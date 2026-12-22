//! GitLens Supercharged built-in extension:
//! - Full GitLens workbench (Inspect: Current Line Blame, Line History, File History;
//!   Repo: Branches, Stashes with file peek, Tags, Remotes, Contributors;
//!   Search: commit message / author / code pickaxe `-S` / hash;
//!   Compare: compare any two branches/tags/commits with per-file diff stats & native side-by-side diff).
//! - Editor enhancements: File Blame Gutter Annotations + GitLens Age Heatmap strip.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Align2, Color32, FontId, Margin, Pos2, Rect, Sense, Ui, Vec2};
use serde::{Deserialize, Serialize};

use crate::app::OxideApp;
use crate::ext::ui_shared::{
    badge_pill, card_fill, card_frame, empty_state, filter_chip, hairline, icon_btn, pill_button,
    rel_time, row_hover_fill, search_input, section_header, segmented_tabs, truncate_str,
    with_alpha, workbench_header,
};
use crate::git::{Commit, CommitFile, GitOp, GitSnapshot};
use crate::icons::{self, ci};
use crate::process::{self, Limits};
use crate::theme::{mix, Theme};

const GIT_LIMITS: Limits = Limits {
    timeout: Duration::from_secs(12),
    stdout: 4 * 1024 * 1024,
    stderr: 256 * 1024,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GitLensSettings {
    /// Show compact per-line author & age gutter annotations.
    pub gutter_blame: bool,
    /// Show warm-to-cool recency heatmap bar along the editor gutter.
    pub heatmap: bool,
}

impl Default for GitLensSettings {
    fn default() -> Self {
        Self {
            gutter_blame: false,
            heatmap: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum GitLensTab {
    #[default]
    Inspect,
    Repo,
    Search,
    Compare,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchMode {
    #[default]
    Message,
    Author,
    CodePickaxe,
    Hash,
}

impl SearchMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Message => "Message",
            Self::Author => "Author",
            Self::CodePickaxe => "Code (-S)",
            Self::Hash => "Hash",
        }
    }
}

#[derive(Clone, Debug)]
pub struct BranchInfo {
    pub name: String,
    pub is_current: bool,
    pub is_remote: bool,
    pub upstream: String,
    pub track_short: String,
    pub hash: String,
    pub subject: String,
    pub time: i64,
}

#[derive(Clone, Debug)]
pub struct StashInfo {
    pub selector: String,
    pub message: String,
    pub time: i64,
}

#[derive(Clone, Debug)]
pub struct TagInfo {
    pub name: String,
    pub hash: String,
    pub subject: String,
    pub time: i64,
}

#[derive(Clone, Debug)]
pub struct RemoteInfo {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug)]
pub struct ContributorInfo {
    pub name: String,
    pub email: String,
    pub commits: usize,
}

#[derive(Clone, Debug, Default)]
pub struct RepoOverview {
    pub branches: Vec<BranchInfo>,
    pub stashes: Vec<StashInfo>,
    pub tags: Vec<TagInfo>,
    pub remotes: Vec<RemoteInfo>,
    pub contributors: Vec<ContributorInfo>,
}

#[derive(Clone, Debug)]
pub struct CompareFile {
    pub status: char,
    pub path: PathBuf,
    pub original_path: Option<PathBuf>,
    pub insertions: usize,
    pub deletions: usize,
}

#[derive(Clone, Debug)]
pub struct CompareResult {
    pub base: String,
    pub head: String,
    pub files: Vec<CompareFile>,
}

enum Req {
    Overview {
        root: PathBuf,
    },
    LineHistory {
        root: PathBuf,
        rel: PathBuf,
        line: usize,
    },
    Search {
        root: PathBuf,
        mode: SearchMode,
        query: String,
    },
    Compare {
        root: PathBuf,
        base: String,
        head: String,
    },
    StashFiles {
        root: PathBuf,
        selector: String,
    },
}

enum Res {
    Overview(Result<RepoOverview, String>),
    LineHistory {
        rel: PathBuf,
        line: usize,
        commits: Result<Vec<Commit>, String>,
    },
    Search {
        query: String,
        commits: Result<Vec<Commit>, String>,
    },
    Compare(Result<CompareResult, String>),
    StashFiles {
        selector: String,
        files: Result<Vec<CommitFile>, String>,
    },
}

pub struct GitLensState {
    pub tab: GitLensTab,
    pub overview: Option<RepoOverview>,
    pub overview_error: Option<String>,
    pub overview_loading: bool,
    overview_loaded_for: Option<(PathBuf, Option<String>)>,

    pub line_history_key: Option<(PathBuf, usize)>,
    pub line_history: Option<Result<Vec<Commit>, String>>,
    pub line_history_loading: bool,

    pub search_mode: SearchMode,
    pub search_query: String,
    pub search_results: Option<Result<Vec<Commit>, String>>,
    pub search_loading: bool,

    pub compare_base: String,
    pub compare_head: String,
    pub compare_filter: String,
    pub compare_result: Option<Result<CompareResult, String>>,
    pub compare_loading: bool,

    pub repo_filter: String,
    pub show_remote_branches: bool,
    pub sec_branches: bool,
    pub sec_stashes: bool,
    pub sec_tags: bool,
    pub sec_remotes: bool,
    pub sec_contributors: bool,
    pub sec_line_history: bool,
    pub sec_file_history: bool,

    pub expanded_stash: Option<String>,
    pub stash_files: HashMap<String, Result<Vec<CommitFile>, String>>,

    pub new_branch_open: bool,
    pub new_branch_name: String,
    pub new_stash_open: bool,
    pub new_stash_msg: String,
    pub new_tag_open: bool,
    pub new_tag_name: String,

    worker: crate::ext::LazyWorker<Req, Res>,
    ctx: egui::Context,
}

fn handle_gitlens_req(req: Req) -> Res {
    match req {
        Req::Overview { root } => Res::Overview(fetch_overview(&root)),
        Req::LineHistory { root, rel, line } => Res::LineHistory {
            commits: fetch_line_history(&root, &rel, line),
            rel,
            line,
        },
        Req::Search { root, mode, query } => Res::Search {
            commits: search_commits(&root, mode, &query),
            query,
        },
        Req::Compare { root, base, head } => Res::Compare(compare_refs(&root, &base, &head)),
        Req::StashFiles { root, selector } => Res::StashFiles {
            files: fetch_stash_files(&root, &selector),
            selector,
        },
    }
}

impl GitLensState {
    pub fn new(ctx: egui::Context) -> Self {
        let worker =
            crate::ext::LazyWorker::new("oxide-ext-gitlens", ctx.clone(), handle_gitlens_req);
        Self {
            tab: GitLensTab::Inspect,
            overview: None,
            overview_error: None,
            overview_loading: false,
            overview_loaded_for: None,
            line_history_key: None,
            line_history: None,
            line_history_loading: false,
            search_mode: SearchMode::Message,
            search_query: String::new(),
            search_results: None,
            search_loading: false,
            compare_base: "HEAD~1".to_string(),
            compare_head: "HEAD".to_string(),
            compare_filter: String::new(),
            compare_result: None,
            compare_loading: false,
            repo_filter: String::new(),
            show_remote_branches: false,
            sec_branches: true,
            sec_stashes: true,
            sec_tags: false,
            sec_remotes: false,
            sec_contributors: true,
            sec_line_history: true,
            sec_file_history: true,
            expanded_stash: None,
            stash_files: HashMap::new(),
            new_branch_open: false,
            new_branch_name: String::new(),
            new_stash_open: false,
            new_stash_msg: String::new(),
            new_tag_open: false,
            new_tag_name: String::new(),
            worker,
            ctx,
        }
    }

    pub fn reset(&mut self) {
        let ctx = self.ctx.clone();
        *self = Self::new(ctx);
    }

    pub fn poll(&mut self) {
        while let Some(res) = self.worker.try_recv() {
            match res {
                Res::Overview(r) => {
                    self.overview_loading = false;
                    match r {
                        Ok(ov) => {
                            if self.compare_base == "HEAD~1" {
                                if let Some(main_b) = ov.branches.iter().find(|b| {
                                    !b.is_remote && (b.name == "main" || b.name == "master")
                                }) {
                                    self.compare_base = main_b.name.clone();
                                }
                            }
                            self.overview = Some(ov);
                            self.overview_error = None;
                        }
                        Err(e) => self.overview_error = Some(e),
                    }
                }
                Res::LineHistory { rel, line, commits } => {
                    if self.line_history_key.as_ref() == Some(&(rel, line)) {
                        self.line_history_loading = false;
                        self.line_history = Some(commits);
                    }
                }
                Res::Search { query, commits } => {
                    if self.search_query.trim() == query {
                        self.search_loading = false;
                        self.search_results = Some(commits);
                    }
                }
                Res::Compare(r) => {
                    self.compare_loading = false;
                    self.compare_result = Some(r);
                }
                Res::StashFiles { selector, files } => {
                    if self.stash_files.len() >= 32 {
                        self.stash_files.clear();
                    }
                    self.stash_files.insert(selector, files);
                }
            }
        }
    }

    pub fn request_overview(&mut self, root: PathBuf, head: Option<String>, force: bool) {
        let key = (root.clone(), head);
        if !force && (self.overview_loading || self.overview_loaded_for.as_ref() == Some(&key)) {
            return;
        }
        self.overview_loaded_for = Some(key);
        self.overview_loading = true;
        self.stash_files.clear();
        self.worker.send(Req::Overview { root });
    }

    pub fn request_line_history(&mut self, root: PathBuf, rel: PathBuf, line: usize, force: bool) {
        let key = (rel.clone(), line);
        if !force && self.line_history_key.as_ref() == Some(&key) {
            return;
        }
        self.line_history_key = Some(key);
        self.line_history_loading = true;
        self.line_history = None;
        self.worker.send(Req::LineHistory { root, rel, line });
    }

    pub fn request_search(&mut self, root: PathBuf) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.search_loading = true;
        self.search_results = None;
        self.worker.send(Req::Search {
            root,
            mode: self.search_mode,
            query: q,
        });
    }

    pub fn request_compare(&mut self, root: PathBuf, base: String, head: String) {
        if base.trim().is_empty() || head.trim().is_empty() {
            return;
        }
        self.compare_base = base.trim().to_string();
        self.compare_head = head.trim().to_string();
        self.compare_loading = true;
        self.compare_result = None;
        self.worker.send(Req::Compare {
            root,
            base: self.compare_base.clone(),
            head: self.compare_head.clone(),
        });
    }

    pub fn request_stash_files(&mut self, root: PathBuf, selector: String) {
        if self.stash_files.contains_key(&selector) {
            return;
        }
        self.worker.send(Req::StashFiles { root, selector });
    }
}

