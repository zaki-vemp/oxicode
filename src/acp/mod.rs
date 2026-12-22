//! Multi-agent ACP (Agent Client Protocol) harness and change review engine.
//!
//! Connects OxideCode to Claude, Antigravity (`agy`), Codex, OpenCode, and
//! Devin CLI over native ACP JSON-RPC 2.0 (`stdio`) or direct streaming CLI
//! bridges, tracking every file edit with pre-turn snapshots so the user can
//! inspect thinking, tool calls, inline diffs, and Accept or Reject changes.

pub mod cli_bridge;
pub mod context;
pub mod options;
pub mod protocol;

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::diff::{self, DiffRow, DiffTag};

use self::cli_bridge::{BridgeEvent, CliDialect, CliRunOptions, CliTurn};
use self::context::ContextItem;
use self::options::{AgentOptions, OptionCategory, OptionSetter};
use self::protocol::{
    AcpDiffContent, AcpIncoming, AcpPermissionOption, AcpPlanEntry, AcpProcess, AcpSessionUpdate,
};

/// Maximum single file size snapshotted before a turn (256 KiB).
const SNAPSHOT_MAX_FILE_BYTES: u64 = 256 * 1024;
/// Total pre-turn snapshot memory budget (24 MiB).
const SNAPSHOT_TOTAL_BUDGET: usize = 24 * 1024 * 1024;
/// Maximum workspace files inspected during a turn snapshot/scan.
const SNAPSHOT_MAX_FILES: usize = 4_000;

/// Supported coding agents in the OxideCode ACP harness.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentKind {
    #[default]
    Claude,
    Antigravity,
    Codex,
    OpenCode,
    Devin,
}

impl AgentKind {
    pub const ALL: [AgentKind; 5] = [
        AgentKind::Claude,
        AgentKind::Antigravity,
        AgentKind::Codex,
        AgentKind::OpenCode,
        AgentKind::Devin,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Antigravity => "antigravity",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Devin => "devin",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" => Some(Self::Claude),
            "antigravity" | "agy" => Some(Self::Antigravity),
            "codex" | "openai" => Some(Self::Codex),
            "opencode" => Some(Self::OpenCode),
            "devin" | "devin-cli" => Some(Self::Devin),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Antigravity => "Antigravity",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
            Self::Devin => "Devin CLI",
        }
    }

    pub fn short_badge(self) -> &'static str {
        match self {
            Self::Claude => "CL",
            Self::Antigravity => "AG",
            Self::Codex => "CX",
            Self::OpenCode => "OC",
            Self::Devin => "DV",
        }
    }

    pub fn vendor(self) -> &'static str {
        match self {
            Self::Claude => "Anthropic",
            Self::Antigravity => "Google",
            Self::Codex => "OpenAI",
            Self::OpenCode => "OpenCode",
            Self::Devin => "Cognition",
        }
    }

    pub fn install_hint(self) -> &'static str {
        match self {
            Self::Claude => {
                "Install Claude Code CLI (`claude`) or `@agentclientprotocol/claude-agent-acp`"
            }
            Self::Antigravity => "Install Antigravity CLI (`agy acp`)",
            Self::Codex => "Install Codex CLI (`codex`) or `@zed-industries/codex-acp`",
            Self::OpenCode => "Install OpenCode CLI (`opencode acp`)",
            Self::Devin => "Install Devin CLI (`devin`) or configure a custom ACP command",
        }
    }

    pub fn npx_acp_package(self) -> Option<&'static str> {
        match self {
            Self::Claude => Some("@agentclientprotocol/claude-agent-acp"),
            Self::Codex => Some("@zed-industries/codex-acp"),
            _ => None,
        }
    }
}

/// How the harness communicates with a resolved agent binary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentTransport {
    AcpStdio,
    CliStream(CliDialect),
}

impl AgentTransport {
    pub fn badge(self) -> &'static str {
        match self {
            Self::AcpStdio => "ACP",
            Self::CliStream(_) => "CLI",
        }
    }
}

/// Per-agent persisted override configuration.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentOverride {
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub prefer_acp_adapter: bool,
}

/// Per-agent persisted model, reasoning effort, and mode preferences.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentPrefs {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
}

impl AgentPrefs {
    pub fn get(&self, cat: OptionCategory) -> Option<&str> {
        match cat {
            OptionCategory::Model => self.model.as_deref(),
            OptionCategory::Effort => self.effort.as_deref(),
            OptionCategory::Mode => self.mode.as_deref(),
        }
    }

    pub fn set(&mut self, cat: OptionCategory, value: Option<String>) {
        match cat {
            OptionCategory::Model => self.model = value,
            OptionCategory::Effort => self.effort = value,
            OptionCategory::Mode => self.mode = value,
        }
    }
}

/// Persisted settings for the Agent ACP harness.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentSettings {
    #[serde(default)]
    pub selected: AgentKind,
    #[serde(default = "default_true")]
    pub include_active_file: bool,
    #[serde(default)]
    pub overrides: HashMap<String, AgentOverride>,
    #[serde(default)]
    pub prefs: HashMap<String, AgentPrefs>,
}

fn default_true() -> bool {
    true
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            selected: AgentKind::Claude,
            include_active_file: true,
            overrides: HashMap::new(),
            prefs: HashMap::new(),
        }
    }
}

/// Which upward composer / header popup is currently open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerPopup {
    Agent,
    Mode,
    Model,
    Context,
    More,
}

/// Modal state for adding or editing a custom / pasted text context chip.
#[derive(Clone, Debug, Default)]
pub struct CustomDialog {
    pub title: String,
    pub text: String,
    /// When `Some(idx)`, saving replaces `harness.context[idx]`.
    pub editing: Option<usize>,
}

/// Right inspector tab inside the full-window Agent overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OverlayInspectorTab {
    #[default]
    Changes,
    Context,
    Log,
}

/// Snapshot of an inactive conversation thread kept in memory for the session.
struct AgentThread {
    id: u64,
    agent: AgentKind,
    model_label: Option<String>,
    messages: Vec<ChatMessage>,
    changes: Vec<FileChange>,
    context: Vec<ContextItem>,
    input: String,
    notice: Option<String>,
    cli_sessions: HashMap<AgentKind, String>,
    baseline: Option<WorkspaceBaseline>,
    pinned: bool,
    settled: bool,
    updated_at: SystemTime,
}

/// Lightweight thread metadata for rendering the overlay inbox sidebar.
#[derive(Clone, Debug)]
pub struct ThreadSummary {
    pub id: u64,
    pub title: String,
    pub agent: AgentKind,
    pub model_label: Option<String>,
    pub pending_changes: usize,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub pinned: bool,
    pub settled: bool,
    pub is_active: bool,
    pub is_running: bool,
    pub updated_at: SystemTime,
}

/// Transient UI state owned by the Agent harness.
#[derive(Clone, Debug)]
pub struct AgentUiState {
    pub open_popup: Option<ComposerPopup>,
    pub popup_query: String,
    pub thread_query: String,
    pub overlay_sidebar_open: bool,
    pub overlay_inspector_open: bool,
    pub overlay_settled_open: bool,
    pub overlay_tab: OverlayInspectorTab,
    pub selected_change_id: Option<u64>,
    pub custom_dialog: Option<CustomDialog>,
    pub settings_open: bool,
    pub log_open: bool,
}

impl Default for AgentUiState {
    fn default() -> Self {
        Self {
            open_popup: None,
            popup_query: String::new(),
            thread_query: String::new(),
            overlay_sidebar_open: true,
            overlay_inspector_open: true,
            overlay_settled_open: false,
            overlay_tab: OverlayInspectorTab::Changes,
            selected_change_id: None,
            custom_dialog: None,
            settings_open: false,
            log_open: false,
        }
    }
}

/// Resolved executable and transport for one agent on this machine.
#[derive(Clone, Debug)]
pub struct DetectedAgent {
    pub kind: AgentKind,
    pub program: Option<PathBuf>,
    pub args: Vec<String>,
    pub transport: AgentTransport,
    pub display_cmd: String,
}

impl DetectedAgent {
    pub fn available(&self) -> bool {
        self.program.is_some()
    }
}

/// Connection lifecycle for the active agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Idle,
    Connecting,
    Ready { server_label: String },
    Running,
    NotInstalled,
    Error(String),
}

/// Role of one conversation message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageRole {
    User,
    Assistant,
}

/// Lifecycle state of one tool invocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolStatus {
    Pending,
    Running,
    Completed,
    Failed,
}

impl ToolStatus {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "completed" | "done" | "ok" | "success" => Self::Completed,
            "failed" | "error" | "cancelled" | "canceled" => Self::Failed,
            "pending" => Self::Pending,
            _ => Self::Running,
        }
    }
}

/// Review state of one agent file change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeStatus {
    Pending,
    Accepted,
    Rejected,
}

/// Kind of file mutation made by the agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileChangeKind {
    Created,
    Modified,
    Deleted,
}

impl FileChangeKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Created => "NEW",
            Self::Modified => "MOD",
            Self::Deleted => "DEL",
        }
    }
}

/// One tracked file edit produced by an agent turn, with full rollback data.
#[derive(Clone, Debug)]
pub struct FileChange {
    pub id: u64,
    pub abs_path: PathBuf,
    pub rel_path: String,
    pub kind: FileChangeKind,
    pub before: Option<String>,
    pub after: Option<String>,
    pub added_lines: usize,
    pub removed_lines: usize,
    pub diff_rows: Vec<DiffRow>,
    pub status: ChangeStatus,
    pub expanded: bool,
    pub agent: AgentKind,
}

impl FileChange {
    pub fn build(
        id: u64,
        abs_path: PathBuf,
        rel_path: String,
        before: Option<String>,
        after: Option<String>,
        agent: AgentKind,
        expanded: bool,
    ) -> Self {
        let kind = match (&before, &after) {
            (None, Some(_)) => FileChangeKind::Created,
            (Some(_), None) => FileChangeKind::Deleted,
            _ => FileChangeKind::Modified,
        };
        let old_lines = text_lines(before.as_deref());
        let new_lines = text_lines(after.as_deref());
        let diff_rows = diff::diff_lines(&old_lines, &new_lines);
        let added_lines = diff_rows
            .iter()
            .filter(|r| r.tag == DiffTag::Insert)
            .count();
        let removed_lines = diff_rows
            .iter()
            .filter(|r| r.tag == DiffTag::Delete)
            .count();
        Self {
            id,
            abs_path,
            rel_path,
            kind,
            before,
            after,
            added_lines,
            removed_lines,
            diff_rows,
            status: ChangeStatus::Pending,
            expanded,
            agent,
        }
    }
}

/// Chronological part inside a single assistant or user turn.
#[derive(Clone, Debug)]
pub enum TurnPart {
    Thinking {
        text: String,
        collapsed: bool,
        started_at: Instant,
        duration_secs: f32,
        finished: bool,
    },
    ToolCall {
        id: String,
        title: String,
        kind: String,
        status: ToolStatus,
        target_path: Option<String>,
        detail: Option<String>,
        expanded: bool,
    },
    Plan {
        entries: Vec<AcpPlanEntry>,
    },
    CodeChange {
        change_id: u64,
    },
    Markdown {
        text: String,
    },
    Permission {
        rpc_id: Value,
        title: String,
        detail: Option<String>,
        options: Vec<AcpPermissionOption>,
        resolved: Option<String>,
    },
}

/// One message in the conversation timeline.
#[derive(Clone, Debug)]
pub struct ChatMessage {
    pub id: u64,
    pub role: MessageRole,
    pub agent: AgentKind,
    pub model_label: Option<String>,
    pub parts: Vec<TurnPart>,
    pub attached_files: Vec<String>,
    pub in_progress: bool,
    pub error: Option<String>,
}

/// Effects returned to `OxideApp` after polling the harness.
#[derive(Default)]
pub struct PollEffect {
    pub reload_paths: Vec<PathBuf>,
    pub refresh_git: bool,
    pub notice: Option<String>,
}

/// File operation performed by Accept / Reject / Re-apply.
#[derive(Clone, Debug)]
pub struct AppliedFileOp {
    pub abs_path: PathBuf,
    pub rel_path: String,
    /// `Some(text)` when the file now exists with this content, `None` when removed.
    pub new_content: Option<String>,
    pub accepted: bool,
}

#[derive(Clone)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
    content: Option<String>,
}

struct WorkspaceBaseline {
    root: PathBuf,
    files: HashMap<PathBuf, FileStamp>,
}

