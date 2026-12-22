//! Application shell: state, menus, status bar, command palette, and
//! file/project dialogs — laid out like VS Code's title/menu/status bars.

mod files;
mod menus;
pub(crate) use files::Picker;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;

use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::diagnostics::{self, Diagnostic, Severity};
use crate::git::GitState;
use crate::icons::{self, ci};
use crate::languages::Language;
use crate::project::Workspace;
use crate::pty_terminal::{click_focus, TerminalManager};
use crate::terminal::Terminal;
use crate::theme::{self, Theme, ThemeKind};

/// Left Activity Bar selection.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Activity {
    #[default]
    Explorer,
    Search,
    Git,
    Debug,
    Extensions,
    GitLens,
    Docker,
    RestClient,
    Todos,
    Tasks,
    Database,
    Settings,
}

impl Activity {
    pub fn is_extension_view(self) -> bool {
        matches!(
            self,
            Self::Extensions
                | Self::GitLens
                | Self::Docker
                | Self::RestClient
                | Self::Todos
                | Self::Tasks
                | Self::Database
        )
    }
}

/// Bottom panel tab.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BottomTab {
    Problems,
    Output,
    DebugConsole,
    #[default]
    Terminal,
}

/// Inline explorer text edit (new file / new folder / rename input row).
#[derive(Clone)]
pub struct ExplorerEdit {
    pub kind: ExplorerEditKind,
    /// Directory for New*/the entry itself for Rename.
    pub target: PathBuf,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExplorerEditKind {
    NewFile,
    NewFolder,
    Rename,
}

#[derive(Serialize, Deserialize, Default)]
struct SavedConfig {
    theme: Option<String>,
    font_size: Option<f32>,
    #[serde(default)]
    fonts: Option<crate::fonts::FontSettings>,
    tab_size: Option<usize>,
    format_on_save: Option<bool>,
    last_folder: Option<PathBuf>,
    #[serde(default)]
    recent: Vec<PathBuf>,
    #[serde(default)]
    extensions: Vec<PathBuf>,
    extension_theme: Option<String>,
    check_on_save: Option<bool>,
    minimap_enabled: Option<bool>,
    gitlens_blame: Option<bool>,
    preview_editors: Option<bool>,
    layout: Option<String>,
    #[serde(default)]
    studio_terminal_mode: Option<String>,
    inspector_open: Option<bool>,
    agent_open: Option<bool>,
    agent: Option<crate::acp::AgentSettings>,
    #[serde(default)]
    extensions_hub: Option<crate::ext::ExtensionsSettings>,
}

/// Metadata for a currently viewed historical commit diff.
#[derive(Clone, Debug)]
pub struct CommitDiffMeta {
    pub commit: crate::git::Commit,
}

#[derive(Clone)]
enum UnsavedAction {
    CloseTabs(Vec<PathBuf>),
    OpenFolder(PathBuf),
    CloseFolder,
    Quit,
}

type OutlineSymbols = Arc<[(String, usize)]>;

type AppliedStyleKey = (
    ThemeKind,
    u32,
    Option<String>,
    crate::studio::UiLayout,
    crate::fonts::FontSyntaxKey,
);

pub struct OxideApp {
    pub workspace: Option<Workspace>,
    pub tabs: Vec<PathBuf>,
    pub active: Option<PathBuf>,
    pub editor_text: String,
    pub editor_for: Option<PathBuf>,
    pub highlight_cache: crate::highlight::HighlightCache,
    pub preview: crate::preview::Preview,
    pub json_view: crate::json_view::JsonView,
    pub find: crate::editor_find::Find,
    symbol_cache: Option<(PathBuf, u64, OutlineSymbols)>,
    unsaved_action: Option<UnsavedAction>,
    quit_confirmed: bool,
    capture: Option<(PathBuf, Instant, bool)>,
    pub cursor: (usize, usize),
    pub activity: Activity,
    pub sidebar_open: bool,
    pub inspector_open: bool,
    pub inspector_tab: crate::horizon::InspectorTab,
    pub agent_open: bool,
    pub agent_maximized: bool,
    pub agent: crate::acp::AcpHarness,
    pub ext: crate::ext::ExtensionHub,
    pub bottom_open: bool,
    pub bottom_tab: BottomTab,
    pub studio_terminal_mode: crate::studio::StudioTerminalMode,
    pub terminal_tab_open: bool,
    pub terminal_tab_active: bool,
    pub split_open: bool,
    pub diff_mode: bool,
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_selected: usize,
    pub extensions: Vec<crate::extensions::Extension>,
    pub extension_theme: Option<String>,
    pub show_add_extension: bool,
    pub extension_path: String,
    pub extension_error: Option<String>,
    pub show_snippets: bool,
    pub snippet_query: String,
    pub pending_snippet: Option<crate::snippets::Snippet>,
    pub ext_search: String,
    pub gitlens_blame: bool,
    pub preview_editors: bool,
    pub preview_tab: Option<PathBuf>,
    pub group_locked: bool,
    pub show_opened_editors: bool,
    pub gitlens_commit: Option<String>,
    pub commit_diff_meta: Option<CommitDiffMeta>,
    pub local_history: crate::local_history::LocalHistory,
    pub patch_ui: crate::ui_patch::PatchModalState,
    pub last_edit_at: Option<Instant>,
    idle_snap_revs: std::collections::HashMap<PathBuf, u64>,
    pub minimap_enabled: bool,
    pub expanded_dirs: HashSet<PathBuf>,
    pub explorer_edit: Option<ExplorerEdit>,
    pub terminal: Terminal,
    pub pty: TerminalManager,
    pub git: GitState,
    pub git_refresh: std::time::Instant,
    pub git_diff: Option<crate::git::GitDiff>,
    /// Bumped whenever `git_diff` is replaced; keys the diff model cache.
    pub git_diff_gen: u64,
    /// Reopen this (relative path, staged) diff after the next status.
    pub git_diff_follow: Option<(PathBuf, bool)>,
    /// Set once the action behind `git_diff_follow` has finished.
    git_diff_follow_armed: bool,
    pub diff_cache: crate::diff_view::Cache,
    pub diff_prefs: crate::diff_view::Prefs,
    /// Open git dialog (branch name, pick list, confirmation).
    pub git_prompt: Option<crate::git_menu::Prompt>,
    pub git_index: std::collections::HashMap<std::path::PathBuf, Option<Arc<str>>>,
    git_index_pending: HashSet<PathBuf>,
    index_active: Option<PathBuf>,
    pub gutter_marks: Option<Vec<(usize, char)>>,
    pub gutter_source: Option<(PathBuf, Option<Arc<str>>, u64)>,
    pub scm_msg: String,
    pub confirm_discard: Option<std::path::PathBuf>,
    pub term_pane_rects: Vec<(u64, egui::Rect)>,
    pub pty_hook_done: bool,
    pub output_lines: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
    /// Compiler (cargo) diagnostics; `diagnostics` = these + language servers.
    pub build_diagnostics: Vec<Diagnostic>,
    pub lsp: crate::lsp::LspManager,
    pub intellisense: crate::intellisense::Intellisense,
    lsp_diagnostics_seen: u64,
    diag_rx: Option<Receiver<Vec<Diagnostic>>>,
    pub diag_busy: bool,
    pub theme_kind: ThemeKind,
    pub layout: crate::studio::UiLayout,
    /// First painted frame, for the Studio entrance.
    pub started: Instant,
    entered: bool,
    window_focused: bool,
    pub theme: Theme,
    applied_style: Option<AppliedStyleKey>,
    applied_fonts: Option<crate::fonts::FontInstallKey>,
    pub font_size: f32,
    pub font_prefs: crate::fonts::FontSettings,
    pub tab_size: usize,
    pub format_on_save: bool,
    pub check_on_save: bool,
    picker: Option<Picker>,
    picker_task: Option<files::PickerTask>,
    pub(crate) recent: Vec<PathBuf>,
    chord_start: Option<Instant>,
    menu_action: Option<fn(&mut Self)>,
    pub show_new_project: bool,
    pub new_proj_name: String,
    pub new_proj_lib: bool,
    pub show_about: bool,
    pub search_opts: crate::search::SearchOptions,
    pub search_results: Option<crate::search::SearchResults>,
    pub search_running: bool,
    pub search_gen: u64,
    search_cancel: Arc<AtomicBool>,
    search_rx:
        Option<std::sync::mpsc::Receiver<(u64, Result<crate::search::SearchResults, String>)>>,
    pub replace_confirm: Option<(crate::search::SearchResults, String)>,
    pub search_error: Option<String>,
    pub replace_text: String,
    pub file_list: Vec<PathBuf>,
    file_list_rx: Option<std::sync::mpsc::Receiver<Vec<PathBuf>>>,
    pub pending_col: Option<usize>,
    pub pending_selection: Option<(PathBuf, std::ops::Range<usize>)>,
    pub status_msg: String,
    pub(crate) status_until: Option<Instant>,
    pub pending_goto: Option<(PathBuf, usize)>,
    pub confirm_delete: Option<PathBuf>,
    pub select_all_requested: bool,
    pub panel_maximized: bool,
    pub blame: Option<(PathBuf, usize, Vec<crate::project::BlameLine>)>,
    git_branch: Option<String>,
    git_branch_at: Instant,
    last_title: String,
    last_user_activity: Instant,
    cursor_blink_enabled: bool,
    ctx: egui::Context,
}

impl OxideApp {
    pub fn modal_open(&self) -> bool {
        self.palette_open
            || self.show_about
            || self.show_opened_editors
            || self.gitlens_commit.is_some()
            || self.patch_ui.open
            || self.confirm_delete.is_some()
            || self.confirm_discard.is_some()
            || self.picker.is_some()
            || self.picker_task.is_some()
            || self.show_new_project
            || self.show_add_extension
            || self.show_snippets
            || self.unsaved_action.is_some()
            || self.find.open
            || self.agent.ui.custom_dialog.is_some()
            || self.agent.ui.settings_open
            || self.agent.ui.log_open
    }

    fn selected_theme_colors(&self) -> Theme {
        self.extensions
            .iter()
            .flat_map(|e| &e.themes)
            .find(|t| self.extension_theme.as_ref() == Some(&t.id))
            .map(|t| t.theme.clone())
            .unwrap_or_else(|| self.theme_kind.colors())
    }

    pub fn select_theme(&mut self, kind: ThemeKind) {
        self.theme_kind = kind;
        self.extension_theme = None;
        self.theme = self.selected_theme_colors();
        self.save_config();
        self.ctx.request_repaint();
    }

    pub fn set_layout(&mut self, layout: crate::studio::UiLayout) {
        let was_studio = self.layout.is_studio();
        self.layout = layout;
        if was_studio && !layout.is_studio() && self.terminal_tab_active {
            self.terminal_tab_active = false;
            self.terminal_tab_open = false;
            self.bottom_open = true;
            self.bottom_tab = BottomTab::Terminal;
        } else if !was_studio
            && layout.is_studio()
            && self.studio_terminal_mode == crate::studio::StudioTerminalMode::EditorTab
            && self.bottom_open
            && self.bottom_tab == BottomTab::Terminal
        {
            self.bottom_open = false;
            self.terminal_tab_open = true;
            self.terminal_tab_active = true;
        }
        self.save_config();
        self.ctx.request_repaint();
    }

    /// True when the interactive terminal is currently displayed inside the center editor island.
    pub fn terminal_in_editor_tab(&self) -> bool {
        self.layout.is_studio()
            && self.terminal_tab_active
            && self.git_diff.is_none()
            && self.ext.active_workbench.is_none()
    }

    /// Switch Studio terminal mode to Editor Tab ("file window") and focus it.
    pub fn open_terminal_in_editor(&mut self) {
        self.studio_terminal_mode = crate::studio::StudioTerminalMode::EditorTab;
        self.focus_terminal_tab();
        self.save_config();
    }

    /// Switch Studio terminal mode to Bottom Panel and dock the terminal there.
    pub fn dock_terminal_to_bottom(&mut self) {
        self.studio_terminal_mode = crate::studio::StudioTerminalMode::Bottom;
        self.terminal_tab_open = false;
        self.terminal_tab_active = false;
        self.show_panel_in_bottom(BottomTab::Terminal);
        self.save_config();
    }

    /// Activate the terminal editor tab (keeping PTY sessions live).
    pub fn focus_terminal_tab(&mut self) {
        self.agent_maximized = false;
        self.git_diff = None;
        self.commit_diff_meta = None;
        self.git.cancel_diff();
        self.ext.active_workbench = None;
        if self.bottom_open && self.bottom_tab == BottomTab::Terminal {
            self.bottom_open = false;
        }
        self.terminal_tab_open = true;
        self.terminal_tab_active = true;
        self.pty.ensure_session();
        if let Some(id) = self.pty.panes.target() {
            self.pty.focus_pane(id);
        }
        self.ctx.request_repaint();
    }

    /// Close the terminal editor tab (sessions stay alive in `self.pty` for quick reopen).
    pub fn close_terminal_tab(&mut self) {
        self.terminal_tab_open = false;
        self.terminal_tab_active = false;
        self.term_pane_rects.clear();
        self.pty.unfocus();
        if !self.modal_open() && self.source_editor_visible() {
            self.focus_editor();
        }
        self.ctx.request_repaint();
    }

    pub fn toggle_agent(&mut self) {
        if self.layout.is_horizon() {
            if self.inspector_open && self.inspector_tab == crate::horizon::InspectorTab::Agent {
                self.inspector_open = false;
                self.agent_maximized = false;
            } else {
                self.inspector_tab = crate::horizon::InspectorTab::Agent;
                self.inspector_open = true;
            }
        } else {
            self.agent_open = !self.agent_open;
            if !self.agent_open {
                self.agent_maximized = false;
            }
        }
        self.save_config();
    }

    pub fn agent_is_maximized(&self) -> bool {
        self.agent_maximized
            && if self.layout.is_horizon() {
                self.inspector_open && self.inspector_tab == crate::horizon::InspectorTab::Agent
            } else {
                self.agent_open
            }
    }

    pub fn toggle_agent_maximized(&mut self) {
        if self.agent_is_maximized() {
            self.agent_maximized = false;
        } else {
            if self.layout.is_horizon() {
                self.inspector_open = true;
                self.inspector_tab = crate::horizon::InspectorTab::Agent;
            } else {
                self.agent_open = true;
            }
            self.agent_maximized = true;
        }
    }

    pub fn select_extension_theme(&mut self, id: String) {
        self.extension_theme = Some(id);
        self.theme = self.selected_theme_colors();
        self.save_config();
        self.ctx.request_repaint();
    }

    pub fn load_extension(&mut self, path: &Path) {
        match crate::extensions::load(path) {
            Ok(extension) => {
                let id = extension.themes.first().map(|t| t.id.clone());
                self.extensions.retain(|e| e.id != extension.id);
                self.extensions.push(extension);
                self.extension_error = None;
                if id.is_some() {
                    self.extension_theme = id;
                }
                self.applied_style = None;
                self.save_config();
                self.show_add_extension = false;
            }
            Err(error) => self.extension_error = Some(format!("{error:#}")),
        }
    }

    pub fn remove_extension(&mut self, id: &str) {
        if self
            .extension_theme
            .as_ref()
            .is_some_and(|t| t.starts_with(&format!("{id}/")))
        {
            self.extension_theme = None;
        }
        self.extensions.retain(|e| e.id != id);
        self.save_config();
    }

    pub fn import_vscode_extensions(&mut self) {
        let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
        else {
            return;
        };
        let mut loaded = 0;
        for folder in [
            ".vscode/extensions",
            ".vscode-oss/extensions",
            ".vscode-insiders/extensions",
        ] {
            let Ok(entries) = std::fs::read_dir(PathBuf::from(&home).join(folder)) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(extension) = crate::extensions::load(&entry.path()) else {
                    continue;
                };
                if !self
                    .extensions
                    .iter()
                    .any(|e| e.id.eq_ignore_ascii_case(&extension.id))
                {
                    self.extensions.push(extension);
                    loaded += 1;
                }
            }
        }
        self.save_config();
        self.status(format!(
            "Loaded {loaded} compatible theme/snippet packages from VS Code"
        ));
    }