// ---------- Editor Helpers (Heatmap + Gutter Blame) ----------

/// GitLens-style age heatmap color: warm glowing amber/orange for recent lines
/// fading smoothly to cool teal/slate for older stable lines.
pub fn heatmap_color(unix_secs: i64, uncommitted: bool, theme: &Theme) -> Color32 {
    if uncommitted {
        return theme.accent;
    }
    if unix_secs <= 0 {
        return with_alpha(theme.dim, 0.25);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let age_days = ((now - unix_secs).max(0) as f32) / 86_400.0;
    let hot = Color32::from_rgb(0xf9, 0x73, 0x16); // vibrant warm orange (today)
    let warm = Color32::from_rgb(0xea, 0xb3, 0x08); // amber (within ~1-2 weeks)
    let cool = Color32::from_rgb(0x38, 0xbd, 0xf8); // cool sky blue (~1-6 months)
    let cold = if theme.dark {
        Color32::from_rgb(0x47, 0x55, 0x69)
    } else {
        Color32::from_rgb(0x94, 0xa3, 0xb8)
    };
    if age_days <= 3.0 {
        mix(hot, warm, (age_days / 3.0).clamp(0.0, 1.0))
    } else if age_days <= 30.0 {
        mix(warm, cool, ((age_days - 3.0) / 27.0).clamp(0.0, 1.0))
    } else if age_days <= 180.0 {
        mix(cool, cold, ((age_days - 30.0) / 150.0).clamp(0.0, 1.0))
    } else {
        cold
    }
}

/// Compact 2-letter author initials for gutter blame pills.
pub fn author_initials(author: &str) -> String {
    let parts: Vec<&str> = author.split_whitespace().collect();
    match parts.as_slice() {
        [] => "??".into(),
        [only] => only.chars().take(2).collect::<String>().to_uppercase(),
        [first, .., last] => {
            let a = first.chars().next().unwrap_or('?');
            let b = last.chars().next().unwrap_or('?');
            format!("{a}{b}").to_uppercase()
        }
    }
}

/// Ultra-compact age label for gutter blame (`2m`, `4h`, `9d`, `3mo`, `1y`).
pub fn short_age(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return "-".into();
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let diff = (now - unix_secs).max(0);
    if diff < 60 {
        "now".into()
    } else if diff < 3600 {
        format!("{}m", diff / 60)
    } else if diff < 86_400 {
        format!("{}h", diff / 3600)
    } else if diff < 86_400 * 30 {
        format!("{}d", diff / 86_400)
    } else if diff < 86_400 * 365 {
        format!("{}mo", diff / (86_400 * 30))
    } else {
        format!("{}y", diff / (86_400 * 365))
    }
}

// ---------- Git CLI Backend ----------

fn run_git(root: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.arg("--no-optional-locks")
        .arg("-C")
        .arg(root)
        .args(args);
    let out = process::capture(&mut cmd, GIT_LIMITS).map_err(|e| format!("git failed: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("git exited with {}", out.status)
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn fetch_overview(root: &Path) -> Result<RepoOverview, String> {
    let mut ov = RepoOverview::default();

    // 1. Branches (local + remote)
    if let Ok(text) = run_git(
        root,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(HEAD)\x1f%(refname)\x1f%(refname:short)\x1f%(upstream:short)\x1f%(upstream:trackshort)\x1f%(objectname:short)\x1f%(committerdate:unix)\x1f%(subject)",
            "refs/heads",
            "refs/remotes",
        ],
    ) {
        ov.branches = parse_branches(&text);
    }

    // 2. Stashes
    if let Ok(text) = run_git(root, &["stash", "list", "--format=%gd\x1f%ct\x1f%gs"]) {
        ov.stashes = parse_stashes(&text);
    }

    // 3. Tags
    if let Ok(text) = run_git(
        root,
        &[
            "for-each-ref",
            "--sort=-creatordate",
            "--count=80",
            "--format=%(refname:short)\x1f%(objectname:short)\x1f%(creatordate:unix)\x1f%(subject)",
            "refs/tags",
        ],
    ) {
        ov.tags = parse_tags(&text);
    }

    // 4. Remotes
    if let Ok(text) = run_git(root, &["remote", "-v"]) {
        ov.remotes = parse_remotes(&text);
    }

    // 5. Contributors
    if let Ok(text) = run_git(root, &["shortlog", "-sne", "--all"]) {
        ov.contributors = parse_contributors(&text);
    }

    Ok(ov)
}

fn parse_branches(text: &str) -> Vec<BranchInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let p: Vec<&str> = line.split('\x1f').collect();
        if p.len() < 8 {
            continue;
        }
        let is_remote = p[1].starts_with("refs/remotes/");
        if is_remote && p[2].ends_with("/HEAD") {
            continue;
        }
        out.push(BranchInfo {
            is_current: p[0].trim() == "*",
            is_remote,
            name: p[2].to_string(),
            upstream: p[3].to_string(),
            track_short: p[4].to_string(),
            hash: p[5].to_string(),
            time: p[6].parse().unwrap_or(0),
            subject: p[7].to_string(),
        });
    }
    out
}

fn parse_stashes(text: &str) -> Vec<StashInfo> {
    text.lines()
        .filter_map(|line| {
            let p: Vec<&str> = line.split('\x1f').collect();
            if p.len() < 3 {
                return None;
            }
            Some(StashInfo {
                selector: p[0].to_string(),
                time: p[1].parse().unwrap_or(0),
                message: p[2].to_string(),
            })
        })
        .collect()
}

fn parse_tags(text: &str) -> Vec<TagInfo> {
    text.lines()
        .filter_map(|line| {
            let p: Vec<&str> = line.split('\x1f').collect();
            if p.len() < 4 {
                return None;
            }
            Some(TagInfo {
                name: p[0].to_string(),
                hash: p[1].to_string(),
                time: p[2].parse().unwrap_or(0),
                subject: p[3].to_string(),
            })
        })
        .collect()
}

fn parse_remotes(text: &str) -> Vec<RemoteInfo> {
    let mut seen = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 && !seen.iter().any(|r: &RemoteInfo| r.name == parts[0]) {
            seen.push(RemoteInfo {
                name: parts[0].to_string(),
                url: parts[1].to_string(),
            });
        }
    }
    seen
}

fn parse_contributors(text: &str) -> Vec<ContributorInfo> {
    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            let (count_s, rest) = trimmed.split_once(|c: char| c.is_whitespace())?;
            let commits: usize = count_s.trim().parse().ok()?;
            let rest = rest.trim();
            let (name, email) = if let Some(idx) = rest.rfind('<') {
                (
                    rest[..idx].trim().to_string(),
                    rest[idx + 1..].trim_end_matches('>').trim().to_string(),
                )
            } else {
                (rest.to_string(), String::new())
            };
            Some(ContributorInfo {
                name,
                email,
                commits,
            })
        })
        .take(50)
        .collect()
}