impl WorkspaceBaseline {
    fn capture(root: &Path, open_buffers: &[(PathBuf, String)]) -> Self {
        let root_canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let mut files = HashMap::new();
        let mut budget = SNAPSHOT_TOTAL_BUDGET;
        let mut count = 0usize;

        for (path, text) in open_buffers {
            let key = path.canonicalize().unwrap_or_else(|_| {
                path.strip_prefix(root)
                    .map(|rel| root_canon.join(rel))
                    .unwrap_or_else(|_| path.clone())
            });
            let meta = std::fs::metadata(&key).ok();
            let len = meta.as_ref().map(|m| m.len()).unwrap_or(text.len() as u64);
            let modified = meta.and_then(|m| m.modified().ok());
            budget = budget.saturating_sub(text.len());
            files.insert(
                key,
                FileStamp {
                    len,
                    modified,
                    content: Some(text.clone()),
                },
            );
            count += 1;
        }

        let mut walker = ignore::WalkBuilder::new(&root_canon);
        walker
            .follow_links(false)
            .hidden(false)
            .git_ignore(true)
            .git_exclude(true)
            .ignore(true)
            .filter_entry(|entry| {
                let name = entry.file_name().to_string_lossy();
                !matches!(
                    name.as_ref(),
                    ".git" | "target" | "node_modules" | ".next" | "dist" | "build"
                )
            });

        for entry in walker.build().flatten() {
            if count >= SNAPSHOT_MAX_FILES {
                break;
            }
            if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                continue;
            }
            let path = entry.into_path();
            if files.contains_key(&path) {
                continue;
            }
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            let len = meta.len();
            let modified = meta.modified().ok();
            let content = if len <= SNAPSHOT_MAX_FILE_BYTES && len as usize <= budget {
                match std::fs::read_to_string(&path) {
                    Ok(text) => {
                        budget = budget.saturating_sub(text.len());
                        Some(text)
                    }
                    Err(_) => None,
                }
            } else {
                None
            };
            files.insert(
                path,
                FileStamp {
                    len,
                    modified,
                    content,
                },
            );
            count += 1;
        }

        Self {
            root: root_canon,
            files,
        }
    }

    fn ensure_snapshot(&mut self, abs_path: &Path) {
        if self.files.contains_key(abs_path) {
            return;
        }
        if let Ok(meta) = std::fs::metadata(abs_path) {
            if meta.is_file() && meta.len() <= SNAPSHOT_MAX_FILE_BYTES {
                let content = std::fs::read_to_string(abs_path).ok();
                self.files.insert(
                    abs_path.to_path_buf(),
                    FileStamp {
                        len: meta.len(),
                        modified: meta.modified().ok(),
                        content,
                    },
                );
            }
        }
    }

    /// Scan workspace for files created, modified, or deleted relative to baseline.
    fn diff_workspace(&self) -> Vec<(PathBuf, Option<String>, Option<String>)> {
        let mut results = Vec::new();
        let mut seen = HashMap::new();

        let mut walker = ignore::WalkBuilder::new(&self.root);
        walker
            .follow_links(false)
            .hidden(false)
            .git_ignore(true)
            .git_exclude(true)
            .ignore(true)
            .filter_entry(|entry| {
                let name = entry.file_name().to_string_lossy();
                !matches!(
                    name.as_ref(),
                    ".git" | "target" | "node_modules" | ".next" | "dist" | "build"
                )
            });

        let mut visited = 0usize;
        for entry in walker.build().flatten() {
            if visited >= SNAPSHOT_MAX_FILES {
                break;
            }
            if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                continue;
            }
            visited += 1;
            let path = entry.into_path();
            seen.insert(path.clone(), ());

            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if meta.len() > SNAPSHOT_MAX_FILE_BYTES {
                continue;
            }
            match self.files.get(&path) {
                None => {
                    if let Ok(after) = std::fs::read_to_string(&path) {
                        results.push((path, None, Some(after)));
                    }
                }
                Some(stamp) => {
                    let modified_now = meta.modified().ok();
                    let changed_meta = stamp.len != meta.len() || stamp.modified != modified_now;
                    if !changed_meta {
                        continue;
                    }
                    if let Ok(after) = std::fs::read_to_string(&path) {
                        if stamp.content.as_deref() != Some(after.as_str()) {
                            results.push((path, stamp.content.clone(), Some(after)));
                        }
                    }
                }
            }
        }

        for (path, stamp) in &self.files {
            if !seen.contains_key(path) && !path.exists() {
                results.push((path.clone(), stamp.content.clone(), None));
            }
        }

        results.sort_by(|a, b| a.0.cmp(&b.0));
        results
    }
}

enum AcpRpcState {
    Initializing {
        init_id: i64,
    },
    CreatingSession {
        new_id: i64,
        server_label: String,
    },
    Ready {
        session_id: String,
        server_label: String,
    },
    Prompting {
        session_id: String,
        prompt_id: i64,
        server_label: String,
    },
}

struct ActiveAcp {
    kind: AgentKind,
    cwd: PathBuf,
    process: AcpProcess,
    rpc_state: AcpRpcState,
    queued_prompt: Option<String>,
    pending_setters: HashMap<i64, (OptionCategory, String)>,
}

impl ActiveAcp {
    fn session_id(&self) -> Option<&str> {
        match &self.rpc_state {
            AcpRpcState::Ready { session_id, .. } | AcpRpcState::Prompting { session_id, .. } => {
                Some(session_id.as_str())
            }
            AcpRpcState::Initializing { .. } | AcpRpcState::CreatingSession { .. } => None,
        }
    }
}

struct ActiveCli {
    kind: AgentKind,
    turn: CliTurn,
}

/// Top-level ACP agent harness owned by `OxideApp`.
pub struct AcpHarness {
    pub settings: AgentSettings,
    pub detected: Vec<DetectedAgent>,
    pub connection: ConnectionState,
    pub messages: Vec<ChatMessage>,
    pub changes: Vec<FileChange>,
    pub input: String,
    pub context: Vec<ContextItem>,
    pub ui: AgentUiState,
    pub notice: Option<String>,
    pub logs: VecDeque<String>,
    pub scroll_to_bottom: bool,
    pub review_expanded: bool,
    cwd: PathBuf,
    ctx: egui::Context,
    next_msg_id: u64,
    next_change_id: u64,
    active_acp: Option<ActiveAcp>,
    active_cli: Option<ActiveCli>,
    cli_sessions: HashMap<AgentKind, String>,
    baseline: Option<WorkspaceBaseline>,
    options: HashMap<AgentKind, AgentOptions>,
    auto_connect_tried: HashSet<AgentKind>,
    active_thread_id: u64,
    next_thread_id: u64,
    active_thread_pinned: bool,
    active_thread_settled: bool,
    active_thread_updated_at: SystemTime,
    threads: Vec<AgentThread>,
}

impl AcpHarness {
    pub fn new(ctx: egui::Context, cwd: PathBuf, settings: AgentSettings) -> Self {
        let mut harness = Self {
            settings,
            detected: Vec::new(),
            connection: ConnectionState::Idle,
            messages: Vec::new(),
            changes: Vec::new(),
            input: String::new(),
            context: Vec::new(),
            ui: AgentUiState::default(),
            notice: None,
            logs: VecDeque::new(),
            scroll_to_bottom: false,
            review_expanded: false,
            cwd,
            ctx,
            next_msg_id: 1,
            next_change_id: 1,
            active_acp: None,
            active_cli: None,
            cli_sessions: HashMap::new(),
            baseline: None,
            options: HashMap::new(),
            auto_connect_tried: HashSet::new(),
            active_thread_id: 1,
            next_thread_id: 2,
            active_thread_pinned: false,
            active_thread_settled: false,
            active_thread_updated_at: SystemTime::now(),
            threads: Vec::new(),
        };
        harness.refresh_detection();
        harness
    }

    pub fn set_cwd(&mut self, cwd: PathBuf) {
        if self.cwd == cwd {
            return;
        }
        self.cwd = cwd;
        self.disconnect();
        self.cli_sessions.clear();
        self.auto_connect_tried.clear();
        self.refresh_detection();
    }

    pub fn refresh_detection(&mut self) {
        self.detected = AgentKind::ALL
            .iter()
            .map(|&kind| detect_agent(kind, &self.cwd, self.override_for(kind)))
            .collect();
        self.populate_static_options();
        self.sync_idle_connection_state();
    }

    fn populate_static_options(&mut self) {
        let claude_home = claude_home_dir();
        let codex_home = codex_home_dir();
        let detected = self.detected.clone();
        for det in detected {
            match det.transport {
                AgentTransport::AcpStdio => {
                    // Drop any stale CLI-flag options if the user switched to an ACP adapter.
                    let was_cli = self.options.get(&det.kind).is_some_and(|o| {
                        o.model
                            .as_ref()
                            .is_some_and(|c| c.setter == OptionSetter::CliFlag)
                            || o.mode
                                .as_ref()
                                .is_some_and(|c| c.setter == OptionSetter::CliFlag)
                    });
                    if was_cli {
                        self.options.remove(&det.kind);
                    }
                }
                AgentTransport::CliStream(CliDialect::ClaudeStreamJson) => {
                    let home = claude_home.as_deref().unwrap_or(Path::new(""));
                    let mut opts = options::claude_static_options(home);
                    if let Some(saved_model) = self
                        .settings
                        .prefs
                        .get(det.kind.id())
                        .and_then(|p| p.model.as_deref())
                    {
                        if let Some(eff) = opts.effort.as_mut() {
                            eff.items = options::claude_efforts_for(home, saved_model);
                        }
                    }
                    self.apply_saved_prefs_to_static(det.kind, &mut opts);
                    self.options.insert(det.kind, opts);
                }
                AgentTransport::CliStream(CliDialect::CodexExecJson) => {
                    let mut opts = match codex_home.as_deref() {
                        Some(home) => options::codex_static_options(home),
                        None => options::codex_static_options(Path::new("")),
                    };
                    if let Some(saved_model) = self
                        .settings
                        .prefs
                        .get(det.kind.id())
                        .and_then(|p| p.model.as_deref())
                    {
                        if let Some(home) = codex_home.as_deref() {
                            if let Some(eff) = opts.effort.as_mut() {
                                eff.items = options::codex_efforts_for(home, saved_model);
                            }
                        }
                    }
                    self.apply_saved_prefs_to_static(det.kind, &mut opts);
                    self.options.insert(det.kind, opts);
                }
                AgentTransport::CliStream(CliDialect::DevinCli) => {
                    self.options.insert(det.kind, AgentOptions::default());
                }
            }
        }
    }

    fn apply_saved_prefs_to_static(&self, kind: AgentKind, opts: &mut AgentOptions) {
        let Some(prefs) = self.settings.prefs.get(kind.id()) else {
            return;
        };
        for cat in [
            OptionCategory::Model,
            OptionCategory::Effort,
            OptionCategory::Mode,
        ] {
            if let (Some(saved), Some(cat_opts)) = (prefs.get(cat), opts.category_mut(cat).as_mut())
            {
                if cat_opts.items.iter().any(|it| it.value == saved) {
                    cat_opts.current = Some(saved.to_string());
                }
            }
        }
    }

    pub fn options_for(&self, kind: AgentKind) -> Option<&AgentOptions> {
        self.options.get(&kind)
    }

    /// Return the currently effective value for `cat` on `kind`.
    pub fn effective(&self, kind: AgentKind, cat: OptionCategory) -> Option<String> {
        if let Some(cat_opts) = self.options.get(&kind).and_then(|o| o.category(cat)) {
            if cat_opts.setter == OptionSetter::CliFlag {
                if let Some(saved) = self.settings.prefs.get(kind.id()).and_then(|p| p.get(cat)) {
                    if cat_opts.items.iter().any(|it| it.value == saved) {
                        return Some(saved.to_string());
                    }
                }
                return cat_opts.current.clone();
            }
            // For live ACP sessions, trust the server-reported current value.
            if let Some(cur) = cat_opts.current.as_ref() {
                return Some(cur.clone());
            }
        }
        self.settings
            .prefs
            .get(kind.id())
            .and_then(|p| p.get(cat))
            .map(str::to_string)
    }

    /// Return the human-readable display name for the effective value of `cat`.
    pub fn effective_display(&self, kind: AgentKind, cat: OptionCategory) -> Option<String> {
        let val = self.effective(kind, cat)?;
        let cat_opts = self.options.get(&kind)?.category(cat)?;
        Some(cat_opts.display_name(&val))
    }

    /// True while an ACP agent is connecting and has not yet advertised options.
    pub fn options_loading(&self, kind: AgentKind) -> bool {
        let is_acp = self
            .detected_for(kind)
            .is_some_and(|d| d.available() && d.transport == AgentTransport::AcpStdio);
        if !is_acp {
            return false;
        }
        let empty = self.options.get(&kind).is_none_or(AgentOptions::is_empty);
        empty
            && (matches!(self.connection, ConnectionState::Connecting)
                || self.active_acp.as_ref().is_some_and(|a| a.kind == kind))
    }

