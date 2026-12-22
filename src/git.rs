//! Real Git integration: async status snapshot, index/worktree actions,
//! and HEAD/index/working diffs. All invocations use `Command` args —
//! never interpolated shell strings; `--literal-pathspecs` and `--` guard
//! every path operand.

use eframe::egui;
use std::ffi::OsString;
#[cfg(unix)]
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitEntry {
    /// Repo-relative path.
    pub path: PathBuf,
    /// Rename source when the index reports one.
    pub original_path: Option<PathBuf>,
    /// Index (staged) status letter, ' ' = clean.
    pub index: char,
    /// Worktree (unstaged) status letter, ' ' = clean.
    pub worktree: char,
}

impl GitEntry {
    pub fn is_staged(&self) -> bool {
        self.index != ' ' && self.index != '?' && self.index != '!'
    }
    pub fn is_unstaged(&self) -> bool {
        self.worktree != ' ' && self.worktree != '!'
    }
    pub fn is_untracked(&self) -> bool {
        self.index == '?'
    }
    pub fn is_conflicted(&self) -> bool {
        self.index == 'U'
            || self.worktree == 'U'
            || matches!((self.index, self.worktree), ('D', 'D') | ('A', 'A'))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitSnapshot {
    pub root: PathBuf,
    pub branch: String,
    pub head: Option<String>,
    pub entries: Vec<GitEntry>,
    /// Tracking branch (`origin/main`), None when unset or gone.
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// A merge, rebase, cherry-pick or revert waiting to be finished.
    pub state: RepoState,
    /// At least one remote is configured.
    pub has_remote: bool,
    /// Primary remote URL (`origin`, else first configured remote).
    pub remote_url: Option<String>,
}

/// Multi-step operation git has paused, usually on a conflict.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepoState {
    #[default]
    Clean,
    Merging,
    Rebasing,
    CherryPicking,
    Reverting,
}

impl RepoState {
    pub fn label(self) -> Option<&'static str> {
        match self {
            RepoState::Clean => None,
            RepoState::Merging => Some("Merge"),
            RepoState::Rebasing => Some("Rebase"),
            RepoState::CherryPicking => Some("Cherry-pick"),
            RepoState::Reverting => Some("Revert"),
        }
    }
    /// Subcommand that takes `--continue` / `--abort` for this state.
    pub fn command(self) -> Option<&'static str> {
        match self {
            RepoState::Clean => None,
            RepoState::Merging => Some("merge"),
            RepoState::Rebasing => Some("rebase"),
            RepoState::CherryPicking => Some("cherry-pick"),
            RepoState::Reverting => Some("revert"),
        }
    }
}

/// Branches, tags, stashes and remotes, loaded on demand for menus.
#[derive(Clone, Debug, Default)]
pub struct GitRefs {
    pub branches: Vec<String>,
    pub remote_branches: Vec<String>,
    pub tags: Vec<String>,
    /// `stash@{n}` subjects, newest first.
    pub stashes: Vec<String>,
    /// (name, fetch url)
    pub remotes: Vec<(String, String)>,
}

/// One user-level git command: steps run in order and stop at the first
/// failure. Every argument is passed as-is (never through a shell).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitOp {
    pub title: String,
    pub steps: Vec<Vec<OsString>>,
    /// Talks to a remote: runs on its own thread with a longer timeout.
    pub network: bool,
    /// Commit message this op records; the composer clears it on success.
    pub message: Option<String>,
    /// Web page to open once every step succeeded (pull requests).
    pub open_url: Option<String>,
    /// Undo the last commit, restoring its message to the composer.
    pub undo_commit: bool,
}

impl GitOp {
    pub fn new(title: impl Into<String>, args: &[&str]) -> Self {
        Self {
            title: title.into(),
            steps: vec![args.iter().map(OsString::from).collect()],
            network: false,
            message: None,
            open_url: None,
            undo_commit: false,
        }
    }
    /// Owned arguments, for values typed by the user (branch names, messages).
    pub fn args(title: impl Into<String>, args: Vec<String>) -> Self {
        let mut op = Self::new(title, &[]);
        op.steps = vec![args.into_iter().map(OsString::from).collect()];
        op
    }
    pub fn then(mut self, args: &[&str]) -> Self {
        self.steps.push(args.iter().map(OsString::from).collect());
        self
    }
    pub fn then_args(mut self, args: Vec<String>) -> Self {
        self.steps
            .push(args.into_iter().map(OsString::from).collect());
        self
    }
    pub fn net(mut self) -> Self {
        self.network = true;
        self
    }
    pub fn records(mut self, message: &str) -> Self {
        self.message = Some(message.to_owned());
        self
    }
    pub fn undo_last_commit() -> Self {
        let mut op = Self::new("Undo Last Commit", &[]);
        op.steps.clear();
        op.undo_commit = true;
        op
    }
}