fn parse_commits(text: &str) -> Vec<Commit> {
    text.lines()
        .filter_map(|line| {
            let p: Vec<&str> = line.split('\x1f').collect();
            if p.len() < 6 {
                return None;
            }
            Some(Commit {
                id: p[0].to_string(),
                parents: p[1].split_whitespace().map(str::to_string).collect(),
                author: p[2].to_string(),
                date: p[3].to_string(),
                time: p[4].parse().unwrap_or(0),
                subject: p[5].to_string(),
            })
        })
        .collect()
}

fn fetch_line_history(root: &Path, rel: &Path, line: usize) -> Result<Vec<Commit>, String> {
    let line = line.max(1);
    let rel_s = rel.to_string_lossy();
    let spec = format!("{line},{line}:{rel_s}");
    let text = run_git(
        root,
        &[
            "log",
            "-n",
            "30",
            "--no-patch",
            "--date=short",
            "--format=%H\x1f%P\x1f%an\x1f%ad\x1f%at\x1f%s",
            "-L",
            &spec,
        ],
    )?;
    Ok(parse_commits(&text))
}

fn search_commits(root: &Path, mode: SearchMode, query: &str) -> Result<Vec<Commit>, String> {
    let fmt = "--format=%H\x1f%P\x1f%an\x1f%ad\x1f%at\x1f%s";
    let mut args: Vec<String> = vec![
        "log".into(),
        "-n".into(),
        "80".into(),
        "--date=short".into(),
        fmt.into(),
    ];
    match mode {
        SearchMode::Message => {
            args.push("--regexp-ignore-case".into());
            args.push("--fixed-strings".into());
            args.push(format!("--grep={query}"));
        }
        SearchMode::Author => {
            args.push("--regexp-ignore-case".into());
            args.push(format!("--author={query}"));
        }
        SearchMode::CodePickaxe => {
            args.push("-S".into());
            args.push(query.to_string());
        }
        SearchMode::Hash => {
            args.push(query.to_string());
        }
    }
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let text = run_git(root, &refs)?;
    Ok(parse_commits(&text))
}

fn compare_refs(root: &Path, base: &str, head: &str) -> Result<CompareResult, String> {
    let range = format!("{base}..{head}");
    let status_out = run_git(root, &["diff", "--name-status", &range])?;
    let stat_out = run_git(root, &["diff", "--numstat", &range])?;
    let files = parse_compare_output(&status_out, &stat_out);
    Ok(CompareResult {
        base: base.to_string(),
        head: head.to_string(),
        files,
    })
}

fn parse_compare_output(status_out: &str, stat_out: &str) -> Vec<CompareFile> {
    let mut stats: HashMap<String, (usize, usize)> = HashMap::new();
    for line in stat_out.lines() {
        let p: Vec<&str> = line.split('\t').collect();
        if p.len() >= 3 {
            let ins = p[0].parse().unwrap_or(0);
            let del = p[1].parse().unwrap_or(0);
            let path = p.last().copied().unwrap_or_default().to_string();
            stats.insert(path, (ins, del));
        }
    }
    let mut files = Vec::new();
    for line in status_out.lines() {
        let p: Vec<&str> = line.split('\t').collect();
        if p.len() < 2 {
            continue;
        }
        let status = p[0].chars().next().unwrap_or('M');
        let (path_s, orig) = if (status == 'R' || status == 'C') && p.len() >= 3 {
            (p[2], Some(PathBuf::from(p[1])))
        } else {
            (p[1], None)
        };
        let (insertions, deletions) = stats.get(path_s).copied().unwrap_or((0, 0));
        files.push(CompareFile {
            status,
            path: PathBuf::from(path_s),
            original_path: orig,
            insertions,
            deletions,
        });
    }
    files
}

fn fetch_stash_files(root: &Path, selector: &str) -> Result<Vec<CommitFile>, String> {
    let text = run_git(root, &["stash", "show", "--name-status", selector])?;
    let mut out = Vec::new();
    for line in text.lines() {
        let p: Vec<&str> = line.split('\t').collect();
        if p.len() < 2 {
            continue;
        }
        let status = p[0].chars().next().unwrap_or('M');
        let (path, original_path) = if (status == 'R' || status == 'C') && p.len() >= 3 {
            (PathBuf::from(p[2]), Some(PathBuf::from(p[1])))
        } else {
            (PathBuf::from(p[1]), None)
        };
        out.push(CommitFile {
            path,
            original_path,
            status,
        });
    }
    Ok(out)
}

// ---------- Sidebar UI ----------

pub fn show_sidebar(app: &mut OxideApp, ui: &mut Ui) {
    let theme = app.theme.clone();
    let Some(snap) = app.git.snapshot.clone() else {
        egui::Frame::NONE
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                empty_state(
                    ui,
                    &theme,
                    ci::GIT_COMPARE,
                    "No Git Repository",
                    "Open a folder initialized with Git to unlock GitLens blame, heatmaps, history, stashes & ref comparison.",
                );
            });
        return;
    };

    // Kick off lazy overview load when HEAD changes.
    app.ext
        .gitlens
        .request_overview(snap.root.clone(), snap.head.clone(), false);

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 7.0);

            // Top header bar: title + quick editor toggle pills.
            ui.horizontal(|ui| {
                icons::codicon(
                    ui.painter(),
                    ui.cursor().left_top() + Vec2::new(8.0, 9.0),
                    ci::GIT_COMPARE,
                    15.0,
                    theme.accent,
                );
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new("GITLENS")
                        .strong()
                        .size(11.5)
                        .color(theme.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_btn(ui, &theme, ci::REFRESH, "Refresh GitLens data", None).clicked() {
                        app.git.request_status(snap.root.clone());
                        app.ext.gitlens.request_overview(
                            snap.root.clone(),
                            snap.head.clone(),
                            true,
                        );
                    }
                    if app.ext.gitlens.overview_loading {
                        ui.spinner();
                    }
                });
            });

            // Quick 1-click toggles for GitLens editor features!
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                if filter_chip(
                    ui,
                    &theme,
                    "Inline Blame",
                    Some(theme.accent),
                    app.gitlens_blame,
                )
                .on_hover_text("Show Git blame annotation at the end of the active cursor line")
                .clicked()
                {
                    app.gitlens_blame = !app.gitlens_blame;
                    app.save_config();
                }
                if filter_chip(
                    ui,
                    &theme,
                    "Gutter Blame",
                    Some(theme.typ),
                    app.ext.settings.gitlens.gutter_blame,
                )
                .on_hover_text("Show compact author initials and commit age beside every line")
                .clicked()
                {
                    app.ext.settings.gitlens.gutter_blame = !app.ext.settings.gitlens.gutter_blame;
                    app.save_config();
                }
                if filter_chip(
                    ui,
                    &theme,
                    "Heatmap",
                    Some(Color32::from_rgb(0xf9, 0x73, 0x16)),
                    app.ext.settings.gitlens.heatmap,
                )
                .on_hover_text(
                    "Color-code gutter lines by commit recency (warm = recent, cool = older)",
                )
                .clicked()
                {
                    app.ext.settings.gitlens.heatmap = !app.ext.settings.gitlens.heatmap;
                    app.save_config();
                }
            });

            // 4-tab switcher
            let mut tab = app.ext.gitlens.tab;
            segmented_tabs(
                ui,
                &theme,
                "gitlens-tabs",
                &[
                    (GitLensTab::Inspect, "Inspect", None),
                    (GitLensTab::Repo, "Repo", None),
                    (GitLensTab::Search, "Search", None),
                    (GitLensTab::Compare, "Compare", None),
                ],
                &mut tab,
            );
            app.ext.gitlens.tab = tab;

            hairline(ui, &theme);

            match tab {
                GitLensTab::Inspect => show_inspect_tab(app, ui, &snap, &theme),
                GitLensTab::Repo => show_repo_tab(app, ui, &snap, &theme),
                GitLensTab::Search => show_search_tab(app, ui, &snap, &theme),
                GitLensTab::Compare => show_compare_tab(app, ui, &snap, &theme),
            }
        });
}