    pub(crate) fn empty(ctx: &egui::Context) -> Self {
        theme::install_fonts(ctx);
        Self {
            workspace: None,
            tabs: Vec::new(),
            active: None,
            editor_text: String::new(),
            editor_for: None,
            highlight_cache: crate::highlight::HighlightCache::default(),
            preview: crate::preview::Preview::default(),
            json_view: crate::json_view::JsonView::default(),
            find: crate::editor_find::Find::default(),
            symbol_cache: None,
            unsaved_action: None,
            quit_confirmed: false,
            capture: std::env::var_os("OXIDE_CAPTURE")
                .map(|path| (PathBuf::from(path), Instant::now(), false)),
            cursor: (1, 1),
            activity: Activity::Explorer,
            sidebar_open: true,
            inspector_open: true,
            inspector_tab: crate::horizon::InspectorTab::Git,
            agent_open: false,
            agent_maximized: false,
            agent: crate::acp::AcpHarness::new(
                ctx.clone(),
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
                crate::acp::AgentSettings::default(),
            ),
            ext: crate::ext::ExtensionHub::new(ctx.clone()),
            bottom_open: true,
            bottom_tab: BottomTab::Terminal,
            studio_terminal_mode: crate::studio::StudioTerminalMode::Bottom,
            terminal_tab_open: false,
            terminal_tab_active: false,
            split_open: false,
            diff_mode: false,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            extensions: Vec::new(),
            extension_theme: None,
            show_add_extension: false,
            extension_path: String::new(),
            extension_error: None,
            show_snippets: false,
            snippet_query: String::new(),
            pending_snippet: None,
            ext_search: String::new(),
            gitlens_blame: false,
            preview_editors: true,
            preview_tab: None,
            group_locked: false,
            show_opened_editors: false,
            gitlens_commit: None,
            commit_diff_meta: None,
            local_history: crate::local_history::LocalHistory::default(),
            patch_ui: crate::ui_patch::PatchModalState::default(),
            last_edit_at: None,
            idle_snap_revs: std::collections::HashMap::new(),
            minimap_enabled: true,
            expanded_dirs: HashSet::new(),
            explorer_edit: None,
            terminal: Terminal::new(std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))),
            pty: TerminalManager::new(
                ctx.clone(),
                std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            ),
            term_pane_rects: Vec::new(),
            pty_hook_done: false,
            git: GitState::new(ctx.clone()),
            git_refresh: std::time::Instant::now(),
            git_diff: None,
            git_diff_gen: 0,
            git_diff_follow: None,
            git_diff_follow_armed: false,
            diff_cache: Default::default(),
            diff_prefs: Default::default(),
            git_prompt: None,
            git_index: std::collections::HashMap::new(),
            git_index_pending: HashSet::new(),
            index_active: None,
            gutter_marks: None,
            gutter_source: None,
            scm_msg: String::new(),
            confirm_discard: None,
            output_lines: Vec::new(),
            diagnostics: Vec::new(),
            build_diagnostics: Vec::new(),
            lsp: crate::lsp::LspManager::new(ctx.clone()),
            intellisense: Default::default(),
            lsp_diagnostics_seen: 0,
            diag_rx: None,
            diag_busy: false,
            theme_kind: ThemeKind::DarkModern,
            layout: crate::studio::UiLayout::Classic,
            started: Instant::now(),
            entered: false,
            window_focused: true,
            theme: ThemeKind::DarkModern.colors(),
            applied_style: None,
            applied_fonts: None,
            font_size: 14.0,
            font_prefs: crate::fonts::FontSettings::default(),
            tab_size: 4,
            format_on_save: true,
            check_on_save: true,
            picker: None,
            picker_task: None,
            recent: vec![],
            chord_start: None,
            menu_action: None,
            show_new_project: false,
            new_proj_name: String::new(),
            new_proj_lib: false,
            show_about: false,
            search_opts: crate::search::SearchOptions::default(),
            search_results: None,
            search_running: false,
            search_gen: 0,
            search_cancel: Arc::new(AtomicBool::new(false)),
            search_rx: None,
            replace_confirm: None,
            search_error: None,
            replace_text: String::new(),
            file_list: Vec::new(),
            file_list_rx: None,
            pending_col: None,
            pending_selection: None,
            status_msg: String::new(),
            status_until: None,
            pending_goto: None,
            confirm_delete: None,
            select_all_requested: false,
            panel_maximized: false,
            blame: None,
            git_branch: None,
            git_branch_at: Instant::now() - std::time::Duration::from_secs(60),
            last_title: String::new(),
            last_user_activity: Instant::now(),
            cursor_blink_enabled: true,
            ctx: ctx.clone(),
        }
    }

    pub fn new(cc: &eframe::CreationContext<'_>, paths: &[PathBuf]) -> Self {
        let mut app = Self::empty(&cc.egui_ctx);
        // New installs start in the Horizon layout with Oxide Carbon; a saved
        // config keeps the user's own choice.
        app.layout = crate::studio::UiLayout::Horizon;
        app.theme_kind = ThemeKind::OxideCarbon;
        app.agent_open = true;
        let last_folder = app.load_config();
        // Screenshot and demo hooks.
        if let Some(layout) = std::env::var("OXIDE_LAYOUT")
            .ok()
            .and_then(|v| crate::studio::UiLayout::parse(&v))
        {
            app.layout = layout;
        }
        if let Some(mode) = std::env::var("OXIDE_STUDIO_TERMINAL")
            .ok()
            .and_then(|v| crate::studio::StudioTerminalMode::parse(&v))
        {
            app.studio_terminal_mode = mode;
        }
        if let Ok(insp) = std::env::var("OXIDE_INSPECTOR") {
            let v = insp.trim().to_ascii_lowercase();
            if v == "off" || v == "false" || v == "0" {
                app.inspector_open = false;
                app.agent_open = false;
            } else if let Some(tab) = crate::horizon::InspectorTab::parse(&v) {
                app.inspector_tab = tab;
                app.inspector_open = true;
                if tab == crate::horizon::InspectorTab::Agent {
                    app.agent_open = true;
                }
            }
        }
        if let Ok(agent_env) = std::env::var("OXIDE_AGENT") {
            if let Some(kind) = crate::acp::AgentKind::parse(&agent_env) {
                app.agent.select_agent(kind);
            }
        }
        if std::env::var_os("OXIDE_HIDE_SIDEBAR").is_some() {
            app.sidebar_open = false;
        }
        if let Ok(name) = std::env::var("OXIDE_THEME") {
            if let Some((_, kind)) = ThemeKind::all().iter().find(|(n, _)| *n == name) {
                app.theme_kind = *kind;
                app.extension_theme = None;
            }
        }
        if let Ok(font_name) = std::env::var("OXIDE_FONT") {
            if !font_name.trim().is_empty() {
                app.font_prefs.editor_font = font_name.trim().to_string();
            }
        }
        if std::env::var_os("OXIDE_IMPORT_VSCODE").is_some() {
            app.import_vscode_extensions();
        }
        app.theme = app.selected_theme_colors();

        let start_dir = paths
            .iter()
            .find(|p| p.is_dir())
            .cloned()
            .or_else(|| {
                paths
                    .first()
                    .and_then(|p| p.parent())
                    .map(Path::to_path_buf)
            })
            .or_else(|| last_folder.filter(|dir| dir.is_dir()))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        app.open_folder(&start_dir);
        for path in paths.iter().filter(|p| p.is_file()) {
            app.open_file(path);
        }
        if std::env::var_os("OXIDE_JSON_TREE").is_some() {
            app.json_view.tree = true;
        }
        if std::env::var_os("OXIDE_HIDE_PANEL").is_some() {
            app.bottom_open = false;
        }

        // Test/screenshot hooks: OXIDE_OPEN=rel/file, OXIDE_EXPAND=rel/dir,…,
        // OXIDE_BOTTOM=problems|output|debugconsole|terminal.
        if let Ok(f) = std::env::var("OXIDE_OPEN") {
            let p = app.cwd().join(&f);
            app.open_file(&p);
        }
        if let Ok(dirs) = std::env::var("OXIDE_EXPAND") {
            for d in dirs.split(',').filter(|d| !d.is_empty()) {
                let mut cur = Some(app.cwd().join(d));
                while let Some(dir) = cur {
                    app.expanded_dirs.insert(dir.clone());
                    if dir == app.cwd() {
                        break;
                    }
                    cur = dir.parent().map(|p| p.to_path_buf());
                }
            }
        }
        if let Ok(v) = std::env::var("OXIDE_VIEW") {
            app.activity = match v.to_ascii_lowercase().as_str() {
                "git" | "scm" => Activity::Git,
                "gitlens" => Activity::GitLens,
                "docker" | "containers" => Activity::Docker,
                "rest" | "api" | "http" => Activity::RestClient,
                "todos" | "bookmarks" => Activity::Todos,
                "tasks" | "ports" => Activity::Tasks,
                "db" | "database" | "sqlite" => Activity::Database,
                "search" => Activity::Search,
                "debug" => Activity::Debug,
                "extensions" => Activity::Extensions,
                "settings" => Activity::Settings,
                _ => Activity::Explorer,
            };
            app.sidebar_open = true;
            if app.layout.is_horizon() && app.activity == Activity::Git {
                app.inspector_tab = crate::horizon::InspectorTab::Git;
                app.inspector_open = true;
            }
        }
        if let Ok(q) = std::env::var("OXIDE_PALETTE") {
            app.open_palette(if q == "1" { "" } else { &q });
            app.refresh_file_list();
        }
        if let Ok(tab) = std::env::var("OXIDE_BOTTOM") {
            app.bottom_open = true;
            app.bottom_tab = match tab.to_ascii_lowercase().as_str() {
                "problems" => BottomTab::Problems,
                "output" => BottomTab::Output,
                "debugconsole" => BottomTab::DebugConsole,
                _ => BottomTab::Terminal,
            };
        }
        if app.layout.is_studio()
            && app.studio_terminal_mode == crate::studio::StudioTerminalMode::EditorTab
            && app.bottom_open
            && app.bottom_tab == BottomTab::Terminal
        {
            app.bottom_open = false;
            app.terminal_tab_open = true;
            app.terminal_tab_active = true;
        }
        if std::env::var_os("OXIDE_AGENT_DEMO").is_some() {
            app.agent.seed_demo_conversation();
        }
        if std::env::var_os("OXIDE_HIDE_INSPECTOR").is_some() {
            app.inspector_open = false;
            app.agent_open = false;
        }
        if std::env::var_os("OXIDE_EXT_DEMO").is_some() {
            let root = app.cwd();
            app.ext.seed_demo(&root);
            app.gitlens_blame = true;
            let diag_file = std::env::var("OXIDE_OPEN").unwrap_or_else(|_| "src/main.rs".into());
            app.diagnostics = vec![
                Diagnostic {
                    file: diag_file.clone(),
                    line: 12,
                    col: 5,
                    message: "unused import: `crate::diagnostics::Severity`".into(),
                    severity: crate::diagnostics::Severity::Warning,
                    code: Some("unused_imports".into()),
                    source: Some("rustc".into()),
                },
                Diagnostic {
                    file: diag_file.clone(),
                    line: 21,
                    col: 5,
                    message: "cannot find type `WorkspacePanel` in module `horizon`".into(),
                    severity: crate::diagnostics::Severity::Error,
                    code: Some("E0412".into()),
                    source: Some("rustc".into()),
                },
                Diagnostic {
                    file: diag_file,
                    line: 26,
                    col: 5,
                    message: "consider pinning snapshot retention limit via config".into(),
                    severity: crate::diagnostics::Severity::Info,
                    code: Some("clippy::pedantic".into()),
                    source: Some("clippy".into()),
                },
            ];
        }
        if let Ok(line_str) = std::env::var("OXIDE_LINE") {
            if let Ok(line_no) = line_str.trim().parse::<usize>() {
                if let Some(path) = app.active.clone() {
                    app.goto_location_col(&path, line_no.max(1), 1);
                }
            }
        }
        if std::env::var_os("OXIDE_GITLENS_GUTTER").is_some() {
            app.ext.settings.gitlens.gutter_blame = true;
            app.ext.settings.gitlens.heatmap = true;
        }
        if let Ok(tab) = std::env::var("OXIDE_GITLENS_TAB") {
            app.ext.gitlens.tab = match tab.trim().to_ascii_lowercase().as_str() {
                "repo" => crate::ext::gitlens::GitLensTab::Repo,
                "search" => crate::ext::gitlens::GitLensTab::Search,
                "compare" => crate::ext::gitlens::GitLensTab::Compare,
                _ => crate::ext::gitlens::GitLensTab::Inspect,
            };
        }
        if let Ok(tab) = std::env::var("OXIDE_TASKS_TAB") {
            app.ext.tasks.tab = match tab.trim().to_ascii_lowercase().as_str() {
                "ports" => crate::ext::tasks_ports::TasksTab::Ports,
                _ => crate::ext::tasks_ports::TasksTab::Tasks,
            };
        }
        if let Ok(tab) = std::env::var("OXIDE_TODOS_TAB") {
            app.ext.todos.tab = match tab.trim().to_ascii_lowercase().as_str() {
                "bookmarks" => crate::ext::todo_bookmarks::TodoPanelTab::Bookmarks,
                _ => crate::ext::todo_bookmarks::TodoPanelTab::Todos,
            };
        }
        if let Ok(wb) = std::env::var("OXIDE_WORKBENCH") {
            let view = match wb.trim().to_ascii_lowercase().as_str() {
                "rest" | "api" => Some(crate::ext::WorkbenchView::RestClient),
                "sqlite" | "db" => Some(crate::ext::WorkbenchView::Sqlite),
                "docker_logs" | "logs" => Some(crate::ext::WorkbenchView::DockerLogs),
                "docker_inspect" | "inspect" => Some(crate::ext::WorkbenchView::DockerInspect),
                "gitlens_compare" | "compare" => {
                    let root = app.cwd();
                    app.ext.gitlens.compare_base = "HEAD~4".into();
                    app.ext.gitlens.compare_head = "HEAD".into();
                    app.ext
                        .gitlens
                        .request_compare(root, "HEAD~4".into(), "HEAD".into());
                    Some(crate::ext::WorkbenchView::GitLensCompare)
                }
                _ => None,
            };
            app.ext.active_workbench = view;
        }
        if std::env::var_os("OXIDE_AGENT_MAX").is_some() {
            app.toggle_agent_maximized();
        }
        if let Ok(popup_env) = std::env::var("OXIDE_AGENT_POPUP") {
            app.agent.ui.open_popup = match popup_env.trim().to_ascii_lowercase().as_str() {
                "agent" => Some(crate::acp::ComposerPopup::Agent),
                "mode" => Some(crate::acp::ComposerPopup::Mode),
                "model" => Some(crate::acp::ComposerPopup::Model),
                "context" => {
                    if app.file_list.is_empty() {
                        app.refresh_file_list();
                    }
                    Some(crate::acp::ComposerPopup::Context)
                }
                "more" => Some(crate::acp::ComposerPopup::More),
                _ => None,
            };
        }
        if let Ok(dlg_env) = std::env::var("OXIDE_AGENT_DIALOG") {
            match dlg_env.trim().to_ascii_lowercase().as_str() {
                "custom" => {
                    app.agent.ui.custom_dialog = Some(crate::acp::CustomDialog {
                        title: "Error log".into(),
                        text: [
                            "error[E0308]: mismatched types",
                            "  --> src/client.rs:42:12",
                            "   |",
                            "42 |     return Ok(resp.body);",
                            "   |            ^^^^^^^^^^^^^ expected Result<String, Error>",
                            "note: retry backoff expects transient 503 responses only",
                        ]
                        .join("\n"),
                        editing: None,
                    });
                }
                "settings" => app.agent.ui.settings_open = true,
                "log" => app.agent.ui.log_open = true,
                _ => {}
            }
        }

        crate::fonts::install(&cc.egui_ctx, &app.font_prefs);
        app.applied_fonts = Some(app.font_prefs.install_key());
        theme::apply(
            &cc.egui_ctx,
            &app.theme,
            app.font_size,
            app.layout.is_elevated(),
        );
        app.applied_style = Some((
            app.theme_kind,
            app.font_size.to_bits(),
            app.extension_theme.clone(),
            app.layout,
            app.font_prefs.syntax_key(),
        ));
        app.started = Instant::now();
        app
    }

    // ---------- workspace / file actions ----------

    pub fn cwd(&self) -> PathBuf {
        self.workspace
            .as_ref()
            .map(|w| w.root.clone())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
    }

    /// Workspace folder display name (for the title bar / command center).
    pub fn workspace_name(&self) -> String {
        if self.workspace.is_none() {
            return "No Folder Open".into();
        }
        self.cwd()
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.cwd().to_string_lossy().into_owned())
    }

    pub fn open_folder(&mut self, path: &Path) {
        if self
            .workspace
            .as_ref()
            .is_some_and(|w| !w.dirty_paths().is_empty())
        {
            self.unsaved_action = Some(UnsavedAction::OpenFolder(path.to_path_buf()));
            return;
        }
        self.open_folder_unchecked(path);
    }

    fn open_folder_unchecked(&mut self, path: &Path) {
        match Workspace::open_folder(path) {
            Ok(ws) => {
                self.reset_workspace(Some(ws));
                self.remember_path(&self.cwd());
                self.status(format!("Opened {}", self.cwd().display()));
            }
            Err(e) => self.status(format!("Cannot open folder: {e}")),
        }
    }

    fn close_folder(&mut self) {
        if self
            .workspace
            .as_ref()
            .is_some_and(|ws| !ws.dirty_paths().is_empty())
        {
            self.unsaved_action = Some(UnsavedAction::CloseFolder);
        } else {
            self.finish_unsaved_action(UnsavedAction::CloseFolder);
        }
    }

    fn reset_workspace(&mut self, workspace: Option<Workspace>) {
        self.workspace = workspace;
        let root = self.cwd();
        self.terminal.set_cwd(root.clone());
        self.pty.set_cwd(root.clone());
        self.agent.set_cwd(root.clone());
        self.ext.on_workspace_changed();
        if self.workspace.is_some() {
            self.git.reset(root.clone());
            self.local_history =
                crate::local_history::LocalHistory::open(Self::timeline_dir(&root));
        } else {
            self.git = GitState::new(self.ctx.clone());
            self.local_history = crate::local_history::LocalHistory::in_memory();
        }
        self.patch_ui = crate::ui_patch::PatchModalState::default();
        self.last_edit_at = None;
        self.idle_snap_revs.clear();
        self.git_diff = None;
        self.commit_diff_meta = None;
        self.git_index.clear();
        self.git_index_pending.clear();
        self.index_active = None;
        self.gutter_source = None;
        self.gutter_marks = None;
        self.symbol_cache = None;
        self.highlight_cache = crate::highlight::HighlightCache::default();
        self.preview.clear();
        self.search_cancel.store(true, Ordering::Relaxed);
        self.search_rx = None;
        self.search_running = false;
        self.search_results = None;
        self.file_list_rx = None;
        self.file_list.clear();
        self.confirm_discard = None;

        self.refresh_file_list();
        let old_tabs = std::mem::take(&mut self.tabs);
        self.ctx.memory_mut(|m| {
            for p in &old_tabs {
                m.data
                    .remove::<egui::widgets::text_edit::TextEditState>(egui::Id::new((
                        "source-editor",
                        p,
                    )));
            }
        });
        self.preview_tab = None;
        self.group_locked = false;
        self.show_opened_editors = false;
        self.gitlens_commit = None;
        self.active = None;
        self.editor_for = None;
        self.expanded_dirs.clear();
        self.explorer_edit = None;
        self.git_branch = None;
        self.git_branch_at = Instant::now() - std::time::Duration::from_secs(60);
        self.find = Default::default();
        self.editor_text.clear();
        self.pending_goto = None;
        self.pending_selection = None;
        self.pending_col = None;
        self.confirm_delete = None;
        self.replace_confirm = None;
        self.pending_snippet = None;
        self.cursor = (1, 1);
        self.diagnostics.clear();
        self.build_diagnostics.clear();
        self.lsp.shutdown_all();
        self.intellisense = Default::default();
        self.diag_rx = None;
        self.diag_busy = false;
        self.blame = None;
    }

    /// After a git command rewrote files: refresh every open buffer that has
    /// no unsaved edits. Buffers with edits keep them.
    pub fn reload_from_disk(&mut self) {
        let Some(ws) = self.workspace.as_mut() else {
            return;
        };
        let changed = ws.reload_clean();
        if let Some(active) = self.active.clone() {
            if changed.contains(&active) {
                if let Some(b) = ws.get(&active) {
                    self.editor_text = b.text();
                    self.editor_for = Some(active);
                }
            }
        }
    }

    /// Reload specific paths (relative to the repository root) from disk.
    fn reload_paths(&mut self, rels: &[PathBuf]) {
        let root = self.git.snapshot.as_ref().map(|s| s.root.clone());
        for rel in rels {
            let abs = root
                .as_ref()
                .map(|r| r.join(rel))
                .unwrap_or_else(|| rel.clone());
            if let (Some(ws), Ok(text)) = (self.workspace.as_mut(), std::fs::read_to_string(&abs)) {
                if let Some(buf) = ws.get_mut(&abs) {
                    buf.set_text(&text);
                    buf.mark_saved();
                }
                if self.active.as_ref() == Some(&abs) {
                    self.editor_text = text;
                    self.editor_for = Some(abs);
                }
            }
        }
    }

    /// Show the diff for `rel` again after a stage/unstage changed it: the
    /// same side while it still has changes, else the other side, else close.
    fn follow_diff(&mut self, snap: &crate::git::GitSnapshot, rel: &Path, staged: bool) {
        let entry = snap.entries.iter().find(|e| e.path == rel).cloned();
        let has = |e: &crate::git::GitEntry, staged: bool| {
            if staged {
                e.is_staged()
            } else {
                e.is_unstaged() || e.is_untracked()
            }
        };
        match entry {
            Some(e) if has(&e, staged) => {
                self.git
                    .request_diff(&snap.root, &e, staged, snap.head.is_some())
            }
            Some(e) if has(&e, !staged) => {
                self.git
                    .request_diff(&snap.root, &e, !staged, snap.head.is_some())
            }
            _ => {
                self.git_diff = None;
                self.git.cancel_diff();
                self.status("No changes left in this file.".into());
            }
        }
    }

    pub fn toggle_bookmark_at_cursor(&mut self) {
        let Some(active) = self.active.clone() else {
            return;
        };
        let line = self.cursor.0.max(1);
        let preview = self
            .editor_text
            .lines()
            .nth(line.saturating_sub(1))
            .unwrap_or("")
            .to_string();
        let added = self.ext.todos.toggle_bookmark(active, line, preview);
        self.save_config();
        self.status(if added {
            format!("Bookmarked line {line}")
        } else {
            format!("Removed bookmark at line {line}")
        });
    }

    pub fn jump_next_bookmark(&mut self) {
        let target = self
            .ext
            .todos
            .next_bookmark(self.active.as_deref(), self.cursor.0)
            .map(|b| (b.path.clone(), b.line));
        if let Some((path, line)) = target {
            self.goto_location_col(&path, line, 1);
        } else {
            self.status("No bookmarks saved yet (Ctrl+Alt+K to add one)".into());
        }
    }

    pub fn open_file(&mut self, path: &Path) {
        self.agent_maximized = false;
        self.terminal_tab_active = false;
        self.pty.unfocus();
        self.ext.active_workbench = None;
        self.git_diff = None;
        self.commit_diff_meta = None;
        self.git.cancel_diff();
        let path = self.canonical_tab_path(path);
        if self.preview_tab.as_ref() == Some(&path) {
            self.preview_tab = None;
        }
        if self.workspace.is_none() {
            if let Some(parent) = path.parent() {
                self.open_folder(parent);
            }
        }
        let Some(root) = self.workspace.as_ref().map(|w| w.root.clone()) else {
            return;
        };
        if self.preview.wants_preview(&path) {
            if !self.tabs.contains(&path) {
                self.tabs.push(path.clone());
            }
            self.remember_path(&path);
            self.active = Some(path);
            self.editor_for = None;
            self.diff_mode = false;
            return;
        }
        let rel = path
            .strip_prefix(&root)
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|_| path.clone());
        if self
            .workspace
            .as_mut()
            .is_some_and(|ws| ws.buffer(&rel).is_ok())
        {
            if let Some(text) = self
                .workspace
                .as_ref()
                .and_then(|ws| ws.get(&path))
                .map(|b| b.text())
            {
                self.local_history.note_baseline(&rel, &text);
            }
            if !self.tabs.contains(&path) {
                self.tabs.push(path.clone());
            }
            self.remember_path(&path);
            self.active = Some(path);
            self.editor_for = None;
            self.diff_mode = false;
        } else {
            let display = rel.to_string_lossy().into_owned();
            self.status(format!("Cannot read {display}"));
        }
    }

    /// Open a file as a reusable preview tab when Preview Editors is enabled
    /// (unless the group is locked or the tab is already open).
    pub fn open_preview(&mut self, path: &Path) {
        let canon = self.canonical_tab_path(path);
        if !self.preview_editors || self.group_locked || self.tabs.contains(&canon) {
            self.open_file(&canon);
            return;
        }
        let prev = self.preview_tab.clone();
        self.open_file(&canon);
        if self.active.as_ref() != Some(&canon) {
            return;
        }
        if let Some(old) = prev {
            let dirty = self
                .workspace
                .as_ref()
                .and_then(|w| w.get(&old))
                .is_some_and(|b| b.is_dirty());
            if old != canon && !dirty {
                if let Some(pos) = self.tabs.iter().position(|t| t == &old) {
                    self.tabs.remove(pos);
                    if let Some(ws) = &mut self.workspace {
                        let rel = PathBuf::from(ws.rel_path(&old));
                        ws.close_buffer(&old);
                        self.git_index.remove(&old);
                        self.local_history.forget_baseline(&rel);
                    }
                    self.ctx.memory_mut(|m| {
                        m.data
                            .remove::<egui::widgets::text_edit::TextEditState>(egui::Id::new((
                                "source-editor",
                                &old,
                            )));
                    });
                    if let Some(new_pos) = self.tabs.iter().position(|t| t == &canon) {
                        let p = self.tabs.remove(new_pos);
                        self.tabs.insert(pos.min(self.tabs.len()), p);
                    }
                }
            }
        }
        self.preview_tab = Some(canon);
    }

    pub fn pin_tab(&mut self, path: &Path) {
        if self.preview_tab.as_deref() == Some(path) {
            self.preview_tab = None;
        }
    }

    fn canonical_tab_path(&self, path: &Path) -> PathBuf {
        if path.is_absolute() {
            return path.to_path_buf();
        }
        if let Some(ws) = self.workspace.as_ref() {
            return ws.root.join(path);
        }
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }

    pub fn active_language(&self) -> Language {
        self.active
            .as_ref()
            .map(|p| Language::from_path(&p.to_string_lossy()))
            .unwrap_or(Language::Plain)
    }

    pub fn active_symbols(&mut self) -> OutlineSymbols {
        let Some(active) = &self.active else {
            return Arc::default();
        };
        let Some(buffer) = self.workspace.as_ref().and_then(|w| w.get(active)) else {
            return Arc::default();
        };
        if !self
            .symbol_cache
            .as_ref()
            .is_some_and(|(path, revision, _)| path == active && *revision == buffer.revision())
        {
            self.symbol_cache = Some((
                active.clone(),
                buffer.revision(),
                crate::highlight::symbols(&buffer.text(), self.active_language()).into(),
            ));
        }
        self.symbol_cache.as_ref().unwrap().2.clone()
    }

    pub fn save_active(&mut self) {
        let Some(active) = self.active.clone() else {
            return;
        };
        if self
            .workspace
            .as_ref()
            .and_then(|w| w.get(&active))
            .is_none()
        {
            self.status("This is a read-only file preview. Open in System App to edit it.".into());
            return;
        }
        if self.editor_for.as_ref() == Some(&active) {
            if let Some(ws) = self.workspace.as_mut() {
                if let Some(buf) = ws.get_mut(&active) {
                    buf.set_text(&self.editor_text);
                }
            }
        }
        let result = self.workspace.as_mut().map(|ws| ws.save(&active));
        match result {
            Some(Ok(())) => {
                let rel = self
                    .workspace
                    .as_ref()
                    .map(|w| w.rel_path(&active))
                    .unwrap_or_default();
                self.status(format!("Saved {rel}"));
                let text = self.editor_text.clone();
                if let Some(rev) = self
                    .workspace
                    .as_ref()
                    .and_then(|w| w.get(&active))
                    .map(|b| b.revision())
                {
                    self.local_history.record_edit(
                        Path::new(&rel),
                        &text,
                        crate::local_history::SnapshotKind::Save,
                    );
                    self.idle_snap_revs.insert(active.clone(), rev);
                }
                self.last_edit_at = None;
                self.lsp.did_save(&active, &text);
                let lang = Language::from_path(&active.to_string_lossy());
                if self.format_on_save && lang == Language::Rust {
                    self.run_rustfmt(&active);
                }
                if self.check_on_save {
                    self.refresh_diagnostics(false);
                }
            }
            Some(Err(e)) => self.status(format!("Save failed: {e}")),
            None => {}
        }
    }

    pub fn format_json(&mut self, compact: bool) {
        let Some(active) = &self.active else {
            return;
        };
        let Some(buffer) = self.workspace.as_ref().and_then(|w| w.get(active)) else {
            return;
        };
        let text = if self.editor_for.as_ref() == Some(active) {
            self.editor_text.clone()
        } else {
            buffer.text()
        };
        match crate::json_view::format(&text, self.tab_size, compact) {
            Ok(formatted) => {
                if let Some(buffer) = self.workspace.as_mut().and_then(|w| w.get_mut(active)) {
                    buffer.set_text(&formatted);
                }
                self.editor_text = formatted;
                self.editor_for = Some(active.clone());
                self.status(
                    if compact {
                        "JSON minified"
                    } else {
                        "JSON formatted"
                    }
                    .into(),
                );
            }
            Err(error) => self.status(format!("JSON formatting failed: {error}")),
        }
    }

    pub fn format_document(&mut self) {
        if self.active_language() == Language::Json {
            self.format_json(false);
            return;
        }
        if self.active_language() != Language::Rust {
            let Some(active) = self.active.clone() else {
                return;
            };
            let revision = self
                .workspace
                .as_ref()
                .and_then(|w| w.get(&active))
                .map(|b| b.revision())
                .unwrap_or(0);
            if let Some(root) = self.workspace.as_ref().map(|w| w.root.clone()) {
                let text = &self.editor_text;
                self.lsp
                    .sync(&active, &root, revision, &|| text.clone(), true);
            }
            if self.lsp.can_format(&active) && self.lsp.format(&active, self.tab_size, revision) {
                self.status("Formatting…".into());
            } else {
                let hint = self
                    .lsp
                    .status(&active)
                    .map(|s| s.detail)
                    .unwrap_or_else(|| "No formatter is available for this language.".into());
                self.status(format!("Cannot format: {hint}"));
            }
            return;
        }
        let Some(active) = self.active.clone() else {
            return;
        };
        let text = self
            .workspace
            .as_ref()
            .and_then(|w| w.get(&active))
            .map(|b| b.text())
            .unwrap_or_default();
        let result = (|| -> std::io::Result<String> {
            use std::io::Write;
            use std::process::{Command, Stdio};
            let mut child = Command::new("rustfmt")
                .args(["--edition", "2021", "--emit", "stdout"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;
            let mut stdin = child.stdin.take().expect("piped stdin");
            let writer = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
            let output = child.wait_with_output()?;
            writer
                .join()
                .map_err(|_| std::io::Error::other("Formatter input worker stopped"))??;
            if !output.status.success() {
                return Err(std::io::Error::other(
                    String::from_utf8_lossy(&output.stderr).to_string(),
                ));
            }
            String::from_utf8(output.stdout).map_err(std::io::Error::other)
        })();
        match result {
            Ok(text) => {
                if let Some(buffer) = self.workspace.as_mut().and_then(|w| w.get_mut(&active)) {
                    buffer.set_text(&text);
                }
                self.editor_text = text.clone();
                self.editor_for = Some(active.clone());
                let rel = self
                    .workspace
                    .as_ref()
                    .map(|w| w.rel_path(&active))
                    .unwrap_or_default();
                self.local_history.record_edit(
                    Path::new(&rel),
                    &text,
                    crate::local_history::SnapshotKind::Save,
                );
                self.status("Document formatted with rustfmt".into());
            }
            Err(error) => self.status(format!("Formatting failed: {error}")),
        }
    }

    pub fn save_all(&mut self) {
        if self.editor_for.as_ref() == self.active.as_ref() {
            if let (Some(ws), Some(active)) = (self.workspace.as_mut(), self.active.clone()) {
                if let Some(buf) = ws.get_mut(&active) {
                    buf.set_text(&self.editor_text);
                }
            }
        }
        let dirty_after: Vec<(PathBuf, String, u64)> = self
            .workspace
            .as_ref()
            .map(|ws| {
                ws.dirty_paths()
                    .into_iter()
                    .filter_map(|p| {
                        let b = ws.get(&p)?;
                        Some((PathBuf::from(ws.rel_path(&p)), b.text(), b.revision()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(ws) = self.workspace.as_mut() {
            match ws.save_all() {
                Ok(n) => {
                    for (rel, text, _) in dirty_after {
                        self.local_history.record_edit(
                            &rel,
                            &text,
                            crate::local_history::SnapshotKind::Save,
                        );
                    }
                    self.last_edit_at = None;
                    self.status(format!("Saved {n} file(s)"));
                }
                Err(e) => self.status(format!("Save all failed: {e}")),
            }
        }
    }

    pub fn close_tab(&mut self, path: &Path) {
        self.request_close_tabs(vec![path.to_path_buf()]);
    }

    pub fn close_others(&mut self, keep: &Path) {
        if self.group_locked {
            self.status("Editor group is locked — unlock from the ⋯ menu.".into());
            return;
        }
        self.request_close_tabs(self.tabs.iter().filter(|p| *p != keep).cloned().collect());
    }

    pub fn close_to_right(&mut self, path: &Path) {
        if self.group_locked {
            self.status("Editor group is locked — unlock from the ⋯ menu.".into());
            return;
        }
        if let Some(i) = self.tabs.iter().position(|t| t == path) {
            self.request_close_tabs(self.tabs[i + 1..].to_vec());
        }
    }

    pub fn close_all(&mut self) {
        if self.group_locked {
            self.status("Editor group is locked — unlock from the ⋯ menu.".into());
            return;
        }
        self.terminal_tab_open = false;
        self.terminal_tab_active = false;
        self.pty.unfocus();
        self.request_close_tabs(self.tabs.clone());
    }

    fn request_close_tabs(&mut self, paths: Vec<PathBuf>) {
        if self
            .workspace
            .as_ref()
            .is_some_and(|w| paths.iter().any(|p| w.get(p).is_some_and(|b| b.is_dirty())))
        {
            self.unsaved_action = Some(UnsavedAction::CloseTabs(paths));
        } else {
            self.finish_unsaved_action(UnsavedAction::CloseTabs(paths));
        }
    }

    fn finish_unsaved_action(&mut self, action: UnsavedAction) {
        match action {
            UnsavedAction::CloseTabs(paths) => {
                self.tabs.retain(|p| !paths.contains(p));
                if self.preview_tab.as_ref().is_some_and(|p| paths.contains(p)) {
                    self.preview_tab = None;
                }
                if let Some(ws) = &mut self.workspace {
                    for path in &paths {
                        let rel = PathBuf::from(ws.rel_path(path));
                        ws.close_buffer(path);
                        self.git_index.remove(path);
                        self.local_history.forget_baseline(&rel);
                    }
                }
                self.ctx.memory_mut(|m| {
                    for path in &paths {
                        m.data
                            .remove::<egui::widgets::text_edit::TextEditState>(egui::Id::new((
                                "source-editor",
                                path,
                            )));
                    }
                });
                if self.active.as_ref().is_some_and(|p| !self.tabs.contains(p)) {
                    self.active = self.tabs.last().cloned();
                    self.editor_for = None;
                    self.editor_text.clear();
                    self.highlight_cache = crate::highlight::HighlightCache::default();
                    self.symbol_cache = None;
                }
            }
            UnsavedAction::OpenFolder(path) => self.open_folder_unchecked(&path),
            UnsavedAction::CloseFolder => {
                self.reset_workspace(None);
                self.activity = Activity::Explorer;
                self.sidebar_open = true;
                self.save_config();
            }
            UnsavedAction::Quit => {
                self.quit_confirmed = true;
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    pub fn close_saved(&mut self) {
        if self.group_locked {
            self.status("Editor group is locked — unlock from the ⋯ menu.".into());
            return;
        }
        let paths = self
            .tabs
            .iter()
            .filter(|p| {
                !self
                    .workspace
                    .as_ref()
                    .and_then(|w| w.get(p))
                    .is_some_and(|b| b.is_dirty())
            })
            .cloned()
            .collect();
        self.request_close_tabs(paths);
    }

    fn run_rustfmt(&mut self, file: &Path) {
        let (ok, _) = Terminal::run_blocking(
            "rustfmt",
            &["--edition", "2021", &file.to_string_lossy()],
            &self.cwd(),
        );
        if ok {
            if let Some(ws) = self.workspace.as_mut() {
                if let Ok(text) = std::fs::read_to_string(file) {
                    if let Some(buf) = ws.get_mut(file) {
                        buf.set_text(&text);
                        buf.mark_saved();
                    }
                    if self.active.as_ref() == Some(&file.to_path_buf()) {
                        self.editor_text = text;
                    }
                }
            }
        }
    }

    // ---------- explorer ----------

    /// Directory that explorer "New File/Folder" actions target: the folder
    /// containing the active file, else the workspace root.
    pub fn explorer_target_dir(&self) -> PathBuf {
        if let (Some(ws), Some(active)) = (&self.workspace, &self.active) {
            if let Some(parent) = active.parent() {
                if parent.starts_with(&ws.root) {
                    return parent.to_path_buf();
                }
            }
        }
        self.cwd()
    }

    pub fn commit_explorer_edit(&mut self) {
        let Some(edit) = self.explorer_edit.take() else {
            return;
        };
        let name = edit.text.trim().to_string();
        if name.is_empty() {
            return;
        }
        let Some(ws) = self.workspace.as_mut() else {
            return;
        };
        match edit.kind {
            ExplorerEditKind::NewFile => match ws.new_file(&edit.target, &name) {
                Ok(path) => {
                    self.open_file(&path);
                    self.status(format!("Created {name}"));
                }
                Err(e) => {
                    self.status(format!("Cannot create file: {e}"));
                    self.explorer_edit = Some(edit);
                }
            },
            ExplorerEditKind::NewFolder => match ws.new_folder(&edit.target, &name) {
                Ok(path) => {
                    self.expanded_dirs.insert(path);
                    self.status(format!("Created {name}"));
                }
                Err(e) => {
                    self.status(format!("Cannot create folder: {e}"));
                    self.explorer_edit = Some(edit);
                }
            },
            ExplorerEditKind::Rename => {
                let to = edit
                    .target
                    .parent()
                    .map(|p| p.join(&name))
                    .unwrap_or_else(|| PathBuf::from(&name));
                if to == edit.target {
                    return;
                }
                match ws.rename(&edit.target, &to) {
                    Ok(()) => {
                        self.remap_open_paths(&edit.target, &to);
                        self.status(format!("Renamed to {name}"));
                    }
                    Err(e) => {
                        self.status(format!("Cannot rename: {e}"));
                        self.explorer_edit = Some(edit);
                    }
                }
            }
        }
    }

    /// Update tabs/active/editor paths after a file or folder rename.
    fn remap_open_paths(&mut self, from: &Path, to: &Path) {
        let remap = |p: &PathBuf| -> PathBuf {
            p.strip_prefix(from)
                .map(|s| to.join(s))
                .unwrap_or_else(|_| p.clone())
        };
        for t in &mut self.tabs {
            *t = remap(t);
        }
        self.active = self.active.as_ref().map(&remap);
        self.editor_for = self.editor_for.as_ref().map(&remap);
        if let Some((p, _, _)) = &mut self.blame {
            *p = remap(p);
        }
        for d in self.expanded_dirs.clone() {
            self.expanded_dirs.remove(&d);
            self.expanded_dirs.insert(remap(&d));
        }
    }

    // ---------- cargo tasks ----------

    pub fn run_cargo(&mut self, task: &str) {
        let cwd = self.cwd();
        self.show_panel(BottomTab::Output);
        match task {
            "check" => {
                self.terminal
                    .run_program("cargo", &["check", "--message-format=short"], &cwd);
                self.refresh_diagnostics(false);
            }
            "clippy" => {
                self.terminal
                    .run_program("cargo", &["clippy", "--message-format=short"], &cwd);
                self.refresh_diagnostics(true);
            }
            "test" => {
                self.terminal.run_program("cargo", &["test"], &cwd);
            }
            "run" => {
                self.terminal.run_program("cargo", &["run"], &cwd);
            }
            "build" => {
                self.terminal.run_program("cargo", &["build"], &cwd);
            }
            "fmt" => {
                self.terminal.run_program("cargo", &["fmt", "--all"], &cwd);
            }
            _ => {}
        }
    }

    pub fn refresh_diagnostics(&mut self, clippy: bool) {
        if self.diag_busy {
            return;
        }
        let cwd = self.cwd();
        let (tx, rx) = std::sync::mpsc::channel();
        self.diag_rx = Some(rx);
        self.diag_busy = true;
        std::thread::spawn(move || {
            let args: &[&str] = if clippy {
                &["clippy", "--message-format=json", "--quiet"]
            } else {
                &["check", "--message-format=json", "--quiet"]
            };
            let (_, text) = Terminal::run_blocking("cargo", args, &cwd);
            let mut diags = diagnostics::parse_cargo_json(&text);
            if diags.is_empty() {
                diags = diagnostics::parse_human(&text);
            }
            let _ = tx.send(diags);
        });
    }

    pub fn poll_diagnostics(&mut self) {
        if let Some(rx) = self.diag_rx.take() {
            match rx.try_recv() {
                Ok(diags) => {
                    if !diags.is_empty() {
                        self.build_diagnostics = diags;
                        self.merge_diagnostics();
                    }
                    self.diag_busy = false;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => self.diag_rx = Some(rx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.diag_busy = false,
            }
        }
    }

    /// Problems = compiler output + language server diagnostics.
    pub fn merge_diagnostics(&mut self) {
        let mut all = self.build_diagnostics.clone();
        let root = self.workspace.as_ref().map(|w| w.root.clone());
        let mut paths: Vec<&PathBuf> = self.lsp.diagnostics.keys().collect();
        paths.sort();
        for path in paths {
            let file = match &root {
                Some(root) => path
                    .strip_prefix(root)
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| path.to_string_lossy().into_owned()),
                None => path.to_string_lossy().into_owned(),
            };
            for d in &self.lsp.diagnostics[path] {
                let severity = match d.severity {
                    1 => Severity::Error,
                    2 => Severity::Warning,
                    _ => Severity::Info,
                };
                let duplicate = all.iter().any(|b| {
                    b.file == file && b.line == d.start.0 as usize + 1 && b.message == d.message
                });
                if !duplicate {
                    all.push(Diagnostic {
                        file: file.clone(),
                        line: d.start.0 as usize + 1,
                        col: d.start.1 as usize + 1,
                        message: d.message.clone(),
                        severity,
                        code: d.code.clone(),
                        source: d.source.clone(),
                    });
                }
            }
        }
        self.diagnostics = all;
    }

    /// Palette helpers: open with a seeded query ("", ">", ":", "@", or a
    /// file name).
    pub fn open_palette(&mut self, query: &str) {
        self.palette_open = true;
        self.palette_query = query.to_string();
        self.palette_selected = 0;
    }

    /// goto_location with a column; column is in *characters*.
    pub fn goto_location_col(&mut self, path: &Path, line: usize, col: usize) {
        self.pending_col = Some(col.max(1));
        self.goto_location(path, line);
    }

    /// Kick an async workspace search (generation-tagged; stale results
    /// are ignored). Buffers are snapshotted so unsaved edits count.
    pub fn run_search(&mut self) {
        let Some(ws) = &self.workspace else { return };
        self.search_gen += 1;
        let gen = self.search_gen;
        let (tx, rx) = std::sync::mpsc::channel();
        self.search_rx = Some(rx);
        self.search_running = true;
        let root = ws.root.clone();
        let opts = self.search_opts.clone();
        self.search_cancel.store(true, Ordering::Relaxed);
        self.search_cancel = Arc::new(AtomicBool::new(false));
        let cancelled = self.search_cancel.clone();
        let ctx = self.ctx.clone();
        // Every cached buffer, not only open tabs — a replaced file
        // must stay searchable/editable even untabbed.
        let buffers: Vec<(PathBuf, String)> = ws.buffer_snapshots();
        std::thread::spawn(move || {
            let _ = tx.send((
                gen,
                crate::search::search_cancellable(&root, &opts, &buffers, &cancelled),
            ));
            ctx.request_repaint();
        });
    }

    /// Background workspace file list for quick-open.
    pub fn refresh_file_list(&mut self) {
        if self.file_list_rx.is_some() {
            return;
        }
        let Some(ws) = &self.workspace else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        self.file_list_rx = Some(rx);
        let root = ws.root.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let mut w = ignore::WalkBuilder::new(&root);
            w.follow_links(false)
                .hidden(false)
                .git_ignore(true)
                .git_exclude(true)
                .ignore(true)
                .filter_entry(|e| {
                    !matches!(
                        e.file_name().to_str(),
                        Some(
                            ".git"
                                | "node_modules"
                                | "target"
                                | ".venv"
                                | "__pycache__"
                                | ".next"
                                | "dist"
                        )
                    )
                });
            let mut v = Vec::new();
            const MAX_FILE_LIST: usize = 50_000;
            for e in w.build().flatten() {
                if v.len() >= MAX_FILE_LIST {
                    break;
                }
                if e.path().is_file() {
                    if let Ok(r) = e.path().strip_prefix(&root) {
                        v.push(r.to_path_buf());
                    }
                }
            }
            let _ = tx.send(v);
            ctx.request_repaint();
        });
    }

    pub fn goto_location(&mut self, path: &Path, line: usize) {
        self.open_file(path);
        let path = self.canonical_tab_path(path);
        self.pending_goto = Some((path, line.max(1)));
    }

    // ---------- status + config ----------

    pub fn status(&mut self, msg: String) {
        self.status_msg = msg;
        self.status_until = Some(Instant::now() + std::time::Duration::from_secs(5));
    }

    /// Git branch of the workspace, refreshed at most every 2 seconds.
    pub fn git_branch_cached(&mut self) -> Option<String> {
        self.git
            .snapshot
            .as_ref()
            .map(|s| s.branch.clone())
            .or_else(|| self.git_branch.clone())
    }

    fn config_path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("OXIDE_CONFIG_DIR") {
            return Some(PathBuf::from(path).join("config.json"));
        }
        // Unit tests open folders too; they must never touch the user's file.
        if cfg!(test) {
            return None;
        }
        #[cfg(target_os = "macos")]
        let base = std::env::var("HOME")
            .ok()
            .map(|h| PathBuf::from(h).join("Library/Application Support"))?;
        #[cfg(target_os = "windows")]
        let base = std::env::var("APPDATA").ok().map(PathBuf::from)?;
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("oxide-code").join("config.json"))
    }

    fn timeline_dir(workspace_root: &Path) -> Option<PathBuf> {
        let base = Self::config_path()?.parent()?.to_path_buf();
        Some(crate::local_history::LocalHistory::workspace_dir(
            &base,
            workspace_root,
        ))
    }

    fn load_config(&mut self) -> Option<PathBuf> {
        let text = std::fs::read_to_string(Self::config_path()?).ok()?;
        let cfg: SavedConfig = serde_json::from_str(&text).ok()?;
        if let Some(name) = cfg.theme {
            if let Some((_, kind)) = ThemeKind::all().iter().find(|(n, _)| *n == name) {
                self.theme_kind = *kind;
            }
        }
        if let Some(f) = cfg.font_size {
            self.font_size = f.clamp(9.0, 24.0);
        }
        if let Some(mut fonts) = cfg.fonts {
            fonts.clamp();
            self.font_prefs = fonts;
        }
        if let Some(t) = cfg.tab_size {
            self.tab_size = t.clamp(2, 8);
        }
        if let Some(f) = cfg.format_on_save {
            self.format_on_save = f;
        }
        if let Some(value) = cfg.check_on_save {
            self.check_on_save = value;
        }
        if let Some(value) = cfg.minimap_enabled {
            self.minimap_enabled = value;
        }
        if let Some(value) = cfg.gitlens_blame {
            self.gitlens_blame = value;
        }
        if let Some(value) = cfg.preview_editors {
            self.preview_editors = value;
        }
        if let Some(layout) = cfg
            .layout
            .as_deref()
            .and_then(crate::studio::UiLayout::parse)
        {
            self.layout = layout;
        }
        if let Some(mode) = cfg
            .studio_terminal_mode
            .as_deref()
            .and_then(crate::studio::StudioTerminalMode::parse)
        {
            self.studio_terminal_mode = mode;
        }
        if let Some(value) = cfg.inspector_open {
            self.inspector_open = value;
        }
        if let Some(value) = cfg.agent_open {
            self.agent_open = value;
        }
        if let Some(agent_cfg) = cfg.agent {
            self.agent.settings = agent_cfg;
            self.agent.refresh_detection();
        }
        if let Some(ext_cfg) = cfg.extensions_hub {
            self.ext.apply_settings(ext_cfg);
        }
        for path in cfg.extensions {
            match crate::extensions::load(&path) {
                Ok(extension) => self.extensions.push(extension),
                Err(error) => self.extension_error = Some(format!("{}: {error:#}", path.display())),
            }
        }
        self.extension_theme = cfg.extension_theme;
        self.recent = cfg.recent;
        cfg.last_folder
    }

    pub fn save_config(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let cfg = SavedConfig {
            theme: Some(self.theme_kind.name().to_string()),
            font_size: Some(self.font_size),
            fonts: Some(self.font_prefs.clone()),
            tab_size: Some(self.tab_size),
            format_on_save: Some(self.format_on_save),
            last_folder: self.workspace.as_ref().map(|ws| ws.root.clone()),
            recent: self.recent.clone(),
            extensions: self.extensions.iter().map(|e| e.path.clone()).collect(),
            extension_theme: self.extension_theme.clone(),
            check_on_save: Some(self.check_on_save),
            minimap_enabled: Some(self.minimap_enabled),
            gitlens_blame: Some(self.gitlens_blame),
            preview_editors: Some(self.preview_editors),
            layout: Some(self.layout.key().to_string()),
            studio_terminal_mode: Some(self.studio_terminal_mode.key().to_string()),
            inspector_open: Some(self.inspector_open),
            agent_open: Some(self.agent_open),
            agent: Some(self.agent.settings.clone()),
            extensions_hub: Some(self.ext.snapshot_settings()),
        };
        if let Ok(text) = serde_json::to_string_pretty(&cfg) {
            let _ = std::fs::write(path, text);
        }
    }

    fn ensure_style(&mut self, ctx: &egui::Context) {
        let font_key = self.font_prefs.install_key();
        let fonts_changed = self.applied_fonts.as_ref() != Some(&font_key);
        if fonts_changed {
            crate::fonts::install(ctx, &self.font_prefs);
            self.applied_fonts = Some(font_key);
            self.highlight_cache = crate::highlight::HighlightCache::default();
        }
        let key = (
            self.theme_kind,
            self.font_size.to_bits(),
            self.extension_theme.clone(),
            self.layout,
            self.font_prefs.syntax_key(),
        );
        if fonts_changed || self.applied_style.as_ref() != Some(&key) {
            self.theme = self.selected_theme_colors();
            theme::apply(ctx, &self.theme, self.font_size, self.layout.is_elevated());
            let blink = self.cursor_blink_enabled;
            ctx.all_styles_mut(|s| {
                s.visuals.text_cursor.blink = blink;
                s.visuals.text_cursor.on_duration = 0.55;
                s.visuals.text_cursor.off_duration = 0.55;
            });
            self.applied_style = Some(key);
        }
    }

    /// `"<file>[ ●] - <folder> - OxideCode"` — sent to the OS only on change.
    fn update_title(&mut self, ctx: &egui::Context) {
        let folder = self.workspace_name();
        let title = match self.active.clone() {
            Some(a) => {
                let name = a
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let dirty = self
                    .workspace
                    .as_ref()
                    .and_then(|w| w.get(&a))
                    .is_some_and(|b| b.is_dirty());
                format!(
                    "{name}{} - {folder} - OxideCode",
                    if dirty { " ●" } else { "" }
                )
            }
            None => format!("{folder} - OxideCode"),
        };
        if title != self.last_title {
            self.last_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }
}

/// Command palette entries: (category, title, shortcut).
const PALETTE_ITEMS: &[(&str, &str, &str)] = &[
    ("File", "New File…", "Ctrl+N"),
    ("File", "New Folder…", ""),
    ("File", "New Window", "Ctrl+Shift+N"),
    ("File", "New Rust Project…", ""),
    ("File", "Open File…", "Ctrl+O"),
    ("File", "Open Folder…", "Ctrl+K Ctrl+O"),
    ("File", "Save", "Ctrl+S"),
    ("File", "Save As…", "Ctrl+Shift+S"),
    ("File", "Save All", "Ctrl+K S"),
    ("File", "Close All Editors", "Ctrl+K W"),
    ("File", "Close Folder", "Ctrl+K F"),
    ("Cargo", "Cargo: Check", "Ctrl+Shift+B"),
    ("Cargo", "Cargo: Build", ""),
    ("Cargo", "Cargo: Run", ""),
    ("Cargo", "Cargo: Test", ""),
    ("Cargo", "Cargo: Clippy", ""),
    ("Cargo", "Format Document (rustfmt)", "Shift+Alt+F"),
    ("JSON", "JSON: Format Document", "Shift+Alt+F"),
    ("JSON", "JSON: Minify Document", ""),
    ("JSON", "JSON: Toggle Tree View", ""),
    ("Snippets", "Snippets: Insert Snippet…", ""),
    ("Editor", "Trigger Suggest", "Ctrl+Space"),
    ("Editor", "Go to Definition", "F12"),
    ("Editor", "Restart Language Server", ""),
    (
        "Extensions",
        "Extensions: Import Compatible Packages from VS Code",
        "",
    ),
    ("View", "Split Editor (Side-by-Side)", "Ctrl+\\"),
    ("View", "Toggle Minimap", ""),
    ("View", "Toggle Diff vs Saved", ""),
    ("View", "Git: Toggle Inline Blame", ""),
    ("Patch", "Patch: Surgical Timespan Un-Patch…", ""),
    ("Patch", "Patch: Rollback Last Surgical Un-Patch", ""),
    (
        "Theme",
        "Preferences: Color Theme -> VS Code Dark Modern",
        "",
    ),
    ("Preferences", "Preferences: Color Theme", ""),
    (
        "Extensions",
        "Extensions: Load VSIX or Extension Folder…",
        "",
    ),
    (
        "Theme",
        "Preferences: Color Theme -> VS Code Light Modern",
        "",
    ),
    ("Theme", "Preferences: Color Theme -> VS Code Dark+", ""),
    (
        "Theme",
        "Preferences: Color Theme -> VS Code Dark (Visual Studio)",
        "",
    ),
    ("Theme", "Preferences: Color Theme -> VS Code Light+", ""),
    (
        "Theme",
        "Preferences: Color Theme -> VS Code Light (Visual Studio)",
        "",
    ),
    (
        "Theme",
        "Preferences: Color Theme -> VS Code Dark High Contrast",
        "",
    ),
    (
        "Theme",
        "Preferences: Color Theme -> VS Code Light High Contrast",
        "",
    ),
    ("Theme", "Preferences: Color Theme -> One Dark Pro", ""),
    ("Theme", "Preferences: Color Theme -> Dracula", ""),
    (
        "Theme",
        "Preferences: Color Theme -> GitHub Dark Default",
        "",
    ),
    (
        "Theme",
        "Preferences: Color Theme -> GitHub Light Default",
        "",
    ),
    ("Theme", "Preferences: Color Theme -> Gruvbox Dark", ""),
    ("Theme", "Preferences: Color Theme -> Nord", ""),
    ("Theme", "Preferences: Color Theme -> Tokyo Night", ""),
    ("Theme", "Preferences: Color Theme -> Catppuccin Mocha", ""),
    ("Theme", "Preferences: Color Theme -> Monokai", ""),
    ("Theme", "Preferences: Color Theme -> Solarized Dark", ""),
    ("Theme", "Preferences: Color Theme -> Solarized Light", ""),
    ("Theme", "Preferences: Color Theme -> Oxide Carbon", ""),
    ("Theme", "Preferences: Color Theme -> Oxide Alabaster", ""),
    ("Theme", "Preferences: Color Theme -> Oxide Blueprint", ""),
    ("Theme", "Preferences: Color Theme -> Oxide Ember", ""),
    ("Theme", "Preferences: Color Theme -> Oxide Tide", ""),
    ("Theme", "Preferences: Color Theme -> Oxide Grove", ""),
    ("Theme", "Preferences: Color Theme -> Oxide Noir", ""),
    ("Theme", "Preferences: Color Theme -> Oxide Paper", ""),
    ("Theme", "Preferences: Color Theme -> Oxide Frost", ""),
    ("View", "View: Toggle Bracket Pair Colorization", ""),
    ("View", "View: Toggle Indent Guides", ""),
    ("View", "Editor: Reset Font Settings", ""),
    ("View", "View: Horizon Layout", ""),
    ("View", "View: Studio Layout", ""),
    ("View", "View: Classic Layout", ""),
    ("Terminal", "Terminal: Open in Editor Tab (Studio)", ""),
    ("Terminal", "Terminal: Dock to Bottom Panel (Studio)", ""),
    ("View", "View: Toggle Live Inspector", ""),
    ("Agent", "Agent: Toggle ACP Harness Panel", "Ctrl+Shift+A"),
    (
        "Agent",
        "Agent: Open Agent Window (Overlay)",
        "Ctrl+Shift+L",
    ),
    ("Agent", "Agent: New Chat Session", ""),
    ("Agent", "Agent: Switch to Claude", ""),
    ("Agent", "Agent: Switch to Antigravity", ""),
    ("Agent", "Agent: Switch to Codex", ""),
    ("Agent", "Agent: Switch to OpenCode", ""),
    ("Agent", "Agent: Switch to Devin CLI", ""),
    (
        "Extensions",
        "Extensions: Open Extensions Hub",
        "Ctrl+Shift+X",
    ),
    ("GitLens", "GitLens: Open GitLens Workbench", ""),
    ("GitLens", "GitLens: Toggle File Blame Gutter", ""),
    ("GitLens", "GitLens: Toggle Age Heatmap", ""),
    ("GitLens", "GitLens: Compare Branches / Refs…", ""),
    ("Docker", "Docker: Open Containers & Images", ""),
    ("Error Lens", "Error Lens: Toggle Inline Diagnostics", ""),
    ("REST Client", "REST Client: Open API Workbench", ""),
    ("REST Client", "REST Client: New HTTP Request", ""),
    ("TODOs", "TODO Tree: Scan Workspace Markers", ""),
    (
        "Bookmarks",
        "Bookmarks: Toggle Bookmark on Current Line",
        "Ctrl+Alt+K",
    ),
    ("Bookmarks", "Bookmarks: Jump to Next Bookmark", ""),
    ("Tasks", "Tasks & Ports: Open Project Tasks", ""),
    ("Tasks", "Tasks & Ports: Open Local Listening Ports", ""),
    ("Database", "SQLite: Open Database Explorer", ""),
];

impl OxideApp {
    fn run_palette_item(&mut self, title: &str) {
        if let Some(cmd) = crate::git_menu::palette_cmd(title) {
            crate::git_menu::run(self, cmd);
            return;
        }
        match title {
            "Snippets: Insert Snippet…" => self.show_snippets = true,
            "Trigger Suggest" => self.intellisense.completion_requested = true,
            "Go to Definition" => self.intellisense.definition_requested = true,
            "Restart Language Server" => self.restart_language_server(),
            "Extensions: Import Compatible Packages from VS Code" => {
                self.import_vscode_extensions()
            }
            "Extensions: Open Extensions Hub" => self.show_activity(Activity::Extensions),
            "GitLens: Open GitLens Workbench" => {
                self.ext.set_enabled(crate::ext::ExtensionId::GitLens, true);
                self.show_activity(Activity::GitLens);
            }
            "GitLens: Toggle File Blame Gutter" => {
                self.ext.set_enabled(crate::ext::ExtensionId::GitLens, true);
                self.ext.settings.gitlens.gutter_blame = !self.ext.settings.gitlens.gutter_blame;
                self.save_config();
            }
            "GitLens: Toggle Age Heatmap" => {
                self.ext.set_enabled(crate::ext::ExtensionId::GitLens, true);
                self.ext.settings.gitlens.heatmap = !self.ext.settings.gitlens.heatmap;
                self.save_config();
            }
            "GitLens: Compare Branches / Refs…" => {
                self.ext.set_enabled(crate::ext::ExtensionId::GitLens, true);
                self.ext.gitlens.tab = crate::ext::gitlens::GitLensTab::Compare;
                self.show_activity(Activity::GitLens);
                self.ext.active_workbench = Some(crate::ext::WorkbenchView::GitLensCompare);
            }
            "Docker: Open Containers & Images" => {
                self.ext.set_enabled(crate::ext::ExtensionId::Docker, true);
                self.show_activity(Activity::Docker);
            }
            "Error Lens: Toggle Inline Diagnostics" => {
                let on = !self.ext.is_enabled(crate::ext::ExtensionId::ErrorLens);
                self.ext.set_enabled(crate::ext::ExtensionId::ErrorLens, on);
                self.save_config();
                self.status(format!("Error Lens: {}", if on { "On" } else { "Off" }));
            }
            "REST Client: Open API Workbench" => {
                self.ext
                    .set_enabled(crate::ext::ExtensionId::RestClient, true);
                self.show_activity(Activity::RestClient);
                self.ext.active_workbench = Some(crate::ext::WorkbenchView::RestClient);
            }
            "REST Client: New HTTP Request" => {
                self.ext
                    .set_enabled(crate::ext::ExtensionId::RestClient, true);
                self.ext.rest.active = crate::ext::rest_client::HttpRequest::default();
                self.ext.rest.response = None;
                self.show_activity(Activity::RestClient);
                self.ext.active_workbench = Some(crate::ext::WorkbenchView::RestClient);
            }
            "TODO Tree: Scan Workspace Markers" => {
                self.ext
                    .set_enabled(crate::ext::ExtensionId::TodoBookmarks, true);
                self.ext.todos.tab = crate::ext::todo_bookmarks::TodoPanelTab::Todos;
                if let Some(root) = self.workspace.as_ref().map(|w| w.root.clone()) {
                    self.ext.todos.request_scan(root, true);
                }
                self.show_activity(Activity::Todos);
            }
            "Bookmarks: Toggle Bookmark on Current Line" => self.toggle_bookmark_at_cursor(),
            "Bookmarks: Jump to Next Bookmark" => self.jump_next_bookmark(),
            "Tasks & Ports: Open Project Tasks" => {
                self.ext
                    .set_enabled(crate::ext::ExtensionId::TasksPorts, true);
                self.ext.tasks.tab = crate::ext::tasks_ports::TasksTab::Tasks;
                self.show_activity(Activity::Tasks);
            }
            "Tasks & Ports: Open Local Listening Ports" => {
                self.ext
                    .set_enabled(crate::ext::ExtensionId::TasksPorts, true);
                self.ext.tasks.tab = crate::ext::tasks_ports::TasksTab::Ports;
                self.ext.tasks.refresh_ports(true);
                self.show_activity(Activity::Tasks);
            }
            "SQLite: Open Database Explorer" => {
                self.ext.set_enabled(crate::ext::ExtensionId::Sqlite, true);
                self.show_activity(Activity::Database);
                if self.ext.sqlite.active_db.is_some() {
                    self.ext.active_workbench = Some(crate::ext::WorkbenchView::Sqlite);
                }
            }
            "JSON: Format Document" => self.format_json(false),
            "JSON: Minify Document" => self.format_json(true),
            "JSON: Toggle Tree View" => self.json_view.tree = !self.json_view.tree,
            "Preferences: Color Theme" => {
                self.activity = Activity::Settings;
                self.sidebar_open = true;
            }
            "Extensions: Load VSIX or Extension Folder…" => {
                self.show_add_extension = true;
            }
            "Preferences: Color Theme -> VS Code Light Modern" => {
                self.select_theme(ThemeKind::LightModern)
            }
            "Preferences: Color Theme -> VS Code Dark+" => self.select_theme(ThemeKind::DarkPlus),
            "Preferences: Color Theme -> VS Code Light+" => self.select_theme(ThemeKind::LightPlus),
            "Preferences: Color Theme -> VS Code Dark High Contrast" => {
                self.select_theme(ThemeKind::HighContrastDark)
            }
            "Preferences: Color Theme -> VS Code Light High Contrast" => {
                self.select_theme(ThemeKind::HighContrastLight)
            }
            "Format Document (rustfmt)" => self.format_document(),
            "Cargo: Check" => self.run_cargo("check"),
            "Cargo: Build" => self.run_cargo("build"),
            "Cargo: Run" => self.run_cargo("run"),
            "Cargo: Test" => self.run_cargo("test"),
            "Cargo: Clippy" => self.run_cargo("clippy"),
            "Split Editor (Side-by-Side)" => self.split_open = !self.split_open,
            "Toggle Minimap" => self.minimap_enabled = !self.minimap_enabled,
            "View: Toggle Bracket Pair Colorization" => {
                self.font_prefs.bracket_colorization = !self.font_prefs.bracket_colorization;
                self.save_config();
            }
            "View: Toggle Indent Guides" => {
                self.font_prefs.indent_guides = !self.font_prefs.indent_guides;
                self.save_config();
            }
            "Editor: Reset Font Settings" => {
                self.font_prefs = crate::fonts::FontSettings::default();
                self.font_size = 14.0;
                self.save_config();
            }
            "Toggle Diff vs Saved" => self.diff_mode = !self.diff_mode,
            "Git: Toggle Inline Blame" => self.gitlens_blame = !self.gitlens_blame,
            "Patch: Surgical Timespan Un-Patch…" => {
                crate::ui_patch::open(self, crate::ui_patch::PatchSource::Local);
            }
            "Patch: Rollback Last Surgical Un-Patch" => {
                crate::ui_patch::rollback_last(self);
            }
            "Preferences: Color Theme -> VS Code Dark Modern" => {
                self.select_theme(ThemeKind::DarkModern);
                self.save_config();
            }
            "Preferences: Color Theme -> Tokyo Night" => {
                self.select_theme(ThemeKind::TokyoNight);
                self.save_config();
            }
            "Preferences: Color Theme -> Catppuccin Mocha" => {
                self.select_theme(ThemeKind::Catppuccin);
                self.save_config();
            }
            "Preferences: Color Theme -> Monokai" => {
                self.select_theme(ThemeKind::Monokai);
                self.save_config();
            }
            "New File…" | "New Folder…" => {
                self.activity = Activity::Explorer;
                self.sidebar_open = true;
                let kind = if title == "New File…" {
                    ExplorerEditKind::NewFile
                } else {
                    ExplorerEditKind::NewFolder
                };
                crate::ui_sidebar::start_edit(self, kind);
            }
            "New Rust Project…" => {
                self.new_proj_name.clear();
                self.show_new_project = true;
            }
            "New Window" => self.new_window(),
            "Open Folder…" => self.pick(Picker::Folder),
            "Open File…" => self.pick(Picker::Files),
            "Save As…" => self.pick(Picker::SaveAs),
            "Save" => self.save_active(),
            "Save All" => self.save_all(),
            "Close All Editors" => {
                self.git_diff = None;
                self.git.cancel_diff();
                self.close_all();
            }
            "Close Folder" => self.close_folder(),
            "View: Horizon Layout" => self.set_layout(crate::studio::UiLayout::Horizon),
            "View: Studio Layout" => self.set_layout(crate::studio::UiLayout::Studio),
            "View: Classic Layout" => self.set_layout(crate::studio::UiLayout::Classic),
            "Terminal: Open in Editor Tab (Studio)" => {
                if !self.layout.is_studio() {
                    self.set_layout(crate::studio::UiLayout::Studio);
                }
                self.open_terminal_in_editor();
            }
            "Terminal: Dock to Bottom Panel (Studio)" => {
                if !self.layout.is_studio() {
                    self.set_layout(crate::studio::UiLayout::Studio);
                }
                self.dock_terminal_to_bottom();
            }
            "View: Toggle Live Inspector" => {
                self.inspector_open = !self.inspector_open;
                self.save_config();
            }
            "Agent: Toggle ACP Harness Panel" => self.toggle_agent(),
            "Agent: Open Agent Window (Overlay)" => self.toggle_agent_maximized(),
            "Agent: New Chat Session" => {
                if self.layout.is_horizon() {
                    self.inspector_open = true;
                    self.inspector_tab = crate::horizon::InspectorTab::Agent;
                } else {
                    self.agent_open = true;
                }
                self.agent.new_thread();
            }
            "Agent: Switch to Claude" => {
                self.agent.select_agent(crate::acp::AgentKind::Claude);
                self.save_config();
            }
            "Agent: Switch to Antigravity" => {
                self.agent.select_agent(crate::acp::AgentKind::Antigravity);
                self.save_config();
            }
            "Agent: Switch to Codex" => {
                self.agent.select_agent(crate::acp::AgentKind::Codex);
                self.save_config();
            }
            "Agent: Switch to OpenCode" => {
                self.agent.select_agent(crate::acp::AgentKind::OpenCode);
                self.save_config();
            }
            "Agent: Switch to Devin CLI" => {
                self.agent.select_agent(crate::acp::AgentKind::Devin);
                self.save_config();
            }
            _ => {
                if let Some(name) = title.strip_prefix("Preferences: Color Theme -> ") {
                    if let Some((_, kind)) = ThemeKind::all().iter().find(|(n, _)| *n == name) {
                        self.select_theme(*kind);
                    }
                }
            }
        }
        self.palette_open = false;
    }

    /// VS Code title bar (35px): menu row, centered command-center box,
    /// right-side layout toggles. The OS window chrome stays native.
    fn show_menu(&mut self, ctx: &egui::Context) {
        let theme = self.theme.clone();
        egui::TopBottomPanel::top("title_bar")
            .exact_height(35.0)
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(theme.titlebar)
                    .inner_margin(egui::Margin::symmetric(8, 0))
                    .stroke(egui::Stroke::new(1.0_f32, theme.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                    ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
                    ui.style_mut().visuals.widgets.hovered.weak_bg_fill = theme.list_hover;
                    ui.style_mut().visuals.widgets.hovered.corner_radius =
                        egui::CornerRadius::same(4);
                    ui.style_mut().spacing.item_spacing.x = 2.0;

                    self.menu_buttons(ui);

                    // Center command center: arrows + workspace search box.
                    let avail = ui.available_width();
                    let right_reserve = 60.0;
                    let box_w = (avail * 0.38)
                        .clamp(240.0, 600.0)
                        .min(avail - right_reserve);
                    let pad = ((avail - right_reserve - box_w - 44.0) * 0.5).max(4.0);
                    // Only the blank gaps can initiate a native window drag.
                    // An overlapping drag target steals button releases on X11.
                    title_drag_space(ui, pad);

                    let arrow_c = theme.gutter;
                    let (ar, prev) =
                        ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                    icons::codicon(ui.painter(), ar.center(), ci::ARROW_LEFT, 14.0, arrow_c);
                    let (ar, next) =
                        ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                    icons::codicon(ui.painter(), ar.center(), ci::ARROW_RIGHT, 14.0, arrow_c);
                    if prev.on_hover_text("Previous Editor").clicked() {
                        self.cycle_tab(true);
                    }
                    if next.on_hover_text("Next Editor").clicked() {
                        self.cycle_tab(false);
                    }
                    ui.add_space(6.0);

                    let folder = self.workspace_name();
                    let (srect, sresp) =
                        ui.allocate_exact_size(egui::vec2(box_w, 22.0), egui::Sense::click());
                    let sp = ui.painter_at(srect);
                    sp.rect_filled(
                        srect,
                        6.0,
                        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 13),
                    );
                    icons::rect_outline(
                        &sp,
                        srect,
                        if sresp.hovered() {
                            theme.border
                        } else {
                            egui::Color32::from_rgba_unmultiplied(204, 204, 204, 51)
                        },
                        1.0,
                        6.0,
                    );
                    let search_g =
                        sp.layout_no_wrap(folder, egui::FontId::proportional(12.0), theme.dim);
                    let text_w = search_g.size().x;
                    let mut cx = srect.center().x - (text_w + 18.0) / 2.0;
                    icons::codicon(
                        &sp,
                        egui::pos2(cx + 8.0, srect.center().y),
                        ci::SEARCH,
                        13.0,
                        theme.dim,
                    );
                    cx += 18.0;
                    sp.galley(
                        egui::pos2(cx, srect.center().y - search_g.size().y / 2.0),
                        search_g,
                        theme.dim,
                    );
                    if sresp.clicked() {
                        self.quick_open();
                    }
                    sresp.on_hover_text("Search files, symbols, commands (Ctrl+P)");

                    // Right: layout toggles.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(4.0);
                        let g = if self.bottom_open {
                            ci::LAYOUT_PANEL
                        } else {
                            ci::LAYOUT_PANEL_OFF
                        };
                        if icons::icon_button(ui, g, "Toggle Panel (Ctrl+J)", &theme).clicked() {
                            self.toggle_panel();
                        }
                        let g = if self.sidebar_open {
                            ci::LAYOUT_SIDEBAR_LEFT
                        } else {
                            ci::LAYOUT_SIDEBAR_LEFT_OFF
                        };
                        if icons::icon_button(ui, g, "Toggle Primary Side Bar (Ctrl+B)", &theme)
                            .clicked()
                        {
                            self.sidebar_open = !self.sidebar_open;
                        }
                        let ag_g = if self.agent_open {
                            ci::LAYOUT_SIDEBAR_RIGHT
                        } else {
                            ci::LAYOUT_SIDEBAR_RIGHT_OFF
                        };
                        if icons::icon_button(
                            ui,
                            ag_g,
                            "Toggle ACP Agent Panel (Ctrl+Shift+A)",
                            &theme,
                        )
                        .clicked()
                        {
                            self.toggle_agent();
                        }
                        title_drag_space(ui, ui.available_width());
                    });
                });
            });
    }

    /// VS Code status bar (22px): branch, problem counts, status message on
    /// the left; cursor position / indentation / encoding / EOL / language /
    /// notifications on the right.
    fn show_status(&mut self, ctx: &egui::Context) {
        let theme = self.theme.clone();
        let (line, col) = self.cursor;
        let lang = self.active_language();
        let errors = self
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count();
        let warnings = self
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count();
        let branch = self.git_branch_cached();
        let msg = if self.status_until.is_some_and(|u| Instant::now() < u) {
            self.status_msg.clone()
        } else {
            String::new()
        };

        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(22.0)
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(theme.status)
                    .inner_margin(egui::Margin::symmetric(10, 0))
                    .stroke(egui::Stroke::new(1.0_f32, theme.border)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.horizontal_centered(|ui| {
                    if let Some(branch) = &branch {
                        if status_icon_text(ui, &theme, ci::GIT_BRANCH, branch, "Checkout to…")
                            .clicked()
                        {
                            crate::git_menu::run(self, crate::git_menu::Cmd::Checkout);
                        }
                    }
                    // Sync state: running command, or behind/ahead counts.
                    let sync = self.git.snapshot.as_ref().and_then(|s| {
                        if let Some(t) = self.git.running.first() {
                            Some((format!("{t}…"), "Running"))
                        } else if s.upstream.is_some() {
                            Some((format!("{}↓ {}↑", s.behind, s.ahead), "Synchronize Changes"))
                        } else if s.has_remote && s.head.is_some() {
                            Some((String::new(), "Publish Branch"))
                        } else {
                            None
                        }
                    });
                    if let Some((text, tip)) = sync {
                        let glyph = if tip == "Publish Branch" {
                            '\u{eac3}'
                        } else {
                            ci::SYNC
                        };
                        if status_icon_text(ui, &theme, glyph, &text, tip).clicked() {
                            let cmd = if tip == "Publish Branch" {
                                crate::git_menu::Cmd::Publish
                            } else {
                                crate::git_menu::Cmd::Sync
                            };
                            if tip != "Running" {
                                crate::git_menu::run(self, cmd);
                            }
                        }
                    }
                    let problems = format!("{errors}  {warnings}");
                    let pw = 16.0 + text_w(ui, &problems, 12.0) + 16.0 + 8.0;
                    let (rect, resp) =
                        ui.allocate_exact_size(egui::vec2(pw, 18.0), egui::Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            0.0,
                            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 31),
                        );
                    }
                    let p = ui.painter_at(rect);
                    let mid = rect.center().y;
                    icons::codicon(
                        &p,
                        egui::pos2(rect.left() + 10.0, mid),
                        ci::ERROR,
                        12.0,
                        theme.status_fg,
                    );
                    p.text(
                        egui::pos2(rect.left() + 19.0, mid),
                        egui::Align2::LEFT_CENTER,
                        errors.to_string(),
                        egui::FontId::proportional(12.0),
                        theme.status_fg,
                    );
                    icons::codicon(
                        &p,
                        egui::pos2(rect.left() + 34.0, mid),
                        ci::WARNING,
                        12.0,
                        theme.status_fg,
                    );
                    p.text(
                        egui::pos2(rect.left() + 43.0, mid),
                        egui::Align2::LEFT_CENTER,
                        warnings.to_string(),
                        egui::FontId::proportional(12.0),
                        theme.status_fg,
                    );
                    if resp.clicked() {
                        self.show_panel(BottomTab::Problems);
                    }
                    resp.on_hover_text("Problems");

                    let el_on = self.ext.is_enabled(crate::ext::ExtensionId::ErrorLens);
                    if status_icon_text(
                        ui,
                        &theme,
                        ci::BRACKET_ERROR,
                        if el_on {
                            "Error Lens"
                        } else {
                            "Error Lens: Off"
                        },
                        "Toggle inline Error Lens diagnostics",
                    )
                    .clicked()
                    {
                        self.ext
                            .set_enabled(crate::ext::ExtensionId::ErrorLens, !el_on);
                        self.save_config();
                    }
                    if self.ext.is_enabled(crate::ext::ExtensionId::Docker) {
                        let running = self.ext.docker.running_count();
                        if running > 0
                            && status_icon_text(
                                ui,
                                &theme,
                                ci::PACKAGE,
                                &running.to_string(),
                                "Running Docker containers (click to open)",
                            )
                            .clicked()
                        {
                            self.show_activity(Activity::Docker);
                        }
                    }

                    if !msg.is_empty() {
                        ui.label(egui::RichText::new(msg).color(theme.status_fg).size(12.0));
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let (br, bresp) =
                            ui.allocate_exact_size(egui::vec2(20.0, 18.0), egui::Sense::click());
                        if bresp.hovered() {
                            ui.painter().rect_filled(
                                br,
                                0.0,
                                egui::Color32::from_rgba_unmultiplied(255, 255, 255, 31),
                            );
                        }
                        icons::codicon(ui.painter(), br.center(), ci::BELL, 13.0, theme.status_fg);
                        bresp.on_hover_text("Notifications");

                        status_text(ui, &theme, lang.display(), "");
                        if let Some(active) = self.active.clone() {
                            if let Some(lsp) = self.lsp.status(&active) {
                                let (glyph, label) = match lsp.state {
                                    crate::lsp::State::Ready if self.lsp.busy(&active) => {
                                        (ci::SYNC, lsp.name.to_string())
                                    }
                                    crate::lsp::State::Ready => (ci::CHECK, lsp.name.to_string()),
                                    crate::lsp::State::Starting => (ci::SYNC, lsp.name.to_string()),
                                    crate::lsp::State::Dead => {
                                        (ci::WARNING, format!("{}: no language server", lsp.name))
                                    }
                                };
                                if status_icon_text(ui, &theme, glyph, &label, &lsp.detail)
                                    .clicked()
                                {
                                    if lsp.state == crate::lsp::State::Dead {
                                        self.restart_language_server();
                                        ctx.copy_text(lsp.detail.clone());
                                        self.status(format!(
                                            "{} (copied to clipboard)",
                                            lsp.detail
                                        ));
                                    } else {
                                        self.status(lsp.detail.clone());
                                    }
                                }
                            }
                        }
                        status_text(ui, &theme, "LF", "");
                        status_text(ui, &theme, "UTF-8", "");
                        status_text(ui, &theme, format!("Spaces: {}", self.tab_size), "");
                        if status_text(
                            ui,
                            &theme,
                            format!("Ln {line}, Col {col}"),
                            "Go to Line/Column…",
                        )
                        .clicked()
                        {
                            self.open_palette(":");
                        }
                    });
                });
            });
    }

    /// Command palette modal anchored at the top, VS Code quick-pick style.
    fn show_palette(&mut self, ctx: &egui::Context) {
        if !self.palette_open {
            return;
        }
        let theme = self.theme.clone();
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("palette-backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(r, 0.0, egui::Color32::from_black_alpha(140));
                if resp.clicked() {
                    self.palette_open = false;
                }
            });

        let horizon = self.layout.is_horizon();
        let modal_w = if horizon { 620.0 } else { 560.0 };
        let modal_h = if horizon { 454.0 } else { 420.0 };
        egui::Window::new("command_palette_modal")
            .title_bar(false)
            .order(egui::Order::Tooltip)
            .anchor(
                egui::Align2::CENTER_TOP,
                [0.0, if horizon { 54.0 } else { 48.0 }],
            )
            .resizable(false)
            .fixed_size([modal_w, modal_h])
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(if horizon {
                        theme.sidebar
                    } else {
                        theme.widget_bg
                    })
                    .stroke(egui::Stroke::new(
                        1.0_f32,
                        if horizon {
                            crate::horizon::plane_edge(&theme)
                        } else {
                            theme.widget_border
                        },
                    ))
                    .corner_radius(if horizon { 14.0 } else { 6.0 })
                    .inner_margin(egui::Margin::same(if horizon { 12 } else { 6 })),
            )
            .show(ctx, |ui| {
                if horizon {
                    // Mode switcher pills for immediate discoverability out of the box.
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let trimmed = self.palette_query.trim();
                        let active_mode = if trimmed.starts_with('>') {
                            1
                        } else if trimmed.starts_with('@') {
                            2
                        } else if trimmed.starts_with(':') {
                            3
                        } else {
                            0
                        };
                        for (idx, (lbl, prefix)) in [
                            ("Files", ""),
                            ("> Commands", ">"),
                            ("@ Symbols", "@"),
                            (": Line", ":"),
                        ]
                        .iter()
                        .enumerate()
                        {
                            let sel = active_mode == idx;
                            let fg = if sel { theme.text } else { theme.dim };
                            let g = ui.painter().layout_no_wrap(
                                (*lbl).to_string(),
                                egui::FontId::proportional(11.0),
                                fg,
                            );
                            let (pr, presp) = ui.allocate_exact_size(
                                egui::vec2(g.size().x + 14.0, 22.0),
                                egui::Sense::click(),
                            );
                            let presp = presp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let p = ui.painter();
                            if sel {
                                p.rect_filled(
                                    pr,
                                    6.0,
                                    crate::theme::mix(theme.sidebar, theme.accent, 0.22),
                                );
                                icons::rect_outline(
                                    p,
                                    pr,
                                    crate::horizon::with_alpha(theme.accent, 0.45),
                                    1.0,
                                    6.0,
                                );
                            } else if presp.hovered() {
                                p.rect_filled(pr, 6.0, theme.raised());
                            }
                            p.galley(
                                egui::pos2(
                                    pr.center().x - g.size().x / 2.0,
                                    pr.center().y - g.size().y / 2.0,
                                ),
                                g,
                                fg,
                            );
                            if presp.clicked() {
                                let bare = self
                                    .palette_query
                                    .trim_start_matches(['>', '@', ':'])
                                    .to_string();
                                self.palette_query = format!("{prefix}{bare}");
                                self.palette_selected = 0;
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.palette_query)
                        .hint_text("Type a file name, >command, @symbol, or :line…")
                        .font(egui::FontId::proportional(if horizon {
                            14.0
                        } else {
                            13.0
                        }))
                        .margin(egui::Margin::symmetric(10, if horizon { 8 } else { 4 }))
                        .desired_width(f32::INFINITY),
                );
                resp.request_focus();
                if resp.changed() {
                    self.palette_selected = 0;
                }
                ui.add_space(if horizon { 8.0 } else { 4.0 });

                use crate::search::{fuzzy_score, QuickMode};
                let mode = crate::search::parse_query(self.palette_query.trim());
                // Rows: (label, sub, action)
                enum Act {
                    Cmd(&'static str),
                    Open(PathBuf),
                    OpenAt(PathBuf, usize, Option<usize>),
                    Goto(usize, Option<usize>),
                    Sym(usize),
                }
                let mut rows: Vec<(String, String, Act)> = Vec::new();
                match &mode {
                    QuickMode::Commands(q) => {
                        let ql = q.to_lowercase();
                        for (cat, title, shortcut) in PALETTE_ITEMS.iter().filter(|(c, t, _)| {
                            ql.is_empty()
                                || c.to_lowercase().contains(&ql)
                                || t.to_lowercase().contains(&ql)
                        }) {
                            rows.push((
                                format!("{cat}: {title}"),
                                shortcut.to_string(),
                                Act::Cmd(title),
                            ));
                        }
                        for cmd in crate::git_menu::PALETTE {
                            let title = cmd.title();
                            if ql.is_empty()
                                || "git".contains(&ql)
                                || title.to_lowercase().contains(&ql)
                                || format!("git: {}", title.to_lowercase()).contains(&ql)
                            {
                                rows.push((
                                    format!("Git: {title}"),
                                    String::new(),
                                    Act::Cmd(title),
                                ));
                            }
                        }
                    }
                    QuickMode::Goto { line, col } => {
                        rows.push((
                            format!("Go to line {line}"),
                            String::new(),
                            Act::Goto(*line, *col),
                        ));
                    }
                    QuickMode::Symbols(q) => {
                        if let Some(active) = self.active.clone() {
                            let lang = self.active_language();
                            let text = self
                                .workspace
                                .as_ref()
                                .and_then(|w| w.get(&active))
                                .map(|b| b.text())
                                .unwrap_or_default();
                            let ql = q.to_lowercase();
                            for (label, line) in crate::highlight::symbols(&text, lang)
                                .into_iter()
                                .filter(|(l, _)| ql.is_empty() || l.to_lowercase().contains(&ql))
                            {
                                rows.push((label, String::new(), Act::Sym(line)));
                            }
                        }
                    }
                    QuickMode::FileAt { path, line, col } => {
                        let mut v: Vec<(i64, PathBuf)> = self
                            .file_list
                            .iter()
                            .filter_map(|p| {
                                fuzzy_score(path, &p.to_string_lossy()).map(|s| (s, p.clone()))
                            })
                            .collect();
                        v.sort_by_key(|(s, _)| -*s);
                        let (l, c) = (*line, *col);
                        for (_, p) in v.into_iter().take(30) {
                            let disp = p.to_string_lossy().into_owned();
                            rows.push((
                                disp.clone(),
                                l.map(|n| format!(":{n}")).unwrap_or_default(),
                                Act::OpenAt(p, l.unwrap_or(1), c),
                            ));
                        }
                    }
                    QuickMode::Files(q) => {
                        let mut v: Vec<(i64, PathBuf)> = self
                            .file_list
                            .iter()
                            .filter_map(|p| {
                                fuzzy_score(q, &p.to_string_lossy()).map(|s| (s, p.clone()))
                            })
                            .collect();
                        v.sort_by_key(|(s, _)| -*s);
                        for (_, p) in v.into_iter().take(30) {
                            rows.push((
                                p.to_string_lossy().into_owned(),
                                String::new(),
                                Act::Open(p),
                            ));
                        }
                    }
                }

                if !rows.is_empty() {
                    if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                        self.palette_selected = (self.palette_selected + 1) % rows.len();
                    } else if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                        self.palette_selected =
                            (self.palette_selected + rows.len() - 1) % rows.len();
                    } else if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let (_, _, act) = &rows[self.palette_selected.min(rows.len() - 1)];
                        match act {
                            Act::Cmd(t) => self.run_palette_item(t),
                            Act::Open(p) => {
                                let abs = self.cwd().join(p);
                                self.open_file(&abs);
                            }
                            Act::OpenAt(p, l, c) => {
                                let abs = self.cwd().join(p);
                                self.goto_location_col(&abs, *l, c.unwrap_or(1));
                            }
                            Act::Goto(l, c) => {
                                if let Some(active) = self.active.clone() {
                                    self.goto_location_col(&active, *l, c.unwrap_or(1));
                                }
                            }
                            Act::Sym(line) => {
                                if let Some(active) = self.active.clone() {
                                    self.goto_location(&active, *line);
                                }
                            }
                        }
                        self.palette_open = false;
                        return;
                    }
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.palette_open = false;
                    return;
                }

                egui::ScrollArea::vertical()
                    .id_salt("palette-scroll")
                    .max_height(if horizon { 330.0 } else { 360.0 })
                    .show(ui, |ui| {
                        let row_h = if horizon { 30.0 } else { 24.0 };
                        for (idx, (label, sub, act)) in rows.iter().enumerate() {
                            let is_sel = idx == self.palette_selected;
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), row_h),
                                egui::Sense::click(),
                            );
                            if resp.hovered() {
                                self.palette_selected = idx;
                            }
                            let p = ui.painter_at(rect);
                            if is_sel {
                                p.rect_filled(
                                    rect,
                                    if horizon { 8.0 } else { 4.0 },
                                    if horizon {
                                        theme.list_active
                                    } else {
                                        theme.list_focus
                                    },
                                );
                                if horizon {
                                    p.rect_filled(
                                        egui::Rect::from_min_size(
                                            egui::pos2(rect.left() + 2.0, rect.top() + 6.0),
                                            egui::vec2(2.5, rect.height() - 12.0),
                                        ),
                                        1.5,
                                        theme.accent,
                                    );
                                }
                            }
                            let mut tx = rect.left() + if horizon { 12.0 } else { 8.0 };
                            if horizon {
                                match act {
                                    Act::Open(path) | Act::OpenAt(path, _, _) => {
                                        let name = path
                                            .file_name()
                                            .map(|n| n.to_string_lossy().into_owned())
                                            .unwrap_or_default();
                                        let ir = egui::Rect::from_center_size(
                                            egui::pos2(tx + 7.0, rect.center().y),
                                            egui::vec2(14.0, 14.0),
                                        );
                                        icons::draw_file_icon(&p, ir, &name);
                                        tx += 22.0;
                                    }
                                    Act::Cmd(_) => {
                                        icons::codicon(
                                            &p,
                                            egui::pos2(tx + 7.0, rect.center().y),
                                            ci::SYMBOL_EVENT,
                                            13.0,
                                            if is_sel { theme.accent } else { theme.dim },
                                        );
                                        tx += 22.0;
                                    }
                                    Act::Sym(_) => {
                                        icons::codicon(
                                            &p,
                                            egui::pos2(tx + 7.0, rect.center().y),
                                            ci::SYMBOL_METHOD,
                                            13.0,
                                            theme.typ,
                                        );
                                        tx += 22.0;
                                    }
                                    Act::Goto(_, _) => {
                                        icons::codicon(
                                            &p,
                                            egui::pos2(tx + 7.0, rect.center().y),
                                            ci::TARGET,
                                            13.0,
                                            theme.accent,
                                        );
                                        tx += 22.0;
                                    }
                                }
                            }
                            p.text(
                                egui::pos2(tx, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                label,
                                egui::FontId::proportional(if horizon { 12.5 } else { 12.0 }),
                                theme.text,
                            );
                            if !sub.is_empty() {
                                if horizon && matches!(act, Act::Cmd(_)) {
                                    let keys: Vec<&str> =
                                        sub.split(['+', ' ']).filter(|s| !s.is_empty()).collect();
                                    crate::horizon::keycaps(
                                        &p,
                                        rect.right() - 8.0,
                                        rect.center().y,
                                        &keys,
                                        &theme,
                                    );
                                } else {
                                    p.text(
                                        egui::pos2(rect.right() - 8.0, rect.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        sub,
                                        egui::FontId::proportional(11.0),
                                        theme.dim,
                                    );
                                }
                            }
                            if resp.clicked() {
                                self.palette_selected = idx;
                                // synthesize Enter
                                match &rows[idx].2 {
                                    Act::Cmd(t) => self.run_palette_item(t),
                                    Act::Open(p) => {
                                        let abs = self.cwd().join(p);
                                        self.open_file(&abs);
                                    }
                                    Act::OpenAt(p, l, c) => {
                                        let abs = self.cwd().join(p);
                                        self.goto_location_col(&abs, *l, c.unwrap_or(1));
                                    }
                                    Act::Goto(l, c) => {
                                        if let Some(active) = self.active.clone() {
                                            self.goto_location_col(&active, *l, c.unwrap_or(1));
                                        }
                                    }
                                    Act::Sym(line) => {
                                        if let Some(active) = self.active.clone() {
                                            self.goto_location(&active, *line);
                                        }
                                    }
                                }
                                self.palette_open = false;
                            }
                        }
                    });
            });
    }

    fn show_dialogs(&mut self, ctx: &egui::Context) {
        use crate::ui_menu::{self, BtnKind};
        let theme = self.theme.clone();
        if self.show_snippets {
            let mut open = !ui_menu::dialog_backdrop(ctx, "snippets-backdrop", &theme);
            ui_menu::dialog_window("insert-snippet-dialog", &theme, ctx)
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 88.0))
                .fixed_size(egui::vec2(520.0, 0.0))
                .show(ctx, |ui| {
                    ui_menu::dialog_input_style(ui, &theme);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    if ui_menu::dialog_header(
                        ui,
                        &theme,
                        Some(ci::SYMBOL_SNIPPET),
                        "Insert Snippet",
                        false,
                    ) {
                        open = false;
                        return;
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.snippet_query)
                            .hint_text("Search snippet name or prefix…")
                            .font(egui::FontId::proportional(13.0))
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(10, 8)),
                    );
                    let language = self
                        .active
                        .as_deref()
                        .map(crate::snippets::language_id)
                        .unwrap_or_default();
                    let query = self.snippet_query.to_lowercase();
                    ui.label(
                        egui::RichText::new(format!("Language: {language}"))
                            .color(theme.dim)
                            .size(11.5),
                    );
                    let mut count = 0usize;
                    egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for ext in &self.extensions {
                                for snippet in &ext.snippets {
                                    if snippet.language != language
                                        || !format!("{} {}", snippet.label, snippet.prefix)
                                            .to_lowercase()
                                            .contains(&query)
                                    {
                                        continue;
                                    }
                                    count += 1;
                                    if ui_menu::item(
                                        ui,
                                        &theme,
                                        Some(ci::SYMBOL_SNIPPET),
                                        &snippet.label,
                                        &snippet.prefix,
                                        true,
                                    )
                                    .on_hover_text(&snippet.body)
                                    .clicked()
                                    {
                                        self.pending_snippet = Some(snippet.clone());
                                        open = false;
                                    }
                                }
                            }
                            if count == 0 {
                                ui.label(
                                    egui::RichText::new("No matching snippets found.")
                                        .color(theme.dim)
                                        .size(12.5),
                                );
                            }
                        });
                    ui.label(
                        egui::RichText::new(
                            "Load a snippet extension in Extensions, or import compatible packages from VS Code.",
                        )
                        .color(theme.dim)
                        .size(11.5),
                    );
                });
            if !open {
                self.show_snippets = false;
            }
        }
        if let Some(action) = self.unsaved_action.clone() {
            let dirty: Vec<PathBuf> = self
                .workspace
                .as_ref()
                .map(|w| w.dirty_paths())
                .unwrap_or_default()
                .into_iter()
                .filter(|p| match &action {
                    UnsavedAction::CloseTabs(paths) => paths.contains(p),
                    _ => true,
                })
                .collect();
            let mut open = !ui_menu::dialog_backdrop(ctx, "unsaved-backdrop", &theme);
            ui_menu::dialog_window("unsaved-dialog", &theme, ctx)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .fixed_size(egui::vec2(420.0, 0.0))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    if ui_menu::dialog_header(ui, &theme, Some(ci::WARNING), "Save Changes?", false)
                    {
                        open = false;
                        return;
                    }
                    ui.label(
                        egui::RichText::new(format!(
                            "Save changes to {} file{} before continuing?",
                            dirty.len(),
                            if dirty.len() == 1 { "" } else { "s" }
                        ))
                        .color(theme.text)
                        .size(12.5),
                    );
                    egui::Frame::NONE
                        .fill(theme.input_bg)
                        .corner_radius(egui::CornerRadius::same(7))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for path in &dirty {
                                ui.horizontal(|ui| {
                                    let name =
                                        path.file_name().unwrap_or_default().to_string_lossy();
                                    let (ir, _) = ui.allocate_exact_size(
                                        egui::vec2(14.0, 14.0),
                                        egui::Sense::hover(),
                                    );
                                    icons::draw_file_icon(ui.painter(), ir, &name);
                                    ui.label(
                                        egui::RichText::new(name).color(theme.text).size(12.5),
                                    );
                                });
                            }
                        });
                    ui_menu::dialog_footer_space(ui, &theme);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui_menu::dialog_button(ui, &theme, "Save", BtnKind::Primary).clicked() {
                            let result = self
                                .workspace
                                .as_mut()
                                .map(|w| dirty.iter().try_for_each(|p| w.save(p)))
                                .unwrap_or(Ok(()));
                            match result {
                                Ok(()) => {
                                    self.unsaved_action = None;
                                    self.finish_unsaved_action(action.clone());
                                }
                                Err(error) => self.status(format!("Save failed: {error}")),
                            }
                        }
                        if ui_menu::dialog_button(ui, &theme, "Don't Save", BtnKind::DangerOutline)
                            .clicked()
                        {
                            self.unsaved_action = None;
                            self.finish_unsaved_action(action.clone());
                        }
                        if ui_menu::dialog_button(ui, &theme, "Cancel", BtnKind::Secondary)
                            .clicked()
                        {
                            self.unsaved_action = None;
                        }
                    });
                });
            if !open {
                self.unsaved_action = None;
            }
        }
        if self.show_add_extension {
            let mut open = !ui_menu::dialog_backdrop(ctx, "ext-backdrop", &theme);
            ui_menu::dialog_window("add-extension-dialog", &theme, ctx)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .fixed_size(egui::vec2(480.0, 0.0))
                .show(ctx, |ui| {
                    ui_menu::dialog_input_style(ui, &theme);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    if ui_menu::dialog_header(
                        ui,
                        &theme,
                        Some(ci::EXTENSIONS),
                        "Load VS Code Extension",
                        false,
                    ) {
                        open = false;
                        return;
                    }
                    ui.label(
                        egui::RichText::new("VSIX file or extension folder:")
                            .color(theme.text)
                            .size(12.5),
                    );
                    let input = ui.add(
                        egui::TextEdit::singleline(&mut self.extension_path)
                            .hint_text("/path/to/extension.vsix")
                            .font(egui::FontId::proportional(13.0))
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(10, 8)),
                    );
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui_menu::dialog_button(
                            ui,
                            &theme,
                            "Browse VSIX…",
                            BtnKind::Secondary,
                        )
                        .clicked()
                        {
                            self.pick(Picker::Vsix);
                        }
                        if ui_menu::dialog_button(
                            ui,
                            &theme,
                            "Browse Folder…",
                            BtnKind::Secondary,
                        )
                        .clicked()
                        {
                            self.pick(Picker::ExtensionFolder);
                        }
                    });
                    ui.label(
                        egui::RichText::new(
                            "Loads JSON color themes directly from the package. Keep the package at this path for future sessions.",
                        )
                        .color(theme.dim)
                        .size(11.5),
                    );
                    if let Some(error) = &self.extension_error {
                        ui.colored_label(theme.error, error);
                    }
                    ui_menu::dialog_footer_space(ui, &theme);
                    let mut submit = input.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui_menu::dialog_button(ui, &theme, "Load Extension", BtnKind::Primary)
                            .clicked()
                        {
                            submit = true;
                        }
                        if ui_menu::dialog_button(ui, &theme, "Cancel", BtnKind::Secondary)
                            .clicked()
                        {
                            open = false;
                        }
                    });
                    if submit {
                        let path = PathBuf::from(self.extension_path.trim());
                        self.load_extension(&path);
                    }
                });
            if !open {
                self.show_add_extension = false;
            }
        }
        if self.show_new_project {
            let mut open = !ui_menu::dialog_backdrop(ctx, "new-proj-backdrop", &theme);
            ui_menu::dialog_window("new-project-dialog", &theme, ctx)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .fixed_size(egui::vec2(440.0, 0.0))
                .show(ctx, |ui| {
                    ui_menu::dialog_input_style(ui, &theme);
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    if ui_menu::dialog_header(
                        ui,
                        &theme,
                        Some(ci::FILE_CODE),
                        "New Rust Project",
                        false,
                    ) {
                        open = false;
                        return;
                    }
                    ui.label(
                        egui::RichText::new("Project name:")
                            .color(theme.text)
                            .size(12.5),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_proj_name)
                            .hint_text("my-crate")
                            .font(egui::FontId::proportional(13.0))
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(10, 8)),
                    );
                    ui.checkbox(
                        &mut self.new_proj_lib,
                        "Library crate (lib.rs instead of main.rs)",
                    );
                    ui.label(
                        egui::RichText::new(format!("Location: {}", self.cwd().display()))
                            .color(theme.dim)
                            .size(11.5),
                    );
                    ui_menu::dialog_footer_space(ui, &theme);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui_menu::dialog_button(ui, &theme, "Create", BtnKind::Primary).clicked()
                            && !self.new_proj_name.trim().is_empty()
                        {
                            let name = self.new_proj_name.trim().to_string();
                            let cwd = self.cwd();
                            match Workspace::new_rust_project(&cwd, &name, self.new_proj_lib) {
                                Ok(root) => {
                                    self.open_folder(&root);
                                    let main = if self.new_proj_lib {
                                        "src/lib.rs"
                                    } else {
                                        "src/main.rs"
                                    };
                                    let mp = root.join(main);
                                    self.open_file(&mp);
                                    self.status(format!("Created Rust project {name}"));
                                }
                                Err(e) => self.status(format!("Cannot create project: {e}")),
                            }
                            self.show_new_project = false;
                        }
                        if ui_menu::dialog_button(ui, &theme, "Cancel", BtnKind::Secondary)
                            .clicked()
                        {
                            self.show_new_project = false;
                        }
                    });
                });
            if !open {
                self.show_new_project = false;
            }
        }

        if let Some(target) = self.confirm_delete.clone() {
            let mut open = !ui_menu::dialog_backdrop(ctx, "delete-backdrop", &theme);
            let name = target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            ui_menu::dialog_window("delete-dialog", &theme, ctx)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .fixed_size(egui::vec2(410.0, 0.0))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    if ui_menu::dialog_header(ui, &theme, Some(ci::TRASH), "Delete", true) {
                        open = false;
                        return;
                    }
                    ui.label(
                        egui::RichText::new(format!(
                            "Are you sure you want to permanently delete '{name}'?"
                        ))
                        .color(theme.text)
                        .size(12.5),
                    );
                    ui_menu::dialog_footer_space(ui, &theme);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui_menu::dialog_button(ui, &theme, "Delete", BtnKind::Danger).clicked() {
                            if let Some(ws) = self.workspace.as_mut() {
                                match ws.delete(&target) {
                                    Ok(()) => {
                                        self.close_tab(&target);
                                        self.tabs.retain(|t| !t.starts_with(&target));
                                        if self
                                            .active
                                            .as_ref()
                                            .is_some_and(|a| a.starts_with(&target) || a == &target)
                                        {
                                            self.active = self.tabs.last().cloned();
                                            self.editor_for = None;
                                        }
                                        self.status(format!("Deleted {name}"));
                                    }
                                    Err(e) => self.status(format!("Delete failed: {e}")),
                                }
                            }
                            self.confirm_delete = None;
                        }
                        if ui_menu::dialog_button(ui, &theme, "Cancel", BtnKind::Secondary)
                            .clicked()
                        {
                            self.confirm_delete = None;
                        }
                    });
                });
            if !open {
                self.confirm_delete = None;
            }
        }

        // Discard-confirmation dialog (E): names the file, explains the loss.
        if self.confirm_discard.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.confirm_discard = None;
        }
        if let Some(target) = self.confirm_discard.clone() {
            let mut open = !ui_menu::dialog_backdrop(ctx, "discard-backdrop", &theme);
            let name = target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            ui_menu::dialog_window("discard-dialog", &theme, ctx)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .fixed_size(egui::vec2(420.0, 0.0))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    if ui_menu::dialog_header(
                        ui,
                        &theme,
                        Some(ci::DISCARD),
                        "Discard Changes",
                        true,
                    ) {
                        open = false;
                        return;
                    }
                    ui.label(
                        egui::RichText::new(format!("Discard all changes to '{name}'?"))
                            .color(theme.text)
                            .size(12.5),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Both the on-disk edits and any unsaved buffer content will be lost.",
                        )
                        .color(theme.dim)
                        .size(11.5),
                    );
                    ui_menu::dialog_footer_space(ui, &theme);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui_menu::dialog_button(ui, &theme, "Discard", BtnKind::Danger).clicked()
                        {
                            if let Some(snap) = &self.git.snapshot {
                                self.git.discard(&snap.root.clone(), target.clone());
                            }
                            self.confirm_discard = None;
                        }
                        if ui_menu::dialog_button(ui, &theme, "Cancel", BtnKind::Secondary)
                            .clicked()
                        {
                            self.confirm_discard = None;
                        }
                    });
                });
            if !open {
                self.confirm_discard = None;
            }
        }

        crate::git_menu::show_prompt(self, ctx);

        // Replace-all explicit preview-count confirmation.
        if let Some((res, _repl)) = self.replace_confirm.clone() {
            let mut open = !ui_menu::dialog_backdrop(ctx, "replace-backdrop", &theme);
            let n = res.total_matches();
            let f = res.files.len();
            ui_menu::dialog_window("replace-all-dialog", &theme, ctx)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .fixed_size(egui::vec2(420.0, 0.0))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    if ui_menu::dialog_header(
                        ui,
                        &theme,
                        Some(ci::REPLACE_ALL),
                        "Replace All",
                        false,
                    ) {
                        open = false;
                        return;
                    }
                    ui.label(
                        egui::RichText::new(format!("Replace {n} occurrences in {f} files?"))
                            .color(theme.text)
                            .size(12.5),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Changes apply to editor buffers only — save to write to disk.",
                        )
                        .color(theme.dim)
                        .size(11.5),
                    );
                    ui_menu::dialog_footer_space(ui, &theme);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui_menu::dialog_button(ui, &theme, "Replace", BtnKind::Primary).clicked()
                        {
                            match crate::search::Matcher::new(&res.options).map(|m| {
                                self.workspace.as_mut().map(|ws| {
                                    ws.apply_replacements(&res, &m, &_repl, res.options.regex)
                                })
                            }) {
                                Ok(Some(Ok((n, paths)))) => {
                                    for p in &paths {
                                        if !self.tabs.contains(p) {
                                            self.tabs.push(p.clone());
                                        }
                                        if let Some((rel, text)) =
                                            self.workspace.as_ref().and_then(|ws| {
                                                let b = ws.get(p)?;
                                                Some((ws.rel_path(p), b.text()))
                                            })
                                        {
                                            self.local_history.record_edit(
                                                Path::new(&rel),
                                                &text,
                                                crate::local_history::SnapshotKind::Save,
                                            );
                                        }
                                    }
                                    if let Some(active) = self.active.clone() {
                                        if paths.contains(&active) {
                                            if let Some(ws) = self.workspace.as_ref() {
                                                if let Some(b) = ws.get(&active) {
                                                    self.editor_text = b.text();
                                                }
                                            }
                                            self.editor_for = None;
                                        }
                                    }
                                    self.status(format!("Replaced {n}"));
                                }
                                Ok(Some(Err(e))) | Err(e) => self.status(format!("replace: {e}")),
                                _ => {}
                            }
                            self.replace_confirm = None;
                        }
                        if ui_menu::dialog_button(ui, &theme, "Cancel", BtnKind::Secondary)
                            .clicked()
                        {
                            self.replace_confirm = None;
                        }
                    });
                });
            if !open {
                self.replace_confirm = None;
            }
        }

        if self.show_about {
            let mut open = !ui_menu::dialog_backdrop(ctx, "about-backdrop", &theme);
            ui_menu::dialog_window("about-dialog", &theme, ctx)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .fixed_size(egui::vec2(380.0, 0.0))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
                    if ui_menu::dialog_header(ui, &theme, None, "About OxideCode", false) {
                        open = false;
                        return;
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let (mr, _) =
                            ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                        crate::studio::mark(
                            ui.painter(),
                            mr.center(),
                            18.0,
                            theme.accent,
                            ui_menu::surface(&theme),
                        );
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(
                                egui::RichText::new("OxideCode")
                                    .font(egui::FontId::new(
                                        16.0,
                                        egui::FontFamily::Name("bold".into()),
                                    ))
                                    .color(theme.text),
                            );
                            ui.label(
                                egui::RichText::new("Pure-Rust native desktop code editor")
                                    .color(theme.dim)
                                    .size(12.5),
                            );
                        });
                    });
                    ui.label(
                        egui::RichText::new(format!(
                            "Version 0.1.0  ·  {}  ·  {}",
                            self.layout.label(),
                            self.theme.name
                        ))
                        .color(theme.dim)
                        .size(11.5),
                    );
                    ui_menu::dialog_footer_space(ui, &theme);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui_menu::dialog_button(ui, &theme, "Close", BtnKind::Secondary).clicked()
                        {
                            open = false;
                        }
                    });
                });
            if !open {
                self.show_about = false;
            }
        }

        if self.show_opened_editors {
            let mut open = !ui_menu::dialog_backdrop(ctx, "opened-editors-backdrop", &theme);
            let tabs = self.tabs.clone();
            let active = self.active.clone();
            let preview_tab = self.preview_tab.clone();
            let locked = self.group_locked;
            let mut jump: Option<PathBuf> = None;
            let mut close: Option<PathBuf> = None;
            ui_menu::dialog_window("opened-editors-dialog", &theme, ctx)
                .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 72.0))
                .fixed_size(egui::vec2(440.0, 0.0))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    let title = if locked {
                        "Opened Editors (Locked)"
                    } else {
                        "Opened Editors"
                    };
                    if ui_menu::dialog_header(ui, &theme, Some(ci::FILES), title, false) {
                        open = false;
                        return;
                    }
                    if tabs.is_empty() {
                        ui.label(
                            egui::RichText::new("No editors are currently open.")
                                .color(theme.dim)
                                .size(12.5),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(340.0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                for tab in &tabs {
                                    let name = tab
                                        .file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_default();
                                    let dir = self
                                        .workspace
                                        .as_ref()
                                        .map(|w| w.rel_path(tab))
                                        .unwrap_or_default();
                                    let dirty = self
                                        .workspace
                                        .as_ref()
                                        .and_then(|w| w.get(tab))
                                        .is_some_and(|b| b.is_dirty());
                                    let is_active = active.as_ref() == Some(tab);
                                    let is_preview = preview_tab.as_ref() == Some(tab);
                                    let (rect, resp) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 30.0),
                                        egui::Sense::click(),
                                    );
                                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    let p = ui.painter();
                                    if is_active {
                                        p.rect_filled(rect, 6.0, ui_menu::open_fill(&theme));
                                    } else if resp.hovered() {
                                        p.rect_filled(rect, 6.0, ui_menu::hover_fill(&theme));
                                    }
                                    let ir = egui::Rect::from_center_size(
                                        egui::pos2(rect.left() + 14.0, rect.center().y),
                                        egui::vec2(14.0, 14.0),
                                    );
                                    icons::draw_file_icon(p, ir, &name);
                                    let label = if is_preview {
                                        format!("{name}  ·  preview")
                                    } else {
                                        name
                                    };
                                    let g = p.layout_no_wrap(
                                        label,
                                        egui::FontId::proportional(12.5),
                                        theme.text,
                                    );
                                    let nw = g.size().x;
                                    p.galley(
                                        egui::pos2(
                                            ir.right() + 8.0,
                                            rect.center().y - g.size().y / 2.0,
                                        ),
                                        g,
                                        theme.text,
                                    );
                                    let close_r = egui::Rect::from_center_size(
                                        egui::pos2(rect.right() - 14.0, rect.center().y),
                                        egui::vec2(20.0, 20.0),
                                    );
                                    let dx = ir.right() + 8.0 + nw + 8.0;
                                    let dw = (close_r.left() - dx - 6.0).max(0.0);
                                    if dw > 30.0 {
                                        let mut job = egui::text::LayoutJob::simple_singleline(
                                            dir,
                                            egui::FontId::proportional(11.0),
                                            theme.dim,
                                        );
                                        job.wrap = egui::text::TextWrapping::truncate_at_width(dw);
                                        let dg = p.layout_job(job);
                                        p.galley(
                                            egui::pos2(dx, rect.center().y - dg.size().y / 2.0),
                                            dg,
                                            theme.dim,
                                        );
                                    }
                                    if dirty && !resp.hovered() {
                                        icons::codicon(
                                            p,
                                            close_r.center(),
                                            ci::CIRCLE_FILLED,
                                            9.0,
                                            theme.accent,
                                        );
                                    } else {
                                        icons::codicon(
                                            p,
                                            close_r.center(),
                                            ci::CLOSE,
                                            13.0,
                                            if resp.hovered() {
                                                theme.text
                                            } else {
                                                theme.dim
                                            },
                                        );
                                    }
                                    if resp.clicked() {
                                        if resp
                                            .interact_pointer_pos()
                                            .is_some_and(|pos| pos.x >= close_r.left() - 2.0)
                                        {
                                            close = Some(tab.clone());
                                        } else {
                                            jump = Some(tab.clone());
                                            open = false;
                                        }
                                    }
                                }
                            });
                    }
                    ui_menu::dialog_footer_space(ui, &theme);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui_menu::dialog_button(ui, &theme, "Close", BtnKind::Secondary).clicked()
                        {
                            open = false;
                        }
                    });
                });
            if let Some(p) = close {
                self.close_tab(&p);
            }
            if let Some(p) = jump {
                self.open_file(&p);
            }
            if !open {
                self.show_opened_editors = false;
            }
        }

        if self.gitlens_commit.is_some() {
            crate::ui_editor::show_gitlens_dialog(self, ctx);
        }
        if self.patch_ui.open {
            crate::ui_patch::show(self, ctx);
        }
    }
}