impl GitSnapshot {
    #[allow(dead_code)] // used by explorer/gutter decorations in the same module
    pub fn entry(&self, abs: &Path) -> Option<&GitEntry> {
        let relative = abs.strip_prefix(&self.root).ok()?;
        self.entries.iter().find(|e| e.path == relative)
    }
    pub fn staged(&self) -> impl Iterator<Item = &GitEntry> {
        self.entries.iter().filter(|e| e.is_staged())
    }
    pub fn changed(&self) -> impl Iterator<Item = &GitEntry> {
        self.entries
            .iter()
            .filter(|e| e.is_unstaged() || e.is_untracked())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitFile {
    /// Repo-relative path (new path for renames/copies).
    pub path: PathBuf,
    /// Rename/copy source path when present.
    pub original_path: Option<PathBuf>,
    /// Single status letter: 'A', 'M', 'D', 'R', 'C', etc.
    pub status: char,
}

#[derive(Clone, Debug)]
pub struct GitDiff {
    pub path: PathBuf,
    pub staged: bool,
    /// None when the baseline side does not exist (unborn HEAD / untracked).
    pub old_text: Option<String>,
    /// None when the file is absent on disk (deleted).
    pub new_text: Option<String>,
    pub error: Option<String>,
    /// Custom `(left, right)` labels for commit/history diffs; read-only when `Some`.
    pub labels: Option<(String, String)>,
}

/// What the user asked the worker to do (needed to react to outcomes).
#[derive(Debug, PartialEq)]
pub enum ActionKind {
    Stage,
    Unstage,
    Commit {
        message: String,
    },
    Discard {
        path: PathBuf,
    },
    Op {
        title: String,
        message: Option<String>,
        open_url: Option<String>,
        /// Message of an undone commit, for the composer.
        restore: Option<String>,
    },
    /// A hunk was written to the index or (`worktree`) to disk.
    Hunk {
        path: PathBuf,
        worktree: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Commit {
    pub id: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub author: String,
    pub date: String,
    /// Unix author timestamp (`%at`).
    pub time: i64,
}

#[derive(Clone, Debug)]
pub struct SpanFileData {
    pub rel_path: PathBuf,
    pub original_path: Option<PathBuf>,
    pub before: Option<String>,
    pub after: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct FileRevision {
    pub commit: Commit,
    pub file: CommitFile,
}

#[derive(Clone, Debug)]
pub struct CommitDetails {
    pub commit: Commit,
    pub body: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer: String,
    pub committer_date: String,
    pub pr_number: Option<u64>,
    pub files_changed: usize,
    pub insertions: usize,
    pub deletions: usize,
}

pub enum GitResult {
    History {
        head: String,
        commits: Result<Vec<Commit>, String>,
    },
    CommitFiles {
        commit: String,
        to_head: bool,
        files: Result<Vec<CommitFile>, String>,
    },
    FileHistory {
        rel: PathBuf,
        head: Option<String>,
        revisions: Result<Vec<FileRevision>, String>,
    },
    CommitDetails {
        commit: String,
        details: Result<CommitDetails, String>,
    },
    RangeFiles {
        id: u64,
        label: String,
        files: Result<Vec<SpanFileData>, String>,
    },
    Blame {
        path: PathBuf,
        sig: usize,
        lines: Vec<crate::project::BlameLine>,
    },
    Snapshot(Box<Result<GitSnapshot, String>>),
    Action {
        kind: ActionKind,
        ok: bool,
        message: String,
    },
    Diff {
        id: u64,
        diff: Result<GitDiff, String>,
    },
    Index {
        path: PathBuf,
        text: Option<String>,
    },
    Refs(Result<GitRefs, String>),
}

enum GitRequest {
    History {
        root: PathBuf,
        head: String,
    },
    CommitFiles {
        root: PathBuf,
        commit: String,
        to_head: bool,
    },
    FileHistory {
        root: PathBuf,
        rel: PathBuf,
        head: Option<String>,
    },
    CommitDetails {
        root: PathBuf,
        commit: String,
    },
    RangeFiles {
        id: u64,
        root: PathBuf,
        oldest: String,
        newest: String,
    },
    Blame {
        root: PathBuf,
        path: PathBuf,
        rel: String,
        sig: usize,
    },
    Status {
        dir: PathBuf,
    },
    Refs {
        root: PathBuf,
    },
    Index {
        root: PathBuf,
        rel: PathBuf,
    },
    Action(GitAction),
    Diff {
        id: u64,
        root: PathBuf,
        entry: GitEntry,
        staged: bool,
        has_head: bool,
    },
    CommitDiff {
        id: u64,
        root: PathBuf,
        rel: PathBuf,
        original_path: Option<PathBuf>,
        old_rev: Option<String>,
        new_rev: Option<String>,
        labels: (String, String),
    },
}

#[derive(Debug)]
enum GitAction {
    Stage {
        root: PathBuf,
        paths: Vec<PathBuf>,
    },
    Unstage {
        root: PathBuf,
        paths: Vec<PathBuf>,
        has_head: bool,
    },
    Commit {
        root: PathBuf,
        message: String,
    },
    Discard {
        root: PathBuf,
        path: PathBuf,
    },
    Op {
        root: PathBuf,
        op: GitOp,
    },
    /// Replace a path's index blob with `content` if the index still holds
    /// `base` (None = not in the index).
    WriteIndex {
        root: PathBuf,
        rel: PathBuf,
        base: Option<String>,
        content: String,
    },
    /// Replace a file on disk with `content` if it still reads `base`.
    WriteWorktree {
        root: PathBuf,
        rel: PathBuf,
        base: String,
        content: String,
    },
}

/// Owns the worker thread; the channel serialises operations — requests
/// are always accepted (no dropped clicks) and `pending` tracks them.
pub struct GitState {
    pub snapshot: Option<Arc<GitSnapshot>>,
    history_head: Option<String>,
    pub history: Option<Result<Vec<Commit>, String>>,
    commit_files: std::collections::HashMap<(String, bool), Result<Vec<CommitFile>, String>>,
    commit_files_pending: std::collections::HashSet<(String, bool)>,
    file_history:
        std::collections::HashMap<(PathBuf, Option<String>), Result<Vec<FileRevision>, String>>,
    file_history_pending: std::collections::HashSet<(PathBuf, Option<String>)>,
    commit_details: std::collections::HashMap<String, Result<CommitDetails, String>>,
    commit_details_pending: std::collections::HashSet<String>,
    blame_pending: Option<(PathBuf, usize)>,
    pending_actions: usize,
    tx: Sender<GitRequest>,
    rx: Receiver<GitResult>,
    /// Network operations report here from their own threads.
    result_tx: Sender<GitResult>,
    /// Titles of network operations still running.
    pub running: Vec<String>,
    pub refs: Option<GitRefs>,
    refs_pending: bool,
    pending: usize,
    diff_tag: u64,
    range_tag: u64,
    pub last_error: Option<String>,
    ctx: egui::Context,
}

impl GitState {
    pub fn new(ctx: egui::Context) -> Self {
        let (tx, wrx) = channel::<GitRequest>();
        let (wtx, rx) = channel::<GitResult>();
        let result_tx = wtx.clone();
        let wctx = ctx.clone();
        thread::spawn(move || {
            let mut status_cache = StatusCache::default();
            let mut last_status: Option<Result<GitSnapshot, String>> = None;
            while let Ok(req) = wrx.recv() {
                let mut should_repaint = true;
                let res = match req {
                    GitRequest::History { root, head } => GitResult::History {
                        commits: history(&root, &head),
                        head,
                    },
                    GitRequest::CommitFiles {
                        root,
                        commit,
                        to_head,
                    } => GitResult::CommitFiles {
                        files: commit_files(&root, &commit, to_head),
                        commit,
                        to_head,
                    },
                    GitRequest::FileHistory { root, rel, head } => GitResult::FileHistory {
                        revisions: file_history(&root, &rel),
                        rel,
                        head,
                    },
                    GitRequest::CommitDetails { root, commit } => GitResult::CommitDetails {
                        details: commit_details(&root, &commit),
                        commit,
                    },
                    GitRequest::RangeFiles {
                        id,
                        root,
                        oldest,
                        newest,
                    } => {
                        let o_short = &oldest[..oldest.len().min(7)];
                        let n_short = &newest[..newest.len().min(7)];
                        let label = if oldest == newest {
                            format!("Commit {o_short}")
                        } else {
                            format!("{o_short}..{n_short}")
                        };
                        GitResult::RangeFiles {
                            id,
                            label,
                            files: range_files(&root, &oldest, &newest),
                        }
                    }
                    GitRequest::Blame {
                        root,
                        path,
                        rel,
                        sig,
                    } => GitResult::Blame {
                        lines: blame_file(&root, &rel),
                        path,
                        sig,
                    },
                    GitRequest::Status { dir } => {
                        let next = status_cached(&dir, &mut status_cache);
                        if last_status.as_ref() == Some(&next) {
                            should_repaint = false;
                        } else {
                            last_status = Some(next.clone());
                        }
                        GitResult::Snapshot(Box::new(next))
                    }
                    GitRequest::Refs { root } => GitResult::Refs(refs(&root)),
                    GitRequest::Action(a) => {
                        last_status = None;
                        status_cache.invalidate_config();
                        let (kind, ok, message) = run_action(a);
                        GitResult::Action { kind, ok, message }
                    }
                    GitRequest::Index { root, rel } => {
                        let t = show_blob_limited(&root, &spec(":", &rel)).ok();
                        GitResult::Index {
                            path: root.join(rel),
                            text: t,
                        }
                    }
                    GitRequest::Diff {
                        id,
                        root,
                        entry,
                        staged,
                        has_head,
                    } => GitResult::Diff {
                        id,
                        diff: diff(&root, &entry, staged, has_head),
                    },
                    GitRequest::CommitDiff {
                        id,
                        root,
                        rel,
                        original_path,
                        old_rev,
                        new_rev,
                        labels,
                    } => GitResult::Diff {
                        id,
                        diff: commit_diff(
                            &root,
                            &rel,
                            original_path.as_deref(),
                            old_rev.as_deref(),
                            new_rev.as_deref(),
                            labels,
                        ),
                    },
                };
                if wtx.send(res).is_err() {
                    return;
                }
                if should_repaint {
                    wctx.request_repaint();
                }
            }
        });
        Self {
            snapshot: None,
            history_head: None,
            history: None,
            commit_files: std::collections::HashMap::new(),
            commit_files_pending: std::collections::HashSet::new(),
            file_history: std::collections::HashMap::new(),
            file_history_pending: std::collections::HashSet::new(),
            commit_details: std::collections::HashMap::new(),
            commit_details_pending: std::collections::HashSet::new(),
            blame_pending: None,
            pending_actions: 0,
            tx,
            rx,
            result_tx,
            running: Vec::new(),
            refs: None,
            refs_pending: false,
            pending: 0,
            diff_tag: 0,
            range_tag: 0,
            last_error: None,
            ctx,
        }
    }

    /// Workspace changed: replace the whole worker so no stale result can
    /// ever arrive (old thread dies when its request channel drops).
    pub fn reset(&mut self, root: PathBuf) {
        *self = GitState::new(self.ctx.clone());
        self.request_status(root);
    }

    fn send(&mut self, r: GitRequest) {
        let action = matches!(r, GitRequest::Action(_));
        if self.tx.send(r).is_ok() {
            self.pending_actions += usize::from(action);
            self.pending += 1;
        }
    }

    /// Only read the log when the graph is visible and HEAD has changed.
    pub fn request_history(&mut self, snap: &GitSnapshot, refresh: bool) {
        if !refresh && snap.head == self.history_head {
            return;
        }
        self.history_head.clone_from(&snap.head);
        self.history = None;
        self.commit_files.retain(|(_, to_head), _| !*to_head);
        self.commit_files_pending.retain(|(_, to_head)| !*to_head);
        if let Some(head) = &snap.head {
            self.send(GitRequest::History {
                root: snap.root.clone(),
                head: head.clone(),
            });
        }
    }

    pub fn accept_history(&mut self, head: &str, commits: Result<Vec<Commit>, String>) {
        if self.history_head.as_deref() == Some(head) {
            self.history = Some(commits);
        }
    }

    /// Cached changed-file list for a commit (`to_head = false` shows changes
    /// introduced in the commit; `true` shows changes between the commit and `HEAD`).
    pub fn commit_files(
        &self,
        commit: &str,
        to_head: bool,
    ) -> Option<&Result<Vec<CommitFile>, String>> {
        self.commit_files.get(&(commit.to_owned(), to_head))
    }

    /// Lazily load changed files for `commit` if not already cached or in flight.
    pub fn request_commit_files(&mut self, root: &Path, commit: &str, to_head: bool) {
        let key = (commit.to_owned(), to_head);
        if self.commit_files.contains_key(&key) || self.commit_files_pending.contains(&key) {
            return;
        }
        self.commit_files_pending.insert(key);
        self.send(GitRequest::CommitFiles {
            root: root.to_path_buf(),
            commit: commit.to_owned(),
            to_head,
        });
    }

    pub fn accept_commit_files(
        &mut self,
        commit: String,
        to_head: bool,
        files: Result<Vec<CommitFile>, String>,
    ) {
        let key = (commit, to_head);
        self.commit_files_pending.remove(&key);
        if self.commit_files.len() >= 128 {
            self.commit_files.clear();
        }
        self.commit_files.insert(key, files);
    }

    /// Cached revision history for `rel` at `head` (`--follow`).
    pub fn file_history(
        &self,
        rel: &Path,
        head: Option<&str>,
    ) -> Option<&Result<Vec<FileRevision>, String>> {
        self.file_history
            .get(&(rel.to_path_buf(), head.map(str::to_owned)))
    }

    pub fn request_file_history(&mut self, root: &Path, rel: PathBuf, head: Option<String>) {
        let key = (rel.clone(), head.clone());
        if self.file_history.contains_key(&key) || self.file_history_pending.contains(&key) {
            return;
        }
        self.file_history_pending.insert(key);
        self.send(GitRequest::FileHistory {
            root: root.to_path_buf(),
            rel,
            head,
        });
    }

    pub fn accept_file_history(
        &mut self,
        rel: PathBuf,
        head: Option<String>,
        revisions: Result<Vec<FileRevision>, String>,
    ) {
        let key = (rel, head);
        self.file_history_pending.remove(&key);
        if self.file_history.len() >= 64 {
            self.file_history.clear();
        }
        self.file_history.insert(key, revisions);
    }

    /// Cached rich commit metadata + inferred PR number.
    pub fn commit_details(&self, commit: &str) -> Option<&Result<CommitDetails, String>> {
        self.commit_details.get(commit)
    }

    pub fn request_commit_details(&mut self, root: &Path, commit: &str) {
        if !is_valid_oid(commit)
            || self.commit_details.contains_key(commit)
            || self.commit_details_pending.contains(commit)
        {
            return;
        }
        self.commit_details_pending.insert(commit.to_owned());
        self.send(GitRequest::CommitDetails {
            root: root.to_path_buf(),
            commit: commit.to_owned(),
        });
    }

    pub fn accept_commit_details(
        &mut self,
        commit: String,
        details: Result<CommitDetails, String>,
    ) {
        self.commit_details_pending.remove(&commit);
        if self.commit_details.len() >= 128 {
            self.commit_details.clear();
        }
        self.commit_details.insert(commit, details);
    }

    /// Queue async `git blame --porcelain` for `path` unless already in flight.
    pub fn request_blame(&mut self, root: &Path, path: PathBuf, rel: String, sig: usize) {
        let key = (path.clone(), sig);
        if self.blame_pending.as_ref() == Some(&key) {
            return;
        }
        self.blame_pending = Some(key);
        self.send(GitRequest::Blame {
            root: root.to_path_buf(),
            path,
            rel,
            sig,
        });
    }

    pub fn accept_blame(&mut self, path: &Path, sig: usize) {
        if self
            .blame_pending
            .as_ref()
            .is_some_and(|(p, s)| p == path && *s == sig)
        {
            self.blame_pending = None;
        }
    }

    /// Fetch before/after file snapshots for a single commit or commit range
    /// (`oldest..=newest`). Returns a monotonically increasing request tag.
    pub fn request_range_files(&mut self, root: &Path, oldest: String, newest: String) -> u64 {
        self.range_tag += 1;
        let id = self.range_tag;
        self.send(GitRequest::RangeFiles {
            id,
            root: root.to_path_buf(),
            oldest,
            newest,
        });
        id
    }

    /// Request a read-only diff between two revisions (or empty baseline if `old_rev` is `None`).
    pub fn request_commit_diff(
        &mut self,
        root: &Path,
        file: &CommitFile,
        old_rev: Option<String>,
        new_rev: Option<String>,
        labels: (String, String),
    ) {
        self.diff_tag += 1;
        self.send(GitRequest::CommitDiff {
            id: self.diff_tag,
            root: root.to_path_buf(),
            rel: file.path.clone(),
            original_path: file.original_path.clone(),
            old_rev,
            new_rev,
            labels,
        });
    }

    /// Auto status refresh only when the queue is idle.
    pub fn request_status(&mut self, dir: PathBuf) {
        if self.pending == 0 {
            self.send(GitRequest::Status { dir });
        }
    }

    pub fn stage(&mut self, root: &Path, paths: Vec<PathBuf>) {
        self.send(GitRequest::Action(GitAction::Stage {
            root: root.to_path_buf(),
            paths,
        }));
    }

    pub fn unstage(&mut self, root: &Path, paths: Vec<PathBuf>, has_head: bool) {
        self.send(GitRequest::Action(GitAction::Unstage {
            root: root.to_path_buf(),
            paths,
            has_head,
        }));
    }

    pub fn commit(&mut self, root: &Path, message: String) {
        self.send(GitRequest::Action(GitAction::Commit {
            root: root.to_path_buf(),
            message,
        }));
    }

    /// Restore a tracked file from the index — UI must confirm first.
    pub fn discard(&mut self, root: &Path, path: PathBuf) {
        self.send(GitRequest::Action(GitAction::Discard {
            root: root.to_path_buf(),
            path,
        }));
    }

    /// Run a user-level command. Network commands get their own thread so a
    /// slow push never blocks status or diffs.
    pub fn run(&mut self, root: &Path, op: GitOp) {
        self.refs = None;
        if !op.network {
            self.send(GitRequest::Action(GitAction::Op {
                root: root.to_path_buf(),
                op,
            }));
            return;
        }
        self.pending_actions += 1;
        self.pending += 1;
        self.running.push(op.title.clone());
        let tx = self.result_tx.clone();
        let ctx = self.ctx.clone();
        let root = root.to_path_buf();
        thread::spawn(move || {
            let (kind, ok, message) = run_action(GitAction::Op { root, op });
            let _ = tx.send(GitResult::Action { kind, ok, message });
            ctx.request_repaint();
        });
    }

    /// Load branches, tags, stashes and remotes once; `run` invalidates.
    pub fn request_refs(&mut self, root: &Path) {
        if self.refs.is_none() && !self.refs_pending {
            self.refs_pending = true;
            self.send(GitRequest::Refs {
                root: root.to_path_buf(),
            });
        }
    }

    /// Write one hunk's result into the index.
    pub fn write_index(
        &mut self,
        root: &Path,
        rel: PathBuf,
        base: Option<String>,
        content: String,
    ) {
        self.send(GitRequest::Action(GitAction::WriteIndex {
            root: root.to_path_buf(),
            rel,
            base,
            content,
        }));
    }

    /// Write one hunk's result to the working tree.
    pub fn write_worktree(&mut self, root: &Path, rel: PathBuf, base: String, content: String) {
        self.send(GitRequest::Action(GitAction::WriteWorktree {
            root: root.to_path_buf(),
            rel,
            base,
            content,
        }));
    }

    /// Invalidate any pending diff result (navigating away).
    pub fn cancel_diff(&mut self) {
        self.diff_tag += 1;
    }

    /// Index baseline text of a path (for editor gutter markers).
    pub fn request_index(&mut self, root: &Path, rel: PathBuf) {
        self.send(GitRequest::Index {
            root: root.to_path_buf(),
            rel,
        });
    }

    /// Newer diff requests supersede older queued ones.
    pub fn request_diff(&mut self, root: &Path, entry: &GitEntry, staged: bool, has_head: bool) {
        self.diff_tag += 1;
        self.send(GitRequest::Diff {
            id: self.diff_tag,
            root: root.to_path_buf(),
            entry: entry.clone(),
            staged,
            has_head,
        });
    }

    /// Drains one result; stale diff responses are dropped here.
    pub fn poll(&mut self) -> Option<GitResult> {
        loop {
            match self.rx.try_recv() {
                Ok(r) => {
                    self.pending = self.pending.saturating_sub(1);
                    if let GitResult::Action { kind, .. } = &r {
                        self.pending_actions -= 1;
                        if let ActionKind::Op { title, .. } = kind {
                            if let Some(i) = self.running.iter().position(|t| t == title) {
                                self.running.remove(i);
                            }
                        }
                    }
                    if let GitResult::Refs(refs) = &r {
                        self.refs_pending = false;
                        self.refs = refs.as_ref().ok().cloned();
                    }
                    if let GitResult::Diff { id, .. } = &r {
                        if *id != self.diff_tag {
                            continue;
                        }
                    }
                    return Some(r);
                }
                Err(_) => return None,
            }
        }
    }

    pub fn action_pending(&self) -> bool {
        self.pending_actions > 0
    }
}

fn git_output(command: &mut Command) -> std::io::Result<std::process::Output> {
    git_output_for(command, 120)
}

fn git_output_for(command: &mut Command, secs: u64) -> std::io::Result<std::process::Output> {
    // Never wait on a credential prompt nobody can see; helpers still work.
    command.env("GIT_TERMINAL_PROMPT", "0");
    // No editor can open here: accept the default message (merge, revert,
    // rebase --continue). ":" is git's own "skip the editor" value.
    command.env("GIT_EDITOR", ":");
    crate::process::capture(
        command,
        crate::process::Limits {
            timeout: std::time::Duration::from_secs(secs),
            stdout: 16 * 1024 * 1024,
            stderr: 256 * 1024,
        },
    )
}

fn git(root: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    git_output(Command::new("git").current_dir(root).args(args)).map_err(|e| format!("git: {e}"))
}

/// Walk up from `dir` to the repository working-tree root.
pub fn repo_root(dir: &Path) -> Option<PathBuf> {
    let out = git(dir, &["rev-parse", "--show-toplevel"]).ok()?;
    if !out.status.success() {
        return None;
    }
    let mut b = out.stdout;
    if b.last() == Some(&b'\n') {
        b.pop(); // exactly the trailing newline, nothing else
    }
    Some(same_form_as(dir, bytes_to_path(b)))
}

/// Git prints its root fully resolved: symlinks followed (`/private/var` on
/// macOS), long Windows names with `/` separators. Callers `strip_prefix`
/// paths built from the folder the user opened, so return the ancestor of
/// `dir` that is the same directory, in `dir`'s own spelling. Falls back to
/// git's spelling when no ancestor matches.
fn same_form_as(dir: &Path, top: PathBuf) -> PathBuf {
    let Ok(target) = std::fs::canonicalize(&top) else {
        return top;
    };
    dir.ancestors()
        .find(|a| std::fs::canonicalize(a).is_ok_and(|c| c == target))
        .map(Path::to_path_buf)
        .unwrap_or(top)
}

fn branch_of(root: &Path) -> (String, Option<String>) {
    // HEAD may not exist yet (unborn branch): verify separately.
    let head = git(root, &["rev-parse", "--verify", "-q", "HEAD^{commit}"])
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    if let Ok(out) = git(root, &["symbolic-ref", "--short", "-q", "HEAD"]) {
        if out.status.success() {
            return (
                String::from_utf8_lossy(&out.stdout).trim().to_string(),
                head,
            );
        }
    }
    // Detached HEAD: show the short hash.
    if head.is_some() {
        if let Ok(out) = git(root, &["rev-parse", "--short", "HEAD"]) {
            if out.status.success() {
                return (
                    String::from_utf8_lossy(&out.stdout).trim().to_string(),
                    head,
                );
            }
        }
    }
    ("master".into(), head)
}

fn history(root: &Path, head: &str) -> Result<Vec<Commit>, String> {
    let out = git(
        root,
        &[
            "log",
            "--no-show-signature",
            "--topo-order",
            "-100",
            "-z",
            "--format=%H%x00%P%x00%s%x00%an%x00%as%x00%at",
            head,
            "--",
        ],
    )?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let fields: Vec<_> = text.split_terminator('\0').collect();
    Ok(fields
        .as_chunks::<6>()
        .0
        .iter()
        .map(|row| Commit {
            id: row[0].into(),
            parents: row[1].split_whitespace().map(String::from).collect(),
            subject: row[2].into(),
            author: row[3].into(),
            date: row[4].into(),
            time: row[5].trim().parse().unwrap_or(0),
        })
        .collect())
}

#[cfg(unix)]
fn bytes_to_path(b: Vec<u8>) -> PathBuf {
    PathBuf::from(OsString::from_vec(b))
}
#[cfg(not(unix))]
fn bytes_to_path(b: Vec<u8>) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(&b).into_owned())
}

#[derive(Default)]
struct StatusCache {
    dir: PathBuf,
    root: Option<PathBuf>,
    git_dir: Option<PathBuf>,
    common_dir: Option<PathBuf>,
    config_mtime: Option<std::time::SystemTime>,
    has_remote: bool,
    remote_url: Option<String>,
}

impl StatusCache {
    fn invalidate_config(&mut self) {
        self.config_mtime = None;
    }
}

fn resolve_git_dirs(root: &Path) -> Option<(PathBuf, PathBuf)> {
    let out = git(
        root,
        &["rev-parse", "--absolute-git-dir", "--git-common-dir"],
    )
    .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut lines = text.lines();
    let git_dir = PathBuf::from(lines.next().unwrap_or_default());
    let common = lines
        .next()
        .map(|c| {
            let p = PathBuf::from(c);
            if p.is_absolute() {
                p
            } else {
                root.join(p)
            }
        })
        .unwrap_or_else(|| git_dir.clone());
    Some((git_dir, common))
}

fn repo_state_from_dir(git_dir: &Path) -> RepoState {
    if git_dir.join("rebase-merge").is_dir() || git_dir.join("rebase-apply").is_dir() {
        RepoState::Rebasing
    } else if git_dir.join("MERGE_HEAD").is_file() {
        RepoState::Merging
    } else if git_dir.join("CHERRY_PICK_HEAD").is_file() {
        RepoState::CherryPicking
    } else if git_dir.join("REVERT_HEAD").is_file() {
        RepoState::Reverting
    } else {
        RepoState::Clean
    }
}

/// Fast path for reading `(branch, head_oid)` directly from `.git/HEAD` and its
/// loose ref file without spawning two `git` subprocesses. Returns `None` for
/// packed/unborn/detached/non-standard refs so callers fall back to `branch_of`.
fn fast_branch_of(git_dir: &Path, common_dir: &Path) -> Option<(String, Option<String>)> {
    let head_txt = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let trimmed = head_txt.trim();
    if let Some(ref_name) = trimmed.strip_prefix("ref: ") {
        let short = ref_name.strip_prefix("refs/heads/")?;
        let loose = std::fs::read_to_string(common_dir.join(ref_name))
            .or_else(|_| std::fs::read_to_string(git_dir.join(ref_name)))
            .ok()?;
        let oid = loose.trim();
        if oid.len() == 40 && oid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some((short.to_owned(), Some(oid.to_owned())));
        }
    }
    None
}

#[cfg(test)]
fn status(dir: &Path) -> Result<GitSnapshot, String> {
    status_cached(dir, &mut StatusCache::default())
}

fn status_cached(dir: &Path, cache: &mut StatusCache) -> Result<GitSnapshot, String> {
    let reuse = cache.dir == dir
        && cache.root.is_some()
        && cache.git_dir.as_ref().is_some_and(|g| g.exists());
    let (root, git_dir, common_dir) = if reuse {
        (
            cache.root.clone().unwrap(),
            cache.git_dir.clone(),
            cache.common_dir.clone(),
        )
    } else {
        let root = repo_root(dir).ok_or_else(|| "not a git repository".to_string())?;
        let dirs = resolve_git_dirs(&root);
        cache.dir = dir.to_path_buf();
        cache.root = Some(root.clone());
        cache.git_dir = dirs.as_ref().map(|(g, _)| g.clone());
        cache.common_dir = dirs.as_ref().map(|(_, c)| c.clone());
        cache.config_mtime = None;
        (root, cache.git_dir.clone(), cache.common_dir.clone())
    };

    let (branch, head) = match (&git_dir, &common_dir) {
        (Some(gd), Some(cd)) => fast_branch_of(gd, cd).unwrap_or_else(|| branch_of(&root)),
        _ => branch_of(&root),
    };

    let out = git(
        &root,
        &[
            "-c",
            "core.quotepath=false",
            "status",
            "--porcelain=v1",
            "-z",
            "--branch",
            "--untracked-files=all",
        ],
    )?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let (upstream, ahead, behind) = out
        .stdout
        .split(|b| *b == 0)
        .next()
        .and_then(parse_branch_header)
        .unwrap_or_default();

    let state = git_dir
        .as_deref()
        .map(repo_state_from_dir)
        .unwrap_or(RepoState::Clean);

    let (has_remote, remote_url) = if let Some(cd) = &common_dir {
        let cfg_path = cd.join("config");
        let mtime = std::fs::metadata(&cfg_path).and_then(|m| m.modified()).ok();
        if mtime.is_some() && cache.config_mtime == mtime {
            (cache.has_remote, cache.remote_url.clone())
        } else {
            let has_remote =
                std::fs::read_to_string(&cfg_path).is_ok_and(|c| c.contains("[remote \""));
            let remote_url = if has_remote {
                primary_remote_url(&root)
            } else {
                None
            };
            cache.config_mtime = mtime;
            cache.has_remote = has_remote;
            cache.remote_url.clone_from(&remote_url);
            (has_remote, remote_url)
        }
    } else {
        (false, None)
    };

    // Porcelain puts untracked files last. Sort once on the worker so they
    // appear alongside tracked files in the Source Control list.
    let mut entries = parse_porcelain(&out.stdout);
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(GitSnapshot {
        root,
        branch,
        head,
        entries,
        upstream,
        ahead,
        behind,
        state,
        has_remote,
        remote_url,
    })
}

/// `## main...origin/main [ahead 1, behind 2]` -> (upstream, ahead, behind).
fn parse_branch_header(rec: &[u8]) -> Option<(Option<String>, u32, u32)> {
    let s = std::str::from_utf8(rec.strip_prefix(b"## ")?).ok()?;
    let (head, track) = match s.split_once(" [") {
        Some((h, t)) => (h, t.trim_end_matches(']')),
        None => (s, ""),
    };
    if track == "gone" {
        return Some((None, 0, 0));
    }
    let upstream = head.split_once("...").map(|(_, u)| u.to_string());
    let (mut ahead, mut behind) = (0, 0);
    for part in track.split(", ") {
        if let Some(n) = part.strip_prefix("ahead ") {
            ahead = n.parse().unwrap_or(0);
        } else if let Some(n) = part.strip_prefix("behind ") {
            behind = n.parse().unwrap_or(0);
        }
    }
    Some((upstream, ahead, behind))
}

fn refs(root: &Path) -> Result<GitRefs, String> {
    let out = git(
        root,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname)",
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ],
    )?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    let mut r = GitRefs::default();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(b) = line.strip_prefix("refs/heads/") {
            r.branches.push(b.to_owned());
        } else if let Some(b) = line.strip_prefix("refs/remotes/") {
            if !b.ends_with("/HEAD") {
                r.remote_branches.push(b.to_owned());
            }
        } else if let Some(t) = line.strip_prefix("refs/tags/") {
            r.tags.push(t.to_owned());
        }
    }
    if let Ok(o) = git(root, &["stash", "list", "--format=%gs"]) {
        r.stashes = String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(str::to_owned)
            .collect();
    }
    if let Ok(o) = git(root, &["remote", "-v"]) {
        for line in String::from_utf8_lossy(&o.stdout).lines() {
            let mut it = line.split_whitespace();
            if let (Some(name), Some(url), Some("(fetch)")) = (it.next(), it.next(), it.next()) {
                r.remotes.push((name.to_owned(), url.to_owned()));
            }
        }
    }
    Ok(r)
}