fn show_inspect_tab(app: &mut OxideApp, ui: &mut Ui, snap: &GitSnapshot, theme: &Theme) {
    let active_rel = app
        .active
        .as_ref()
        .and_then(|p| p.strip_prefix(&snap.root).ok())
        .map(Path::to_path_buf);

    let Some(rel) = active_rel else {
        empty_state(
            ui,
            theme,
            ci::FILE_CODE,
            "No Active Tracked File",
            "Open any file in this Git repository to inspect current-line blame, line history, and file history.",
        );
        return;
    };

    // Ensure file history and line history are requested.
    app.git
        .request_file_history(&snap.root, rel.clone(), snap.head.clone());
    let cur_line = app.cursor.0.max(1);
    app.ext
        .gitlens
        .request_line_history(snap.root.clone(), rel.clone(), cur_line, false);

    // Ensure blame data is available for the active file when Inspect tab is open.
    if let Some(active) = app.active.clone() {
        let missing = match &app.blame {
            Some((p, _, _)) => p != &active,
            None => true,
        };
        if missing {
            let sig = app
                .workspace
                .as_ref()
                .and_then(|w| w.get(&active))
                .map(|b| {
                    b.saved_lines().len() * 1_000_003
                        + b.saved_lines().iter().map(|l| l.len()).sum::<usize>()
                })
                .unwrap_or(0);
            let rel_s = rel.to_string_lossy().replace('\\', "/");
            app.git.request_blame(&snap.root, active, rel_s, sig);
        }
    }

    let current_blame = app
        .blame
        .as_ref()
        .and_then(|(_, _, lines)| lines.get(cur_line.saturating_sub(1)))
        .cloned();

    egui::ScrollArea::vertical()
        .id_salt("gitlens-inspect-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;

            // Current Line Blame Card
            card_frame(theme).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("LINE {cur_line} BLAME"))
                            .strong()
                            .size(10.5)
                            .color(theme.dim),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let fname = rel
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        ui.label(egui::RichText::new(fname).size(10.5).color(theme.dim));
                    });
                });
                match current_blame {
                    None => {
                        ui.label(
                            egui::RichText::new("Loading line blame…")
                                .size(11.5)
                                .color(theme.dim),
                        );
                    }
                    Some(bl) if bl.is_uncommitted() => {
                        ui.label(
                            egui::RichText::new("Uncommitted working changes")
                                .strong()
                                .size(12.0)
                                .color(theme.accent),
                        );
                        ui.label(
                            egui::RichText::new("Edit not committed yet on this branch.")
                                .size(11.0)
                                .color(theme.dim),
                        );
                    }
                    Some(bl) => {
                        let short = &bl.commit[..bl.commit.len().min(8)];
                        let heat = heatmap_color(bl.time, false, theme);
                        ui.horizontal(|ui| {
                            badge_pill(ui, short, heat, theme.dark);
                            ui.label(
                                egui::RichText::new(&bl.author)
                                    .strong()
                                    .size(12.0)
                                    .color(theme.text),
                            );
                            ui.label(
                                egui::RichText::new(rel_time(bl.time))
                                    .size(11.0)
                                    .color(theme.dim),
                            );
                        });
                        ui.label(
                            egui::RichText::new(&bl.summary)
                                .size(12.0)
                                .color(theme.text),
                        );
                        ui.horizontal(|ui| {
                            if pill_button(ui, theme, "Commit Card", Some(ci::INSPECT), true, true)
                                .clicked()
                            {
                                app.git.request_commit_details(&snap.root, &bl.commit);
                                app.gitlens_commit = Some(bl.commit.clone());
                            }
                            if pill_button(ui, theme, "Copy SHA", Some(ci::COPY), false, true)
                                .clicked()
                            {
                                ui.ctx().copy_text(bl.commit.clone());
                                app.status(format!("Copied {short}"));
                            }
                        });
                    }
                }
            });

            // Line History section
            let line_commits = app
                .ext
                .gitlens
                .line_history
                .as_ref()
                .and_then(|r| r.as_ref().ok())
                .cloned();
            let lh_count = line_commits.as_ref().map(Vec::len);
            let mut sec_lh = app.ext.gitlens.sec_line_history;
            let mut refresh_lh = false;
            section_header(
                ui,
                theme,
                "gl-sec-lh",
                Some(ci::HISTORY),
                &format!("LINE {cur_line} HISTORY"),
                lh_count,
                &mut sec_lh,
                |ui| {
                    if icon_btn(ui, theme, ci::REFRESH, "Reload line history", None).clicked() {
                        refresh_lh = true;
                    }
                },
            );
            app.ext.gitlens.sec_line_history = sec_lh;
            if refresh_lh {
                app.ext.gitlens.request_line_history(
                    snap.root.clone(),
                    rel.clone(),
                    cur_line,
                    true,
                );
            }
            if sec_lh {
                if app.ext.gitlens.line_history_loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            egui::RichText::new("Tracing line history…")
                                .size(11.5)
                                .color(theme.dim),
                        );
                    });
                } else if let Some(commits) = line_commits {
                    if commits.is_empty() {
                        ui.label(
                            egui::RichText::new("No commits found for this line.")
                                .size(11.5)
                                .color(theme.dim),
                        );
                    } else {
                        for c in &commits {
                            commit_row(app, ui, snap, theme, c, Some(&rel));
                        }
                    }
                } else if let Some(Err(e)) = &app.ext.gitlens.line_history {
                    ui.label(
                        egui::RichText::new(truncate_str(e, 120))
                            .size(11.0)
                            .color(theme.dim),
                    );
                }
            }

            hairline(ui, theme);

            // File History section
            let file_revs = app
                .git
                .file_history(&rel, snap.head.as_deref())
                .and_then(|r| r.as_ref().ok())
                .cloned();
            let fh_count = file_revs.as_ref().map(Vec::len);
            let mut sec_fh = app.ext.gitlens.sec_file_history;
            section_header(
                ui,
                theme,
                "gl-sec-fh",
                Some(ci::GIT_COMMIT),
                "FILE HISTORY",
                fh_count,
                &mut sec_fh,
                |_ui| {},
            );
            app.ext.gitlens.sec_file_history = sec_fh;
            if sec_fh {
                match file_revs {
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                egui::RichText::new("Loading file history…")
                                    .size(11.5)
                                    .color(theme.dim),
                            );
                        });
                    }
                    Some(revs) if revs.is_empty() => {
                        ui.label(
                            egui::RichText::new("File has no commit history yet.")
                                .size(11.5)
                                .color(theme.dim),
                        );
                    }
                    Some(revs) => {
                        for rev in revs.iter().take(40) {
                            commit_row(app, ui, snap, theme, &rev.commit, Some(&rev.file.path));
                        }
                    }
                }
            }
        });
}

fn commit_row(
    app: &mut OxideApp,
    ui: &mut Ui,
    snap: &GitSnapshot,
    theme: &Theme,
    c: &Commit,
    file_rel: Option<&Path>,
) {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 6.0, row_hover_fill(theme));
    }
    let heat = heatmap_color(c.time, false, theme);
    p.rect_filled(
        Rect::from_min_size(
            Pos2::new(rect.left() + 3.0, rect.top() + 7.0),
            Vec2::new(3.0, 26.0),
        ),
        1.5,
        heat,
    );
    let mut subj = egui::text::LayoutJob::simple_singleline(
        c.subject.clone(),
        FontId::proportional(12.0),
        theme.text,
    );
    subj.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 22.0).max(20.0));
    let sg = p.layout_job(subj);
    p.galley(
        Pos2::new(rect.left() + 12.0, rect.top() + 5.0),
        sg,
        theme.text,
    );

    let short = &c.id[..c.id.len().min(7)];
    let meta = format!("{}  ·  {}  ·  {}", short, c.author, rel_time(c.time));
    let mut mjob =
        egui::text::LayoutJob::simple_singleline(meta, FontId::proportional(10.5), theme.dim);
    mjob.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 22.0).max(20.0));
    let mg = p.layout_job(mjob);
    p.galley(
        Pos2::new(rect.left() + 12.0, rect.top() + 22.0),
        mg,
        theme.dim,
    );

    if resp.clicked() {
        if let Some(rel) = file_rel {
            let cf = CommitFile {
                path: rel.to_path_buf(),
                original_path: None,
                status: 'M',
            };
            crate::git_menu::open_commit_file_diff(app, snap, c, &cf, false);
        } else {
            app.git.request_commit_details(&snap.root, &c.id);
            app.gitlens_commit = Some(c.id.clone());
        }
    } else if resp.secondary_clicked() {
        app.git.request_commit_details(&snap.root, &c.id);
        app.gitlens_commit = Some(c.id.clone());
    }
    resp.on_hover_text(format!(
        "{}\n{} · {}\nClick to view diff · Right-click for Commit Details",
        c.subject, c.author, c.date
    ));
}