    /// Persist a model, effort, or mode choice and apply it to any live ACP session.
    pub fn set_pref(&mut self, kind: AgentKind, cat: OptionCategory, value: String) {
        self.notice = None;
        let is_cli = self
            .detected_for(kind)
            .is_some_and(|d| matches!(d.transport, AgentTransport::CliStream(_)));
        self.settings
            .prefs
            .entry(kind.id().to_string())
            .or_default()
            .set(cat, Some(value.clone()));

        if cat == OptionCategory::Model
            && is_cli
            && matches!(kind, AgentKind::Claude | AgentKind::Codex)
        {
            let new_efforts = if kind == AgentKind::Claude {
                let home = claude_home_dir();
                options::claude_efforts_for(home.as_deref().unwrap_or(Path::new("")), &value)
            } else {
                codex_home_dir()
                    .map(|home| options::codex_efforts_for(&home, &value))
                    .unwrap_or_else(|| options::codex_efforts_for(Path::new(""), &value))
            };
            let saved_effort = self
                .settings
                .prefs
                .get(kind.id())
                .and_then(|p| p.effort.clone());
            let still_valid = saved_effort
                .as_deref()
                .is_some_and(|e| new_efforts.iter().any(|it| it.value == e));
            if let Some(opts) = self.options.get_mut(&kind) {
                if let Some(eff) = opts.effort.as_mut() {
                    eff.items = new_efforts;
                    if !still_valid {
                        eff.current = Some(String::new());
                    }
                }
            }
            if !still_valid {
                if let Some(p) = self.settings.prefs.get_mut(kind.id()) {
                    p.effort = None;
                }
            }
        }

        if let Some(cat_opts) = self
            .options
            .get_mut(&kind)
            .and_then(|o| o.category_mut(cat).as_mut())
        {
            if cat_opts.setter == OptionSetter::CliFlag {
                cat_opts.current = Some(value);
                return;
            }
            let setter = cat_opts.setter.clone();
            if self
                .active_acp
                .as_ref()
                .is_some_and(|a| a.kind == kind && a.session_id().is_some())
            {
                if let Some(acp) = self.active_acp.as_mut() {
                    send_setter(acp, &setter, cat, &value);
                }
            }
        }
    }

    /// Auto-connect the selected ACP agent once so models, effort, and modes load.
    pub fn ensure_connected(&mut self) {
        let kind = self.settings.selected;
        if self.active_acp.as_ref().is_some_and(|a| a.kind == kind) {
            return;
        }
        if self.auto_connect_tried.contains(&kind) {
            return;
        }
        let should_connect = self
            .detected_for(kind)
            .is_some_and(|d| d.available() && d.transport == AgentTransport::AcpStdio);
        if should_connect {
            self.auto_connect_tried.insert(kind);
            self.connect_now();
        }
    }

    /// Force a clean disconnect, redetect, and reconnect for the active agent.
    pub fn reconnect(&mut self) {
        let kind = self.settings.selected;
        self.notice = None;
        self.auto_connect_tried.remove(&kind);
        self.disconnect();
        self.refresh_detection();
        self.connect_now();
    }

    pub fn override_for(&self, kind: AgentKind) -> Option<&AgentOverride> {
        self.settings.overrides.get(kind.id())
    }

    pub fn override_mut(&mut self, kind: AgentKind) -> &mut AgentOverride {
        self.settings
            .overrides
            .entry(kind.id().to_string())
            .or_default()
    }

    pub fn detected_for(&self, kind: AgentKind) -> Option<&DetectedAgent> {
        self.detected.iter().find(|d| d.kind == kind)
    }

    pub fn selected_agent(&self) -> AgentKind {
        self.settings.selected
    }

    pub fn selected_detected(&self) -> Option<&DetectedAgent> {
        self.detected_for(self.settings.selected)
    }

    pub fn is_busy(&self) -> bool {
        self.active_cli.is_some()
            || matches!(
                self.active_acp.as_ref().map(|a| &a.rpc_state),
                Some(AcpRpcState::Prompting { .. })
                    | Some(AcpRpcState::Initializing { .. })
                    | Some(AcpRpcState::CreatingSession { .. })
            )
    }

    pub fn pending_changes_count(&self) -> usize {
        self.changes
            .iter()
            .filter(|c| c.status == ChangeStatus::Pending)
            .count()
    }

    pub fn pending_diff_totals(&self) -> (usize, usize) {
        self.changes
            .iter()
            .filter(|c| c.status == ChangeStatus::Pending)
            .fold((0, 0), |(a, r), c| (a + c.added_lines, r + c.removed_lines))
    }

    pub fn change_by_id(&self, id: u64) -> Option<&FileChange> {
        self.changes.iter().find(|c| c.id == id)
    }

    pub fn change_by_id_mut(&mut self, id: u64) -> Option<&mut FileChange> {
        self.changes.iter_mut().find(|c| c.id == id)
    }

    pub fn select_agent(&mut self, kind: AgentKind) {
        if self.settings.selected == kind {
            self.auto_connect_tried.remove(&kind);
            return;
        }
        self.cancel_turn();
        self.disconnect();
        self.notice = None;
        self.auto_connect_tried.remove(&kind);
        self.settings.selected = kind;
        self.sync_idle_connection_state();
        self.push_log(format!("Switched agent to {}", kind.name()));
    }

    pub fn active_thread_id(&self) -> u64 {
        self.active_thread_id
    }

    pub fn active_thread_title(&self) -> String {
        thread_title_from_messages(&self.messages)
    }