/// Parse `git status --porcelain=v1 -z` output.
/// Records are NUL-separated: "XY <path>"; renames append "orig\0" next.
pub fn parse_porcelain(bytes: &[u8]) -> Vec<GitEntry> {
    let mut it = bytes.split(|b| *b == 0);
    let mut out = Vec::new();
    while let Some(rec) = it.next() {
        // `--branch` header ("## main...origin/main"), never a path record.
        if rec.len() < 4 || rec.starts_with(b"## ") {
            continue;
        }
        let index = rec[0] as char;
        let worktree = rec[1] as char;
        // rec[2] is a space; the path occupies the rest of the record.
        let path = bytes_to_path(rec[3..].to_vec());
        let original_path = if index == 'R' || index == 'C' || worktree == 'R' {
            it.next()
                .filter(|p| !p.is_empty())
                .map(|p| bytes_to_path(p.to_vec()))
        } else {
            None
        };
        out.push(GitEntry {
            path,
            original_path,
            index,
            worktree,
        });
    }
    out
}

fn run_action(a: GitAction) -> (ActionKind, bool, String) {
    match a {
        GitAction::Stage { root, paths } => {
            let mut args: Vec<OsString> = vec![
                "--literal-pathspecs".into(),
                "add".into(),
                "-A".into(),
                "--".into(),
            ];
            args.extend(paths.iter().map(|p| p.clone().into_os_string()));
            let (ok, m) = run_args(&root, &args);
            (ActionKind::Stage, ok, m)
        }
        GitAction::Unstage {
            root,
            paths,
            has_head,
        } => {
            let mut args: Vec<OsString> = vec!["--literal-pathspecs".into()];
            if has_head {
                // `reset -q HEAD -- paths` resets only the index.
                args.extend(["reset".into(), "-q".into(), "HEAD".into(), "--".into()]);
            } else {
                // Unborn HEAD: drop index entries only, never disk content.
                args.extend([
                    "rm".into(),
                    "-q".into(),
                    "--cached".into(),
                    "-r".into(),
                    "-f".into(),
                    "--ignore-unmatch".into(),
                    "--".into(),
                ]);
            }
            args.extend(paths.iter().map(|p| p.clone().into_os_string()));
            let (ok, m) = run_args(&root, &args);
            (ActionKind::Unstage, ok, m)
        }
        GitAction::Commit { root, message } => {
            let (ok, m) = run_args(
                &root,
                &["commit".into(), "-m".into(), message.clone().into()],
            );
            (ActionKind::Commit { message }, ok, m)
        }
        GitAction::Discard { root, path } => {
            // Guard: only blob entries may be restored (no submodule/gitlink).
            let ty = git_output(Command::new("git").current_dir(&root).args([
                OsString::from("cat-file"),
                OsString::from("-t"),
                spec(":", &path),
            ]))
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
            if ty != "blob" {
                return (
                    ActionKind::Discard { path },
                    false,
                    format!("cannot discard: not a tracked blob ({ty})"),
                );
            }
            let (ok, m) = run_args(
                &root,
                &[
                    "--literal-pathspecs".into(),
                    "restore".into(),
                    "--worktree".into(),
                    "--".into(),
                    path.clone().into_os_string(),
                ],
            );
            (ActionKind::Discard { path }, ok, m)
        }
        GitAction::Op { root, op } => {
            let mut kind = ActionKind::Op {
                title: op.title.clone(),
                message: op.message.clone(),
                open_url: op.open_url.clone(),
                restore: None,
            };
            if op.undo_commit {
                let (ok, m, restore) = undo_commit(&root);
                if let ActionKind::Op { restore: r, .. } = &mut kind {
                    *r = restore;
                }
                return (kind, ok, m);
            }
            let secs = if op.network { 600 } else { 120 };
            let mut last = String::new();
            for step in &op.steps {
                let (ok, m) = run_args_for(&root, step, secs);
                if !ok {
                    return (kind, false, m);
                }
                if !m.is_empty() {
                    last = m;
                }
            }
            (kind, true, last)
        }
        GitAction::WriteIndex {
            root,
            rel,
            base,
            content,
        } => {
            let r = write_index(&root, &rel, base.as_deref(), &content);
            let ok = r.is_ok();
            (
                ActionKind::Hunk {
                    path: rel,
                    worktree: false,
                },
                ok,
                r.err().unwrap_or_default(),
            )
        }
        GitAction::WriteWorktree {
            root,
            rel,
            base,
            content,
        } => {
            let abs = root.join(&rel);
            let r = match std::fs::read(&abs) {
                Ok(b) if b == base.as_bytes() => {
                    std::fs::write(&abs, content.as_bytes()).map_err(|e| e.to_string())
                }
                Ok(_) => Err("the file changed on disk since this diff was opened".into()),
                Err(e) => Err(e.to_string()),
            };
            let ok = r.is_ok();
            (
                ActionKind::Hunk {
                    path: rel,
                    worktree: true,
                },
                ok,
                r.err().unwrap_or_default(),
            )
        }
    }
}