fn show_repo_tab(app: &mut OxideApp, ui: &mut Ui, snap: &GitSnapshot, theme: &Theme) {
    let w = ui.available_width();
    search_input(
        ui,
        theme,
        "gl-repo-filter",
        &mut app.ext.gitlens.repo_filter,
        "Filter branches, stashes, tags, authors…",
        Some(ci::FILTER),
        w,
    );
    let q = app.ext.gitlens.repo_filter.trim().to_lowercase();
    let Some(ov) = app.ext.gitlens.overview.clone() else {
        if let Some(err) = &app.ext.gitlens.overview_error {
            ui.colored_label(theme.error, err);
        } else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    egui::RichText::new("Scanning repository refs…")
                        .size(12.0)
                        .color(theme.dim),
                );
            });
        }
        return;
    };

    egui::ScrollArea::vertical()
        .id_salt("gitlens-repo-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;

            // --- Branches ---
            let branches: Vec<&BranchInfo> = ov
                .branches
                .iter()
                .filter(|b| app.ext.gitlens.show_remote_branches || !b.is_remote)
                .filter(|b| {
                    q.is_empty()
                        || b.name.to_lowercase().contains(&q)
                        || b.subject.to_lowercase().contains(&q)
                })
                .collect();
            let mut sec_b = app.ext.gitlens.sec_branches;
            let mut toggle_new_branch = false;
            let mut toggle_remotes = false;
            section_header(
                ui,
                theme,
                "gl-sec-branches",
                Some(ci::GIT_BRANCH),
                "BRANCHES",
                Some(branches.len()),
                &mut sec_b,
                |ui| {
                    if icon_btn(ui, theme, ci::ADD, "Create new branch", None).clicked() {
                        toggle_new_branch = true;
                    }
                    if icon_btn(
                        ui,
                        theme,
                        ci::CLOUD,
                        if app.ext.gitlens.show_remote_branches {
                            "Hide remote branches"
                        } else {
                            "Show remote branches"
                        },
                        if app.ext.gitlens.show_remote_branches {
                            Some(theme.accent)
                        } else {
                            None
                        },
                    )
                    .clicked()
                    {
                        toggle_remotes = true;
                    }
                },
            );
            app.ext.gitlens.sec_branches = sec_b;
            if toggle_new_branch {
                app.ext.gitlens.new_branch_open = !app.ext.gitlens.new_branch_open;
                app.ext.gitlens.sec_branches = true;
            }
            if toggle_remotes {
                app.ext.gitlens.show_remote_branches = !app.ext.gitlens.show_remote_branches;
            }
            if app.ext.gitlens.new_branch_open {
                ui.horizontal(|ui| {
                    let iw = (ui.available_width() - 64.0).max(60.0);
                    let r = search_input(
                        ui,
                        theme,
                        "gl-new-branch",
                        &mut app.ext.gitlens.new_branch_name,
                        "new-branch-name",
                        Some(ci::GIT_BRANCH),
                        iw,
                    );
                    let submit = (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        || pill_button(
                            ui,
                            theme,
                            "Create",
                            None,
                            true,
                            !app.ext.gitlens.new_branch_name.trim().is_empty(),
                        )
                        .clicked();
                    if submit {
                        let name = app.ext.gitlens.new_branch_name.trim().to_string();
                        if !name.is_empty() {
                            app.git.run(
                                &snap.root,
                                GitOp::args(
                                    format!("Create Branch {name}"),
                                    vec!["checkout".into(), "-b".into(), name],
                                ),
                            );
                            app.ext.gitlens.new_branch_name.clear();
                            app.ext.gitlens.new_branch_open = false;
                        }
                    }
                });
            }
            if app.ext.gitlens.sec_branches {
                for b in branches {
                    let mut switch_to: Option<String> = None;
                    let mut compare_with: Option<String> = None;
                    let mut delete_branch: Option<String> = None;
                    egui::Frame::NONE
                        .fill(if b.is_current {
                            with_alpha(theme.accent, if theme.dark { 0.14 } else { 0.09 })
                        } else {
                            Color32::TRANSPARENT
                        })
                        .corner_radius(6.0)
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let icon_col = if b.is_current {
                                    theme.accent
                                } else if b.is_remote {
                                    theme.dim
                                } else {
                                    theme.text
                                };
                                icons::codicon(
                                    ui.painter(),
                                    ui.cursor().left_top() + Vec2::new(7.0, 8.0),
                                    if b.is_remote {
                                        ci::CLOUD
                                    } else {
                                        ci::GIT_BRANCH
                                    },
                                    13.0,
                                    icon_col,
                                );
                                ui.add_space(16.0);
                                ui.label(
                                    egui::RichText::new(truncate_str(&b.name, 22))
                                        .strong()
                                        .size(12.0)
                                        .color(if b.is_current {
                                            theme.accent
                                        } else {
                                            theme.text
                                        }),
                                );
                                if !b.track_short.is_empty() {
                                    badge_pill(ui, &b.track_short, theme.accent, theme.dark);
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if !b.is_current
                                            && !b.is_remote
                                            && icon_btn(
                                                ui,
                                                theme,
                                                ci::TRASH,
                                                "Delete local branch",
                                                Some(theme.error),
                                            )
                                            .clicked()
                                        {
                                            delete_branch = Some(b.name.clone());
                                        }
                                        if icon_btn(
                                            ui,
                                            theme,
                                            ci::GIT_COMPARE,
                                            "Compare branch with HEAD",
                                            None,
                                        )
                                        .clicked()
                                        {
                                            compare_with = Some(b.name.clone());
                                        }
                                        if !b.is_current
                                            && icon_btn(
                                                ui,
                                                theme,
                                                ci::ARROW_RIGHT,
                                                "Switch to branch",
                                                Some(theme.accent),
                                            )
                                            .clicked()
                                        {
                                            switch_to = Some(b.name.clone());
                                        }
                                    },
                                );
                            });
                            let up = if b.upstream.is_empty() {
                                String::new()
                            } else {
                                format!(" → {}", b.upstream)
                            };
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} · {}{up} · {}",
                                    b.hash,
                                    rel_time(b.time),
                                    truncate_str(&b.subject, 34)
                                ))
                                .size(10.5)
                                .color(theme.dim),
                            );
                        });
                    if let Some(name) = switch_to {
                        app.git.run(
                            &snap.root,
                            GitOp::args(format!("Checkout {name}"), vec!["checkout".into(), name]),
                        );
                    }
                    if let Some(base) = compare_with {
                        app.ext
                            .gitlens
                            .request_compare(snap.root.clone(), base, "HEAD".into());
                        app.ext.gitlens.tab = GitLensTab::Compare;
                        app.ext.active_workbench = Some(crate::ext::WorkbenchView::GitLensCompare);
                    }
                    if let Some(name) = delete_branch {
                        app.git.run(
                            &snap.root,
                            GitOp::args(
                                format!("Delete Branch {name}"),
                                vec!["branch".into(), "-d".into(), name],
                            ),
                        );
                    }
                }
            }

            hairline(ui, theme);

            // --- Stashes (with file peek!) ---
            let stashes: Vec<&StashInfo> = ov
                .stashes
                .iter()
                .filter(|s| q.is_empty() || s.message.to_lowercase().contains(&q))
                .collect();
            let mut sec_s = app.ext.gitlens.sec_stashes;
            let mut toggle_new_stash = false;
            section_header(
                ui,
                theme,
                "gl-sec-stashes",
                Some(ci::GIT_STASH),
                "STASHES",
                Some(stashes.len()),
                &mut sec_s,
                |ui| {
                    if icon_btn(ui, theme, ci::ADD, "Stash working changes", None).clicked() {
                        toggle_new_stash = true;
                    }
                },
            );
            app.ext.gitlens.sec_stashes = sec_s;
            if toggle_new_stash {
                app.ext.gitlens.new_stash_open = !app.ext.gitlens.new_stash_open;
                app.ext.gitlens.sec_stashes = true;
            }
            if app.ext.gitlens.new_stash_open {
                ui.horizontal(|ui| {
                    let iw = (ui.available_width() - 62.0).max(60.0);
                    let r = search_input(
                        ui,
                        theme,
                        "gl-new-stash",
                        &mut app.ext.gitlens.new_stash_msg,
                        "Optional stash message…",
                        Some(ci::GIT_STASH),
                        iw,
                    );
                    let submit = (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        || pill_button(ui, theme, "Stash", None, true, true).clicked();
                    if submit {
                        let msg = app.ext.gitlens.new_stash_msg.trim().to_string();
                        let args = if msg.is_empty() {
                            vec!["stash".into(), "push".into(), "-u".into()]
                        } else {
                            vec!["stash".into(), "push".into(), "-u".into(), "-m".into(), msg]
                        };
                        app.git.run(&snap.root, GitOp::args("Stash Changes", args));
                        app.ext.gitlens.new_stash_msg.clear();
                        app.ext.gitlens.new_stash_open = false;
                    }
                });
            }
            if app.ext.gitlens.sec_stashes {
                if stashes.is_empty() {
                    ui.label(
                        egui::RichText::new("No stashes saved.")
                            .size(11.0)
                            .color(theme.dim),
                    );
                }
                for st in stashes {
                    let expanded = app.ext.gitlens.expanded_stash.as_deref() == Some(&st.selector);
                    egui::Frame::NONE
                        .fill(card_fill(theme))
                        .corner_radius(6.0)
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                if icon_btn(
                                    ui,
                                    theme,
                                    if expanded {
                                        ci::CHEVRON_DOWN
                                    } else {
                                        ci::CHEVRON_RIGHT
                                    },
                                    "Inspect stash files",
                                    None,
                                )
                                .clicked()
                                {
                                    if expanded {
                                        app.ext.gitlens.expanded_stash = None;
                                    } else {
                                        app.ext.gitlens.expanded_stash = Some(st.selector.clone());
                                        app.ext.gitlens.request_stash_files(
                                            snap.root.clone(),
                                            st.selector.clone(),
                                        );
                                    }
                                }
                                ui.label(
                                    egui::RichText::new(&st.selector)
                                        .monospace()
                                        .size(11.0)
                                        .color(theme.accent),
                                );
                                ui.label(
                                    egui::RichText::new(rel_time(st.time))
                                        .size(10.5)
                                        .color(theme.dim),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_btn(
                                            ui,
                                            theme,
                                            ci::TRASH,
                                            "Drop stash",
                                            Some(theme.error),
                                        )
                                        .clicked()
                                        {
                                            app.git.run(
                                                &snap.root,
                                                GitOp::args(
                                                    format!("Drop {}", st.selector),
                                                    vec![
                                                        "stash".into(),
                                                        "drop".into(),
                                                        st.selector.clone(),
                                                    ],
                                                ),
                                            );
                                        }
                                        if icon_btn(
                                            ui,
                                            theme,
                                            ci::EXPORT,
                                            "Pop stash (apply & drop)",
                                            None,
                                        )
                                        .clicked()
                                        {
                                            app.git.run(
                                                &snap.root,
                                                GitOp::args(
                                                    format!("Pop {}", st.selector),
                                                    vec![
                                                        "stash".into(),
                                                        "pop".into(),
                                                        st.selector.clone(),
                                                    ],
                                                ),
                                            );
                                        }
                                        if icon_btn(
                                            ui,
                                            theme,
                                            ci::CHECK,
                                            "Apply stash (keep in list)",
                                            Some(theme.git_added),
                                        )
                                        .clicked()
                                        {
                                            app.git.run(
                                                &snap.root,
                                                GitOp::args(
                                                    format!("Apply {}", st.selector),
                                                    vec![
                                                        "stash".into(),
                                                        "apply".into(),
                                                        st.selector.clone(),
                                                    ],
                                                ),
                                            );
                                        }
                                    },
                                );
                            });
                            ui.label(
                                egui::RichText::new(truncate_str(&st.message, 44))
                                    .size(11.5)
                                    .color(theme.text),
                            );
                            if expanded {
                                match app.ext.gitlens.stash_files.get(&st.selector).cloned() {
                                    None => {
                                        ui.label(
                                            egui::RichText::new("Loading stash files…")
                                                .size(10.5)
                                                .color(theme.dim),
                                        );
                                    }
                                    Some(Err(e)) => {
                                        ui.colored_label(theme.error, e);
                                    }
                                    Some(Ok(files)) => {
                                        for f in &files {
                                            let fname = f.path.to_string_lossy().into_owned();
                                            if ui
                                                .selectable_label(
                                                    false,
                                                    egui::RichText::new(format!(
                                                        "  {}  {fname}",
                                                        f.status
                                                    ))
                                                    .monospace()
                                                    .size(11.0),
                                                )
                                                .clicked()
                                            {
                                                app.git.request_commit_diff(
                                                    &snap.root,
                                                    f,
                                                    Some(format!("{}^1", st.selector)),
                                                    Some(st.selector.clone()),
                                                    (
                                                        format!("{} base", st.selector),
                                                        st.selector.clone(),
                                                    ),
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        });
                }
            }

            hairline(ui, theme);

            // --- Tags ---
            let tags: Vec<&TagInfo> = ov
                .tags
                .iter()
                .filter(|t| q.is_empty() || t.name.to_lowercase().contains(&q))
                .collect();
            let mut sec_t = app.ext.gitlens.sec_tags;
            let mut toggle_new_tag = false;
            section_header(
                ui,
                theme,
                "gl-sec-tags",
                Some(ci::TAG),
                "TAGS",
                Some(tags.len()),
                &mut sec_t,
                |ui| {
                    if icon_btn(ui, theme, ci::ADD, "Create lightweight tag at HEAD", None)
                        .clicked()
                    {
                        toggle_new_tag = true;
                    }
                },
            );
            app.ext.gitlens.sec_tags = sec_t;
            if toggle_new_tag {
                app.ext.gitlens.new_tag_open = !app.ext.gitlens.new_tag_open;
                app.ext.gitlens.sec_tags = true;
            }
            if app.ext.gitlens.new_tag_open {
                ui.horizontal(|ui| {
                    let iw = (ui.available_width() - 62.0).max(60.0);
                    let r = search_input(
                        ui,
                        theme,
                        "gl-new-tag",
                        &mut app.ext.gitlens.new_tag_name,
                        "v0.2.0",
                        Some(ci::TAG),
                        iw,
                    );
                    let submit = (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        || pill_button(
                            ui,
                            theme,
                            "Tag",
                            None,
                            true,
                            !app.ext.gitlens.new_tag_name.trim().is_empty(),
                        )
                        .clicked();
                    if submit {
                        let name = app.ext.gitlens.new_tag_name.trim().to_string();
                        if !name.is_empty() {
                            app.git.run(
                                &snap.root,
                                GitOp::args(format!("Create Tag {name}"), vec!["tag".into(), name]),
                            );
                            app.ext.gitlens.new_tag_name.clear();
                            app.ext.gitlens.new_tag_open = false;
                        }
                    }
                });
            }
            if app.ext.gitlens.sec_tags {
                for t in tags.iter().take(40) {
                    ui.horizontal(|ui| {
                        let tag_resp = badge_pill(ui, &t.name, theme.warning, theme.dark);
                        if !t.subject.is_empty() {
                            tag_resp.on_hover_text(&t.subject);
                        }
                        ui.label(
                            egui::RichText::new(format!("{} · {}", t.hash, rel_time(t.time)))
                                .size(10.5)
                                .color(theme.dim),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_btn(ui, theme, ci::TRASH, "Delete tag", Some(theme.error))
                                .clicked()
                            {
                                app.git.run(
                                    &snap.root,
                                    GitOp::args(
                                        format!("Delete Tag {}", t.name),
                                        vec!["tag".into(), "-d".into(), t.name.clone()],
                                    ),
                                );
                            }
                            if icon_btn(ui, theme, ci::GIT_COMPARE, "Compare tag to HEAD", None)
                                .clicked()
                            {
                                app.ext.gitlens.request_compare(
                                    snap.root.clone(),
                                    t.name.clone(),
                                    "HEAD".into(),
                                );
                                app.ext.gitlens.tab = GitLensTab::Compare;
                                app.ext.active_workbench =
                                    Some(crate::ext::WorkbenchView::GitLensCompare);
                            }
                        });
                    });
                }
            }

            hairline(ui, theme);

            // --- Remotes ---
            let mut sec_r = app.ext.gitlens.sec_remotes;
            section_header(
                ui,
                theme,
                "gl-sec-remotes",
                Some(ci::REMOTE),
                "REMOTES",
                Some(ov.remotes.len()),
                &mut sec_r,
                |_ui| {},
            );
            app.ext.gitlens.sec_remotes = sec_r;
            if sec_r {
                for r in &ov.remotes {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(&r.name)
                                .strong()
                                .size(11.5)
                                .color(theme.text),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_btn(ui, theme, ci::SYNC, "Fetch remote", Some(theme.accent))
                                .clicked()
                            {
                                app.git.run(
                                    &snap.root,
                                    GitOp::args(
                                        format!("Fetch {}", r.name),
                                        vec!["fetch".into(), r.name.clone()],
                                    )
                                    .net(),
                                );
                            }
                            if icon_btn(ui, theme, ci::COPY, "Copy remote URL", None).clicked() {
                                ui.ctx().copy_text(r.url.clone());
                                app.status(format!("Copied {}", r.url));
                            }
                        });
                    });
                    ui.label(
                        egui::RichText::new(truncate_str(&r.url, 40))
                            .size(10.5)
                            .color(theme.dim),
                    );
                }
            }

            hairline(ui, theme);

            // --- Contributors ---
            let contribs: Vec<&ContributorInfo> = ov
                .contributors
                .iter()
                .filter(|c| q.is_empty() || c.name.to_lowercase().contains(&q))
                .collect();
            let mut sec_c = app.ext.gitlens.sec_contributors;
            section_header(
                ui,
                theme,
                "gl-sec-contribs",
                Some(ci::ORGANIZATION),
                "CONTRIBUTORS",
                Some(contribs.len()),
                &mut sec_c,
                |_ui| {},
            );
            app.ext.gitlens.sec_contributors = sec_c;
            if sec_c {
                let max_c = contribs.first().map(|c| c.commits).unwrap_or(1).max(1) as f32;
                for c in contribs.iter().take(20) {
                    let (rect, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
                    let resp = resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!(
                            "{} <{}>\n{} commits · Click to search their commits",
                            c.name, c.email, c.commits
                        ));
                    let p = ui.painter();
                    if resp.hovered() {
                        p.rect_filled(rect, 5.0, row_hover_fill(theme));
                    }
                    let init = author_initials(&c.name);
                    let av = Rect::from_center_size(
                        Pos2::new(rect.left() + 14.0, rect.center().y),
                        Vec2::new(22.0, 22.0),
                    );
                    p.rect_filled(av, 11.0, with_alpha(theme.accent, 0.18));
                    p.text(
                        av.center(),
                        Align2::CENTER_CENTER,
                        init,
                        FontId::proportional(9.5),
                        theme.accent,
                    );
                    p.text(
                        Pos2::new(rect.left() + 31.0, rect.top() + 5.0),
                        Align2::LEFT_TOP,
                        truncate_str(&c.name, 22),
                        FontId::proportional(11.5),
                        theme.text,
                    );
                    p.text(
                        Pos2::new(rect.right() - 6.0, rect.top() + 5.0),
                        Align2::RIGHT_TOP,
                        c.commits.to_string(),
                        FontId::monospace(10.5),
                        theme.dim,
                    );
                    // Commit-share bar
                    let bar_w = (rect.width() - 40.0).max(20.0);
                    let frac = (c.commits as f32 / max_c).clamp(0.04, 1.0);
                    let bg_bar = Rect::from_min_size(
                        Pos2::new(rect.left() + 31.0, rect.bottom() - 7.0),
                        Vec2::new(bar_w, 3.0),
                    );
                    p.rect_filled(bg_bar, 1.5, with_alpha(theme.text, 0.08));
                    p.rect_filled(
                        Rect::from_min_size(bg_bar.min, Vec2::new(bar_w * frac, 3.0)),
                        1.5,
                        theme.accent,
                    );
                    if resp.clicked() {
                        app.ext.gitlens.search_mode = SearchMode::Author;
                        app.ext.gitlens.search_query = c.name.clone();
                        app.ext.gitlens.tab = GitLensTab::Search;
                        app.ext.gitlens.request_search(snap.root.clone());
                    }
                }
            }
        });
}