    pub fn thread_summaries(&self) -> Vec<ThreadSummary> {
        let active_model = self
            .effective_display(self.settings.selected, OptionCategory::Model)
            .filter(|s| !s.is_empty());
        let (active_add, active_rem) = diff_totals(&self.changes);
        let mut out = Vec::with_capacity(self.threads.len() + 1);
        out.push(ThreadSummary {
            id: self.active_thread_id,
            title: thread_title_from_messages(&self.messages),
            agent: self.settings.selected,
            model_label: active_model,
            pending_changes: self.pending_changes_count(),
            added_lines: active_add,
            removed_lines: active_rem,
            pinned: self.active_thread_pinned,
            settled: self.active_thread_settled,
            is_active: true,
            is_running: self.is_busy(),
            updated_at: self.active_thread_updated_at,
        });
        for t in &self.threads {
            let (added_lines, removed_lines) = diff_totals(&t.changes);
            out.push(ThreadSummary {
                id: t.id,
                title: thread_title_from_messages(&t.messages),
                agent: t.agent,
                model_label: t.model_label.clone(),
                pending_changes: t
                    .changes
                    .iter()
                    .filter(|c| c.status == ChangeStatus::Pending)
                    .count(),
                added_lines,
                removed_lines,
                pinned: t.pinned,
                settled: t.settled,
                is_active: false,
                is_running: false,
                updated_at: t.updated_at,
            });
        }
        out.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| b.id.cmp(&a.id))
        });
        out
    }

    fn has_active_thread_content(&self) -> bool {
        !self.messages.is_empty() || !self.changes.is_empty() || !self.input.trim().is_empty()
    }

    fn stash_active_thread(&mut self) {
        if !self.has_active_thread_content() {
            return;
        }
        let model_label = self
            .effective_display(self.settings.selected, OptionCategory::Model)
            .filter(|s| !s.is_empty());
        let snapshot = AgentThread {
            id: self.active_thread_id,
            agent: self.settings.selected,
            model_label,
            messages: std::mem::take(&mut self.messages),
            changes: std::mem::take(&mut self.changes),
            context: std::mem::take(&mut self.context),
            input: std::mem::take(&mut self.input),
            notice: self.notice.take(),
            cli_sessions: std::mem::take(&mut self.cli_sessions),
            baseline: self.baseline.take(),
            pinned: self.active_thread_pinned,
            settled: self.active_thread_settled,
            updated_at: self.active_thread_updated_at,
        };
        if let Some(slot) = self.threads.iter_mut().find(|t| t.id == snapshot.id) {
            *slot = snapshot;
        } else {
            self.threads.push(snapshot);
            const MAX_INACTIVE_THREADS: usize = 40;
            if self.threads.len() > MAX_INACTIVE_THREADS {
                let evict = self
                    .threads
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| !t.pinned)
                    .min_by_key(|(_, t)| (!t.settled, t.updated_at))
                    .map(|(i, _)| i);
                if let Some(idx) = evict {
                    self.threads.remove(idx);
                }
            }
        }
    }

    fn reset_active_thread_state(&mut self) {
        self.messages.clear();
        self.changes.clear();
        self.context.clear();
        self.input.clear();
        self.notice = None;
        self.baseline = None;
        self.active_thread_pinned = false;
        self.active_thread_settled = false;
        self.active_thread_updated_at = SystemTime::now();
        self.ui.selected_change_id = None;
        self.cli_sessions.remove(&self.settings.selected);
        // Reset persistent ACP session so the agent starts with clean context.
        if let Some(acp) = self.active_acp.as_mut() {
            if let AcpRpcState::Ready { server_label, .. } = &acp.rpc_state {
                let label = server_label.clone();
                let new_id = acp
                    .process
                    .request("session/new", protocol::session_new_params(&acp.cwd));
                acp.pending_setters.clear();
                acp.rpc_state = AcpRpcState::CreatingSession {
                    new_id,
                    server_label: label,
                };
                self.connection = ConnectionState::Connecting;
            }
        }
    }

    /// Archive the current thread (if non-empty) and start a fresh conversation thread.
    pub fn new_thread(&mut self) {
        self.cancel_turn();
        if self.has_active_thread_content() {
            self.stash_active_thread();
            self.active_thread_id = self.next_thread_id;
            self.next_thread_id += 1;
        }
        self.reset_active_thread_state();
        self.push_log("Started new conversation thread".into());
    }

    /// Switch the active workspace conversation to an existing thread id.
    pub fn switch_thread(&mut self, id: u64) {
        if id == self.active_thread_id || !self.threads.iter().any(|t| t.id == id) {
            return;
        }
        self.cancel_turn();
        self.disconnect();
        self.stash_active_thread();
        let Some(idx) = self.threads.iter().position(|t| t.id == id) else {
            return;
        };
        let target = self.threads.remove(idx);
        self.active_thread_id = target.id;
        self.settings.selected = target.agent;
        self.messages = target.messages;
        self.changes = target.changes;
        self.context = target.context;
        self.input = target.input;
        self.notice = target.notice;
        self.cli_sessions = target.cli_sessions;
        self.baseline = target.baseline;
        self.active_thread_pinned = target.pinned;
        self.active_thread_settled = target.settled;
        self.active_thread_updated_at = target.updated_at;
        self.ui.selected_change_id = None;
        self.auto_connect_tried.remove(&target.agent);
        self.sync_idle_connection_state();
        self.scroll_to_bottom = true;
    }

    pub fn toggle_thread_pin(&mut self, id: u64) {
        if id == self.active_thread_id {
            self.active_thread_pinned = !self.active_thread_pinned;
        } else if let Some(t) = self.threads.iter_mut().find(|t| t.id == id) {
            t.pinned = !t.pinned;
        }
    }

    pub fn toggle_thread_settled(&mut self, id: u64) {
        if id == self.active_thread_id {
            self.active_thread_settled = !self.active_thread_settled;
        } else if let Some(t) = self.threads.iter_mut().find(|t| t.id == id) {
            t.settled = !t.settled;
        }
    }

    pub fn delete_thread(&mut self, id: u64) {
        if id == self.active_thread_id {
            self.cancel_turn();
            self.reset_active_thread_state();
        } else {
            self.threads.retain(|t| t.id != id);
        }
    }

    pub fn new_chat(&mut self) {
        self.cancel_turn();
        self.reset_active_thread_state();
        self.push_log("Cleared conversation session".into());
    }

    pub fn disconnect(&mut self) {
        self.active_acp = None;
        self.active_cli = None;
        self.sync_idle_connection_state();
    }

    pub fn connect_now(&mut self) {
        let kind = self.settings.selected;
        let Some(det) = self.detected_for(kind).cloned() else {
            return;
        };
        if det.transport != AgentTransport::AcpStdio {
            self.sync_idle_connection_state();
            return;
        }
        if self.active_acp.as_ref().is_some_and(|a| a.kind == kind) {
            return;
        }
        self.spawn_acp(det, None);
    }

    pub fn cancel_turn(&mut self) {
        if let Some(acp) = self.active_acp.as_mut() {
            if let AcpRpcState::Prompting {
                session_id,
                server_label,
                ..
            } = &acp.rpc_state
            {
                acp.process
                    .notify("session/cancel", json!({ "sessionId": session_id }));
                let sid = session_id.clone();
                let label = server_label.clone();
                acp.rpc_state = AcpRpcState::Ready {
                    session_id: sid,
                    server_label: label.clone(),
                };
                self.connection = ConnectionState::Ready {
                    server_label: label,
                };
            }
            acp.queued_prompt = None;
        }
        if self.active_cli.take().is_some() {
            self.sync_idle_connection_state();
        }
        self.finish_active_assistant(Some("Stopped by user.".into()));
    }

    /// Submit the user's prompt to the selected agent.
    pub fn send_prompt(
        &mut self,
        prompt_text: String,
        active_file: Option<(PathBuf, String, usize)>,
        open_buffers: &[(PathBuf, String)],
    ) {
        let trimmed = prompt_text.trim().to_string();
        if (trimmed.is_empty() && self.context.is_empty()) || self.is_busy() {
            return;
        }
        self.active_thread_updated_at = SystemTime::now();
        self.active_thread_settled = false;
        let kind = self.settings.selected;
        let Some(det) = self.detected_for(kind).cloned() else {
            self.connection = ConnectionState::NotInstalled;
            return;
        };
        if !det.available() {
            self.connection = ConnectionState::NotInstalled;
            self.push_log(format!("{}: {}", kind.name(), kind.install_hint()));
            return;
        }

        // Build attached chip labels + structured prompt body.
        let mut attached_labels = Vec::new();
        let active_ctx = if self.settings.include_active_file {
            active_file.as_ref().map(|(_, rel, line)| {
                attached_labels.push(format!("{rel}:{line}"));
                (rel.as_str(), *line)
            })
        } else {
            None
        };
        for item in &self.context {
            attached_labels.push(item.label());
        }
        let full_prompt = context::build_prompt(&trimmed, active_ctx, &self.context);
        self.context.clear();

        let model_label = self
            .effective_display(kind, OptionCategory::Model)
            .filter(|s| !s.is_empty());

        // Capture workspace baseline before the agent touches anything.
        self.baseline = Some(WorkspaceBaseline::capture(&self.cwd, open_buffers));

        // Append user message + streaming assistant placeholder.
        let user_id = self.alloc_msg_id();
        self.messages.push(ChatMessage {
            id: user_id,
            role: MessageRole::User,
            agent: kind,
            model_label: None,
            parts: vec![TurnPart::Markdown { text: trimmed }],
            attached_files: attached_labels,
            in_progress: false,
            error: None,
        });
        let asst_id = self.alloc_msg_id();
        self.messages.push(ChatMessage {
            id: asst_id,
            role: MessageRole::Assistant,
            agent: kind,
            model_label,
            parts: Vec::new(),
            attached_files: Vec::new(),
            in_progress: true,
            error: None,
        });
        self.scroll_to_bottom = true;

        match det.transport {
            AgentTransport::AcpStdio => {
                let reuse_ready = self
                    .active_acp
                    .as_ref()
                    .is_some_and(|a| a.kind == kind && a.cwd == self.cwd);
                if reuse_ready {
                    let mut sent = false;
                    if let Some(acp) = self.active_acp.as_mut() {
                        match &acp.rpc_state {
                            AcpRpcState::Ready {
                                session_id,
                                server_label,
                            } => {
                                let sid = session_id.clone();
                                let label = server_label.clone();
                                let prompt_id = acp.process.request(
                                    "session/prompt",
                                    protocol::session_prompt_params(&sid, &full_prompt),
                                );
                                acp.rpc_state = AcpRpcState::Prompting {
                                    session_id: sid,
                                    prompt_id,
                                    server_label: label,
                                };
                                self.connection = ConnectionState::Running;
                                sent = true;
                            }
                            AcpRpcState::Initializing { .. }
                            | AcpRpcState::CreatingSession { .. } => {
                                acp.queued_prompt = Some(full_prompt.clone());
                                self.connection = ConnectionState::Connecting;
                                sent = true;
                            }
                            AcpRpcState::Prompting { .. } => {}
                        }
                    }
                    if sent {
                        return;
                    }
                }
                self.spawn_acp(det, Some(full_prompt));
            }
            AgentTransport::CliStream(dialect) => {
                let Some(program) = det.program.as_ref() else {
                    self.finish_active_assistant(Some(kind.install_hint().into()));
                    return;
                };
                let resume = self.cli_sessions.get(&kind).cloned();
                let path_env = augmented_path(&self.cwd);
                let run = CliRunOptions {
                    model: self.effective(kind, OptionCategory::Model),
                    effort: self.effective(kind, OptionCategory::Effort),
                    mode: self.effective(kind, OptionCategory::Mode),
                };
                self.push_log(format!(
                    "Spawning {} CLI ({})",
                    kind.name(),
                    det.display_cmd
                ));
                match CliTurn::spawn(
                    dialect,
                    program,
                    &det.args,
                    &self.cwd,
                    Some(path_env.as_os_str()),
                    &full_prompt,
                    resume.as_deref(),
                    &run,
                    self.ctx.clone(),
                ) {
                    Ok(turn) => {
                        self.active_cli = Some(ActiveCli { kind, turn });
                        self.connection = ConnectionState::Running;
                    }
                    Err(err) => {
                        let msg = format!("Failed to start {}: {err}", kind.name());
                        self.connection = ConnectionState::Error(msg.clone());
                        self.finish_active_assistant(Some(msg));
                    }
                }
            }
        }
    }

    /// Answer an interactive ACP `session/request_permission` card.
    pub fn answer_permission(&mut self, msg_id: u64, part_idx: usize, option_id: Option<String>) {
        let mut chosen_rpc: Option<(Value, String)> = None;
        if let Some(msg) = self.messages.iter_mut().find(|m| m.id == msg_id) {
            if let Some(TurnPart::Permission {
                rpc_id,
                options,
                resolved,
                ..
            }) = msg.parts.get_mut(part_idx)
            {
                if resolved.is_some() {
                    return;
                }
                let label = match &option_id {
                    Some(id) => options
                        .iter()
                        .find(|o| &o.option_id == id)
                        .map(|o| o.name.clone())
                        .unwrap_or_else(|| id.clone()),
                    None => "Cancelled".into(),
                };
                *resolved = Some(label.clone());
                chosen_rpc = Some((rpc_id.clone(), option_id.unwrap_or_default()));
            }
        }
        if let (Some(acp), Some((rpc_id, opt_id))) = (self.active_acp.as_ref(), chosen_rpc) {
            let outcome = if opt_id.is_empty() {
                json!({ "outcome": { "outcome": "cancelled" } })
            } else {
                json!({ "outcome": { "outcome": "selected", "optionId": opt_id } })
            };
            acp.process.respond(rpc_id, outcome);
        }
    }

    /// Poll background ACP and CLI channels once per UI frame.
    pub fn poll(&mut self) -> PollEffect {
        let mut effect = PollEffect::default();
        self.poll_acp(&mut effect);
        self.poll_cli(&mut effect);
        effect
    }

    /// Accept one pending file change.
    pub fn accept_change(&mut self, id: u64) -> Option<AppliedFileOp> {
        let idx = self.changes.iter().position(|c| c.id == id)?;
        if self.changes[idx].status == ChangeStatus::Accepted {
            return None;
        }
        // If previously rejected, re-apply the proposed content first.
        if self.changes[idx].status == ChangeStatus::Rejected {
            let abs = self.changes[idx].abs_path.clone();
            let after = self.changes[idx].after.clone();
            let rel = self.changes[idx].rel_path.clone();
            if let Err(err) = write_or_remove(&abs, after.as_deref()) {
                self.push_log(format!("Failed to apply {rel}: {err}"));
                return None;
            }
        }
        let change = &mut self.changes[idx];
        change.status = ChangeStatus::Accepted;
        change.expanded = false;
        Some(AppliedFileOp {
            abs_path: change.abs_path.clone(),
            rel_path: change.rel_path.clone(),
            new_content: change.after.clone(),
            accepted: true,
        })
    }

    /// Reject one file change, restoring its exact pre-agent content on disk.
    pub fn reject_change(&mut self, id: u64) -> Option<AppliedFileOp> {
        let idx = self.changes.iter().position(|c| c.id == id)?;
        if self.changes[idx].status == ChangeStatus::Rejected {
            return None;
        }
        let abs = self.changes[idx].abs_path.clone();
        let before = self.changes[idx].before.clone();
        let rel = self.changes[idx].rel_path.clone();
        if let Err(err) = write_or_remove(&abs, before.as_deref()) {
            self.push_log(format!("Failed to revert {rel}: {err}"));
            return None;
        }
        let change = &mut self.changes[idx];
        change.status = ChangeStatus::Rejected;
        change.expanded = false;
        Some(AppliedFileOp {
            abs_path: change.abs_path.clone(),
            rel_path: change.rel_path.clone(),
            new_content: change.before.clone(),
            accepted: false,
        })
    }

    /// Re-apply a previously rejected change back into `Pending` review state.
    pub fn reapply_change(&mut self, id: u64) -> Option<AppliedFileOp> {
        let idx = self.changes.iter().position(|c| c.id == id)?;
        if self.changes[idx].status != ChangeStatus::Rejected {
            return None;
        }
        let abs = self.changes[idx].abs_path.clone();
        let after = self.changes[idx].after.clone();
        let rel = self.changes[idx].rel_path.clone();
        if let Err(err) = write_or_remove(&abs, after.as_deref()) {
            self.push_log(format!("Failed to re-apply {rel}: {err}"));
            return None;
        }
        let change = &mut self.changes[idx];
        change.status = ChangeStatus::Pending;
        change.expanded = true;
        Some(AppliedFileOp {
            abs_path: change.abs_path.clone(),
            rel_path: change.rel_path.clone(),
            new_content: change.after.clone(),
            accepted: false,
        })
    }

    pub fn accept_all(&mut self) -> Vec<AppliedFileOp> {
        let ids: Vec<u64> = self
            .changes
            .iter()
            .filter(|c| c.status == ChangeStatus::Pending)
            .map(|c| c.id)
            .collect();
        ids.into_iter()
            .filter_map(|id| self.accept_change(id))
            .collect()
    }

    pub fn reject_all(&mut self) -> Vec<AppliedFileOp> {
        let ids: Vec<u64> = self
            .changes
            .iter()
            .filter(|c| c.status == ChangeStatus::Pending)
            .map(|c| c.id)
            .collect();
        ids.into_iter()
            .filter_map(|id| self.reject_change(id))
            .collect()
    }

    /// Seed a realistic showcase conversation (opt-in via `OXIDE_AGENT_DEMO=1` for UI captures).
    pub fn seed_demo_conversation(&mut self) {
        if !self.messages.is_empty() {
            return;
        }
        let kind = self.settings.selected;
        let model_label = self
            .effective_display(kind, OptionCategory::Model)
            .filter(|s| !s.is_empty());
        let user_id = self.alloc_msg_id();
        self.messages.push(ChatMessage {
            id: user_id,
            role: MessageRole::User,
            agent: kind,
            model_label: None,
            parts: vec![TurnPart::Markdown {
                text:
                    "Add retry backoff to the HTTP client and guard against empty workspace paths."
                        .into(),
            }],
            attached_files: vec!["src/client.rs:42".into(), "Pasted text · 12 lines".into()],
            in_progress: false,
            error: None,
        });

        let c1_id = self.next_change_id;
        self.next_change_id += 1;
        let c1 = FileChange::build(
            c1_id,
            self.cwd.join("src/client.rs"),
            "src/client.rs".into(),
            Some(
                "pub fn send_request(url: &str) -> Result<String, Error> {\n    let resp = http_get(url)?;\n    Ok(resp.body)\n}\n"
                    .into(),
            ),
            Some(
                "pub fn send_request(url: &str) -> Result<String, Error> {\n    let mut delay = Duration::from_millis(120);\n    for attempt in 0..3 {\n        match http_get(url) {\n            Ok(resp) => return Ok(resp.body),\n            Err(err) if attempt < 2 => {\n                std::thread::sleep(delay);\n                delay *= 2;\n            }\n            Err(err) => return Err(err),\n        }\n    }\n    unreachable!()\n}\n"
                    .into(),
            ),
            kind,
            true,
        );
        self.changes.push(c1);

        let c2_id = self.next_change_id;
        self.next_change_id += 1;
        let c2 = FileChange::build(
            c2_id,
            self.cwd.join("src/workspace.rs"),
            "src/workspace.rs".into(),
            Some("pub fn resolve(path: &Path) -> PathBuf {\n    path.to_path_buf()\n}\n".into()),
            Some(
                "pub fn resolve(path: &Path) -> Result<PathBuf, Error> {\n    if path.as_os_str().is_empty() {\n        return Err(Error::EmptyPath);\n    }\n    Ok(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()))\n}\n"
                    .into(),
            ),
            kind,
            false,
        );
        self.changes.push(c2);

        let asst_id = self.alloc_msg_id();
        self.messages.push(ChatMessage {
            id: asst_id,
            role: MessageRole::Assistant,
            agent: kind,
            model_label,
            parts: vec![
                TurnPart::Thinking {
                    text: "Checked `src/client.rs` and `src/workspace.rs`. Transient network errors should retry with exponential backoff (120ms, 240ms) without blocking forever, and `resolve` should reject empty paths early before touching the filesystem."
                        .into(),
                    collapsed: false,
                    started_at: Instant::now(),
                    duration_secs: 2.8,
                    finished: true,
                },
                TurnPart::ToolCall {
                    id: "tc_read".into(),
                    title: "Read src/client.rs".into(),
                    kind: "read".into(),
                    status: ToolStatus::Completed,
                    target_path: Some("src/client.rs".into()),
                    detail: Some("Read lines 1-88".into()),
                    expanded: false,
                },
                TurnPart::ToolCall {
                    id: "tc_edit".into(),
                    title: "Edit src/client.rs & src/workspace.rs".into(),
                    kind: "edit".into(),
                    status: ToolStatus::Completed,
                    target_path: Some("src/client.rs".into()),
                    detail: Some("Applied 2 file updates".into()),
                    expanded: false,
                },
                TurnPart::Markdown {
                    text: "Added exponential retry backoff in `send_request` and explicit empty-path validation in `resolve`. Review the changes below to accept or revert each file."
                        .into(),
                },
                TurnPart::CodeChange { change_id: c1_id },
                TurnPart::CodeChange { change_id: c2_id },
            ],
            attached_files: Vec::new(),
            in_progress: false,
            error: None,
        });
        self.connection = ConnectionState::Ready {
            server_label: format!("{} ACP", kind.name()),
        };
        if self.context.is_empty() {
            self.context.push(ContextItem::File {
                path: self.cwd.join("src/client.rs"),
                rel: "src/client.rs".into(),
            });
            self.context.push(ContextItem::Pasted {
                text: [
                    "thread 'http::tests::retries_503' panicked at src/client.rs:42:9:",
                    "assertion `left == right` failed",
                    "  left: Err(Timeout)",
                    " right: Ok(200)",
                    "stack backtrace:",
                    "   0: rust_begin_unwind",
                    "   1: core::panicking::assert_failed",
                    "   2: client::send_request (src/client.rs:42)",
                    "   3: http::tests::retries_503 (src/client.rs:118)",
                    "   4: test::__rust_begin_short_backtrace",
                    "note: run with `RUST_BACKTRACE=1` for a backtrace",
                    "test http::tests::retries_503 ... FAILED",
                ]
                .join("\n"),
            });
        }
    }

    // ---------- internal ACP & CLI polling ----------

    fn spawn_acp(&mut self, det: DetectedAgent, initial_prompt: Option<String>) {
        let Some(program) = det.program.as_ref() else {
            self.connection = ConnectionState::NotInstalled;
            if initial_prompt.is_some() {
                self.finish_active_assistant(Some(det.kind.install_hint().into()));
            }
            return;
        };
        let path_env = augmented_path(&self.cwd);
        self.push_log(format!(
            "Starting {} ACP: {}",
            det.kind.name(),
            det.display_cmd
        ));
        match AcpProcess::spawn(
            program,
            &det.args,
            &self.cwd,
            Some(path_env.as_os_str()),
            self.ctx.clone(),
        ) {
            Ok(mut process) => {
                let init_id = process.request("initialize", protocol::initialize_params());
                self.active_acp = Some(ActiveAcp {
                    kind: det.kind,
                    cwd: self.cwd.clone(),
                    process,
                    rpc_state: AcpRpcState::Initializing { init_id },
                    queued_prompt: initial_prompt,
                    pending_setters: HashMap::new(),
                });
                self.connection = ConnectionState::Connecting;
            }
            Err(err) => {
                let msg = format!("Failed to spawn {}: {err}", det.display_cmd);
                self.connection = ConnectionState::Error(msg.clone());
                self.push_log(msg.clone());
                if initial_prompt.is_some() {
                    self.finish_active_assistant(Some(msg));
                }
            }
        }
    }

    fn poll_acp(&mut self, effect: &mut PollEffect) {
        let mut incoming = Vec::new();
        let mut exited = false;
        if let Some(acp) = self.active_acp.as_ref() {
            while let Ok(msg) = acp.process.rx.try_recv() {
                if matches!(msg, AcpIncoming::Exited) {
                    exited = true;
                }
                incoming.push(msg);
            }
        }

        for item in incoming {
            match item {
                AcpIncoming::StderrLine(line) => {
                    self.push_log(format!("[stderr] {line}"));
                }
                AcpIncoming::Exited => {
                    let tail = self
                        .active_acp
                        .as_ref()
                        .and_then(|a| a.process.last_stderr_line());
                    let code = self
                        .active_acp
                        .as_mut()
                        .and_then(|a| a.process.try_exit_code());
                    let was_busy = self.is_busy();
                    self.active_acp = None;
                    let msg = match (tail, code) {
                        (Some(t), _) => format!("ACP server exited: {t}"),
                        (None, Some(c)) => format!("ACP server exited with code {c}"),
                        (None, None) => "ACP server disconnected".into(),
                    };
                    self.push_log(msg.clone());
                    if was_busy {
                        self.scan_workspace_changes(effect);
                        self.finish_active_assistant(Some(msg.clone()));
                        self.connection = ConnectionState::Error(msg);
                    } else {
                        self.sync_idle_connection_state();
                    }
                }
                AcpIncoming::Message(value) => {
                    self.handle_acp_message(value, effect);
                }
            }
        }
        if exited {
            self.active_acp = None;
        }
    }

    fn handle_acp_message(&mut self, value: Value, effect: &mut PollEffect) {
        let method = value
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_string);
        let id = value.get("id").cloned();

        match (method, id) {
            // Notification from agent (no id)
            (Some(method), None) => {
                if method == "session/update" {
                    let params = value.get("params").unwrap_or(&Value::Null);
                    let update = protocol::parse_session_update(params);
                    self.apply_acp_update(update, effect);
                }
            }
            // Bidirectional request from agent -> client (has method AND id)
            (Some(method), Some(rpc_id)) => {
                let params = value.get("params").unwrap_or(&Value::Null);
                self.handle_acp_agent_request(&method, rpc_id, params, effect);
            }
            // Response to one of our requests (has id, no method)
            (None, Some(rpc_id)) => {
                let numeric_id = rpc_id.as_i64().unwrap_or(-1);
                self.handle_acp_response(numeric_id, &value, effect);
            }
            (None, None) => {}
        }
    }

    fn handle_acp_response(&mut self, id: i64, value: &Value, effect: &mut PollEffect) {
        // Handle option setter responses before generic RPC errors so a rejected
        // model/effort/mode switch never aborts an active turn.
        let pending_setter = self.active_acp.as_mut().and_then(|acp| {
            acp.pending_setters
                .remove(&id)
                .map(|entry| (acp.kind, entry))
        });
        if let Some((kind, (cat, value_sent))) = pending_setter {
            if let Some(err) = value.get("error") {
                let msg = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("request rejected")
                    .to_string();
                self.push_log(format!("[set {} error] {msg}", cat.label()));
                self.notice = Some(format!("Could not switch {}: {msg}", cat.label()));
                let prev = self
                    .options
                    .get(&kind)
                    .and_then(|o| o.category(cat))
                    .and_then(|c| c.current.clone());
                if let Some(prefs) = self.settings.prefs.get_mut(kind.id()) {
                    prefs.set(cat, prev);
                }
            } else {
                let result = value.get("result").unwrap_or(&Value::Null);
                if result.get("configOptions").is_some() {
                    self.merge_acp_config_options(kind, result);
                } else if let Some(cat_opts) = self
                    .options
                    .get_mut(&kind)
                    .and_then(|o| o.category_mut(cat).as_mut())
                {
                    cat_opts.current = Some(value_sent);
                }
            }
            return;
        }

        if let Some(err) = value.get("error") {
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("ACP error")
                .to_string();
            self.push_log(format!("[rpc error] {msg}"));
            self.scan_workspace_changes(effect);
            self.finish_active_assistant(Some(msg.clone()));
            if let Some(acp) = self.active_acp.as_mut() {
                if let AcpRpcState::Prompting {
                    session_id,
                    server_label,
                    ..
                } = &acp.rpc_state
                {
                    let sid = session_id.clone();
                    let label = server_label.clone();
                    acp.rpc_state = AcpRpcState::Ready {
                        session_id: sid,
                        server_label: label.clone(),
                    };
                    self.connection = ConnectionState::Ready {
                        server_label: label,
                    };
                } else {
                    self.connection = ConnectionState::Error(msg);
                }
            }
            return;
        }

        let result = value.get("result").unwrap_or(&Value::Null);
        let mut next_action: Option<(AgentKind, String, String, Option<String>)> = None;
        let mut prompt_finished = false;
        let mut ready_label: Option<String> = None;

        if let Some(acp) = self.active_acp.as_mut() {
            match &acp.rpc_state {
                AcpRpcState::Initializing { init_id } if *init_id == id => {
                    let info_name = result
                        .get("agentInfo")
                        .and_then(|i| i.get("title").or_else(|| i.get("name")))
                        .and_then(Value::as_str)
                        .unwrap_or_else(|| acp.kind.name());
                    let info_ver = result
                        .get("agentInfo")
                        .and_then(|i| i.get("version"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let server_label = if info_ver.is_empty() {
                        format!("{info_name} ACP")
                    } else {
                        format!("{info_name} {info_ver}")
                    };
                    let new_id = acp
                        .process
                        .request("session/new", protocol::session_new_params(&acp.cwd));
                    acp.rpc_state = AcpRpcState::CreatingSession {
                        new_id,
                        server_label: server_label.clone(),
                    };
                    self.logs
                        .push_back(format!("ACP initialized: {server_label}"));
                }
                AcpRpcState::CreatingSession {
                    new_id,
                    server_label,
                } if *new_id == id => {
                    let session_id = result
                        .get("sessionId")
                        .or_else(|| result.get("session_id"))
                        .and_then(Value::as_str)
                        .unwrap_or("default")
                        .to_string();
                    let label = server_label.clone();
                    let queued = acp.queued_prompt.take();
                    next_action = Some((acp.kind, session_id, label, queued));
                }
                AcpRpcState::Prompting {
                    session_id,
                    prompt_id,
                    server_label,
                } if *prompt_id == id => {
                    let sid = session_id.clone();
                    let label = server_label.clone();
                    acp.rpc_state = AcpRpcState::Ready {
                        session_id: sid,
                        server_label: label.clone(),
                    };
                    ready_label = Some(label);
                    prompt_finished = true;
                }
                _ => {}
            }
        }

        if let Some((kind, session_id, server_label, queued)) = next_action {
            let parsed_opts = options::parse_acp_session_options(result);
            self.options.insert(kind, parsed_opts.clone());
            self.push_log(format!("ACP session ready ({session_id})"));

            // Collect saved prefs to apply BEFORE any queued prompt is sent.
            let mut to_apply = Vec::new();
            if let Some(prefs) = self.settings.prefs.get(kind.id()) {
                for cat in [
                    OptionCategory::Model,
                    OptionCategory::Effort,
                    OptionCategory::Mode,
                ] {
                    if let (Some(saved), Some(cat_opts)) =
                        (prefs.get(cat), parsed_opts.category(cat))
                    {
                        if cat_opts.items.iter().any(|it| it.value == saved)
                            && cat_opts.current.as_deref() != Some(saved)
                        {
                            to_apply.push((cat_opts.setter.clone(), cat, saved.to_string()));
                        }
                    }
                }
            }

            if let Some(acp) = self.active_acp.as_mut() {
                acp.rpc_state = AcpRpcState::Ready {
                    session_id: session_id.clone(),
                    server_label: server_label.clone(),
                };
                for (setter, cat, val) in to_apply {
                    send_setter(acp, &setter, cat, &val);
                }
                if let Some(prompt) = queued {
                    let prompt_id = acp.process.request(
                        "session/prompt",
                        protocol::session_prompt_params(&session_id, &prompt),
                    );
                    acp.rpc_state = AcpRpcState::Prompting {
                        session_id,
                        prompt_id,
                        server_label,
                    };
                    self.connection = ConnectionState::Running;
                } else {
                    self.connection = ConnectionState::Ready { server_label };
                }
            }
        }

        if prompt_finished {
            self.scan_workspace_changes(effect);
            self.finish_active_assistant(None);
            if let Some(label) = ready_label {
                self.connection = ConnectionState::Ready {
                    server_label: label,
                };
            }
        }
    }

    fn merge_acp_config_options(&mut self, kind: AgentKind, payload: &Value) {
        let parsed = options::parse_acp_session_options(payload);
        let entry = self.options.entry(kind).or_default();
        if let Some(m) = parsed.model {
            entry.model = Some(m);
        }
        if let Some(e) = parsed.effort {
            entry.effort = Some(e);
        }
        if let Some(md) = parsed.mode {
            entry.mode = Some(md);
        }
    }

    fn handle_acp_agent_request(
        &mut self,
        method: &str,
        rpc_id: Value,
        params: &Value,
        effect: &mut PollEffect,
    ) {
        match method {
            "fs/read_text_file" => {
                let raw_path = params.get("path").and_then(Value::as_str).unwrap_or("");
                let resolved = resolve_workspace_path(&self.cwd, raw_path);
                let reply = match resolved {
                    Some(path) => match std::fs::read_to_string(&path) {
                        Ok(text) => {
                            let line = params.get("line").and_then(Value::as_u64);
                            let limit = params.get("limit").and_then(Value::as_u64);
                            let sliced = slice_lines(&text, line, limit);
                            Ok(json!({ "content": sliced }))
                        }
                        Err(e) => Err((-32002, format!("Cannot read file: {e}"))),
                    },
                    None => Err((-32001, "Path is outside workspace root".into())),
                };
                if let Some(acp) = self.active_acp.as_ref() {
                    match reply {
                        Ok(res) => acp.process.respond(rpc_id, res),
                        Err((code, msg)) => acp.process.respond_error(rpc_id, code, &msg),
                    }
                }
            }
            "fs/write_text_file" => {
                let raw_path = params.get("path").and_then(Value::as_str).unwrap_or("");
                let content = params.get("content").and_then(Value::as_str).unwrap_or("");
                let resolved = resolve_workspace_path(&self.cwd, raw_path);
                match resolved {
                    Some(path) => {
                        if let Some(base) = self.baseline.as_mut() {
                            base.ensure_snapshot(&path);
                        }
                        let before = self
                            .baseline
                            .as_ref()
                            .and_then(|b| b.files.get(&path))
                            .and_then(|s| s.content.clone())
                            .or_else(|| std::fs::read_to_string(&path).ok());
                        match write_or_remove(&path, Some(content)) {
                            Ok(()) => {
                                self.record_or_update_change(
                                    path.clone(),
                                    before,
                                    Some(content.to_string()),
                                    effect,
                                );
                                if let Some(acp) = self.active_acp.as_ref() {
                                    acp.process.respond(rpc_id, json!({}));
                                }
                            }
                            Err(e) => {
                                if let Some(acp) = self.active_acp.as_ref() {
                                    acp.process.respond_error(
                                        rpc_id,
                                        -32003,
                                        &format!("Write failed: {e}"),
                                    );
                                }
                            }
                        }
                    }
                    None => {
                        if let Some(acp) = self.active_acp.as_ref() {
                            acp.process.respond_error(
                                rpc_id,
                                -32001,
                                "Path is outside workspace root",
                            );
                        }
                    }
                }
            }
            "session/request_permission" => {
                let (title, detail, options) = protocol::parse_permission_request(params);
                if let Some(msg) = self.active_assistant_mut() {
                    msg.parts.push(TurnPart::Permission {
                        rpc_id,
                        title,
                        detail,
                        options,
                        resolved: None,
                    });
                }
                self.scroll_to_bottom = true;
            }
            _ => {
                if let Some(acp) = self.active_acp.as_ref() {
                    acp.process.respond_error(
                        rpc_id,
                        -32601,
                        &format!("Unsupported method: {method}"),
                    );
                }
            }
        }
    }

    fn apply_acp_update(&mut self, update: AcpSessionUpdate, effect: &mut PollEffect) {
        match update {
            AcpSessionUpdate::ThoughtChunk(chunk) => {
                self.append_thinking(&chunk);
            }
            AcpSessionUpdate::MessageChunk(chunk) => {
                self.append_markdown(&chunk);
            }
            AcpSessionUpdate::ToolCall {
                id,
                title,
                kind,
                status,
                target_path,
                diffs,
                detail,
            } => {
                if let Some(ref p) = target_path {
                    self.snapshot_hint_path(p);
                }
                self.upsert_tool_call(
                    id,
                    Some(title),
                    Some(kind),
                    Some(ToolStatus::parse(&status)),
                    target_path,
                    detail,
                );
                self.apply_acp_diffs(diffs, effect);
            }
            AcpSessionUpdate::ToolCallUpdate {
                id,
                title,
                kind,
                status,
                target_path,
                diffs,
                detail,
            } => {
                if let Some(ref p) = target_path {
                    self.snapshot_hint_path(p);
                }
                let parsed_status = status.as_deref().map(ToolStatus::parse);
                let finished = matches!(parsed_status, Some(ToolStatus::Completed));
                self.upsert_tool_call(id, title, kind, parsed_status, target_path.clone(), detail);
                let had_diffs = !diffs.is_empty();
                self.apply_acp_diffs(diffs, effect);
                if finished && !had_diffs {
                    if let Some(p) = target_path {
                        self.check_single_file_change(&p, effect);
                    }
                }
            }
            AcpSessionUpdate::Plan(entries) => {
                if let Some(msg) = self.active_assistant_mut() {
                    if let Some(TurnPart::Plan { entries: existing }) = msg
                        .parts
                        .iter_mut()
                        .rev()
                        .find(|p| matches!(p, TurnPart::Plan { .. }))
                    {
                        *existing = entries;
                    } else {
                        msg.parts.push(TurnPart::Plan { entries });
                    }
                }
                self.scroll_to_bottom = true;
            }
            AcpSessionUpdate::ModeChanged(mode) => {
                self.push_log(format!("Agent mode: {mode}"));
                if let Some(kind) = self.active_acp.as_ref().map(|a| a.kind) {
                    if let Some(md) = self.options.get_mut(&kind).and_then(|o| o.mode.as_mut()) {
                        md.current = Some(mode);
                    }
                }
            }
            AcpSessionUpdate::ConfigOptions(payload) => {
                if let Some(kind) = self.active_acp.as_ref().map(|a| a.kind) {
                    self.merge_acp_config_options(kind, &payload);
                }
            }
            AcpSessionUpdate::Ignored => {}
        }
    }

    fn apply_acp_diffs(&mut self, diffs: Vec<AcpDiffContent>, effect: &mut PollEffect) {
        for diff in diffs {
            let Some(abs_path) = resolve_workspace_path(&self.cwd, &diff.path) else {
                continue;
            };
            let before = self
                .baseline
                .as_ref()
                .and_then(|b| b.files.get(&abs_path))
                .and_then(|s| s.content.clone())
                .or(diff.old_text);
            self.record_or_update_change(abs_path, before, Some(diff.new_text), effect);
        }
    }

    fn poll_cli(&mut self, effect: &mut PollEffect) {
        let mut events = Vec::new();
        let mut kind_opt = None;
        if let Some(cli) = self.active_cli.as_ref() {
            kind_opt = Some(cli.kind);
            while let Ok(ev) = cli.turn.rx.try_recv() {
                events.push(ev);
            }
        }
        let Some(kind) = kind_opt else {
            return;
        };

        let mut finished = false;
        let mut final_error: Option<String> = None;

        for ev in events {
            match ev {
                BridgeEvent::SessionId(sid) => {
                    self.cli_sessions.insert(kind, sid);
                }
                BridgeEvent::ThoughtDelta(delta) => {
                    self.append_thinking(&delta);
                }
                BridgeEvent::TextDelta(delta) => {
                    self.append_markdown(&delta);
                }
                BridgeEvent::ToolStart {
                    id,
                    title,
                    kind: tool_kind,
                    target_path,
                    detail,
                } => {
                    if let Some(ref p) = target_path {
                        self.snapshot_hint_path(p);
                    }
                    self.upsert_tool_call(
                        id,
                        Some(title),
                        Some(tool_kind),
                        Some(ToolStatus::Running),
                        target_path,
                        detail,
                    );
                }
                BridgeEvent::ToolFinish {
                    id,
                    status,
                    target_path,
                    detail,
                } => {
                    let st = ToolStatus::parse(&status);
                    self.upsert_tool_call(id, None, None, Some(st), target_path.clone(), detail);
                    if let Some(p) = target_path {
                        self.check_single_file_change(&p, effect);
                    }
                }
                BridgeEvent::FileTouched(path) => {
                    self.check_single_file_change(&path, effect);
                }
                BridgeEvent::Stderr(line) => {
                    self.push_log(format!("[{}] {line}", kind.id()));
                }
                BridgeEvent::Done { error } => {
                    finished = true;
                    if error.is_some() {
                        final_error = error;
                    }
                }
            }
        }

        if finished {
            let exit_code = self
                .active_cli
                .as_mut()
                .and_then(|c| c.turn.try_exit_code());
            self.active_cli = None;
            self.scan_workspace_changes(effect);
            if final_error.is_none() {
                if let Some(code) = exit_code.filter(|&c| c != 0) {
                    let hint = self
                        .logs
                        .iter()
                        .rev()
                        .find(|l| l.starts_with(&format!("[{}]", kind.id())))
                        .cloned();
                    final_error = Some(match hint {
                        Some(h) => format!("{} exited ({code}): {h}", kind.name()),
                        None => format!("{} exited with code {code}", kind.name()),
                    });
                }
            }
            self.finish_active_assistant(final_error);
            self.sync_idle_connection_state();
        }
    }

    // ---------- assistant turn mutation helpers ----------

    fn alloc_msg_id(&mut self) -> u64 {
        let id = self.next_msg_id;
        self.next_msg_id += 1;
        id
    }

    fn active_assistant_mut(&mut self) -> Option<&mut ChatMessage> {
        self.messages
            .iter_mut()
            .rev()
            .find(|m| m.role == MessageRole::Assistant && m.in_progress)
    }

    fn append_thinking(&mut self, delta: &str) {
        if delta.is_empty() {
            return;
        }
        if let Some(msg) = self.active_assistant_mut() {
            if let Some(TurnPart::Thinking {
                text,
                started_at,
                duration_secs,
                finished,
                ..
            }) = msg.parts.last_mut()
            {
                if !*finished {
                    text.push_str(delta);
                    *duration_secs = started_at.elapsed().as_secs_f32();
                    self.scroll_to_bottom = true;
                    return;
                }
            }
            msg.parts.push(TurnPart::Thinking {
                text: delta.to_string(),
                collapsed: false,
                started_at: Instant::now(),
                duration_secs: 0.0,
                finished: false,
            });
            self.scroll_to_bottom = true;
        }
    }

    fn close_open_thinking(msg: &mut ChatMessage) {
        for part in &mut msg.parts {
            if let TurnPart::Thinking {
                started_at,
                duration_secs,
                finished,
                ..
            } = part
            {
                if !*finished {
                    *duration_secs = started_at.elapsed().as_secs_f32().max(0.1);
                    *finished = true;
                }
            }
        }
    }

    fn append_markdown(&mut self, delta: &str) {
        if delta.is_empty() {
            return;
        }
        if let Some(msg) = self.active_assistant_mut() {
            Self::close_open_thinking(msg);
            if let Some(TurnPart::Markdown { text }) = msg.parts.last_mut() {
                text.push_str(delta);
            } else {
                msg.parts.push(TurnPart::Markdown {
                    text: delta.to_string(),
                });
            }
            self.scroll_to_bottom = true;
        }
    }

    fn upsert_tool_call(
        &mut self,
        id: String,
        title: Option<String>,
        kind: Option<String>,
        status: Option<ToolStatus>,
        target_path: Option<String>,
        detail: Option<String>,
    ) {
        if let Some(msg) = self.active_assistant_mut() {
            Self::close_open_thinking(msg);
            for part in msg.parts.iter_mut().rev() {
                if let TurnPart::ToolCall {
                    id: existing_id,
                    title: ex_title,
                    kind: ex_kind,
                    status: ex_status,
                    target_path: ex_target,
                    detail: ex_detail,
                    ..
                } = part
                {
                    if *existing_id == id {
                        if let Some(t) = title {
                            *ex_title = t;
                        }
                        if let Some(k) = kind {
                            *ex_kind = k;
                        }
                        if let Some(s) = status {
                            *ex_status = s;
                        }
                        if let Some(p) = target_path {
                            *ex_target = Some(p);
                        }
                        if let Some(d) = detail {
                            *ex_detail = Some(d);
                        }
                        self.scroll_to_bottom = true;
                        return;
                    }
                }
            }
            msg.parts.push(TurnPart::ToolCall {
                id,
                title: title.unwrap_or_else(|| "Tool".into()),
                kind: kind.unwrap_or_else(|| "other".into()),
                status: status.unwrap_or(ToolStatus::Running),
                target_path,
                detail,
                expanded: false,
            });
            self.scroll_to_bottom = true;
        }
    }

    fn finish_active_assistant(&mut self, error: Option<String>) {
        if let Some(msg) = self.active_assistant_mut() {
            Self::close_open_thinking(msg);
            for part in &mut msg.parts {
                if let TurnPart::ToolCall { status, .. } = part {
                    if matches!(status, ToolStatus::Pending | ToolStatus::Running) {
                        *status = if error.is_some() {
                            ToolStatus::Failed
                        } else {
                            ToolStatus::Completed
                        };
                    }
                }
            }
            msg.in_progress = false;
            if error.is_some() {
                msg.error = error;
            }
            self.scroll_to_bottom = true;
        }
    }

    fn snapshot_hint_path(&mut self, raw: &str) {
        if let Some(abs) = resolve_workspace_path(&self.cwd, raw) {
            if let Some(base) = self.baseline.as_mut() {
                base.ensure_snapshot(&abs);
            }
        }
    }

    fn check_single_file_change(&mut self, raw: &str, effect: &mut PollEffect) {
        let Some(abs_path) = resolve_workspace_path(&self.cwd, raw) else {
            return;
        };
        let before = self
            .baseline
            .as_ref()
            .and_then(|b| b.files.get(&abs_path))
            .and_then(|s| s.content.clone());
        let after = std::fs::read_to_string(&abs_path).ok();
        if before == after {
            return;
        }
        self.record_or_update_change(abs_path, before, after, effect);
    }

    fn scan_workspace_changes(&mut self, effect: &mut PollEffect) {
        let diffs = self
            .baseline
            .as_ref()
            .map(WorkspaceBaseline::diff_workspace)
            .unwrap_or_default();
        for (abs_path, before, after) in diffs {
            self.record_or_update_change(abs_path, before, after, effect);
        }
    }

    fn record_or_update_change(
        &mut self,
        abs_path: PathBuf,
        before: Option<String>,
        after: Option<String>,
        effect: &mut PollEffect,
    ) {
        if before == after {
            return;
        }
        let rel_path = rel_display(&self.cwd, &abs_path);
        let agent = self.settings.selected;

        // If a pending change for this path already exists in the current turn, update it in place.
        if let Some(existing) = self
            .changes
            .iter_mut()
            .rev()
            .find(|c| c.abs_path == abs_path && c.status == ChangeStatus::Pending)
        {
            let keep_before = existing.before.clone();
            let expanded = existing.expanded;
            let id = existing.id;
            *existing = FileChange::build(
                id,
                abs_path.clone(),
                rel_path,
                keep_before,
                after,
                agent,
                expanded,
            );
            if !effect.reload_paths.contains(&abs_path) {
                effect.reload_paths.push(abs_path);
            }
            effect.refresh_git = true;
            return;
        }

        let id = self.next_change_id;
        self.next_change_id += 1;
        let auto_expand = self.pending_changes_count() < 2;
        let change = FileChange::build(
            id,
            abs_path.clone(),
            rel_path,
            before,
            after,
            agent,
            auto_expand,
        );
        self.changes.push(change);

        let target_idx = self
            .messages
            .iter()
            .rposition(|m| m.role == MessageRole::Assistant && m.in_progress)
            .or_else(|| {
                self.messages
                    .iter()
                    .rposition(|m| m.role == MessageRole::Assistant)
            });
        if let Some(idx) = target_idx {
            let msg = &mut self.messages[idx];
            let already_linked = msg
                .parts
                .iter()
                .any(|p| matches!(p, TurnPart::CodeChange { change_id } if *change_id == id));
            if !already_linked {
                msg.parts.push(TurnPart::CodeChange { change_id: id });
            }
        }
        if !effect.reload_paths.contains(&abs_path) {
            effect.reload_paths.push(abs_path);
        }
        effect.refresh_git = true;
        self.scroll_to_bottom = true;
    }

    fn sync_idle_connection_state(&mut self) {
        let kind = self.settings.selected;
        if let Some(acp) = self.active_acp.as_ref() {
            if acp.kind == kind {
                self.connection = match &acp.rpc_state {
                    AcpRpcState::Initializing { .. } | AcpRpcState::CreatingSession { .. } => {
                        ConnectionState::Connecting
                    }
                    AcpRpcState::Ready { server_label, .. } => ConnectionState::Ready {
                        server_label: server_label.clone(),
                    },
                    AcpRpcState::Prompting { .. } => ConnectionState::Running,
                };
                return;
            }
        }
        if self.active_cli.is_some() {
            self.connection = ConnectionState::Running;
            return;
        }
        match self.detected_for(kind) {
            Some(det) if det.available() => {
                self.connection = ConnectionState::Idle;
            }
            _ => {
                self.connection = ConnectionState::NotInstalled;
            }
        }
    }

    fn push_log(&mut self, line: String) {
        if self.logs.len() >= 120 {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }
}

fn send_setter(acp: &mut ActiveAcp, setter: &OptionSetter, cat: OptionCategory, value: &str) {
    let Some(session_id) = acp.session_id().map(str::to_string) else {
        return;
    };
    let rpc_id = match setter {
        OptionSetter::ConfigOption(config_id) => acp.process.request(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": config_id,
                "value": value,
            }),
        ),
        OptionSetter::SetModel => acp.process.request(
            "session/set_model",
            json!({
                "sessionId": session_id,
                "modelId": value,
            }),
        ),
        OptionSetter::SetMode => acp.process.request(
            "session/set_mode",
            json!({
                "sessionId": session_id,
                "modeId": value,
            }),
        ),
        OptionSetter::CliFlag => return,
    };
    acp.pending_setters.insert(rpc_id, (cat, value.to_string()));
}