/// `reset --soft HEAD~1`, or drop HEAD entirely when it is the root commit;
/// returns the undone message so the composer can offer it again.
fn undo_commit(root: &Path) -> (bool, String, Option<String>) {
    let message = git(root, &["log", "-1", "--format=%B"])
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim_end().to_owned());
    let has_parent = git(root, &["rev-parse", "-q", "--verify", "HEAD~1^{commit}"])
        .is_ok_and(|o| o.status.success());
    let args: &[&str] = if has_parent {
        &["reset", "--soft", "HEAD~1"]
    } else {
        &["update-ref", "-d", "HEAD"]
    };
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let (ok, m) = run_args(root, &args);
    (ok, m, message.filter(|_| ok))
}

/// Store `content` as the index blob of `rel`, keeping its file mode, but
/// only if the index still holds `base`: a stale diff never overwrites.
fn write_index(root: &Path, rel: &Path, base: Option<&str>, content: &str) -> Result<(), String> {
    let current = show_blob_limited(root, &spec(":", rel)).ok();
    if current.as_deref() != base {
        return Err("the index changed since this diff was opened; refresh and try again".into());
    }
    let staged = git_output(
        Command::new("git")
            .current_dir(root)
            .args(["ls-files", "-s", "--"])
            .arg(rel),
    )
    .map_err(|e| e.to_string())?;
    let listed = String::from_utf8_lossy(&staged.stdout).into_owned();
    let mode = match listed.split_whitespace().next() {
        Some(m) => m.to_owned(),
        None => file_mode(&root.join(rel)).to_owned(),
    };
    let tmp = std::env::temp_dir().join(format!(
        "oxide-hunk-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default()
    ));
    std::fs::write(&tmp, content.as_bytes()).map_err(|e| e.to_string())?;
    let hashed = git_output(
        Command::new("git")
            .current_dir(root)
            .args(["hash-object", "-w", "--no-filters", "--"])
            .arg(&tmp),
    );
    let _ = std::fs::remove_file(&tmp);
    let hashed = hashed.map_err(|e| e.to_string())?;
    if !hashed.status.success() {
        return Err(String::from_utf8_lossy(&hashed.stderr).trim().to_owned());
    }
    let sha = String::from_utf8_lossy(&hashed.stdout).trim().to_owned();
    let mut info = OsString::from(format!("{mode},{sha},"));
    info.push(index_path(rel));
    let (ok, m) = run_args(
        root,
        &[
            "update-index".into(),
            "--add".into(),
            "--cacheinfo".into(),
            info,
        ],
    );
    if ok {
        Ok(())
    } else {
        Err(m)
    }
}