fn show_search_tab(app: &mut OxideApp, ui: &mut Ui, snap: &GitSnapshot, theme: &Theme) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        for mode in [
            SearchMode::Message,
            SearchMode::Author,
            SearchMode::CodePickaxe,
            SearchMode::Hash,
        ] {
            if filter_chip(
                ui,
                theme,
                mode.label(),
                Some(theme.accent),
                app.ext.gitlens.search_mode == mode,
            )
            .clicked()
            {
                app.ext.gitlens.search_mode = mode;
            }
        }
    });

    let hint = match app.ext.gitlens.search_mode {
        SearchMode::Message => "Search commit messages…",
        SearchMode::Author => "Filter by author name or email…",
        SearchMode::CodePickaxe => "Find commits adding/removing text…",
        SearchMode::Hash => "Commit hash or ref…",
    };
    let mut fire = false;
    ui.horizontal(|ui| {
        let iw = (ui.available_width() - 64.0).max(60.0);
        let r = search_input(
            ui,
            theme,
            "gl-search-query",
            &mut app.ext.gitlens.search_query,
            hint,
            Some(ci::TELESCOPE),
            iw,
        );
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            fire = true;
        }
        if pill_button(
            ui,
            theme,
            "Find",
            None,
            true,
            !app.ext.gitlens.search_query.trim().is_empty(),
        )
        .clicked()
        {
            fire = true;
        }
    });
    if fire {
        app.ext.gitlens.request_search(snap.root.clone());
    }

    if app.ext.gitlens.search_loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                egui::RichText::new("Searching commits…")
                    .size(11.5)
                    .color(theme.dim),
            );
        });
        return;
    }

    match app.ext.gitlens.search_results.clone() {
        None => {
            empty_state(
                ui,
                theme,
                ci::TELESCOPE,
                "Search Repository History",
                "Search by commit message, author, hash, or use Code (-S) pickaxe to find when a symbol was added or removed.",
            );
        }
        Some(Err(e)) => {
            ui.colored_label(theme.error, e);
        }
        Some(Ok(commits)) if commits.is_empty() => {
            empty_state(
                ui,
                theme,
                ci::SEARCH,
                "No Matching Commits",
                "Try a broader query or switch search mode.",
            );
        }
        Some(Ok(commits)) => {
            ui.label(
                egui::RichText::new(format!("{} commits found", commits.len()))
                    .size(11.0)
                    .color(theme.dim),
            );
            egui::ScrollArea::vertical()
                .id_salt("gitlens-search-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for c in &commits {
                        commit_row(app, ui, snap, theme, c, None);
                    }
                });
        }
    }
}