fn text_w(ui: &egui::Ui, s: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(
            s.to_string(),
            egui::FontId::proportional(size),
            egui::Color32::WHITE,
        )
        .size()
        .x
}

fn status_text(
    ui: &mut egui::Ui,
    theme: &Theme,
    text: impl Into<String>,
    tip: &str,
) -> egui::Response {
    let text = text.into();
    let g = ui
        .painter()
        .layout_no_wrap(text, egui::FontId::proportional(12.0), theme.status_fg);
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(g.size().x + 10.0, 18.0), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            0.0,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 31),
        );
    }
    ui.painter().galley(
        egui::pos2(rect.left() + 5.0, rect.center().y - g.size().y / 2.0),
        g,
        theme.status_fg,
    );
    if !tip.is_empty() {
        resp.clone().on_hover_text(tip);
    }
    resp
}

fn status_icon_text(
    ui: &mut egui::Ui,
    theme: &Theme,
    glyph: char,
    text: &str,
    tip: &str,
) -> egui::Response {
    let g = ui.painter().layout_no_wrap(
        text.to_string(),
        egui::FontId::proportional(12.0),
        theme.status_fg,
    );
    let w = 14.0 + 4.0 + g.size().x + 10.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 18.0), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            0.0,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 31),
        );
    }
    let p = ui.painter_at(rect);
    icons::codicon(
        &p,
        egui::pos2(rect.left() + 10.0, rect.center().y),
        glyph,
        12.0,
        theme.status_fg,
    );
    p.galley(
        egui::pos2(rect.left() + 18.0, rect.center().y - g.size().y / 2.0),
        g,
        theme.status_fg,
    );
    if !tip.is_empty() {
        resp.clone().on_hover_text(tip);
    }
    resp
}