#[cfg(unix)]
fn file_mode(abs: &Path) -> &'static str {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(abs) {
        Ok(m) if m.permissions().mode() & 0o111 != 0 => "100755",
        _ => "100644",
    }
}
#[cfg(not(unix))]
fn file_mode(_abs: &Path) -> &'static str {
    "100644"
}

/// Index paths always use `/`.
fn index_path(rel: &Path) -> OsString {
    if cfg!(windows) {
        OsString::from(rel.to_string_lossy().replace('\\', "/"))
    } else {
        rel.as_os_str().to_owned()
    }
}

fn run_args(root: &Path, args: &[OsString]) -> (bool, String) {
    run_args_for(root, args, 120)
}

fn run_args_for(root: &Path, args: &[OsString], secs: u64) -> (bool, String) {
    match git_output_for(Command::new("git").current_dir(root).args(args), secs) {
        Ok(o) if o.status.success() => {
            (true, String::from_utf8_lossy(&o.stdout).trim().to_string())
        }
        Ok(o) => {
            // git reports failures on either stream (e.g. "nothing to commit").
            let mut m = String::from_utf8_lossy(&o.stderr).trim().to_string();
            if m.is_empty() {
                m = String::from_utf8_lossy(&o.stdout).trim().to_string();
            }
            (false, m)
        }
        Err(e) => (false, format!("git: {e}")),
    }
}

const MAX_DIFF_BYTES: u64 = 4 * 1024 * 1024;

fn spec(prefix: &str, rel: &Path) -> OsString {
    let mut s = OsString::from(prefix);
    s.push(rel.as_os_str());
    s
}

/// Read a blob only after confirming its size is within the diff budget.
fn show_blob_limited(root: &Path, spec: &OsString) -> Result<String, String> {
    // Submodules/commit objects are not renderable text.
    let ty = git_output(Command::new("git").current_dir(root).args([
        OsString::from("cat-file"),
        OsString::from("-t"),
        spec.clone(),
    ]))
    .map_err(|e| e.to_string())?;
    if !ty.status.success() {
        return Err(String::from_utf8_lossy(&ty.stderr).trim().to_string());
    }
    if String::from_utf8_lossy(&ty.stdout).trim() != "blob" {
        return Err("not a regular file (submodule?) — diff unsupported".into());
    }
    let size = git_output(Command::new("git").current_dir(root).args([
        OsString::from("cat-file"),
        OsString::from("-s"),
        spec.clone(),
    ]))
    .map_err(|e| e.to_string())?;
    if !size.status.success() {
        return Err(String::from_utf8_lossy(&size.stderr).trim().to_string());
    }
    let n: u64 = String::from_utf8_lossy(&size.stdout)
        .trim()
        .parse()
        .map_err(|_| "bad cat-file size".to_string())?;
    if n > MAX_DIFF_BYTES {
        return Err("file too large to diff".into());
    }
    let out = git_output(Command::new("git").current_dir(root).args([
        OsString::from("cat-file"),
        OsString::from("-p"),
        spec.clone(),
    ]))
    .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    text_or_err(out.stdout)
}

fn text_or_err(b: Vec<u8>) -> Result<String, String> {
    if b.contains(&0) {
        return Err("binary file — diff unsupported".into());
    }
    String::from_utf8(b).map_err(|_| "non-UTF-8 file — diff unsupported".into())
}