fn show_compare_tab(app: &mut OxideApp, ui: &mut Ui, snap: &GitSnapshot, theme: &Theme) {
    let w = ui.available_width();
    ui.label(
        egui::RichText::new("BASE REF (OLD)")
            .size(10.0)
            .color(theme.dim),
    );
    search_input(
        ui,
        theme,
        "gl-cmp-base",
        &mut app.ext.gitlens.compare_base,
        "e.g. main, HEAD~5, v0.1.0",
        Some(ci::GIT_BRANCH),
        w,
    );
    ui.label(
        egui::RichText::new("HEAD REF (NEW)")
            .size(10.0)
            .color(theme.dim),
    );
    search_input(
        ui,
        theme,
        "gl-cmp-head",
        &mut app.ext.gitlens.compare_head,
        "e.g. HEAD, feature-branch",
        Some(ci::GIT_COMMIT),
        w,
    );

    ui.horizontal(|ui| {
        if pill_button(ui, theme, "Compare", Some(ci::GIT_COMPARE), true, true).clicked() {
            let b = app.ext.gitlens.compare_base.clone();
            let h = app.ext.gitlens.compare_head.clone();
            app.ext.gitlens.request_compare(snap.root.clone(), b, h);
        }
        if pill_button(ui, theme, "Swap", Some(ci::ARROW_SWAP), false, true).clicked() {
            std::mem::swap(
                &mut app.ext.gitlens.compare_base,
                &mut app.ext.gitlens.compare_head,
            );
        }
        if pill_button(ui, theme, "Full View", Some(ci::SCREEN_FULL), false, true).clicked() {
            let b = app.ext.gitlens.compare_base.clone();
            let h = app.ext.gitlens.compare_head.clone();
            if app.ext.gitlens.compare_result.is_none() {
                app.ext.gitlens.request_compare(snap.root.clone(), b, h);
            }
            app.ext.active_workbench = Some(crate::ext::WorkbenchView::GitLensCompare);
        }
    });

    hairline(ui, theme);

    if app.ext.gitlens.compare_loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                egui::RichText::new("Comparing refs…")
                    .size(11.5)
                    .color(theme.dim),
            );
        });
        return;
    }

    match app.ext.gitlens.compare_result.clone() {
        None => {
            empty_state(
                ui,
                theme,
                ci::GIT_COMPARE,
                "Compare Any Two Refs",
                "Compare branches, tags, or commits to inspect every changed file with side-by-side diffs.",
            );
        }
        Some(Err(e)) => {
            ui.colored_label(theme.error, e);
        }
        Some(Ok(cmp)) if cmp.files.is_empty() => {
            empty_state(
                ui,
                theme,
                ci::CHECK,
                "No Differences",
                &format!("{} and {} are identical.", cmp.base, cmp.head),
            );
        }
        Some(Ok(cmp)) => {
            let tot_ins: usize = cmp.files.iter().map(|f| f.insertions).sum();
            let tot_del: usize = cmp.files.iter().map(|f| f.deletions).sum();
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("{} files", cmp.files.len()))
                        .strong()
                        .size(11.5)
                        .color(theme.text),
                );
                ui.label(
                    egui::RichText::new(format!("+{tot_ins}"))
                        .monospace()
                        .size(11.0)
                        .color(theme.git_added),
                );
                ui.label(
                    egui::RichText::new(format!("-{tot_del}"))
                        .monospace()
                        .size(11.0)
                        .color(theme.git_deleted),
                );
            });
            egui::ScrollArea::vertical()
                .id_salt("gitlens-cmp-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for f in &cmp.files {
                        compare_file_row(app, ui, snap, theme, &cmp.base, &cmp.head, f);
                    }
                });
        }
    }
}

