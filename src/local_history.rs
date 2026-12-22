//! Persistent local edit timeline and atomic rollback store.
//!
//! Records content-addressed snapshots on file save and idle edit pauses so
//! users can select any earlier timespan across multiple files even without
//! Git commits. Also stores pre-patch rollback points before applying a
//! surgical un-patch.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::diff::{self, DiffTag};

const MAX_BLOB_BYTES: usize = 2 * 1024 * 1024;
const MAX_ENTRIES: usize = 2_000;
const MAX_ROLLBACKS: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapshotKind {
    Save,
    Idle,
    #[allow(dead_code)]
    PrePatch,
    Rollback,
}

impl SnapshotKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Save => "Save",
            Self::Idle => "Auto",
            Self::PrePatch => "Pre-patch",
            Self::Rollback => "Un-patch",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineEntry {
    pub id: u64,
    pub timestamp: i64,
    pub rel_path: String,
    pub kind: SnapshotKind,
    pub before_blob: Option<String>,
    pub after_blob: Option<String>,
    pub added: usize,
    pub removed: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollbackFile {
    pub rel_path: String,
    pub had_file: bool,
    pub blob: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RollbackPoint {
    pub id: u64,
    pub timestamp: i64,
    pub label: String,
    pub files: Vec<RollbackFile>,
}

pub struct LocalHistory {
    dir: Option<PathBuf>,
    pub entries: Vec<TimelineEntry>,
    pub rollbacks: Vec<RollbackPoint>,
    /// Last known text per repo-relative path (written to blob store only on edit).
    baselines: HashMap<String, String>,
    /// In-memory fallback blob store (used when `dir` is `None` or unwritable).
    mem_blobs: HashMap<String, String>,
    next_id: u64,
}

impl Default for LocalHistory {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl LocalHistory {
    pub fn in_memory() -> Self {
        Self {
            dir: None,
            entries: Vec::new(),
            rollbacks: Vec::new(),
            baselines: HashMap::new(),
            mem_blobs: HashMap::new(),
            next_id: 1,
        }
    }

    pub fn workspace_dir(base_config_dir: &Path, workspace_root: &Path) -> PathBuf {
        let h = fnv1a_64(
            workspace_root.to_string_lossy().as_bytes(),
            0xcbf29ce484222325,
        );
        base_config_dir.join("timeline").join(format!("{h:016x}"))
    }

    pub fn open(dir: Option<PathBuf>) -> Self {
        let Some(dir) = dir else {
            return Self::in_memory();
        };
        let blobs = dir.join("blobs");
        if fs::create_dir_all(&blobs).is_err() {
            return Self::in_memory();
        }
        let mut entries: Vec<TimelineEntry> = read_jsonl(&dir.join("journal.jsonl"));
        let mut pruned = false;
        if entries.len() > MAX_ENTRIES {
            entries.drain(..entries.len() - MAX_ENTRIES);
            pruned = true;
        }
        if pruned {
            let _ = rewrite_jsonl(&dir.join("journal.jsonl"), &entries);
        }
        let mut rollbacks: Vec<RollbackPoint> = read_jsonl(&dir.join("rollbacks.jsonl"));
        if rollbacks.len() > MAX_ROLLBACKS {
            rollbacks.drain(..rollbacks.len() - MAX_ROLLBACKS);
            let _ = rewrite_jsonl(&dir.join("rollbacks.jsonl"), &rollbacks);
        }
        let next_id = entries
            .iter()
            .map(|e| e.id)
            .chain(rollbacks.iter().map(|r| r.id))
            .max()
            .unwrap_or(0)
            + 1;
        Self {
            dir: Some(dir),
            entries,
            rollbacks,
            baselines: HashMap::new(),
            mem_blobs: HashMap::new(),
            next_id,
        }
    }

    /// Record an initial in-memory baseline for `rel` without creating a
    /// journal entry until the file actually changes.
    pub fn note_baseline(&mut self, rel: &Path, text: &str) {
        if !is_trackable(text) {
            return;
        }
        let key = norm_rel(rel);
        if self.baselines.len() >= 32 && !self.baselines.contains_key(&key) {
            // Evict one arbitrary stale baseline to keep RAM strictly bounded.
            if let Some(old_key) = self.baselines.keys().next().cloned() {
                self.baselines.remove(&old_key);
            }
        }
        self.baselines.insert(key, text.to_owned());
    }

    /// Drop an in-memory baseline when a clean tab closes.
    pub fn forget_baseline(&mut self, rel: &Path) {
        self.baselines.remove(&norm_rel(rel));
    }

    /// Record an edit to `rel` if its content differs from the last baseline.
    /// Returns `true` when a new timeline entry was recorded.
    pub fn record_edit(&mut self, rel: &Path, new_text: &str, kind: SnapshotKind) -> bool {
        if !is_trackable(new_text) {
            return false;
        }
        let key = norm_rel(rel);
        let prev = self.baselines.get(&key).cloned();
        if prev.as_deref() == Some(new_text) {
            return false;
        }
        let Some(before_text) = prev else {
            // First time seeing this file: establish baseline only.
            if self.baselines.len() >= 32 {
                if let Some(old_key) = self.baselines.keys().next().cloned() {
                    self.baselines.remove(&old_key);
                }
            }
            self.baselines.insert(key, new_text.to_owned());
            return false;
        };
        let (added, removed) = line_counts(&before_text, new_text);
        let before_blob = self.store_blob(&before_text);
        let after_blob = self.store_blob(new_text);
        let entry = TimelineEntry {
            id: self.alloc_id(),
            timestamp: now_unix(),
            rel_path: key.clone(),
            kind,
            before_blob,
            after_blob,
            added,
            removed,
        };
        self.baselines.insert(key, new_text.to_owned());
        self.push_entry(entry);
        true
    }

    /// Return `(oldest_idx, newest_idx)` covering entries with
    /// `timestamp >= since_unix`.
    pub fn entries_in_window(&self, since_unix: i64) -> Option<(usize, usize)> {
        let first = self
            .entries
            .iter()
            .position(|e| e.timestamp >= since_unix)?;
        Some((first, self.entries.len() - 1))
    }

    /// Collapse chronological entries in `oldest_idx..=newest_idx` into one
    /// `(rel_path, before, after)` tuple per file (first `before` to last `after`).
    pub fn span_files(
        &self,
        oldest_idx: usize,
        newest_idx: usize,
    ) -> Vec<(PathBuf, Option<String>, Option<String>)> {
        if self.entries.is_empty() || oldest_idx > newest_idx {
            return Vec::new();
        }
        let end = newest_idx.min(self.entries.len() - 1);
        let mut per_file: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
        for e in &self.entries[oldest_idx..=end] {
            per_file
                .entry(e.rel_path.clone())
                .and_modify(|pair| pair.1.clone_from(&e.after_blob))
                .or_insert_with(|| (e.before_blob.clone(), e.after_blob.clone()));
        }
        per_file
            .into_iter()
            .filter_map(|(rel, (b_key, a_key))| {
                let before = b_key.as_deref().and_then(|k| self.read_blob(k));
                let after = a_key.as_deref().and_then(|k| self.read_blob(k));
                if before == after {
                    None
                } else {
                    Some((PathBuf::from(rel), before, after))
                }
            })
            .collect()
    }

    /// Persist a rollback restore point before modifying files on disk.
    pub fn save_rollback(
        &mut self,
        label: String,
        files: Vec<(PathBuf, Option<String>)>,
    ) -> io::Result<RollbackPoint> {
        let mut stored = Vec::with_capacity(files.len());
        for (rel, content) in files {
            let (had_file, blob) = match content {
                Some(text) => {
                    if text.len() > MAX_BLOB_BYTES || text.as_bytes().contains(&0) {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("{} is binary or exceeds rollback limit", rel.display()),
                        ));
                    }
                    let key = self.store_blob_checked(&text)?;
                    (true, Some(key))
                }
                None => (false, None),
            };
            stored.push(RollbackFile {
                rel_path: norm_rel(&rel),
                had_file,
                blob,
            });
        }
        let rp = RollbackPoint {
            id: self.alloc_id(),
            timestamp: now_unix(),
            label,
            files: stored,
        };
        if let Some(dir) = &self.dir {
            append_jsonl(&dir.join("rollbacks.jsonl"), &rp)?;
        }
        self.rollbacks.push(rp.clone());
        if self.rollbacks.len() > MAX_ROLLBACKS {
            self.rollbacks.drain(..self.rollbacks.len() - MAX_ROLLBACKS);
            if let Some(dir) = &self.dir {
                let _ = rewrite_jsonl(&dir.join("rollbacks.jsonl"), &self.rollbacks);
            }
        }
        Ok(rp)
    }

    pub fn latest_rollback(&self) -> Option<&RollbackPoint> {
        self.rollbacks.last()
    }

    pub fn pop_rollback(&mut self) -> Option<RollbackPoint> {
        let rp = self.rollbacks.pop()?;
        if let Some(dir) = &self.dir {
            let _ = rewrite_jsonl(&dir.join("rollbacks.jsonl"), &self.rollbacks);
        }
        Some(rp)
    }

    pub fn read_rollback_files(&self, rp: &RollbackPoint) -> Vec<(PathBuf, Option<String>)> {
        rp.files
            .iter()
            .map(|f| {
                let content = if f.had_file {
                    f.blob.as_deref().and_then(|k| self.read_blob(k))
                } else {
                    None
                };
                (PathBuf::from(&f.rel_path), content)
            })
            .collect()
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn push_entry(&mut self, entry: TimelineEntry) {
        if let Some(dir) = &self.dir {
            let _ = append_jsonl(&dir.join("journal.jsonl"), &entry);
        }
        self.entries.push(entry);
        if self.entries.len() > MAX_ENTRIES {
            self.entries.drain(..self.entries.len() - MAX_ENTRIES);
            if let Some(dir) = &self.dir {
                let _ = rewrite_jsonl(&dir.join("journal.jsonl"), &self.entries);
            }
        }
    }

    fn store_blob(&mut self, text: &str) -> Option<String> {
        self.store_blob_checked(text).ok()
    }

    fn store_blob_checked(&mut self, text: &str) -> io::Result<String> {
        let base = blob_key(text);
        if let Some(dir) = &self.dir {
            let blobs_dir = dir.join("blobs");
            fs::create_dir_all(&blobs_dir)?;
            let mut key = base.clone();
            let mut suffix = 0u32;
            loop {
                let path = blobs_dir.join(&key);
                if path.is_file() {
                    if let Ok(existing) = fs::read_to_string(&path) {
                        if existing == text {
                            return Ok(key);
                        }
                    }
                    suffix += 1;
                    key = format!("{base}_{suffix}");
                } else {
                    fs::write(path, text.as_bytes())?;
                    return Ok(key);
                }
            }
        } else {
            let mut key = base.clone();
            let mut suffix = 0u32;
            while let Some(existing) = self.mem_blobs.get(&key) {
                if existing == text {
                    return Ok(key);
                }
                suffix += 1;
                key = format!("{base}_{suffix}");
            }
            if self.mem_blobs.len() >= 64 {
                if let Some(old) = self.mem_blobs.keys().next().cloned() {
                    self.mem_blobs.remove(&old);
                }
            }
            self.mem_blobs.insert(key.clone(), text.to_owned());
            Ok(key)
        }
    }

    fn read_blob(&self, key: &str) -> Option<String> {
        if let Some(dir) = &self.dir {
            fs::read_to_string(dir.join("blobs").join(key)).ok()
        } else {
            self.mem_blobs.get(key).cloned()
        }
    }
}

fn is_trackable(text: &str) -> bool {
    text.len() <= MAX_BLOB_BYTES && !text.as_bytes().contains(&0)
}

fn norm_rel(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/")
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn fnv1a_64(bytes: &[u8], seed: u64) -> u64 {
    let mut h = seed;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn blob_key(text: &str) -> String {
    let bytes = text.as_bytes();
    let h1 = fnv1a_64(bytes, 0xcbf29ce484222325);
    let mut h2 = 0x84222325cbf29ce4u64;
    for &b in bytes.iter().rev() {
        h2 ^= u64::from(b);
        h2 = h2.wrapping_mul(0x100000001b3);
    }
    format!("{h1:016x}{h2:016x}_{}", bytes.len())
}

fn line_counts(old: &str, new: &str) -> (usize, usize) {
    let a: Vec<String> = old.lines().map(str::to_owned).collect();
    let b: Vec<String> = new.lines().map(str::to_owned).collect();
    let mut added = 0usize;
    let mut removed = 0usize;
    for r in diff::diff_lines(&a, &b) {
        match r.tag {
            DiffTag::Insert => added += 1,
            DiffTag::Delete => removed += 1,
            DiffTag::Equal => {}
        }
    }
    (added, removed)
}

fn read_jsonl<T: for<'de> Deserialize<'de>>(path: &Path) -> Vec<T> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| serde_json::from_str::<T>(line).ok())
        .collect()
}

fn append_jsonl<T: Serialize>(path: &Path, item: &T) -> io::Result<()> {
    let mut line =
        serde_json::to_string(item).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    line.push('\n');
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())
}

fn rewrite_jsonl<T: Serialize>(path: &Path, items: &[T]) -> io::Result<()> {
    let mut buf = String::new();
    for item in items {
        buf.push_str(
            &serde_json::to_string(item)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
        );
        buf.push('\n');
    }
    fs::write(path, buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "oxide-hist-test-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn collapses_multiple_saves_across_files() {
        let mut h = LocalHistory::in_memory();
        h.note_baseline(Path::new("src/a.rs"), "v0\n");
        h.note_baseline(Path::new("src/b.rs"), "b0\n");
        assert!(h.record_edit(Path::new("src/a.rs"), "v1\n", SnapshotKind::Save));
        assert!(h.record_edit(Path::new("src/b.rs"), "b1\n", SnapshotKind::Idle));
        assert!(h.record_edit(Path::new("src/a.rs"), "v2\n", SnapshotKind::Save));

        let files = h.span_files(0, 2);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].0, PathBuf::from("src/a.rs"));
        assert_eq!(files[0].1.as_deref(), Some("v0\n"));
        assert_eq!(files[0].2.as_deref(), Some("v2\n"));
        assert_eq!(files[1].0, PathBuf::from("src/b.rs"));
        assert_eq!(files[1].1.as_deref(), Some("b0\n"));
        assert_eq!(files[1].2.as_deref(), Some("b1\n"));
    }

    #[test]
    fn skips_duplicate_and_binary_snapshots() {
        let mut h = LocalHistory::in_memory();
        h.note_baseline(Path::new("a.rs"), "same\n");
        assert!(!h.record_edit(Path::new("a.rs"), "same\n", SnapshotKind::Save));
        assert!(!h.record_edit(Path::new("bin.dat"), "abc\0def", SnapshotKind::Save));
        let giant = "x".repeat(MAX_BLOB_BYTES + 1);
        assert!(!h.record_edit(Path::new("big.txt"), &giant, SnapshotKind::Save));
        assert!(h.entries.is_empty());
    }

    #[test]
    fn persists_journal_and_rollbacks_across_reload() {
        let d = tmp_dir("persist");
        {
            let mut h = LocalHistory::open(Some(d.clone()));
            h.note_baseline(Path::new("src/main.rs"), "fn main() {}\n");
            assert!(h.record_edit(
                Path::new("src/main.rs"),
                "fn main() { println!(\"hi\"); }\n",
                SnapshotKind::Save,
            ));
            h.save_rollback(
                "Un-patch test".into(),
                vec![(PathBuf::from("src/main.rs"), Some("before\n".into()))],
            )
            .unwrap();
        }
        let mut reloaded = LocalHistory::open(Some(d.clone()));
        assert_eq!(reloaded.entries.len(), 1);
        let span = reloaded.span_files(0, 0);
        assert_eq!(span[0].1.as_deref(), Some("fn main() {}\n"));
        let rp = reloaded.pop_rollback().unwrap();
        assert_eq!(rp.label, "Un-patch test");
        let files = reloaded.read_rollback_files(&rp);
        assert_eq!(files[0].1.as_deref(), Some("before\n"));
        assert!(reloaded.latest_rollback().is_none());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn forget_baseline_and_cache_bounds_stay_capped() {
        let mut h = LocalHistory::in_memory();
        h.note_baseline(Path::new("src/a.rs"), "v0\n");
        assert_eq!(h.baselines.len(), 1);
        h.forget_baseline(Path::new("src/a.rs"));
        assert!(h.baselines.is_empty());

        for i in 0..80 {
            let path = format!("src/file_{i}.rs");
            h.note_baseline(Path::new(&path), &format!("initial_{i}\n"));
            let _ = h.record_edit(
                Path::new(&path),
                &format!("edited_{i}\n"),
                SnapshotKind::Save,
            );
        }
        assert!(h.baselines.len() <= 32);
        assert!(h.mem_blobs.len() <= 64);
    }
}