/// `staged` => HEAD -> index; else index -> worktree. Side existence is
/// decided from the entry's status letters, never stderr text matching.
fn diff(root: &Path, entry: &GitEntry, staged: bool, has_head: bool) -> Result<GitDiff, String> {
    let mut d = GitDiff {
        path: root.join(&entry.path),
        staged,
        old_text: None,
        new_text: None,
        error: None,
        labels: None,
    };
    if entry.is_conflicted() {
        d.error = Some("conflicted file — resolve conflicts first".into());
        return Ok(d);
    }
    if staged {
        // HEAD side: absent when unborn or the index entry is an addition.
        // Renames compare against the ORIGINAL path in HEAD.
        if !has_head || entry.index == 'A' || entry.is_untracked() {
            d.old_text = None;
        } else {
            let head_path = entry.original_path.as_ref().unwrap_or(&entry.path);
            match show_blob_limited(root, &spec("HEAD:", head_path)) {
                Ok(t) => d.old_text = Some(t),
                Err(e) => {
                    d.error = Some(e);
                    return Ok(d);
                }
            }
        }
        // Index side: absent when the index entry is a deletion.
        if entry.index == 'D' {
            d.new_text = None;
        } else {
            match show_blob_limited(root, &spec(":", &entry.path)) {
                Ok(t) => d.new_text = Some(t),
                Err(e) => {
                    d.error = Some(e);
                    return Ok(d);
                }
            }
        }
    } else {
        // Index baseline: absent for untracked entries.
        if entry.is_untracked() {
            d.old_text = None;
        } else {
            match show_blob_limited(root, &spec(":", &entry.path)) {
                Ok(t) => d.old_text = Some(t),
                Err(e) => {
                    d.error = Some(e);
                    return Ok(d);
                }
            }
        }
        // Disk side: absent when the worktree says deleted.
        if entry.worktree == 'D' {
            d.new_text = None;
        } else {
            let abs = root.join(&entry.path);
            match std::fs::metadata(&abs) {
                Ok(md) if md.len() > MAX_DIFF_BYTES => {
                    d.error = Some("file too large to diff".into());
                    return Ok(d);
                }
                Ok(_) => match std::fs::read(&abs) {
                    Ok(b) => match text_or_err(b) {
                        Ok(t) => d.new_text = Some(t),
                        Err(e) => {
                            d.error = Some(e);
                            return Ok(d);
                        }
                    },
                    Err(e) => {
                        d.error = Some(e.to_string());
                        return Ok(d);
                    }
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => d.new_text = None,
                Err(e) => {
                    d.error = Some(e.to_string());
                    return Ok(d);
                }
            }
        }
    }
    Ok(d)
}

fn is_valid_oid(s: &str) -> bool {
    (4..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_valid_rev(s: &str) -> bool {
    s == "HEAD" || is_valid_oid(s)
}

/// Parse NUL-delimited `git diff-tree/diff --name-status -z` output.
pub fn parse_name_status(bytes: &[u8]) -> Vec<CommitFile> {
    let mut it = bytes.split(|b| *b == 0);
    let mut out = Vec::new();
    while let Some(rec) = it.next() {
        if rec.is_empty() {
            continue;
        }
        let status = rec[0] as char;
        if status == 'R' || status == 'C' {
            let (Some(orig), Some(path)) = (it.next(), it.next()) else {
                break;
            };
            if !path.is_empty() {
                out.push(CommitFile {
                    path: bytes_to_path(path.to_vec()),
                    original_path: (!orig.is_empty()).then(|| bytes_to_path(orig.to_vec())),
                    status,
                });
            }
        } else if let Some(path) = it.next() {
            if !path.is_empty() {
                out.push(CommitFile {
                    path: bytes_to_path(path.to_vec()),
                    original_path: None,
                    status,
                });
            }
        }
    }
    out
}

fn commit_files(root: &Path, commit: &str, to_head: bool) -> Result<Vec<CommitFile>, String> {
    if !is_valid_oid(commit) {
        return Err("invalid commit id".into());
    }
    let out = if to_head {
        git(
            root,
            &["diff", "--name-status", "-M", "-z", commit, "HEAD", "--"],
        )?
    } else {
        git(
            root,
            &[
                "diff-tree",
                "--root",
                "--no-commit-id",
                "--name-status",
                "-r",
                "-m",
                "--first-parent",
                "-M",
                "-z",
                commit,
            ],
        )?
    };
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(parse_name_status(&out.stdout))
}

fn show_optional_blob(root: &Path, rev: &str, rel: &Path) -> Result<Option<String>, String> {
    if !is_valid_rev(rev) {
        return Err("invalid revision".into());
    }
    let obj = spec(&format!("{rev}:"), rel);
    let exists = git_output(Command::new("git").current_dir(root).args([
        OsString::from("cat-file"),
        OsString::from("-e"),
        obj.clone(),
    ]))
    .map_err(|e| e.to_string())?;
    if !exists.status.success() {
        return Ok(None);
    }
    show_blob_limited(root, &obj).map(Some)
}

fn commit_diff(
    root: &Path,
    rel: &Path,
    original_path: Option<&Path>,
    old_rev: Option<&str>,
    new_rev: Option<&str>,
    labels: (String, String),
) -> Result<GitDiff, String> {
    let mut d = GitDiff {
        path: root.join(rel),
        staged: false,
        old_text: None,
        new_text: None,
        error: None,
        labels: Some(labels),
    };
    if let Some(rev) = old_rev {
        let old_path = original_path.unwrap_or(rel);
        match show_optional_blob(root, rev, old_path) {
            Ok(t) => d.old_text = t,
            Err(e) => {
                d.error = Some(e);
                return Ok(d);
            }
        }
    }
    if let Some(rev) = new_rev {
        match show_optional_blob(root, rev, rel) {
            Ok(t) => d.new_text = t,
            Err(e) => {
                d.error = Some(e);
                return Ok(d);
            }
        }
    }
    Ok(d)
}

const MAX_RANGE_FILES: usize = 100;

fn range_files(root: &Path, oldest: &str, newest: &str) -> Result<Vec<SpanFileData>, String> {
    if !is_valid_oid(oldest) || !is_valid_oid(newest) {
        return Err("invalid commit id".into());
    }
    let parent_spec = format!("{oldest}^");
    let before_rev = match git(root, &["rev-parse", "--verify", "--quiet", &parent_spec]) {
        Ok(out) if out.status.success() => {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if is_valid_oid(&s) {
                Some(s)
            } else {
                None
            }
        }
        _ => None,
    };
    let out = match &before_rev {
        Some(base) => git(
            root,
            &["diff", "--name-status", "-M", "-z", base, newest, "--"],
        )?,
        None => {
            if oldest == newest {
                git(
                    root,
                    &[
                        "diff-tree",
                        "--root",
                        "--no-commit-id",
                        "--name-status",
                        "-r",
                        "-m",
                        "--first-parent",
                        "-M",
                        "-z",
                        newest,
                    ],
                )?
            } else {
                let empty_tree = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
                git(
                    root,
                    &[
                        "diff",
                        "--name-status",
                        "-M",
                        "-z",
                        empty_tree,
                        newest,
                        "--",
                    ],
                )?
            }
        }
    };
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    let entries = parse_name_status(&out.stdout);
    let mut out_files = Vec::with_capacity(entries.len().min(MAX_RANGE_FILES));
    for file in entries.into_iter().take(MAX_RANGE_FILES) {
        let old_path = file.original_path.as_deref().unwrap_or(&file.path);
        let before = match &before_rev {
            Some(base) => match show_optional_blob(root, base, old_path) {
                Ok(t) => t,
                Err(e) => {
                    out_files.push(SpanFileData {
                        rel_path: file.path,
                        original_path: file.original_path,
                        before: None,
                        after: None,
                        error: Some(e),
                    });
                    continue;
                }
            },
            None => None,
        };
        let after = match show_optional_blob(root, newest, &file.path) {
            Ok(t) => t,
            Err(e) => {
                out_files.push(SpanFileData {
                    rel_path: file.path,
                    original_path: file.original_path,
                    before: None,
                    after: None,
                    error: Some(e),
                });
                continue;
            }
        };
        out_files.push(SpanFileData {
            rel_path: file.path,
            original_path: file.original_path,
            before,
            after,
            error: None,
        });
    }
    Ok(out_files)
}

fn primary_remote_url(root: &Path) -> Option<String> {
    if let Ok(out) = git(root, &["config", "--get", "remote.origin.url"]) {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    let out = git(root, &["config", "--get-regexp", r"^remote\..*\.url$"]).ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|line| {
            let (_, url) = line.split_once(' ')?;
            let url = url.trim();
            (!url.is_empty()).then(|| url.to_owned())
        })
}

fn blame_file(root: &Path, rel: &str) -> Vec<crate::project::BlameLine> {
    let Ok(out) = git(root, &["blame", "--porcelain", "--", rel]) else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    crate::project::parse_blame_porcelain(&text)
}

fn parse_shortstat(text: &str) -> (usize, usize, usize) {
    let mut files = 0usize;
    let mut ins = 0usize;
    let mut del = 0usize;
    for part in text.split(',') {
        let mut words = part.split_whitespace();
        let Some(n) = words.next().and_then(|w| w.parse::<usize>().ok()) else {
            continue;
        };
        let label = words.next().unwrap_or_default();
        if label.starts_with("file") {
            files = n;
        } else if label.starts_with("insertion") {
            ins = n;
        } else if label.starts_with("deletion") {
            del = n;
        }
    }
    (files, ins, del)
}

fn parse_file_history(text: &str) -> Vec<FileRevision> {
    let mut out = Vec::new();
    for rec in text.split('\x1e') {
        let rec = rec.trim_matches(['\r', '\n']);
        if rec.is_empty() {
            continue;
        }
        let mut lines = rec.lines();
        let Some(header) = lines.next() else {
            continue;
        };
        let fields: Vec<&str> = header.split('\x1f').collect();
        if fields.len() < 5 {
            continue;
        }
        let commit = Commit {
            id: fields[0].to_owned(),
            parents: fields[1].split_whitespace().map(String::from).collect(),
            subject: fields[2].to_owned(),
            author: fields[3].to_owned(),
            date: fields[4].to_owned(),
            time: fields
                .get(5)
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(0),
        };
        let status_line = lines.find(|l| !l.trim().is_empty()).unwrap_or_default();
        let parts: Vec<&str> = status_line.split('\t').collect();
        if parts.len() < 2 {
            continue;
        }
        let status = parts[0].chars().next().unwrap_or('M');
        let (path, original_path) = if matches!(status, 'R' | 'C') && parts.len() >= 3 {
            (PathBuf::from(parts[2]), Some(PathBuf::from(parts[1])))
        } else {
            (PathBuf::from(parts[1]), None)
        };
        out.push(FileRevision {
            commit,
            file: CommitFile {
                path,
                original_path,
                status,
            },
        });
    }
    out
}

fn file_history(root: &Path, rel: &Path) -> Result<Vec<FileRevision>, String> {
    let mut args: Vec<OsString> = vec![
        "-c".into(),
        "core.quotepath=false".into(),
        "log".into(),
        "--follow".into(),
        "--topo-order".into(),
        "--no-merges".into(),
        "--no-show-signature".into(),
        "-50".into(),
        "--name-status".into(),
        "-M".into(),
        "--format=%x1e%H%x1f%P%x1f%s%x1f%an%x1f%as%x1f%at".into(),
        "--".into(),
        rel.as_os_str().to_owned(),
    ];
    let out = git_output(Command::new("git").current_dir(root).args(args.drain(..)))
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(parse_file_history(&String::from_utf8_lossy(&out.stdout)))
}

fn parse_commit_details(raw: &str) -> Result<CommitDetails, String> {
    let (header, tail) = raw.split_once('\x1e').unwrap_or((raw, ""));
    let fields: Vec<&str> = header.split('\x1f').collect();
    if fields.len() < 11 {
        return Err("unexpected commit metadata format".into());
    }
    let subject = fields[2].to_owned();
    let body = fields[3].trim().to_owned();
    let pr_number = crate::git_menu::extract_pr_number(&subject, &body);
    let (files_changed, insertions, deletions) = parse_shortstat(tail.trim());
    Ok(CommitDetails {
        commit: Commit {
            id: fields[0].to_owned(),
            parents: fields[1].split_whitespace().map(String::from).collect(),
            subject,
            author: fields[4].to_owned(),
            date: fields[7].to_owned(),
            time: fields[6].trim().parse().unwrap_or(0),
        },
        body,
        author_email: fields[5].to_owned(),
        author_time: fields[6].trim().parse().unwrap_or(0),
        committer: fields[8].to_owned(),
        committer_date: fields[10].trim().to_owned(),
        pr_number,
        files_changed,
        insertions,
        deletions,
    })
}

fn enclosing_pr_number(root: &Path, commit: &str) -> Option<u64> {
    let range = format!("{commit}..HEAD");
    let out = git(
        root,
        &[
            "log",
            "--ancestry-path",
            "--merges",
            "--reverse",
            "--no-show-signature",
            "-30",
            "--format=%s%x1f%b%x1e",
            &range,
            "--",
        ],
    )
    .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for rec in text.split('\x1e') {
        let rec = rec.trim_matches(['\r', '\n']);
        if rec.is_empty() {
            continue;
        }
        let (subj, body) = rec.split_once('\x1f').unwrap_or((rec, ""));
        if let Some(n) = crate::git_menu::extract_pr_number(subj, body) {
            return Some(n);
        }
    }
    None
}

fn commit_details(root: &Path, commit: &str) -> Result<CommitDetails, String> {
    if !is_valid_oid(commit) {
        return Err("invalid commit id".into());
    }
    let out = git(
        root,
        &[
            "show",
            "--no-patch",
            "--no-show-signature",
            "--shortstat",
            "--format=%H%x1f%P%x1f%s%x1f%b%x1f%an%x1f%ae%x1f%at%x1f%as%x1f%cn%x1f%ct%x1f%cs%x1e",
            commit,
        ],
    )?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    let mut details = parse_commit_details(&String::from_utf8_lossy(&out.stdout))?;
    if details.pr_number.is_none() {
        details.pr_number = enclosing_pr_number(root, commit);
    }
    Ok(details)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, Instant};

    struct Repo(PathBuf);
    impl Repo {
        fn new() -> Self {
            static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            // Unique per test AND per call; never wipe a preexisting path.
            let d = std::env::temp_dir().join(format!(
                "oxide-git-test-{}-{}-{}",
                std::process::id(),
                N.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(&d).unwrap();
            let g = |args: &[&str]| {
                let o = Command::new("git")
                    .current_dir(&d)
                    .args(args)
                    .output()
                    .unwrap();
                assert!(
                    o.status.success(),
                    "{args:?}: {}",
                    String::from_utf8_lossy(&o.stderr)
                );
            };
            g(&["init", "-b", "main"]);
            g(&["config", "user.email", "t@t"]);
            g(&["config", "user.name", "t"]);
            g(&["config", "commit.gpgsign", "false"]);
            // Windows runners default to autocrlf=true; tests compare bytes.
            g(&["config", "core.autocrlf", "false"]);
            Repo(d)
        }
        fn write(&self, rel: &str, text: &str) {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, text).unwrap();
        }
        fn commit_all(&self, msg: &str) {
            let o = Command::new("git")
                .current_dir(&self.0)
                .args(["add", "-A"])
                .output()
                .unwrap();
            assert!(o.status.success());
            let o = Command::new("git")
                .current_dir(&self.0)
                .args(["commit", "-qm", msg])
                .output()
                .unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        }
        fn snap(&self) -> GitSnapshot {
            status(&self.0).unwrap()
        }
        fn entry(&self, rel: &str) -> GitEntry {
            self.snap()
                .entries
                .into_iter()
                .find(|e| e.path == Path::new(rel))
                .unwrap()
        }
    }
    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn wait_result(m: &mut GitState) -> GitResult {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(r) = m.poll() {
                return r;
            }
            assert!(Instant::now() < deadline, "worker never replied");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn history_follows_head_and_preserves_subjects() {
        let r = Repo::new();
        r.write("a", "one");
        r.commit_all("first | commit");
        let first = r.snap().head.unwrap();
        r.write("a", "two");
        r.commit_all("second: café");
        let head = r.snap().head.unwrap();
        let log = history(&r.0, &head).unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].id, head);
        assert_eq!(log[0].parents, [first]);
        assert_eq!(log[0].subject, "second: café");
        assert_eq!(log[1].subject, "first | commit");
        assert!(log[1].parents.is_empty());
    }

    #[test]
    fn parses_porcelain_records() {
        let raw = b" M src/a.rs\0M  staged.rs\0R  new name\0old name\0?? untracked.txt\0";
        let e = parse_porcelain(raw);
        assert_eq!(e.len(), 4);
        assert_eq!(e[0].worktree, 'M');
        assert_eq!(e[2].original_path, Some(PathBuf::from("old name")));
        assert!(e[3].is_untracked());
    }

    #[test]
    fn status_staged_unstaged_untracked() {
        let r = Repo::new();
        r.write("a.rs", "fn a() {}\n");
        r.commit_all("init");
        r.write("a.rs", "fn a() { let x = 1; }\n");
        r.write("new file.rs", "x\n");
        let snap = r.snap();
        assert_eq!(snap.branch, "main");
        assert!(snap.head.is_some());
        let a = snap
            .entries
            .iter()
            .find(|e| e.path == Path::new("a.rs"))
            .unwrap();
        assert!(a.is_unstaged() && !a.is_staged());
        assert!(snap.entries.iter().any(|e| e.is_untracked()));
    }

    #[test]
    fn unborn_has_head_false() {
        let r = Repo::new();
        let snap = r.snap();
        assert!(snap.head.is_none());
        assert_eq!(snap.branch, "main");
    }

    #[test]
    fn stage_unstage_preserves_disk() {
        let r = Repo::new();
        r.write("a.rs", "v1\n");
        r.commit_all("init");
        r.write("a.rs", "v2\n");
        let (_, ok, _) = run_action(GitAction::Stage {
            root: r.0.clone(),
            paths: vec![PathBuf::from("a.rs")],
        });
        assert!(ok);
        let (_, ok, _) = run_action(GitAction::Unstage {
            root: r.0.clone(),
            paths: vec![PathBuf::from("a.rs")],
            has_head: true,
        });
        assert!(ok);
        assert_eq!(fs::read_to_string(r.0.join("a.rs")).unwrap(), "v2\n");
    }

    #[test]
    fn unborn_unstage_keeps_disk_and_index_differs() {
        let r = Repo::new();
        r.write("a.rs", "on disk\n");
        run_action(GitAction::Stage {
            root: r.0.clone(),
            paths: vec![PathBuf::from("a.rs")],
        });
        // Change disk after staging so index != worktree.
        r.write("a.rs", "on disk edited\n");
        let has_head = r.snap().head.is_some();
        assert!(!has_head);
        let (_, ok, _) = run_action(GitAction::Unstage {
            root: r.0.clone(),
            paths: vec![PathBuf::from("a.rs")],
            has_head,
        });
        assert!(ok);
        assert_eq!(
            fs::read_to_string(r.0.join("a.rs")).unwrap(),
            "on disk edited\n"
        );
    }

    #[test]
    fn rename_diff_uses_original_path() {
        let r = Repo::new();
        r.write("old.rs", "v1\n");
        r.commit_all("init");
        fs::rename(r.0.join("old.rs"), r.0.join("new.rs")).unwrap();
        run_action(GitAction::Stage {
            root: r.0.clone(),
            paths: vec![PathBuf::from("new.rs"), PathBuf::from("old.rs")],
        });
        let snap = r.snap();
        let e = snap.entries.iter().find(|e| e.index == 'R').unwrap();
        // staged diff: HEAD side must come from old.rs, not full addition.
        let d = diff(&r.0, e, true, snap.head.is_some()).unwrap();
        assert_eq!(d.old_text.as_deref(), Some("v1\n"));
        assert_eq!(d.new_text.as_deref(), Some("v1\n"));
    }

    #[test]
    fn odd_names_stage_literally() {
        let r = Repo::new();
        r.write("a.rs", "x\n");
        r.commit_all("init");
        // `*` is not a legal file name character on Windows.
        let names: &[&str] = if cfg!(windows) {
            &["weird -name.rs", "with space.rs", "-leading-dash.rs"]
        } else {
            &["weird -name*.rs", "with space.rs", "-leading-dash.rs"]
        };
        for &name in names {
            r.write(name, "y\n");
            let (_, ok, m) = run_action(GitAction::Stage {
                root: r.0.clone(),
                paths: vec![PathBuf::from(name)],
            });
            assert!(ok, "{name}: {m}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn newline_and_rawbyte_paths() {
        use std::os::unix::ffi::OsStrExt;
        let r = Repo::new();
        r.write("a.rs", "x\n");
        r.commit_all("init");
        let weird = "line1\nline2.rs";
        r.write(weird, "z\n");
        let (kind, ok, m) = run_action(GitAction::Stage {
            root: r.0.clone(),
            paths: vec![PathBuf::from(std::ffi::OsStr::from_bytes(weird.as_bytes()))],
        });
        assert!(ok, "{m}");
        assert_eq!(kind, ActionKind::Stage);
        let snap = r.snap();
        assert!(snap.entries.iter().any(|e| e.path == Path::new(weird)));
    }

    #[test]
    fn commit_metachars_and_failure() {
        let r = Repo::new();
        r.write("a.rs", "x\n");
        run_action(GitAction::Stage {
            root: r.0.clone(),
            paths: vec![PathBuf::from("a.rs")],
        });
        let (kind, ok, _) = run_action(GitAction::Commit {
            root: r.0.clone(),
            message: "msg with $(rm -rf) `back` \"quotes\"".into(),
        });
        assert!(ok);
        assert!(matches!(kind, ActionKind::Commit { .. }));
        let out = Command::new("git")
            .current_dir(&r.0)
            .args(["log", "-1", "--format=%s"])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "msg with $(rm -rf) `back` \"quotes\""
        );
        let (_, ok, msg) = run_action(GitAction::Commit {
            root: r.0.clone(),
            message: "again".into(),
        });
        assert!(!ok);
        assert!(!msg.is_empty());
    }

    #[test]
    fn discard_restores_tracked_only() {
        let r = Repo::new();
        r.write("a.rs", "v1\n");
        r.commit_all("init");
        r.write("a.rs", "v2\n");
        let (kind, ok, _) = run_action(GitAction::Discard {
            root: r.0.clone(),
            path: PathBuf::from("a.rs"),
        });
        assert!(ok);
        assert!(matches!(kind, ActionKind::Discard { .. }));
        assert_eq!(fs::read_to_string(r.0.join("a.rs")).unwrap(), "v1\n");
    }

    #[test]
    fn diff_sides_and_deleted() {
        let r = Repo::new();
        r.write("a.rs", "v1\n");
        r.commit_all("init");
        r.write("a.rs", "v2\n");
        let e = r.entry("a.rs");
        let d = diff(&r.0, &e, false, true).unwrap();
        assert_eq!(d.old_text.as_deref(), Some("v1\n"));
        assert_eq!(d.new_text.as_deref(), Some("v2\n"));
        run_action(GitAction::Stage {
            root: r.0.clone(),
            paths: vec![PathBuf::from("a.rs")],
        });
        let e = r.entry("a.rs");
        let d = diff(&r.0, &e, true, true).unwrap();
        assert_eq!(d.old_text.as_deref(), Some("v1\n"));
        assert_eq!(d.new_text.as_deref(), Some("v2\n"));
        fs::remove_file(r.0.join("a.rs")).unwrap();
        let e = r.entry("a.rs");
        let d = diff(&r.0, &e, false, true).unwrap();
        assert!(d.new_text.is_none());
        r.write("u.rs", "u\n");
        let e = r.entry("u.rs");
        let d = diff(&r.0, &e, false, true).unwrap();
        assert!(d.old_text.is_none());
        assert_eq!(d.new_text.as_deref(), Some("u\n"));
    }

    #[test]
    fn binary_and_oversized_rejected() {
        let r = Repo::new();
        r.write("a.rs", "x\n");
        r.commit_all("init");
        fs::write(r.0.join("a.rs"), b"bin\0ary").unwrap();
        let e = r.entry("a.rs");
        let d = diff(&r.0, &e, false, true).unwrap();
        assert!(d.error.is_some());
    }

    #[test]
    fn branch_header_reads_tracking_state() {
        assert_eq!(
            parse_branch_header(b"## main...origin/main [ahead 2, behind 1]"),
            Some((Some("origin/main".into()), 2, 1))
        );
        assert_eq!(parse_branch_header(b"## main"), Some((None, 0, 0)));
        assert_eq!(
            parse_branch_header(b"## topic...origin/topic [gone]"),
            Some((None, 0, 0))
        );
        assert_eq!(parse_branch_header(b"MM file"), None);
        // The header is never mistaken for a file record.
        assert!(parse_porcelain(b"## main...origin/main\0 M a.rs\0").len() == 1);
    }

    #[test]
    fn hunk_writes_go_to_index_or_disk_only_when_unchanged() {
        let r = Repo::new();
        r.write("a.rs", "one\ntwo\n");
        r.commit_all("init");
        r.write("a.rs", "one\nTWO\nthree\n");
        // Stage a result the index did not have: only the first edit.
        let (kind, ok, m) = run_action(GitAction::WriteIndex {
            root: r.0.clone(),
            rel: PathBuf::from("a.rs"),
            base: Some("one\ntwo\n".into()),
            content: "one\nTWO\n".into(),
        });
        assert!(ok, "{m}");
        assert!(matches!(
            kind,
            ActionKind::Hunk {
                worktree: false,
                ..
            }
        ));
        assert_eq!(
            show_blob_limited(&r.0, &spec(":", Path::new("a.rs"))).unwrap(),
            "one\nTWO\n"
        );
        // Disk is untouched by staging.
        assert_eq!(
            fs::read_to_string(r.0.join("a.rs")).unwrap(),
            "one\nTWO\nthree\n"
        );
        // A stale base is refused.
        let (_, ok, _) = run_action(GitAction::WriteIndex {
            root: r.0.clone(),
            rel: PathBuf::from("a.rs"),
            base: Some("one\ntwo\n".into()),
            content: "x\n".into(),
        });
        assert!(!ok);
        // Reverting on disk needs the disk text to match too.
        let (_, ok, _) = run_action(GitAction::WriteWorktree {
            root: r.0.clone(),
            rel: PathBuf::from("a.rs"),
            base: "stale".into(),
            content: "y\n".into(),
        });
        assert!(!ok);
        let (_, ok, m) = run_action(GitAction::WriteWorktree {
            root: r.0.clone(),
            rel: PathBuf::from("a.rs"),
            base: "one\nTWO\nthree\n".into(),
            content: "one\nTWO\n".into(),
        });
        assert!(ok, "{m}");
        assert_eq!(fs::read_to_string(r.0.join("a.rs")).unwrap(), "one\nTWO\n");
        // A new file can be staged hunk by hunk.
        r.write("new.rs", "a\nb\n");
        let (_, ok, m) = run_action(GitAction::WriteIndex {
            root: r.0.clone(),
            rel: PathBuf::from("new.rs"),
            base: None,
            content: "a\n".into(),
        });
        assert!(ok, "{m}");
        assert!(r
            .snap()
            .entries
            .iter()
            .any(|e| e.path == Path::new("new.rs") && e.index == 'A'));
    }

    #[test]
    fn ops_run_in_order_and_undo_restores_message() {
        let r = Repo::new();
        r.write("a.rs", "x\n");
        r.commit_all("first");
        r.write("a.rs", "y\n");
        let op = GitOp::new("Commit All", &["add", "-A", "--", "."]).then_args(vec![
            "commit".into(),
            "-m".into(),
            "second".into(),
        ]);
        let (_, ok, m) = run_action(GitAction::Op {
            root: r.0.clone(),
            op,
        });
        assert!(ok, "{m}");
        let (kind, ok, m) = run_action(GitAction::Op {
            root: r.0.clone(),
            op: GitOp::undo_last_commit(),
        });
        assert!(ok, "{m}");
        match kind {
            ActionKind::Op { restore, .. } => assert_eq!(restore.as_deref(), Some("second")),
            other => panic!("{other:?}"),
        }
        // Soft reset: the change is staged again, HEAD is the first commit.
        let s = r.snap();
        assert!(s.entries.iter().any(|e| e.index == 'M'));
        // Undo on the root commit empties HEAD instead of failing.
        let (_, ok, m) = run_action(GitAction::Op {
            root: r.0.clone(),
            op: GitOp::undo_last_commit(),
        });
        assert!(ok, "{m}");
        assert!(r.snap().head.is_none());
        // A failing step stops the rest.
        let bad = GitOp::new("x", &["switch", "does-not-exist"]).then(&["tag", "never"]);
        let (_, ok, _) = run_action(GitAction::Op {
            root: r.0.clone(),
            op: bad,
        });
        assert!(!ok);
    }

    #[test]
    fn merge_conflict_is_reported_as_in_progress() {
        let r = Repo::new();
        r.write("a.rs", "base\n");
        r.commit_all("base");
        let run = |args: &[&str]| {
            run_action(GitAction::Op {
                root: r.0.clone(),
                op: GitOp::new("t", args),
            })
        };
        assert!(run(&["switch", "-c", "other"]).1);
        r.write("a.rs", "theirs\n");
        r.commit_all("theirs");
        assert!(run(&["switch", "main"]).1);
        r.write("a.rs", "ours\n");
        r.commit_all("ours");
        let (_, ok, _) = run(&["merge", "--no-edit", "other"]);
        assert!(!ok);
        let s = r.snap();
        assert_eq!(s.state, RepoState::Merging);
        assert!(s.entries.iter().any(|e| e.is_conflicted()));
        assert!(run(&["merge", "--abort"]).1);
        assert_eq!(r.snap().state, RepoState::Clean);
    }

    #[test]
    fn subfolder_discovers_root() {
        let r = Repo::new();
        r.write("src/a.rs", "x\n");
        r.commit_all("init");
        assert_eq!(repo_root(&r.0.join("src")).unwrap(), r.0);
    }

    #[cfg(unix)]
    #[test]
    fn root_keeps_the_callers_spelling_through_a_symlink() {
        let r = Repo::new();
        r.write("src/a.rs", "x\n");
        r.commit_all("init");
        let link = r.0.with_extension("link");
        std::os::unix::fs::symlink(&r.0, &link).unwrap();
        let root = repo_root(&link.join("src"));
        let _ = fs::remove_file(&link);
        assert_eq!(root.unwrap(), link);
    }

    #[test]
    fn subfolder_workspace_accepts_snapshot() {
        let r = Repo::new();
        r.write("src/a.rs", "x\n");
        r.commit_all("init");
        // Status run FROM the subfolder still reports the repo root.
        let snap = status(&r.0.join("src")).unwrap();
        assert_eq!(snap.root, r.0);
    }

    #[test]
    fn queued_action_executes_after_status() {
        let r = Repo::new();
        r.write("a.rs", "x\n");
        r.commit_all("init");
        r.write("a.rs", "y\n");
        let mut m = GitState::new(egui::Context::default());
        // Status + stage queued back to back: neither is dropped.
        m.request_status(r.0.clone());
        m.stage(&r.0, vec![PathBuf::from("a.rs")]);
        let mut saw_snap = false;
        let mut saw_action = false;
        for _ in 0..4 {
            match wait_result(&mut m) {
                GitResult::Snapshot(s) => {
                    assert!(s.is_ok());
                    saw_snap = true;
                }
                GitResult::Action { kind, ok, .. } => {
                    assert_eq!(kind, ActionKind::Stage);
                    assert!(ok);
                    saw_action = true;
                }
                _ => {}
            }
            if saw_snap && saw_action {
                break;
            }
        }
        assert!(saw_snap && saw_action);
    }

    #[test]
    fn reset_ignores_old_workspace() {
        let r1 = Repo::new();
        let r2 = Repo::new();
        let mut m = GitState::new(egui::Context::default());
        m.request_status(r1.0.clone());
        m.reset(r2.0.clone()); // queues fresh status for r2
        let mut saw_r2 = false;
        for _ in 0..4 {
            match wait_result(&mut m) {
                GitResult::Snapshot(s) => {
                    let snap = s.unwrap();
                    assert_eq!(snap.root, r2.0);
                    saw_r2 = true;
                    break;
                }
                _ => continue,
            }
        }
        assert!(saw_r2);
    }

    #[test]
    fn parse_name_status_handles_renames_and_special_paths() {
        let raw = b"A\0dir/new file.rs\0M\0src/lib.rs\0R100\0old.rs\0new.rs\0D\0gone.txt\0";
        let files = parse_name_status(raw);
        assert_eq!(files.len(), 4);
        assert_eq!(files[0].status, 'A');
        assert_eq!(files[0].path, PathBuf::from("dir/new file.rs"));
        assert_eq!(files[0].original_path, None);
        assert_eq!(files[1].status, 'M');
        assert_eq!(files[2].status, 'R');
        assert_eq!(files[2].original_path, Some(PathBuf::from("old.rs")));
        assert_eq!(files[2].path, PathBuf::from("new.rs"));
        assert_eq!(files[3].status, 'D');
    }

    #[test]
    fn commit_files_and_diffs_cover_root_modify_merge_and_to_head() {
        let r = Repo::new();
        r.write("a.txt", "v1\n");
        r.commit_all("root");
        let h1 = r.snap().head.unwrap();

        let root_files = commit_files(&r.0, &h1, false).unwrap();
        assert_eq!(root_files.len(), 1);
        assert_eq!(root_files[0].status, 'A');
        let root_diff = commit_diff(
            &r.0,
            Path::new("a.txt"),
            None,
            None,
            Some(&h1),
            ("(empty)".into(), h1[..7].into()),
        )
        .unwrap();
        assert_eq!(root_diff.old_text, None);
        assert_eq!(root_diff.new_text.as_deref(), Some("v1\n"));

        r.write("a.txt", "v2\n");
        r.write("temp.txt", "gone later\n");
        r.commit_all("second");
        let h2 = r.snap().head.unwrap();

        fs::remove_file(r.0.join("temp.txt")).unwrap();
        r.write("b.txt", "added\n");
        r.commit_all("third");
        let h3 = r.snap().head.unwrap();

        let in_h2 = commit_files(&r.0, &h2, false).unwrap();
        assert_eq!(in_h2.len(), 2);
        let d_h2 = commit_diff(
            &r.0,
            Path::new("a.txt"),
            None,
            Some(&h1),
            Some(&h2),
            ("h1".into(), "h2".into()),
        )
        .unwrap();
        assert_eq!(d_h2.old_text.as_deref(), Some("v1\n"));
        assert_eq!(d_h2.new_text.as_deref(), Some("v2\n"));

        let h1_to_head = commit_files(&r.0, &h1, true).unwrap();
        assert_eq!(h1_to_head.len(), 2); // a.txt (M) and b.txt (A); temp.txt added & deleted
        let deleted_by_head = commit_diff(
            &r.0,
            Path::new("temp.txt"),
            None,
            Some(&h2),
            Some("HEAD"),
            ("h2".into(), "HEAD".into()),
        )
        .unwrap();
        assert_eq!(deleted_by_head.old_text.as_deref(), Some("gone later\n"));
        assert_eq!(deleted_by_head.new_text, None);
        assert_eq!(deleted_by_head.error, None);

        // Reject option-like revisions.
        assert!(commit_files(&r.0, "--exec=id", false).is_err());
        assert!(show_optional_blob(&r.0, "--bad", Path::new("a.txt")).is_err());
        assert_ne!(h3, h2);
    }

    #[test]
    fn file_history_and_commit_details_find_enclosing_pr() {
        let r = Repo::new();
        fs::write(r.0.join("f.txt"), "one\n").unwrap();
        r.commit_all("init");
        let c1 = String::from_utf8_lossy(&git(&r.0, &["rev-parse", "HEAD"]).unwrap().stdout)
            .trim()
            .to_owned();

        let _ = git(&r.0, &["checkout", "-qb", "feat"]).unwrap();
        fs::write(r.0.join("f.txt"), "one\ntwo\n").unwrap();
        r.commit_all("feat: add line two");
        let feat_c = String::from_utf8_lossy(&git(&r.0, &["rev-parse", "HEAD"]).unwrap().stdout)
            .trim()
            .to_owned();

        let _ = git(&r.0, &["checkout", "-q", "-"]).unwrap();
        let _ = git(
            &r.0,
            &[
                "merge",
                "--no-ff",
                "feat",
                "-m",
                "Merge pull request #72 from org/feat",
            ],
        )
        .unwrap();

        let hist = file_history(&r.0, Path::new("f.txt")).unwrap();
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[0].commit.id, feat_c);
        assert_eq!(hist[1].commit.id, c1);

        let d = commit_details(&r.0, &feat_c).unwrap();
        assert_eq!(d.pr_number, Some(72));
        assert_eq!(d.files_changed, 1);
        assert_eq!(d.insertions, 1);
        assert_eq!(d.deletions, 0);
        assert!(commit_details(&r.0, "--bad").is_err());
    }

    #[test]
    fn range_files_captures_single_root_and_multi_commit_spans() {
        let r = Repo::new();
        r.write("a.txt", "v1\n");
        r.commit_all("root");
        let h1 = String::from_utf8_lossy(&git(&r.0, &["rev-parse", "HEAD"]).unwrap().stdout)
            .trim()
            .to_owned();

        r.write("a.txt", "v2\n");
        r.write("b.txt", "new\n");
        r.commit_all("second");
        let h2 = String::from_utf8_lossy(&git(&r.0, &["rev-parse", "HEAD"]).unwrap().stdout)
            .trim()
            .to_owned();

        r.write("a.txt", "v3\n");
        r.commit_all("third");
        let h3 = String::from_utf8_lossy(&git(&r.0, &["rev-parse", "HEAD"]).unwrap().stdout)
            .trim()
            .to_owned();

        let root_span = range_files(&r.0, &h1, &h1).unwrap();
        assert_eq!(root_span.len(), 1);
        assert_eq!(root_span[0].before, None);
        assert_eq!(root_span[0].after.as_deref(), Some("v1\n"));

        let multi = range_files(&r.0, &h2, &h3).unwrap();
        let a = multi
            .iter()
            .find(|f| f.rel_path == Path::new("a.txt"))
            .unwrap();
        let b = multi
            .iter()
            .find(|f| f.rel_path == Path::new("b.txt"))
            .unwrap();
        assert_eq!(a.before.as_deref(), Some("v1\n"));
        assert_eq!(a.after.as_deref(), Some("v3\n"));
        assert_eq!(b.before, None);
        assert_eq!(b.after.as_deref(), Some("new\n"));

        assert!(range_files(&r.0, "--bad", &h3).is_err());
    }
}