fn claude_home_dir() -> Option<PathBuf> {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".claude")))
}

fn codex_home_dir() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".codex")))
}

fn thread_title_from_messages(messages: &[ChatMessage]) -> String {
    messages
        .iter()
        .find(|m| m.role == MessageRole::User)
        .and_then(|m| {
            m.parts.iter().find_map(|p| match p {
                TurnPart::Markdown { text } if !text.trim().is_empty() => {
                    Some(text.lines().next().unwrap_or(text).trim().to_string())
                }
                _ => None,
            })
        })
        .unwrap_or_else(|| "New thread".to_string())
}

fn diff_totals(changes: &[FileChange]) -> (usize, usize) {
    changes
        .iter()
        .fold((0, 0), |(a, r), c| (a + c.added_lines, r + c.removed_lines))
}

// ---------- Binary Discovery & Path Utilities ----------

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn extra_agent_dirs(cwd: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![cwd.join("node_modules/.bin")];
    if let Some(home) = home_dir() {
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join(".opencode/bin"));
        dirs.push(home.join(".cargo/bin"));
        dirs.push(home.join(".bun/bin"));
        dirs.push(home.join(".npm-global/bin"));
        dirs.push(home.join("bin"));
        // Common nvm node installs on macOS/Linux.
        if let Ok(entries) = std::fs::read_dir(home.join(".nvm/versions/node")) {
            let mut versions: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path().join("bin"))
                .filter(|p| p.is_dir())
                .collect();
            versions.sort();
            versions.reverse();
            dirs.extend(versions);
        }
    }
    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    #[cfg(target_os = "linux")]
    {
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    dirs
}