impl eframe::App for OxideApp {
    /// The gaps between floating islands show the window clear, so paint it
    /// directly from OxideCode's theme rather than egui's OS-driven visuals.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let color = if self.layout.is_elevated() {
            self.theme.ground()
        } else {
            self.theme.bg
        };
        color.to_normalized_gamma_f32()
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        release_after_window_drag(ctx, raw_input);
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.show_picker(frame);
        // Menu clicks first release pointer focus. Apply the command after
        // the popup closes so edits go to the active text widget.
        if let Some(action) = self.menu_action.take() {
            action(self);
        }
        self.ensure_style(ctx);
        let has_user_input = ctx.input(|i| {
            i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key { .. }
                        | egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Copy
                        | egui::Event::Cut
                        | egui::Event::Ime(_)
                        | egui::Event::PointerButton { .. }
                        | egui::Event::MouseWheel { .. }
                        | egui::Event::Touch { .. }
                )
            })
        });
        if has_user_input {
            self.last_user_activity = Instant::now();
        }
        // Blink while actively editing, then settle into a steady visible caret
        // after 6s of inactivity so immediate-mode GPU repaints stop while reading.
        let want_blink = self.last_user_activity.elapsed() < std::time::Duration::from_secs(6);
        if want_blink != self.cursor_blink_enabled {
            self.cursor_blink_enabled = want_blink;
            ctx.all_styles_mut(|s| {
                s.visuals.text_cursor.blink = want_blink;
                s.visuals.text_cursor.on_duration = 0.55;
                s.visuals.text_cursor.off_duration = 0.55;
            });
        }
        if !self.entered {
            // GPU setup takes a while; the entrance starts when it can be seen.
            self.entered = true;
            self.started = Instant::now();
        }
        if !self.quit_confirmed
            && ctx.input(|i| i.viewport().close_requested())
            && self
                .workspace
                .as_ref()
                .is_some_and(|w| !w.dirty_paths().is_empty())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.palette_open = false;
            self.unsaved_action = Some(UnsavedAction::Quit);
        }
        if self.palette_open
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.palette_open = false;
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !self.palette_open {
            let had_agent_modal = self.agent.ui.open_popup.is_some()
                || self.agent.ui.custom_dialog.is_some()
                || self.agent.ui.settings_open
                || self.agent.ui.log_open;
            self.show_new_project = false;
            self.show_add_extension = false;
            self.confirm_delete = None;
            self.show_about = false;
            self.show_opened_editors = false;
            self.gitlens_commit = None;
            self.patch_ui.open = false;
            self.explorer_edit = None;
            self.unsaved_action = None;
            self.show_snippets = false;
            self.find.open = false;
            self.agent.ui.open_popup = None;
            self.agent.ui.custom_dialog = None;
            self.agent.ui.settings_open = false;
            self.agent.ui.log_open = false;
            if !had_agent_modal && self.agent_is_maximized() {
                self.agent_maximized = false;
            }
            if !ctx.wants_keyboard_input() {
                self.ext.active_workbench = None;
            }
        }
        self.handle_shortcuts(ctx);
        self.terminal.poll();
        self.pty.poll_events();
        if let Some(toast) = self.ext.poll() {
            self.status(toast);
        }
        if let Some(rx) = &self.search_rx {
            if let Ok((gen, res)) = rx.try_recv() {
                self.search_running = false;
                self.search_rx = None;
                if gen == self.search_gen {
                    match res {
                        Ok(r) => self.search_results = Some(r),
                        Err(e) => {
                            self.search_error = Some(e);
                            self.search_results = None;
                        }
                    }
                }
            }
        }
        if let Some(rx) = &self.file_list_rx {
            if let Ok(v) = rx.try_recv() {
                self.file_list = v;
                self.file_list_rx = None;
            }
        }
        // Once-per-frame terminal focus resolution BEFORE any header/menu
        // actions so deliberate focus changes made this frame survive.
        if ((self.bottom_open && self.bottom_tab == BottomTab::Terminal)
            || self.terminal_in_editor_tab())
            && ctx.input(|i| i.pointer.primary_clicked())
        {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                match click_focus(&self.term_pane_rects, pos) {
                    Ok(id) => self.pty.focus_pane(id),
                    Err(()) => self.pty.unfocus(),
                }
            }
        }
        let (focused, minimized) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.focused.unwrap_or(true), vp.minimized.unwrap_or(false))
        });
        let regained_focus = focused && !self.window_focused;
        self.window_focused = focused;

        // Local timeline idle auto-snapshot (after 15s pause in typing).
        if let Some(last) = self.last_edit_at {
            if last.elapsed() >= std::time::Duration::from_secs(15) {
                if let Some(active) = self.active.clone() {
                    if let Some((rel, text, rev, dirty)) = self.workspace.as_ref().and_then(|ws| {
                        let b = ws.get(&active)?;
                        Some((ws.rel_path(&active), b.text(), b.revision(), b.is_dirty()))
                    }) {
                        if dirty && self.idle_snap_revs.get(&active).copied() != Some(rev) {
                            self.local_history.record_edit(
                                Path::new(&rel),
                                &text,
                                crate::local_history::SnapshotKind::Idle,
                            );
                            self.idle_snap_revs.insert(active, rev);
                        }
                    }
                }
                self.last_edit_at = None;
            } else if !minimized {
                let remaining = std::time::Duration::from_secs(15).saturating_sub(last.elapsed());
                ctx.request_repaint_after(remaining.max(std::time::Duration::from_millis(250)));
            }
        }
        // Git: refresh status on a calm cadence while the window is active,
        // immediately on focus regain (in case git ran externally), and pause
        // completely while unfocused or minimized so laptops idle at ~0% CPU.
        if self.workspace.is_some() && focused && !minimized {
            const GIT_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(6);
            if regained_focus || self.git_refresh.elapsed() >= GIT_POLL_INTERVAL {
                if let Some(ws) = &self.workspace {
                    self.git.request_status(ws.root.clone());
                }
                if regained_focus {
                    if let (Some(active), Some(snap)) = (&self.active, &self.git.snapshot) {
                        if let Ok(rel) = active.strip_prefix(&snap.root) {
                            let root = snap.root.clone();
                            let rel = rel.to_path_buf();
                            if self.git_index_pending.insert(active.clone()) {
                                self.git.request_index(&root, rel);
                            }
                        }
                    }
                }
                self.git_refresh = std::time::Instant::now();
            }
            let next_poll = GIT_POLL_INTERVAL.saturating_sub(self.git_refresh.elapsed());
            ctx.request_repaint_after(next_poll.max(std::time::Duration::from_secs(1)));
        }
        while let Some(res) = self.git.poll() {
            match res {
                crate::git::GitResult::History { head, commits } => {
                    self.git.accept_history(&head, commits);
                }
                crate::git::GitResult::CommitFiles {
                    commit,
                    to_head,
                    files,
                } => {
                    self.git.accept_commit_files(commit, to_head, files);
                }
                crate::git::GitResult::FileHistory {
                    rel,
                    head,
                    revisions,
                } => {
                    self.git.accept_file_history(rel, head, revisions);
                }
                crate::git::GitResult::CommitDetails { commit, details } => {
                    self.git.accept_commit_details(commit, details);
                }
                crate::git::GitResult::RangeFiles { id, label, files } => {
                    crate::ui_patch::accept_git_range(self, id, label, files);
                }
                crate::git::GitResult::Blame { path, sig, lines } => {
                    self.git.accept_blame(&path, sig);
                    self.blame = Some((path, sig, lines));
                }
                crate::git::GitResult::Snapshot(s) => match *s {
                    Ok(snap) => {
                        let changed = self.git.snapshot.as_deref() != Some(&snap);
                        self.git.last_error = None;
                        self.git_branch = Some(snap.branch.clone());
                        if let Some(active) = self.active.clone() {
                            if changed || !self.git_index.contains_key(&active) {
                                if let Ok(rel) = active.strip_prefix(&snap.root) {
                                    let rel = rel.to_path_buf();
                                    if self.git_index_pending.insert(active) {
                                        self.git.request_index(&snap.root, rel);
                                    }
                                }
                            }
                        }
                        if self.git_diff_follow_armed {
                            self.git_diff_follow_armed = false;
                            if let Some((rel, staged)) = self.git_diff_follow.take() {
                                self.follow_diff(&snap, &rel, staged);
                            }
                        }
                        self.git.snapshot = Some(snap.into());
                    }
                    Err(e) => {
                        self.git.last_error = Some(e);
                        self.git.snapshot = None;
                    }
                },
                crate::git::GitResult::Action { kind, ok, message } => {
                    use crate::git::ActionKind;
                    if self.git_diff_follow.is_some() {
                        self.git_diff_follow_armed = true;
                    }
                    if let ActionKind::Op { title, .. } = &kind {
                        self.output_lines.push(format!(
                            "[git] {title}: {}",
                            if ok { "done" } else { "failed" }
                        ));
                        self.output_lines
                            .extend(message.lines().map(|l| format!("      {l}")));
                        const MAX_OUTPUT_LINES: usize = 2_000;
                        if self.output_lines.len() > MAX_OUTPUT_LINES {
                            let excess = self.output_lines.len() - MAX_OUTPUT_LINES;
                            self.output_lines.drain(..excess);
                        }
                    }
                    if !ok {
                        let first = message.lines().next().unwrap_or_default();
                        let more = if message.lines().count() > 1 {
                            " (details in Output)"
                        } else {
                            ""
                        };
                        let what = match &kind {
                            ActionKind::Op { title, .. } => format!("{title} failed"),
                            _ => "git".into(),
                        };
                        self.status(format!("{what}: {first}{more}"));
                        if matches!(kind, ActionKind::Op { .. }) {
                            self.reload_from_disk();
                        }
                    } else {
                        match &kind {
                            ActionKind::Op {
                                title,
                                message: recorded,
                                open_url,
                                restore,
                            } => {
                                if recorded.as_ref() == Some(&self.scm_msg) {
                                    self.scm_msg.clear();
                                }
                                if let Some(r) = restore {
                                    if self.scm_msg.trim().is_empty() {
                                        self.scm_msg = r.clone();
                                    }
                                }
                                if let Some(url) = open_url {
                                    crate::git_menu::open_url(url);
                                }
                                self.reload_from_disk();
                                self.status(format!("{title}: done"));
                            }
                            ActionKind::Hunk {
                                path,
                                worktree: true,
                            } => {
                                let path = path.clone();
                                self.reload_paths(&[path]);
                            }
                            // Clear the box only if the submitted message
                            // is still what's typed there.
                            ActionKind::Commit { message } => {
                                if self.scm_msg == *message {
                                    self.scm_msg.clear();
                                }
                            }
                            // Successful discard reloads only that buffer.
                            ActionKind::Discard { path } => {
                                let abs = self
                                    .git
                                    .snapshot
                                    .as_ref()
                                    .map(|s| s.root.join(path))
                                    .unwrap_or_else(|| path.clone());
                                if let (Some(ws), Ok(text)) =
                                    (self.workspace.as_mut(), std::fs::read_to_string(&abs))
                                {
                                    if let Some(buf) = ws.get_mut(&abs) {
                                        buf.set_text(&text);
                                        buf.mark_saved();
                                    }
                                    if self.active.as_ref() == Some(&abs) {
                                        self.editor_text = text;
                                        self.editor_for = Some(abs);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    if let Some(ws) = &self.workspace {
                        self.git.request_status(ws.root.clone());
                    }
                    if let (Some(active), Some(snap)) = (&self.active, &self.git.snapshot) {
                        if let Ok(rel) = active.strip_prefix(&snap.root) {
                            let root = snap.root.clone();
                            let rel = rel.to_path_buf();
                            if self.git_index_pending.insert(active.clone()) {
                                self.git.request_index(&root, rel);
                            }
                        }
                    }
                }
                crate::git::GitResult::Diff { diff, .. } => {
                    self.git_diff = diff.ok();
                    self.git_diff_gen += 1;
                }
                crate::git::GitResult::Refs(_) => {}
                crate::git::GitResult::Index { path, text } => {
                    self.git_index_pending.remove(&path);
                    let unchanged = self
                        .git_index
                        .get(&path)
                        .is_some_and(|existing| existing.as_deref() == text.as_deref());
                    if !unchanged {
                        const MAX_GIT_INDEX_ENTRIES: usize = 32;
                        if self.git_index.len() >= MAX_GIT_INDEX_ENTRIES
                            && !self.git_index.contains_key(&path)
                        {
                            if let Some(evict) = self
                                .git_index
                                .keys()
                                .find(|k| self.active.as_ref() != Some(*k))
                                .cloned()
                            {
                                self.git_index.remove(&evict);
                            }
                        }
                        self.git_index.insert(path, text.map(Arc::<str>::from));
                    }
                }
            }
        }
        if self.index_active != self.active {
            self.index_active = self.active.clone();
            if let (Some(active), Some(snap)) = (&self.active, &self.git.snapshot) {
                if let Ok(rel) = active.strip_prefix(&snap.root) {
                    if self.git_index_pending.insert(active.clone()) {
                        let root = snap.root.clone();
                        self.git.request_index(&root, rel.to_path_buf());
                    }
                }
            }
        }
        // A revision catches same-length edits, and the path prevents stale
        // markers when switching between equally sized files.
        if let Some(active) = &self.active {
            if let Some(buf) = self.workspace.as_ref().and_then(|w| w.get(active)) {
                let baseline = self.git_index.get(active).and_then(Option::as_ref);
                if !self
                    .gutter_source
                    .as_ref()
                    .is_some_and(|(path, base, revision)| {
                        let same_base = match (base.as_ref(), baseline) {
                            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                            (None, None) => true,
                            _ => false,
                        };
                        path == active && same_base && *revision == buf.revision()
                    })
                {
                    self.gutter_marks = baseline.map(|base| {
                        let old: Vec<String> = base.split('\n').map(str::to_string).collect();
                        crate::ui_editor::gutter_markers(&old, buf.lines())
                    });
                    self.gutter_source = Some((active.clone(), baseline.cloned(), buf.revision()));
                }
            }
        }
        self.poll_diagnostics();
        self.lsp.poll();
        let agent_effect = self.agent.poll();
        if !agent_effect.reload_paths.is_empty() {
            self.reload_paths(&agent_effect.reload_paths);
            if let Some(ws) = self.workspace.as_mut() {
                ws.refresh();
            }
        }
        if agent_effect.refresh_git {
            if let Some(ws) = &self.workspace {
                self.git.request_status(ws.root.clone());
            }
        }
        if let Some(msg) = agent_effect.notice {
            self.status(msg);
        }
        if self.lsp.diagnostics_version != self.lsp_diagnostics_seen {
            self.lsp_diagnostics_seen = self.lsp.diagnostics_version;
            self.merge_diagnostics();
        }
        if self.lsp.has_open_docs() {
            let open: std::collections::HashSet<&Path> =
                self.tabs.iter().map(PathBuf::as_path).collect();
            self.lsp.retain_open(&open);
        }
        self.update_title(ctx);

        let agent_full = self.agent_is_maximized();
        match self.layout {
            crate::studio::UiLayout::Horizon => {
                crate::horizon::bridge(self, ctx);
                crate::horizon::dock(self, ctx);
                crate::ui_sidebar::show(self, ctx);
                crate::horizon::inspector::show(self, ctx);
                crate::ui_bottom::show(self, ctx);
                crate::ui_editor::show(self, ctx);
            }
            crate::studio::UiLayout::Studio => {
                crate::studio::header(self, ctx);
                crate::ui_sidebar::show(self, ctx);
                if !agent_full {
                    crate::ui_agent::show_side_panel(self, ctx);
                }
                crate::ui_bottom::show(self, ctx);
                crate::ui_editor::show(self, ctx);
            }
            crate::studio::UiLayout::Classic => {
                self.show_menu(ctx);
                self.show_status(ctx);
                crate::ui_sidebar::show(self, ctx);
                if !agent_full {
                    crate::ui_agent::show_side_panel(self, ctx);
                }
                crate::ui_bottom::show(self, ctx);
                crate::ui_editor::show(self, ctx);
            }
        }
        if agent_full {
            crate::ui_agent::show_overlay(self, ctx);
        }
        self.show_palette(ctx);
        self.show_dialogs(ctx);
        crate::ui_agent::show_dialogs(self, ctx);
        if self.picker_task.is_some() {
            egui::Modal::new(egui::Id::new("native-picker"))
                .frame(egui::Frame::NONE)
                .backdrop_color(egui::Color32::from_black_alpha(30))
                .show(ctx, |_| {});
        }

        // Opt-in UI regression captures use the app's framebuffer, never
        // the rest of the desktop. Production sessions have no capture timer.
        if let Some((path, start, requested)) = &mut self.capture {
            if let Some(image) = ctx.input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            }) {
                let rgba: Vec<u8> = image
                    .pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_srgba_unmultiplied())
                    .collect();
                if let Err(error) = image::save_buffer(
                    &*path,
                    &rgba,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                ) {
                    eprintln!("Capture failed: {error}");
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                self.quit_confirmed = true;
            } else if !*requested
                && start.elapsed()
                    > std::time::Duration::from_secs_f32(
                        std::env::var("OXIDE_CAPTURE_DELAY")
                            .ok()
                            .and_then(|v| v.parse::<f32>().ok())
                            .filter(|v| v.is_finite() && *v >= 0.0)
                            .unwrap_or(2.0),
                    )
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                *requested = true;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }

        if !minimized && (self.terminal.is_busy() || self.diag_busy || self.agent.is_busy()) {
            let delay = if focused { 100 } else { 250 };
            ctx.request_repaint_after(std::time::Duration::from_millis(delay));
        }
    }
}

pub(crate) fn title_drag_space(ui: &mut egui::Ui, width: f32) {
    if width > 0.0 {
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(width, ui.available_height()),
            egui::Sense::drag(),
        );
        if response.drag_started_by(egui::PointerButton::Primary)
            && response
                .interact_pointer_pos()
                .is_some_and(|pos| rect.contains(pos))
        {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            ui.ctx().data_mut(|d| d.insert_temp(window_drag_id(), true));
        }
    }
}

