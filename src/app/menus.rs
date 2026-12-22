//! The menu and keyboard dispatcher share the same command bindings.
use super::*;
use egui::{Key, KeyboardShortcut, Modifiers as Mods, Popup, Ui, ViewportCommand};

const CMD: Mods = Mods::COMMAND;
const SHIFT: Mods = CMD.plus(Mods::SHIFT);

#[derive(Clone, Copy)]
enum Binding {
    None,
    Key(KeyboardShortcut),
    Chord(KeyboardShortcut),
    // Normal typing shortcuts are already handled by the focused text widget.
    Editor(KeyboardShortcut),
}

type Action = fn(&mut OxideApp);

enum Entry {
    Item(&'static str, Binding, Action),
    Separator,
    Recent,
    Layouts,
    Themes,
}
use Entry::*;

const fn item(label: &'static str, action: Action) -> Entry {
    Item(label, Binding::None, action)
}
const fn key(label: &'static str, mods: Mods, key: Key, action: Action) -> Entry {
    Item(
        label,
        Binding::Key(KeyboardShortcut::new(mods, key)),
        action,
    )
}
const fn chord(label: &'static str, mods: Mods, key: Key, action: Action) -> Entry {
    Item(
        label,
        Binding::Chord(KeyboardShortcut::new(mods, key)),
        action,
    )
}
const fn editor(label: &'static str, key: Key, action: Action) -> Entry {
    Item(
        label,
        Binding::Editor(KeyboardShortcut::new(CMD, key)),
        action,
    )
}

const MENUS: &[(&str, &[Entry])] = &[
    (
        "File",
        &[
            key("New File…", CMD, Key::N, |a| {
                a.run_palette_item("New File…")
            }),
            key("New Window", SHIFT, Key::N, OxideApp::new_window),
            item("New Folder…", |a| a.run_palette_item("New Folder…")),
            item("New Rust Project…", |a| {
                a.run_palette_item("New Rust Project…")
            }),
            Separator,
            key("Open File…", CMD, Key::O, |a| a.pick(Picker::Files)),
            chord("Open Folder…", CMD, Key::O, |a| a.pick(Picker::Folder)),
            Recent,
            Separator,
            key("Save", CMD, Key::S, OxideApp::save_active),
            key("Save As…", SHIFT, Key::S, |a| a.pick(Picker::SaveAs)),
            chord("Save All", Mods::NONE, Key::S, OxideApp::save_all),
            Separator,
            key("Settings", CMD, Key::Comma, |a| {
                a.show_activity(Activity::Settings)
            }),
            Separator,
            key("Close Editor", CMD, Key::W, OxideApp::close_editor),
            chord("Close All Editors", Mods::NONE, Key::W, |a| {
                a.close_diff();
                a.close_all();
            }),
            chord(
                "Close Saved Editors",
                Mods::NONE,
                Key::U,
                OxideApp::close_saved,
            ),
            chord("Close Folder", Mods::NONE, Key::F, OxideApp::close_folder),
            Separator,
            key("Exit", CMD, Key::Q, |a| {
                a.ctx.send_viewport_cmd(ViewportCommand::Close)
            }),
        ],
    ),
    (
        "Edit",
        &[
            editor("Undo", Key::Z, |a| a.editor_key(Key::Z)),
            editor("Redo", Key::Y, |a| a.editor_key(Key::Y)),
            Separator,
            editor("Cut", Key::X, |a| a.clipboard(ViewportCommand::RequestCut)),
            editor("Copy", Key::C, |a| {
                a.clipboard(ViewportCommand::RequestCopy)
            }),
            editor("Paste", Key::V, |a| {
                a.clipboard(ViewportCommand::RequestPaste)
            }),
            Separator,
            key("Find", CMD, Key::F, |a| a.find_in_editor(false)),
            key("Replace", CMD, Key::H, |a| a.find_in_editor(true)),
            key("Find Next", Mods::NONE, Key::F3, |a| {
                a.find.open = true;
                a.find.next = 1;
            }),
            key("Find Previous", Mods::SHIFT, Key::F3, |a| {
                a.find.open = true;
                a.find.next = -1;
            }),
            key("Find in Files", SHIFT, Key::F, |a| {
                a.show_activity(Activity::Search)
            }),
            Separator,
            key(
                "Format Document",
                Mods::SHIFT.plus(Mods::ALT),
                Key::F,
                OxideApp::format_document,
            ),
            key("Trigger Suggest", Mods::CTRL, Key::Space, |a| {
                a.intellisense.completion_requested = true
            }),
            item("Insert Snippet…", |a| a.show_snippets = true),
            item("Surgical Timespan Un-Patch…", |a| {
                crate::ui_patch::open(a, crate::ui_patch::PatchSource::Local)
            }),
            Separator,
            item("Copy Path", |a| a.copy_path(false)),
            item("Copy Relative Path", |a| a.copy_path(true)),
        ],
    ),
    (
        "Selection",
        &[
            editor("Select All", Key::A, |a| a.select_all_requested = true),
            key("Select Line", CMD, Key::L, OxideApp::select_line),
        ],
    ),
    (
        "View",
        &[
            key("Command Palette…", SHIFT, Key::P, |a| a.open_palette(">")),
            Separator,
            key("Explorer", SHIFT, Key::E, |a| {
                a.show_activity(Activity::Explorer)
            }),
            item("Search", |a| a.show_activity(Activity::Search)),
            key("Source Control", SHIFT, Key::G, |a| {
                a.show_activity(Activity::Git)
            }),
            key("Run and Debug", SHIFT, Key::D, |a| {
                a.show_activity(Activity::Debug)
            }),
            key("Extensions", SHIFT, Key::X, |a| {
                a.show_activity(Activity::Extensions)
            }),
            item("GitLens Supercharged", |a| {
                a.ext.set_enabled(crate::ext::ExtensionId::GitLens, true);
                a.show_activity(Activity::GitLens);
            }),
            item("Docker & Containers", |a| {
                a.ext.set_enabled(crate::ext::ExtensionId::Docker, true);
                a.show_activity(Activity::Docker);
            }),
            item("REST API Client", |a| {
                a.ext.set_enabled(crate::ext::ExtensionId::RestClient, true);
                a.show_activity(Activity::RestClient);
                a.ext.active_workbench = Some(crate::ext::WorkbenchView::RestClient);
            }),
            item("TODOs & Bookmarks", |a| {
                a.ext
                    .set_enabled(crate::ext::ExtensionId::TodoBookmarks, true);
                a.show_activity(Activity::Todos);
            }),
            item("Tasks & Local Ports", |a| {
                a.ext.set_enabled(crate::ext::ExtensionId::TasksPorts, true);
                a.show_activity(Activity::Tasks);
            }),
            item("SQLite Explorer", |a| {
                a.ext.set_enabled(crate::ext::ExtensionId::Sqlite, true);
                a.show_activity(Activity::Database);
            }),
            key(
                "Toggle Line Bookmark",
                CMD.plus(Mods::ALT),
                Key::K,
                OxideApp::toggle_bookmark_at_cursor,
            ),
            Separator,
            key("Problems", SHIFT, Key::M, |a| {
                a.show_panel(BottomTab::Problems)
            }),
            key("Output", SHIFT, Key::U, |a| a.show_panel(BottomTab::Output)),
            key("Terminal", CMD, Key::Backtick, OxideApp::toggle_terminal),
            Separator,
            key("Toggle Primary Side Bar", CMD, Key::B, |a| {
                a.sidebar_open = !a.sidebar_open
            }),
            key("Toggle Panel", CMD, Key::J, OxideApp::toggle_panel),
            key("Split Editor Right", CMD, Key::Backslash, |a| {
                a.split_open = !a.split_open
            }),
            item("Toggle Minimap", |a| {
                a.minimap_enabled = !a.minimap_enabled;
                a.save_config();
            }),
            item("Toggle Diff vs Saved", |a| a.diff_mode = !a.diff_mode),
            item("Toggle Live Inspector", |a| {
                a.inspector_open = !a.inspector_open;
                a.save_config();
            }),
            key(
                "Toggle Agent Harness",
                SHIFT,
                Key::A,
                OxideApp::toggle_agent,
            ),
            key(
                "Open Agent Window (Overlay)",
                SHIFT,
                Key::L,
                OxideApp::toggle_agent_maximized,
            ),
            Layouts,
            Themes,
        ],
    ),
    (
        "Go",
        &[
            key(
                "Previous Editor",
                Mods::CTRL.plus(Mods::SHIFT),
                Key::Tab,
                |a| a.cycle_tab(true),
            ),
            key("Next Editor", Mods::CTRL, Key::Tab, |a| a.cycle_tab(false)),
            Separator,
            key("Go to File…", CMD, Key::P, OxideApp::quick_open),
            key("Go to Symbol in Editor…", SHIFT, Key::O, |a| {
                a.open_palette("@")
            }),
            key("Go to Line/Column…", CMD, Key::G, |a| a.open_palette(":")),
            Separator,
            key("Go to Definition", Mods::NONE, Key::F12, |a| {
                a.intellisense.definition_requested = true
            }),
            item("Restart Language Server", OxideApp::restart_language_server),
        ],
    ),
    (
        "Run",
        &[
            key("Run Without Debugging", Mods::NONE, Key::F5, |a| {
                a.run_cargo("run")
            }),
            Separator,
            key("Run cargo check", SHIFT, Key::B, |a| a.run_cargo("check")),
            item("Run cargo build", |a| a.run_cargo("build")),
            item("Run cargo test", |a| a.run_cargo("test")),
            item("Run cargo clippy", |a| a.run_cargo("clippy")),
        ],
    ),
    (
        "Terminal",
        &[
            key("New Terminal", SHIFT, Key::Backtick, |a| {
                a.pty.new_session();
                a.show_panel(BottomTab::Terminal);
            }),
            item("Split Terminal", |a| {
                a.pty.split_session();
                a.show_panel(BottomTab::Terminal);
            }),
            item("Clear Terminal", |a| {
                if let Some(id) = a.pty.panes.target() {
                    a.pty.send(id, b"\x0c");
                }
            }),
            item("Kill Terminal", |a| {
                if let Some(id) = a.pty.panes.target() {
                    a.pty.kill(id);
                }
            }),
            Separator,
            item("Open Terminal as Editor Tab (Studio)", |a| {
                if !a.layout.is_studio() {
                    a.set_layout(crate::studio::UiLayout::Studio);
                }
                a.open_terminal_in_editor();
            }),
            item("Dock Terminal to Bottom Panel (Studio)", |a| {
                if !a.layout.is_studio() {
                    a.set_layout(crate::studio::UiLayout::Studio);
                }
                a.dock_terminal_to_bottom();
            }),
            Separator,
            item("Run Build Task", |a| a.run_cargo("build")),
        ],
    ),
    (
        "Help",
        &[
            item("Show All Commands", |a| a.open_palette(">")),
            Separator,
            item("About OxideCode", |a| a.show_about = true),
        ],
    ),
];

fn top_menu_icon(name: &str) -> Option<char> {
    Some(match name {
        "File" => ci::FILE,
        "Edit" => ci::EDIT,
        "Selection" => ci::LIST_FLAT,
        "View" => ci::LAYOUT_SIDEBAR_LEFT,
        "Go" => ci::ARROW_RIGHT,
        "Run" => ci::PLAY,
        "Terminal" => ci::TERMINAL,
        "Help" => ci::INFO,
        _ => return None,
    })
}

fn menu_item_icon(label: &str) -> Option<char> {
    Some(match label {
        "New File…" => ci::NEW_FILE,
        "New Folder…" => ci::NEW_FOLDER,
        "New Rust Project…" => ci::FILE_CODE,
        "Open File…" => ci::FILE,
        "Open Folder…" => ci::FOLDER_OPENED,
        "Settings" => ci::SETTINGS_GEAR,
        "Close Editor" | "Close All Editors" | "Close Folder" | "Exit" => ci::CLOSE,
        "Undo" => ci::DISCARD,
        "Find" | "Find in Files" | "Search" => ci::SEARCH,
        "Replace" => ci::REPLACE,
        "Copy" | "Copy Path" | "Copy Relative Path" => ci::COPY,
        "Insert Snippet…" => ci::SYMBOL_SNIPPET,
        "Trigger Suggest" => ci::LIGHTBULB,
        "Command Palette…" | "Show All Commands" => ci::SYMBOL_EVENT,
        "Explorer" => ci::FILES,
        "Source Control" => ci::SOURCE_CONTROL,
        "Run and Debug" => ci::DEBUG_ALT,
        "Extensions" => ci::EXTENSIONS,
        "Problems" => ci::WARNING,
        "Output" => ci::LIST_FLAT,
        "Terminal" | "New Terminal" => ci::TERMINAL,
        "Toggle Primary Side Bar" => ci::LAYOUT_SIDEBAR_LEFT,
        "Toggle Panel" => ci::LAYOUT_PANEL,
        "Split Editor Right" | "Split Terminal" => ci::SPLIT_HORIZONTAL,
        "Toggle Diff vs Saved" => ci::DIFF,
        "Clear Terminal" => ci::CLEAR_ALL,
        "Kill Terminal" => ci::TRASH,
        "Previous Editor" => ci::ARROW_LEFT,
        "Next Editor" => ci::ARROW_RIGHT,
        "Go to File…" => ci::GO_TO_FILE,
        "Go to Symbol in Editor…" => ci::SYMBOL_STRUCT,
        "Go to Definition" => ci::SYMBOL_METHOD,
        "Restart Language Server" => ci::REFRESH,
        "Run Without Debugging"
        | "Run cargo check"
        | "Run cargo build"
        | "Run cargo test"
        | "Run cargo clippy"
        | "Run Build Task" => ci::PLAY,
        "About OxideCode" => ci::INFO,
        _ => return None,
    })
}

fn shortcut(key: Key, modifiers: Mods, chord: bool) -> Option<&'static Entry> {
    MENUS.iter().flat_map(|(_, items)| *items).find(|item| {
        let binding = match item {
            Item(_, Binding::Key(k), _) if !chord => k,
            Item(_, Binding::Chord(k), _) if chord => k,
            _ => return false,
        };
        binding.logical_key == key && modifiers.matches_exact(binding.modifiers)
    })
}