pub fn augmented_path(cwd: &Path) -> OsString {
    let mut paths: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    for dir in extra_agent_dirs(cwd) {
        if dir.is_dir() && !paths.contains(&dir) {
            paths.push(dir);
        }
    }
    std::env::join_paths(paths).unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default())
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

fn find_executable(name: &str, cwd: &Path) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.components().count() > 1 {
        let expanded = if let Some(rest) = name.strip_prefix("~/") {
            home_dir()
                .map(|h| h.join(rest))
                .unwrap_or_else(|| p.to_path_buf())
        } else {
            p.to_path_buf()
        };
        return is_executable(&expanded).then_some(expanded);
    }
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|v| std::env::split_paths(&v).collect())
        .unwrap_or_default();
    let extras = extra_agent_dirs(cwd);
    for dir in path_dirs.iter().chain(extras.iter()) {
        let mut candidates = vec![dir.join(name)];
        if cfg!(windows) {
            candidates.push(dir.join(format!("{name}.cmd")));
            candidates.push(dir.join(format!("{name}.exe")));
        }
        if let Some(found) = candidates.into_iter().find(|c| is_executable(c)) {
            return Some(found);
        }
    }
    None
}

fn detect_agent(kind: AgentKind, cwd: &Path, ovr: Option<&AgentOverride>) -> DetectedAgent {
    // 1. User-configured explicit command override always wins.
    if let Some(ovr) = ovr {
        let cmd = ovr.command.trim();
        if !cmd.is_empty() {
            let mut parts = cmd.split_whitespace();
            if let Some(prog) = parts.next() {
                let args: Vec<String> = parts.map(str::to_string).collect();
                let resolved = find_executable(prog, cwd);
                return DetectedAgent {
                    kind,
                    program: resolved,
                    args,
                    transport: AgentTransport::AcpStdio,
                    display_cmd: cmd.to_string(),
                };
            }
        }
    }

    let prefer_npx = ovr.is_some_and(|o| o.prefer_acp_adapter);

    match kind {
        AgentKind::Antigravity => {
            for bin in ["agy", "antigravity"] {
                if let Some(path) = find_executable(bin, cwd) {
                    return DetectedAgent {
                        kind,
                        program: Some(path),
                        args: vec!["acp".into()],
                        transport: AgentTransport::AcpStdio,
                        display_cmd: format!("{bin} acp"),
                    };
                }
            }
            DetectedAgent {
                kind,
                program: None,
                args: vec!["acp".into()],
                transport: AgentTransport::AcpStdio,
                display_cmd: "agy acp".into(),
            }
        }
        AgentKind::OpenCode => {
            let path = find_executable("opencode", cwd);
            DetectedAgent {
                kind,
                program: path,
                args: vec!["acp".into()],
                transport: AgentTransport::AcpStdio,
                display_cmd: "opencode acp".into(),
            }
        }
        AgentKind::Claude => {
            for bin in ["claude-agent-acp", "claude-code-acp"] {
                if let Some(path) = find_executable(bin, cwd) {
                    return DetectedAgent {
                        kind,
                        program: Some(path),
                        args: Vec::new(),
                        transport: AgentTransport::AcpStdio,
                        display_cmd: bin.into(),
                    };
                }
            }
            if prefer_npx {
                if let Some(npx) = find_executable("npx", cwd) {
                    return DetectedAgent {
                        kind,
                        program: Some(npx),
                        args: vec!["-y".into(), "@agentclientprotocol/claude-agent-acp".into()],
                        transport: AgentTransport::AcpStdio,
                        display_cmd: "npx -y @agentclientprotocol/claude-agent-acp".into(),
                    };
                }
            }
            if let Some(path) = find_executable("claude", cwd) {
                return DetectedAgent {
                    kind,
                    program: Some(path),
                    args: Vec::new(),
                    transport: AgentTransport::CliStream(CliDialect::ClaudeStreamJson),
                    display_cmd: "claude -p --output-format stream-json".into(),
                };
            }
            DetectedAgent {
                kind,
                program: None,
                args: Vec::new(),
                transport: AgentTransport::AcpStdio,
                display_cmd: "claude / claude-agent-acp".into(),
            }
        }
        AgentKind::Codex => {
            if let Some(path) = find_executable("codex-acp", cwd) {
                return DetectedAgent {
                    kind,
                    program: Some(path),
                    args: Vec::new(),
                    transport: AgentTransport::AcpStdio,
                    display_cmd: "codex-acp".into(),
                };
            }
            if prefer_npx {
                if let Some(npx) = find_executable("npx", cwd) {
                    return DetectedAgent {
                        kind,
                        program: Some(npx),
                        args: vec!["-y".into(), "@zed-industries/codex-acp".into()],
                        transport: AgentTransport::AcpStdio,
                        display_cmd: "npx -y @zed-industries/codex-acp".into(),
                    };
                }
            }
            if let Some(path) = find_executable("codex", cwd) {
                return DetectedAgent {
                    kind,
                    program: Some(path),
                    args: Vec::new(),
                    transport: AgentTransport::CliStream(CliDialect::CodexExecJson),
                    display_cmd: "codex exec --json".into(),
                };
            }
            DetectedAgent {
                kind,
                program: None,
                args: Vec::new(),
                transport: AgentTransport::AcpStdio,
                display_cmd: "codex / codex-acp".into(),
            }
        }
        AgentKind::Devin => {
            if let Some(path) = find_executable("devin-acp", cwd) {
                return DetectedAgent {
                    kind,
                    program: Some(path),
                    args: Vec::new(),
                    transport: AgentTransport::AcpStdio,
                    display_cmd: "devin-acp".into(),
                };
            }
            if let Some(path) = find_executable("devin", cwd) {
                return DetectedAgent {
                    kind,
                    program: Some(path),
                    args: Vec::new(),
                    transport: AgentTransport::CliStream(CliDialect::DevinCli),
                    display_cmd: "devin -p".into(),
                };
            }
            DetectedAgent {
                kind,
                program: None,
                args: Vec::new(),
                transport: AgentTransport::AcpStdio,
                display_cmd: "devin / devin-acp".into(),
            }
        }
    }
}