fn window_drag_id() -> egui::Id {
    egui::Id::new("oxide-native-window-drag")
}

/// A native window move (`StartDrag`) hands the pointer to the compositor,
/// which keeps the button release: X11 window managers and Wayland
/// compositors both do. egui would then believe the button is still held
/// and swallow the next click on any header button. Once pointer events
/// reach the app again, synthesize the missing release first.
fn release_after_window_drag(ctx: &egui::Context, raw: &mut egui::RawInput) {
    if !ctx.data(|d| d.get_temp::<bool>(window_drag_id()).unwrap_or(false)) {
        return;
    }
    let mut pos = None;
    let mut released = false;
    for event in &raw.events {
        match event {
            egui::Event::PointerMoved(p) => {
                pos.get_or_insert(*p);
            }
            egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                ..
            } => {
                pos.get_or_insert(*p);
                released |= !*pressed;
                break;
            }
            egui::Event::PointerGone => {
                pos.get_or_insert(egui::Pos2::ZERO);
            }
            _ => {}
        }
    }
    let Some(pos) = pos else {
        return;
    };
    ctx.data_mut(|d| d.remove_temp::<bool>(window_drag_id()));
    if released || !ctx.input(|i| i.pointer.primary_down()) {
        return;
    }
    let pos = ctx.input(|i| i.pointer.latest_pos()).unwrap_or(pos);
    raw.events.insert(
        0,
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: raw.modifiers,
        },
    );
}