impl OxideApp {
    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.picker_task.is_some()
            || self.unsaved_action.is_some()
            || self.confirm_delete.is_some()
            || self.confirm_discard.is_some()
            || self.replace_confirm.is_some()
        {
            self.chord_start = None;
            return;
        }
        if self.chord_start.is_some_and(|t| t.elapsed().as_secs() >= 5) {
            self.chord_start = None;
        }
        let mut commands = Vec::new();
        let mut chord = self.chord_start.is_some();
        ctx.input_mut(|input| {
            let mut skip_text = None;
            input.events.retain(|event| {
                if let egui::Event::Text(text) = event {
                    return !skip_text
                        .take()
                        .is_some_and(|key: Key| text.eq_ignore_ascii_case(key.name()));
                }
                let egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } = event
                else {
                    return true;
                };
                if *key == Key::K && modifiers.matches_exact(CMD) {
                    chord = true;
                    return false;
                }
                let second = std::mem::take(&mut chord);
                if let Some(command) = shortcut(*key, *modifiers, second) {
                    if !repeat {
                        commands.push(command);
                    }
                    if second {
                        skip_text = Some(*key);
                    }
                    return false;
                }
                !second || *key != Key::Escape
            });
        });
        if chord && self.chord_start.is_none() {
            self.chord_start = Some(Instant::now());
            self.status("Waiting for second key of chord…".into());
        } else if !chord && self.chord_start.take().is_some() {
            self.status_msg.clear();
        }
        for entry in commands {
            if let Item(label, _, action) = entry {
                if self.command_enabled(label) {
                    action(self);
                }
            }
        }
    }

    fn has_editable_file(&self) -> bool {
        !self.terminal_in_editor_tab()
            && self.git_diff.is_none()
            && self
                .active
                .as_ref()
                .is_some_and(|p| self.workspace.as_ref().and_then(|ws| ws.get(p)).is_some())
    }

    pub(crate) fn source_editor_visible(&self) -> bool {
        self.has_editable_file()
            && !self.diff_mode
            && self
                .active
                .as_ref()
                .is_some_and(|p| !self.preview.wants_preview(p))
            && !(self.json_view.tree && self.active_language() == Language::Json)
    }

    fn command_enabled(&self, label: &str) -> bool {
        match label {
            "Undo" | "Redo" | "Cut" | "Copy" | "Paste" | "Select All" | "Select Line" | "Find"
            | "Replace" | "Find Next" | "Find Previous" | "Insert Snippet…" | "Trigger Suggest"
            | "Go to Definition" => self.source_editor_visible(),
            "Save"
            | "Save As…"
            | "Format Document"
            | "Go to Symbol in Editor…"
            | "Go to Line/Column…"
            | "Toggle Diff vs Saved"
            | "Split Editor Right" => self.has_editable_file(),
            "Close Folder"
            | "New File…"
            | "New Folder…"
            | "Go to File…"
            | "Find in Files"
            | "Run Without Debugging"
            | "Run cargo check"
            | "Run cargo build"
            | "Run cargo test"
            | "Run cargo clippy"
            | "Surgical Timespan Un-Patch…"
            | "Run Build Task" => self.workspace.is_some(),
            "Copy Path" | "Copy Relative Path" | "Restart Language Server" => self.active.is_some(),
            "Close Editor" | "Close All Editors" => {
                self.git_diff.is_some() || self.terminal_tab_open || !self.tabs.is_empty()
            }
            "Previous Editor" | "Next Editor" => self.tabs.len() > 1,
            "Clear Terminal" | "Kill Terminal" => self.pty.panes.target().is_some(),
            "Save All" => self
                .workspace
                .as_ref()
                .is_some_and(|ws| !ws.dirty_paths().is_empty()),
            _ => true,
        }
    }

    pub(super) fn menu_buttons(&mut self, ui: &mut Ui) {
        let id = |name: &str| egui::Id::new(("main-menu", name));
        let mut open = MENUS
            .iter()
            .position(|(name, _)| Popup::is_id_open(ui.ctx(), id(name)));
        let mut buttons = vec![];
        ui.visuals_mut().selection.bg_fill = self.theme.list_hover;
        for (i, (name, _)) in MENUS.iter().enumerate() {
            let response = ui.add(
                egui::Button::new(*name)
                    .selected(open == Some(i))
                    .min_size(egui::vec2(0.0, 24.0)),
            );
            if response.hovered() && !response.clicked() && open.is_some() && open != Some(i) {
                Popup::open_id(ui.ctx(), id(name));
                open = Some(i);
            }
            buttons.push(response);
        }
        for ((name, items), button) in MENUS.iter().zip(buttons) {
            crate::ui_menu::popup_menu(&button, &self.theme)
                .id(id(name))
                .show(|ui| self.menu_entries(ui, items));
        }
    }

    /// The rows of one menu, shared by the menu bar and the Studio menu.
    fn menu_entries(&mut self, ui: &mut Ui, items: &[Entry]) {
        let theme = self.theme.clone();
        crate::ui_menu::apply_style(ui, &theme);
        ui.set_min_width(220.0);
        for entry in items {
            match entry {
                Separator => {
                    crate::ui_menu::separator(ui, &theme);
                }
                Recent => {
                    crate::ui_menu::submenu(
                        ui,
                        &theme,
                        Some(ci::FOLDER_OPENED),
                        "Open Recent",
                        |ui| self.recent_menu(ui),
                    );
                }
                Layouts => {
                    crate::ui_menu::submenu(
                        ui,
                        &theme,
                        Some(ci::LAYOUT_SIDEBAR_LEFT),
                        "Layout",
                        |ui| {
                            ui.set_min_width(248.0);
                            for (layout, label, detail) in [
                                (
                                    crate::studio::UiLayout::Horizon,
                                    "Horizon",
                                    "3-Plane + Dock",
                                ),
                                (
                                    crate::studio::UiLayout::Studio,
                                    "Studio",
                                    "Floating Islands",
                                ),
                                (crate::studio::UiLayout::Classic, "Classic", "VS Code"),
                            ] {
                                if crate::ui_menu::check_item(
                                    ui,
                                    &theme,
                                    self.layout == layout,
                                    label,
                                    detail,
                                )
                                .clicked()
                                {
                                    self.set_layout(layout);
                                    ui.close();
                                }
                            }
                        },
                    );
                }
                Themes => {
                    crate::ui_menu::submenu(
                        ui,
                        &theme,
                        Some(ci::SYMBOL_COLOR),
                        "Color Theme",
                        |ui| {
                            ui.set_width(236.0);
                            egui::ScrollArea::vertical()
                                .max_height(380.0)
                                .show(ui, |ui| {
                                    for (name, kind) in ThemeKind::all() {
                                        if crate::ui_menu::check_item(
                                            ui,
                                            &theme,
                                            self.extension_theme.is_none()
                                                && self.theme_kind == *kind,
                                            name,
                                            "",
                                        )
                                        .clicked()
                                        {
                                            self.select_theme(*kind);
                                            ui.close();
                                        }
                                    }
                                });
                        },
                    );
                }
                Item(label, binding, action) => {
                    let keys = match binding {
                        Binding::Key(k) | Binding::Editor(k) => ui.ctx().format_shortcut(k),
                        Binding::Chord(k) => format!(
                            "{} {}",
                            ui.ctx()
                                .format_shortcut(&KeyboardShortcut::new(CMD, Key::K)),
                            ui.ctx().format_shortcut(k)
                        ),
                        Binding::None => String::new(),
                    }
                    .replace("Comma", ",")
                    .replace("Backtick", "`")
                    .replace("Backslash", "\\");
                    let icon = menu_item_icon(label);
                    if crate::ui_menu::item(
                        ui,
                        &theme,
                        icon,
                        label,
                        &keys,
                        self.command_enabled(label),
                    )
                    .clicked()
                    {
                        ui.close();
                        self.menu_action = Some(*action);
                        ui.ctx().request_repaint();
                    }
                }
            }
        }
    }

    /// Studio/Horizon header menu: every top-level menu as a submenu of one button.
    pub(crate) fn studio_menu(&mut self, ui: &mut Ui) {
        let theme = self.theme.clone();
        crate::ui_menu::apply_style(ui, &theme);
        ui.set_min_width(188.0);
        for (name, items) in MENUS {
            crate::ui_menu::submenu(ui, &theme, top_menu_icon(name), name, |ui| {
                self.menu_entries(ui, items)
            });
        }
    }

    pub(super) fn new_window(&mut self) {
        let result = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .arg("--")
                .arg(self.cwd())
                .spawn()
        });
        match result {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(error) => self.status(format!("Cannot open a new window: {error}")),
        }
    }

    pub(crate) fn show_activity(&mut self, activity: Activity) {
        self.agent_maximized = false;
        if self.layout.is_horizon() && activity == Activity::Git {
            self.inspector_tab = crate::horizon::InspectorTab::Git;
            self.inspector_open = true;
            return;
        }
        self.activity = activity;
        self.sidebar_open = true;
    }

    pub(crate) fn show_panel(&mut self, panel: BottomTab) {
        if panel == BottomTab::Terminal
            && self.layout.is_studio()
            && self.studio_terminal_mode == crate::studio::StudioTerminalMode::EditorTab
        {
            self.focus_terminal_tab();
            return;
        }
        self.show_panel_in_bottom(panel);
    }

    pub(crate) fn show_panel_in_bottom(&mut self, panel: BottomTab) {
        self.agent_maximized = false;
        self.bottom_open = true;
        self.bottom_tab = panel;
        if panel == BottomTab::Terminal {
            self.terminal_tab_active = false;
            self.terminal_tab_open = false;
            self.pty.ensure_session();
            if let Some(id) = self.pty.panes.target() {
                self.pty.focus_pane(id);
            }
        } else {
            self.pty.unfocus();
            self.term_pane_rects.clear();
        }
        self.ctx.request_repaint();
    }

    pub(crate) fn hide_panel(&mut self) {
        self.bottom_open = false;
        if !self.terminal_in_editor_tab() {
            self.term_pane_rects.clear();
            self.pty.unfocus();
        }
        if !self.modal_open() && self.source_editor_visible() {
            self.focus_editor();
        }
        self.ctx.request_repaint();
    }

    pub(crate) fn restart_language_server(&mut self) {
        match self.active.clone() {
            Some(active) => {
                self.lsp.restart_for(&active);
                self.intellisense.close();
                self.status("Restarting language server…".into());
            }
            None => self.lsp.restart(),
        }
    }

    pub(crate) fn toggle_panel(&mut self) {
        if self.bottom_open {
            self.hide_panel();
        } else if self.layout.is_studio()
            && self.studio_terminal_mode == crate::studio::StudioTerminalMode::EditorTab
            && self.bottom_tab == BottomTab::Terminal
        {
            self.toggle_terminal();
        } else {
            self.show_panel(self.bottom_tab);
        }
    }

    pub(crate) fn toggle_terminal(&mut self) {
        if self.layout.is_studio()
            && self.studio_terminal_mode == crate::studio::StudioTerminalMode::EditorTab
        {
            if self.terminal_in_editor_tab() {
                self.close_terminal_tab();
            } else {
                self.focus_terminal_tab();
            }
            return;
        }
        if self.bottom_open && self.bottom_tab == BottomTab::Terminal {
            self.hide_panel();
        } else {
            self.show_panel(BottomTab::Terminal);
        }
    }

    pub(crate) fn quick_open(&mut self) {
        self.open_palette("");
        self.refresh_file_list();
    }

    pub(crate) fn close_diff(&mut self) {
        self.git_diff = None;
        self.git.cancel_diff();
    }

    fn close_editor(&mut self) {
        if self.git_diff.is_some() {
            self.close_diff();
        } else if self.terminal_in_editor_tab() {
            self.close_terminal_tab();
        } else if let Some(path) = self.active.clone() {
            self.close_tab(&path);
        }
    }

    pub(super) fn cycle_tab(&mut self, back: bool) {
        if let Some(i) = self
            .tabs
            .iter()
            .position(|p| Some(p) == self.active.as_ref())
        {
            let n = self.tabs.len();
            let next = if back { (i + n - 1) % n } else { (i + 1) % n };
            self.close_diff();
            self.active = Some(self.tabs[next].clone());
            self.editor_for = None;
        }
    }

    fn find_in_editor(&mut self, replace: bool) {
        self.find.open = true;
        self.find.focus = true;
        self.find.replace_open = replace;
    }

    fn copy_path(&self, relative: bool) {
        if let (Some(ws), Some(path)) = (&self.workspace, &self.active) {
            self.ctx.copy_text(if relative {
                ws.rel_path(path)
            } else {
                path.display().to_string()
            });
        }
    }

    pub(crate) fn focus_editor(&mut self) {
        if let Some(path) = &self.active {
            self.pty.unfocus();
            self.ctx
                .memory_mut(|m| m.request_focus(egui::Id::new(("source-editor", path))));
        }
    }

    fn editor_key(&mut self, key: Key) {
        self.focus_editor();
        self.ctx.input_mut(|input| {
            input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: CMD,
            })
        });
    }

    fn clipboard(&mut self, action: ViewportCommand) {
        self.focus_editor();
        self.ctx.send_viewport_cmd(action);
    }

    fn select_line(&mut self) {
        if let (Some(path), Some(ws)) = (&self.active, &self.workspace) {
            if let Some(buf) = ws.get(path) {
                let line = self.cursor.0.saturating_sub(1);
                let start = buf.offset_from_line_col(line, 0);
                let end = if line + 1 < buf.line_count() {
                    buf.offset_from_line_col(line + 1, 0)
                } else {
                    buf.offset_from_line_col(line, usize::MAX)
                };
                self.pending_selection = Some((path.clone(), start..end));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcuts_distinguish_shift_and_chords() {
        for (key, mods, chord, title) in [
            (Key::F, CMD, false, "Find"),
            (Key::F, SHIFT, false, "Find in Files"),
            (Key::G, SHIFT, false, "Source Control"),
            (Key::O, CMD, false, "Open File…"),
            (Key::O, CMD, true, "Open Folder…"),
            (Key::S, SHIFT, false, "Save As…"),
            (Key::Backtick, SHIFT, false, "New Terminal"),
        ] {
            assert!(matches!(shortcut(key,mods,chord), Some(Item(label,..)) if *label==title));
        }
    }
}