fn compare_file_row(
    app: &mut OxideApp,
    ui: &mut Ui,
    snap: &GitSnapshot,
    theme: &Theme,
    base: &str,
    head: &str,
    f: &CompareFile,
) {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 5.0, row_hover_fill(theme));
    }
    let st_col = match f.status {
        'A' => theme.git_added,
        'D' => theme.git_deleted,
        _ => theme.git_modified,
    };
    p.text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        f.status.to_string(),
        FontId::monospace(11.0),
        st_col,
    );
    let stats_txt = format!("+{} -{}", f.insertions, f.deletions);
    let sg = p.layout_no_wrap(stats_txt, FontId::monospace(10.0), theme.dim);
    let sx = rect.right() - sg.size().x - 6.0;
    p.galley(
        Pos2::new(sx, rect.center().y - sg.size().y / 2.0),
        sg,
        theme.dim,
    );

    let path_str = f.path.to_string_lossy().into_owned();
    let mut pjob =
        egui::text::LayoutJob::simple_singleline(path_str, FontId::proportional(11.5), theme.text);
    pjob.wrap = egui::text::TextWrapping::truncate_at_width((sx - rect.left() - 28.0).max(20.0));
    let pg = p.layout_job(pjob);
    p.galley(
        Pos2::new(rect.left() + 22.0, rect.center().y - pg.size().y / 2.0),
        pg,
        theme.text,
    );
    if resp.clicked() {
        let cf = CommitFile {
            path: f.path.clone(),
            original_path: f.original_path.clone(),
            status: f.status,
        };
        app.ext.active_workbench = None;
        app.git.request_commit_diff(
            &snap.root,
            &cf,
            if f.status == 'A' {
                None
            } else {
                Some(base.to_string())
            },
            if f.status == 'D' {
                None
            } else {
                Some(head.to_string())
            },
            (base.to_string(), head.to_string()),
        );
    }
}

/// Full-canvas GitLens Compare Workbench view in the center editor plane.
pub fn show_compare_workbench(app: &mut OxideApp, ui: &mut Ui) {
    let theme = app.theme.clone();
    let subtitle = format!(
        "{}  →  {}",
        app.ext.gitlens.compare_base, app.ext.gitlens.compare_head
    );
    let mut refresh = false;
    if workbench_header(
        ui,
        &theme,
        ci::GIT_COMPARE,
        "GitLens Ref Comparison",
        &subtitle,
        |ui| {
            if pill_button(ui, &theme, "Refresh", Some(ci::REFRESH), false, true).clicked() {
                refresh = true;
            }
        },
    ) {
        app.ext.active_workbench = None;
        return;
    }

    let Some(snap) = app.git.snapshot.clone() else {
        egui::Frame::NONE
            .inner_margin(Margin::same(24))
            .show(ui, |ui| {
                empty_state(
                    ui,
                    &theme,
                    ci::GIT_COMPARE,
                    "No Git Repository Open",
                    "Open a folder with Git to compare branches or commits.",
                );
            });
        return;
    };

    if refresh {
        let b = app.ext.gitlens.compare_base.clone();
        let h = app.ext.gitlens.compare_head.clone();
        app.ext.gitlens.request_compare(snap.root.clone(), b, h);
    }

    egui::Frame::NONE
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);
            ui.horizontal(|ui| {
                search_input(
                    ui,
                    &theme,
                    "gl-wb-base",
                    &mut app.ext.gitlens.compare_base,
                    "Base ref (e.g. main)",
                    Some(ci::GIT_BRANCH),
                    190.0,
                );
                if icon_btn(ui, &theme, ci::ARROW_SWAP, "Swap refs", None).clicked() {
                    std::mem::swap(
                        &mut app.ext.gitlens.compare_base,
                        &mut app.ext.gitlens.compare_head,
                    );
                }
                search_input(
                    ui,
                    &theme,
                    "gl-wb-head",
                    &mut app.ext.gitlens.compare_head,
                    "Head ref (e.g. HEAD)",
                    Some(ci::GIT_COMMIT),
                    190.0,
                );
                if pill_button(ui, &theme, "Compare", Some(ci::GIT_COMPARE), true, true).clicked() {
                    let b = app.ext.gitlens.compare_base.clone();
                    let h = app.ext.gitlens.compare_head.clone();
                    app.ext.gitlens.request_compare(snap.root.clone(), b, h);
                }
                let fw = ui.available_width().clamp(120.0, 260.0);
                search_input(
                    ui,
                    &theme,
                    "gl-wb-filter",
                    &mut app.ext.gitlens.compare_filter,
                    "Filter changed files…",
                    Some(ci::FILTER),
                    fw,
                );
            });

            hairline(ui, &theme);

            if app.ext.gitlens.compare_loading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Computing diff between refs…");
                });
                return;
            }

            let filter = app.ext.gitlens.compare_filter.trim().to_lowercase();
            match app.ext.gitlens.compare_result.clone() {
                None => {
                    empty_state(
                        ui,
                        &theme,
                        ci::GIT_COMPARE,
                        "Select Two Refs to Compare",
                        "Enter any branches, tags, or commit hashes above and click Compare.",
                    );
                }
                Some(Err(e)) => {
                    ui.colored_label(theme.error, e);
                }
                Some(Ok(cmp)) => {
                    let shown: Vec<&CompareFile> = cmp
                        .files
                        .iter()
                        .filter(|f| {
                            filter.is_empty()
                                || f.path.to_string_lossy().to_lowercase().contains(&filter)
                        })
                        .collect();
                    let ins: usize = shown.iter().map(|f| f.insertions).sum();
                    let del: usize = shown.iter().map(|f| f.deletions).sum();
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} changed files between {} and {}",
                                shown.len(),
                                cmp.base,
                                cmp.head
                            ))
                            .strong()
                            .size(12.5),
                        );
                        badge_pill(ui, &format!("+{ins}"), theme.git_added, theme.dark);
                        badge_pill(ui, &format!("-{del}"), theme.git_deleted, theme.dark);
                    });
                    egui::ScrollArea::vertical()
                        .id_salt("gl-wb-cmp-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for f in shown {
                                compare_file_row(app, ui, &snap, &theme, &cmp.base, &cmp.head, f);
                            }
                        });
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_branches_stashes_contributors_and_compare() {
        let b = "*\x1frefs/heads/main\x1fmain\x1forigin/main\x1f=\x1fabc1234\x1f1700000000\x1finit\n \x1frefs/remotes/origin/dev\x1forigin/dev\x1f\x1f\x1fdef5678\x1f1700000100\x1fwork\n";
        let branches = parse_branches(b);
        assert_eq!(branches.len(), 2);
        assert!(branches[0].is_current);
        assert!(!branches[0].is_remote);
        assert!(branches[1].is_remote);

        let st = "stash@{0}\x1f1700000200\x1fWIP on main: wip\n";
        let stashes = parse_stashes(st);
        assert_eq!(stashes.len(), 1);
        assert_eq!(stashes[0].selector, "stash@{0}");

        let c =
            "    42\tAda Lovelace <ada@example.com>\n     7\tGrace Hopper <grace@example.com>\n";
        let contribs = parse_contributors(c);
        assert_eq!(contribs.len(), 2);
        assert_eq!(contribs[0].commits, 42);
        assert_eq!(contribs[0].name, "Ada Lovelace");
        assert_eq!(contribs[0].email, "ada@example.com");

        let cmp = parse_compare_output(
            "M\tsrc/main.rs\nA\tsrc/new.rs\n",
            "12\t4\tsrc/main.rs\n30\t0\tsrc/new.rs\n",
        );
        assert_eq!(cmp.len(), 2);
        assert_eq!(cmp[0].insertions, 12);
        assert_eq!(cmp[0].deletions, 4);
        assert_eq!(cmp[1].status, 'A');
    }

    #[test]
    fn initials_and_short_age_are_compact() {
        assert_eq!(author_initials("Ada Lovelace"), "AL");
        assert_eq!(author_initials("zaki"), "ZA");
        assert_eq!(author_initials(""), "??");
        assert_eq!(short_age(0), "-");
    }
}