pub fn run(paths: Vec<PathBuf>) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 840.0])
            .with_min_inner_size([960.0, 620.0])
            .with_title("OxideCode")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!(
                    "../packaging/icons/oxide-code-256.png"
                ))
                .unwrap_or_default(),
            ),
        ..Default::default()
    };
    eframe::run_native(
        "oxide-code",
        options,
        Box::new(move |cc| Ok(Box::new(OxideApp::new(cc, &paths)) as Box<dyn eframe::App>)),
    )
}

#[cfg(test)]
mod interaction_tests {
    use super::*;

    #[test]
    fn header_buttons_never_start_a_window_drag() {
        let ctx = egui::Context::default();
        let mut app = OxideApp::empty(&ctx);
        app.bottom_tab = BottomTab::Problems;
        theme::apply(&ctx, &app.theme, app.font_size, false);
        let frame = |app: &mut OxideApp, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1366.0, 850.0),
                )),
                events,
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| app.show_menu(ctx));
            output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::ViewportCommand::StartDrag))
        };
        frame(&mut app, vec![]);
        let press = |app: &mut OxideApp, x, pressed| {
            let pos = egui::pos2(x, 18.0);
            frame(
                app,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            )
        };
        let click = |app: &mut OxideApp, x| {
            assert!(!press(app, x, true));
            assert!(!press(app, x, false));
        };
        for open in [false, true] {
            click(&mut app, 1342.);
            assert_eq!(app.bottom_open, open);
            click(&mut app, 1318.);
            assert_eq!(app.sidebar_open, open);
        }
        for open in [true, false] {
            click(&mut app, 26.);
            assert_eq!(
                egui::Popup::is_id_open(&ctx, egui::Id::new(("main-menu", "File"))),
                open
            );
        }
        assert!(press(&mut app, 520., true));
    }

    #[test]
    fn first_header_click_after_window_drag_is_not_swallowed() {
        let ctx = egui::Context::default();
        let mut app = OxideApp::empty(&ctx);
        app.bottom_tab = BottomTab::Problems;
        theme::apply(&ctx, &app.theme, app.font_size, false);
        let frame = |app: &mut OxideApp, events| {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1366.0, 850.0),
                )),
                events,
                ..Default::default()
            };
            eframe::App::raw_input_hook(app, &ctx, &mut input);
            let _ = ctx.run(input, |ctx| app.show_menu(ctx));
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(&mut app, vec![]);
        // Press on blank title space: a native move starts and the
        // compositor keeps the release.
        let gap = egui::pos2(520.0, 18.0);
        frame(
            &mut app,
            vec![egui::Event::PointerMoved(gap), button(gap, true)],
        );
        // The pointer comes back over the panel toggle; one click toggles.
        let toggle = egui::pos2(1342.0, 18.0);
        let open = app.bottom_open;
        frame(&mut app, vec![egui::Event::PointerMoved(toggle)]);
        assert_eq!(
            app.bottom_open, open,
            "the synthetic release is not a click"
        );
        frame(&mut app, vec![button(toggle, true)]);
        frame(&mut app, vec![button(toggle, false)]);
        assert_eq!(app.bottom_open, !open);
    }
}