fn resolve_workspace_path(root: &Path, raw: &str) -> Option<PathBuf> {
    if raw.trim().is_empty() {
        return None;
    }
    let root_canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let candidate = if Path::new(raw).is_absolute() {
        PathBuf::from(raw)
    } else {
        root_canon.join(raw)
    };
    let normalized = normalize_path(&candidate);
    if normalized.starts_with(&root_canon) {
        Some(normalized)
    } else {
        None
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn rel_display(root: &Path, path: &Path) -> String {
    let root_canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    path.strip_prefix(&root_canon)
        .or_else(|_| path.strip_prefix(root))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string_lossy().into_owned())
}

fn text_lines(text: Option<&str>) -> Vec<String> {
    match text {
        None | Some("") => Vec::new(),
        Some(s) => s.lines().map(str::to_string).collect(),
    }
}

fn slice_lines(text: &str, line: Option<u64>, limit: Option<u64>) -> String {
    if line.is_none() && limit.is_none() {
        return text.to_string();
    }
    let start = line.unwrap_or(1).saturating_sub(1) as usize;
    let lines: Vec<&str> = text.lines().collect();
    if start >= lines.len() {
        return String::new();
    }
    let end = match limit {
        Some(n) => (start.saturating_add(n as usize)).min(lines.len()),
        None => lines.len(),
    };
    lines[start..end].join("\n")
}

fn write_or_remove(path: &Path, content: Option<&str>) -> std::io::Result<()> {
    match content {
        Some(text) => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, text)
        }
        None => {
            if path.exists() {
                std::fs::remove_file(path)?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_detects_create_modify_delete_and_reverts() {
        let dir = std::env::temp_dir().join(format!("oxide-acp-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let existing = dir.join("lib.rs");
        let doomed = dir.join("old.rs");
        std::fs::write(&existing, "fn a() {}\n").unwrap();
        std::fs::write(&doomed, "fn old() {}\n").unwrap();

        let ctx = egui::Context::default();
        let mut harness = AcpHarness::new(ctx, dir.clone(), AgentSettings::default());
        harness.baseline = Some(WorkspaceBaseline::capture(&dir, &[]));

        // Simulate agent editing existing, creating new, deleting old.
        let created = dir.join("new.rs");
        std::fs::write(&existing, "fn a() {\n    println!(\"ok\");\n}\n").unwrap();
        std::fs::write(&created, "pub const X: i32 = 1;\n").unwrap();
        std::fs::remove_file(&doomed).unwrap();

        let mut effect = PollEffect::default();
        harness.scan_workspace_changes(&mut effect);
        assert_eq!(harness.changes.len(), 3);
        assert_eq!(harness.pending_changes_count(), 3);

        // Reject all changes -> disk returns to exact original state!
        let ops = harness.reject_all();
        assert_eq!(ops.len(), 3);
        assert_eq!(harness.pending_changes_count(), 0);
        assert_eq!(std::fs::read_to_string(&existing).unwrap(), "fn a() {}\n");
        assert!(!created.exists());
        assert_eq!(std::fs::read_to_string(&doomed).unwrap(), "fn old() {}\n");

        // Re-apply and accept existing change.
        let mod_id = harness
            .changes
            .iter()
            .find(|c| c.rel_path == "lib.rs")
            .unwrap()
            .id;
        harness.reapply_change(mod_id).unwrap();
        assert!(std::fs::read_to_string(&existing)
            .unwrap()
            .contains("println!"));
        harness.accept_change(mod_id).unwrap();
        assert_eq!(
            harness.change_by_id(mod_id).unwrap().status,
            ChangeStatus::Accepted
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_path_guard_blocks_escape() {
        let dir = std::env::temp_dir().join(format!("oxide-acp-guard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(resolve_workspace_path(&dir, "src/main.rs").is_some());
        assert!(resolve_workspace_path(&dir, "../../etc/passwd").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn end_to_end_acp_stdio_session_thinking_write_and_reject() {
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let dir = std::env::temp_dir().join(format!("oxide-acp-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("hello.rs");
        std::fs::write(&target, "fn greet() { println!(\"old\"); }\n").unwrap();

        let mock_script = dir.join("mock_acp.py");
        std::fs::write(
            &mock_script,
            r#"import sys, json, os
def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {
            "protocolVersion": 1,
            "agentInfo": {"name": "MockACP", "version": "1.0"}
        }})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"sessionId": "sess_1"}})
    elif method == "session/prompt":
        send({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": "sess_1",
            "update": {"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "Planning edit..."}}
        }})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": "sess_1",
            "update": {"sessionUpdate": "tool_call", "toolCallId": "tc1", "title": "Write hello.rs", "kind": "edit", "status": "in_progress"}
        }})
        send({"jsonrpc": "2.0", "id": 99, "method": "fs/write_text_file", "params": {
            "sessionId": "sess_1",
            "path": "hello.rs",
            "content": "fn greet() { println!(\"new\"); }\n"
        }})
        # Wait for fs/write_text_file response before completing turn.
        _resp = sys.stdin.readline()
        send({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": "sess_1",
            "update": {"sessionUpdate": "tool_call_update", "toolCallId": "tc1", "status": "completed"}
        }})
        send({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": "sess_1",
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "Updated greeting."}}
        }})
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"stopReason": "end_turn"}})
"#,
        )
        .unwrap();

        let mut settings = AgentSettings {
            selected: AgentKind::Antigravity,
            ..Default::default()
        };
        settings.overrides.insert(
            AgentKind::Antigravity.id().into(),
            AgentOverride {
                command: format!("python3 {}", mock_script.display()),
                prefer_acp_adapter: false,
            },
        );
        let mut harness = AcpHarness::new(egui::Context::default(), dir.clone(), settings);
        harness.send_prompt("Update greeting".into(), None, &[]);

        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while harness.is_busy() {
            harness.poll();
            assert!(
                Instant::now() < deadline,
                "timed out waiting for mock ACP turn"
            );
            std::thread::sleep(std::time::Duration::from_millis(15));
        }

        assert_eq!(harness.messages.len(), 2);
        let asst = &harness.messages[1];
        assert!(asst
            .parts
            .iter()
            .any(|p| matches!(p, TurnPart::Thinking { text, .. } if text.contains("Planning"))));
        assert!(asst.parts.iter().any(
            |p| matches!(p, TurnPart::Markdown { text } if text.contains("Updated greeting."))
        ));
        assert_eq!(harness.pending_changes_count(), 1);
        assert!(std::fs::read_to_string(&target).unwrap().contains("new"));

        // Reject restores original text cleanly.
        let cid = harness.changes[0].id;
        harness.reject_change(cid).unwrap();
        assert!(std::fs::read_to_string(&target).unwrap().contains("old"));
        assert_eq!(harness.pending_changes_count(), 0);

        harness.disconnect();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mock_acp_applies_saved_mode_pref_before_prompt() {
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let dir = std::env::temp_dir().join(format!("oxide-acp-prefs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log_file = dir.join("events.log");

        let mock_script = dir.join("mock_opts.py");
        std::fs::write(
            &mock_script,
            format!(
                r#"import sys, json
log_path = {log_path:?}
def record(s):
    with open(log_path, "a") as f:
        f.write(s + "\n")
def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    if method == "initialize":
        send({{"jsonrpc": "2.0", "id": msg["id"], "result": {{
            "protocolVersion": 1,
            "agentInfo": {{"name": "MockOpts", "version": "1.0"}}
        }}}})
    elif method == "session/new":
        send({{"jsonrpc": "2.0", "id": msg["id"], "result": {{
            "sessionId": "sess_opts",
            "configOptions": [
                {{
                    "id": "model",
                    "category": "model",
                    "type": "select",
                    "currentValue": "m1",
                    "options": [{{"value": "m1", "name": "Model 1"}}]
                }},
                {{
                    "id": "mode",
                    "category": "mode",
                    "type": "select",
                    "currentValue": "default",
                    "options": [
                        {{"value": "default", "name": "Default"}},
                        {{"value": "plan", "name": "Plan"}}
                    ]
                }}
            ]
        }}}})
    elif method == "session/set_config_option":
        p = msg["params"]
        record(f"set:{{p['configId']}}={{p['value']}}")
        send({{"jsonrpc": "2.0", "id": msg["id"], "result": {{}}}})
    elif method == "session/prompt":
        record("prompt")
        send({{"jsonrpc": "2.0", "id": msg["id"], "result": {{"stopReason": "end_turn"}}}})
"#,
                log_path = log_file.to_string_lossy()
            ),
        )
        .unwrap();

        let mut settings = AgentSettings {
            selected: AgentKind::Antigravity,
            ..Default::default()
        };
        settings.overrides.insert(
            AgentKind::Antigravity.id().into(),
            AgentOverride {
                command: format!("python3 {}", mock_script.display()),
                prefer_acp_adapter: false,
            },
        );
        settings.prefs.insert(
            AgentKind::Antigravity.id().into(),
            AgentPrefs {
                mode: Some("plan".into()),
                ..Default::default()
            },
        );
        let mut harness = AcpHarness::new(egui::Context::default(), dir.clone(), settings);
        harness.send_prompt("Plan this".into(), None, &[]);

        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while harness.is_busy() {
            harness.poll();
            assert!(Instant::now() < deadline, "timed out waiting for mock ACP");
            std::thread::sleep(std::time::Duration::from_millis(15));
        }

        let events = std::fs::read_to_string(&log_file).unwrap();
        let lines: Vec<&str> = events.lines().collect();
        assert_eq!(lines, vec!["set:mode=plan", "prompt"]);
        assert_eq!(
            harness
                .options_for(AgentKind::Antigravity)
                .and_then(|o| o.mode.as_ref())
                .and_then(|m| m.current.as_deref()),
            Some("plan")
        );

        harness.disconnect();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn live_agy_lists_models_and_modes() {
        let cwd = std::env::current_dir().unwrap();
        let settings = AgentSettings {
            selected: AgentKind::Antigravity,
            ..Default::default()
        };
        let mut harness = AcpHarness::new(egui::Context::default(), cwd, settings);
        harness.ensure_connected();
        let deadline = Instant::now() + std::time::Duration::from_secs(20);
        loop {
            harness.poll();
            if let Some(opts) = harness.options_for(AgentKind::Antigravity) {
                let has_model = opts.model.as_ref().is_some_and(|c| !c.items.is_empty());
                let has_mode = opts.mode.as_ref().is_some_and(|c| !c.items.is_empty());
                let has_effort = opts.effort.as_ref().is_some_and(|c| !c.items.is_empty());
                if has_model && has_mode && has_effort {
                    println!(
                        "agy models={} modes={} efforts={}",
                        opts.model.as_ref().unwrap().items.len(),
                        opts.mode.as_ref().unwrap().items.len(),
                        opts.effort.as_ref().unwrap().items.len()
                    );
                    harness.disconnect();
                    return;
                }
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for agy options; state={:?} logs={:?}",
                harness.connection,
                harness.logs
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    #[test]
    fn thread_inbox_switches_pins_settles_and_deletes_cleanly() {
        let ctx = egui::Context::default();
        let mut h = AcpHarness::new(ctx, PathBuf::from("."), AgentSettings::default());
        let t1 = h.active_thread_id();

        // Empty thread calling new_thread does not duplicate blank threads.
        h.new_thread();
        assert_eq!(h.thread_summaries().len(), 1);
        assert_eq!(h.active_thread_id(), t1);

        // Populate thread 1 and start thread 2.
        h.messages.push(ChatMessage {
            id: 1,
            role: MessageRole::User,
            agent: AgentKind::Claude,
            model_label: None,
            parts: vec![TurnPart::Markdown {
                text: "First thread prompt".into(),
            }],
            attached_files: Vec::new(),
            in_progress: false,
            error: None,
        });
        h.input = "draft one".into();
        h.new_thread();
        let t2 = h.active_thread_id();
        assert_ne!(t1, t2);
        assert_eq!(h.thread_summaries().len(), 2);
        assert!(h.messages.is_empty());

        // Populate thread 2, pin & settle thread 1, then switch back to thread 1.
        h.messages.push(ChatMessage {
            id: 2,
            role: MessageRole::User,
            agent: AgentKind::Codex,
            model_label: None,
            parts: vec![TurnPart::Markdown {
                text: "Second thread prompt".into(),
            }],
            attached_files: Vec::new(),
            in_progress: false,
            error: None,
        });
        h.settings.selected = AgentKind::Codex;
        h.toggle_thread_pin(t1);
        h.toggle_thread_settled(t1);
        h.switch_thread(t1);
        assert_eq!(h.active_thread_id(), t1);
        assert_eq!(h.active_thread_title(), "First thread prompt");
        assert_eq!(h.input, "draft one");
        assert_eq!(h.settings.selected, AgentKind::Claude);
        let s1 = h
            .thread_summaries()
            .into_iter()
            .find(|s| s.id == t1)
            .unwrap();
        assert!(s1.pinned && s1.settled && s1.is_active);

        h.delete_thread(t2);
        assert_eq!(h.thread_summaries().len(), 1);
    }
}
