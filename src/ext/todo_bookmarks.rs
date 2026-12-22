//! TODO Tree & Code Bookmarks built-in extension:
//! - Async workspace scanner (gitignore-aware via `ignore`) for TODO, FIXME, BUG,
//!   HACK, NOTE, OPTIMIZE, and XXX tags with tag-pill filtering and File/Tag grouping.
//! - Persistent line bookmarks with custom labels, gutter ribbon markers, next/prev jump.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, FontId, Margin, Pos2, Rect, Sense, Ui, Vec2};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::app::OxideApp;
use crate::ext::ui_shared::{
    badge_pill, card_border, card_fill, empty_state, filter_chip, hairline, icon_btn, pill_button,
    row_hover_fill, search_input, section_header, segmented_tabs, truncate_str,
};
use crate::icons::{self, ci};
use crate::theme::Theme;

const MAX_TODOS: usize = 1500;
const MAX_FILE_BYTES: u64 = 1024 * 1024;

pub const ALL_TAGS: [&str; 6] = ["TODO", "FIXME", "BUG", "HACK", "NOTE", "OPTIMIZE"];

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum TodoPanelTab {
    #[default]
    Todos,
    Bookmarks,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum GroupMode {
    #[default]
    ByFile,
    ByTag,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoItem {
    pub path: PathBuf,
    pub rel: String,
    pub line: usize,
    pub col: usize,
    pub tag: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    pub path: PathBuf,
    pub line: usize,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub preview: String,
}

pub struct TodoBookmarksState {
    pub tab: TodoPanelTab,
    pub group_mode: GroupMode,
    pub query: String,
    pub tag_filter: Option<String>,

    pub items: Vec<TodoItem>,
    pub scanning: bool,
    scanned_root: Option<PathBuf>,
    pub collapsed_groups: HashSet<String>,

    pub bookmarks: Vec<Bookmark>,
    pub editing_label: Option<(PathBuf, usize)>,

    worker: crate::ext::LazyWorker<PathBuf, (PathBuf, Vec<TodoItem>)>,
}

fn handle_todo_scan(root: PathBuf) -> (PathBuf, Vec<TodoItem>) {
    let items = scan_workspace_todos(&root);
    (root, items)
}

impl TodoBookmarksState {
    pub fn new(ctx: egui::Context) -> Self {
        let worker = crate::ext::LazyWorker::new("oxide-ext-todos", ctx, handle_todo_scan);
        Self {
            tab: TodoPanelTab::Todos,
            group_mode: GroupMode::ByFile,
            query: String::new(),
            tag_filter: None,
            items: Vec::new(),
            scanning: false,
            scanned_root: None,
            collapsed_groups: HashSet::new(),
            bookmarks: Vec::new(),
            editing_label: None,
            worker,
        }
    }

    pub fn poll(&mut self) {
        while let Some((root, items)) = self.worker.try_recv() {
            if self.scanned_root.as_ref() == Some(&root) {
                self.scanning = false;
                self.items = items;
            }
        }
    }

    pub fn request_scan(&mut self, root: PathBuf, force: bool) {
        if !force && (self.scanning || self.scanned_root.as_ref() == Some(&root)) {
            return;
        }
        self.scanned_root = Some(root.clone());
        self.scanning = true;
        self.worker.send(root);
    }

    pub fn seed_demo_items(&mut self, root: PathBuf, items: Vec<TodoItem>) {
        self.scanned_root = Some(root);
        self.scanning = false;
        self.items = items;
    }

    pub fn is_bookmarked(&self, path: &Path, line: usize) -> bool {
        self.bookmarks
            .iter()
            .any(|b| b.path == path && b.line == line)
    }

    /// Toggle a bookmark at `(path, line)`. Returns `true` if added, `false` if removed.
    pub fn toggle_bookmark(&mut self, path: PathBuf, line: usize, preview: String) -> bool {
        if let Some(idx) = self
            .bookmarks
            .iter()
            .position(|b| b.path == path && b.line == line)
        {
            self.bookmarks.remove(idx);
            false
        } else {
            self.bookmarks.push(Bookmark {
                path,
                line,
                label: String::new(),
                preview: preview.trim().to_string(),
            });
            self.bookmarks
                .sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
            true
        }
    }

    pub fn next_bookmark(&self, active: Option<&Path>, line: usize) -> Option<&Bookmark> {
        if self.bookmarks.is_empty() {
            return None;
        }
        if let Some(cur) = active {
            if let Some(found) = self
                .bookmarks
                .iter()
                .find(|b| b.path.as_path() > cur || (b.path.as_path() == cur && b.line > line))
            {
                return Some(found);
            }
        }
        self.bookmarks.first()
    }
}

pub fn tag_color(tag: &str, theme: &Theme) -> Color32 {
    match tag {
        "FIXME" | "BUG" => theme.error,
        "HACK" | "XXX" => theme.warning,
        "TODO" => theme.accent,
        "NOTE" => theme.git_added,
        "OPTIMIZE" => Color32::from_rgb(0xa8, 0x55, 0xf7),
        _ => theme.dim,
    }
}

pub fn scan_text_todos(text: &str, path: &Path, rel: &str, re: &Regex) -> Vec<TodoItem> {
    let mut out = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let Some(caps) = re.captures(line) else {
            continue;
        };
        let Some(tag_m) = caps.get(1) else {
            continue;
        };
        let tag = tag_m.as_str().to_ascii_uppercase();
        let tail = caps
            .get(2)
            .map(|m| m.as_str().trim().trim_start_matches([':', '-', ' ']).trim())
            .unwrap_or("");
        out.push(TodoItem {
            path: path.to_path_buf(),
            rel: rel.to_string(),
            line: idx + 1,
            col: tag_m.start() + 1,
            tag,
            text: if tail.is_empty() {
                line.trim().to_string()
            } else {
                tail.to_string()
            },
        });
    }
    out
}

fn todo_regex() -> Regex {
    Regex::new(r"(?i)(?://|#|/\*|--|<!--|;)\s*\b(TODO|FIXME|BUG|HACK|NOTE|OPTIMIZE|XXX)\b(?:\([^)]*\))?[:\s-]*(.*)$")
        .expect("valid todo regex")
}

fn scan_workspace_todos(root: &Path) -> Vec<TodoItem> {
    let re = todo_regex();
    let mut out = Vec::new();
    let walker = ignore::WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !matches!(name.as_ref(), ".git" | "target" | "node_modules" | "dist")
        })
        .build();

    for entry in walker.flatten() {
        if out.len() >= MAX_TODOS {
            break;
        }
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if std::fs::metadata(path)
            .map(|m| m.len() > MAX_FILE_BYTES)
            .unwrap_or(true)
        {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if bytes.iter().take(1024).any(|&b| b == 0) {
            continue; // skip binary files
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        for item in scan_text_todos(text, path, &rel, &re) {
            out.push(item);
            if out.len() >= MAX_TODOS {
                break;
            }
        }
    }
    out
}

// ---------- Sidebar UI ----------

pub fn show_sidebar(app: &mut OxideApp, ui: &mut Ui) {
    let theme = app.theme.clone();
    if let Some(root) = app.workspace.as_ref().map(|w| w.root.clone()) {
        app.ext.todos.request_scan(root, false);
    }

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 7.0);

            ui.horizontal(|ui| {
                icons::codicon(
                    ui.painter(),
                    ui.cursor().left_top() + Vec2::new(8.0, 9.0),
                    ci::CHECKLIST,
                    15.0,
                    theme.accent,
                );
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new("TODOS & BOOKMARKS")
                        .strong()
                        .size(11.5)
                        .color(theme.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_btn(ui, &theme, ci::REFRESH, "Rescan workspace TODOs", None).clicked() {
                        if let Some(root) = app.workspace.as_ref().map(|w| w.root.clone()) {
                            app.ext.todos.request_scan(root, true);
                        }
                    }
                    if app.ext.todos.scanning {
                        ui.spinner();
                    }
                });
            });

            let mut tab = app.ext.todos.tab;
            let todo_n = app.ext.todos.items.len();
            let bm_n = app.ext.todos.bookmarks.len();
            segmented_tabs(
                ui,
                &theme,
                "todo-bm-tabs",
                &[
                    (TodoPanelTab::Todos, "TODOs", Some(todo_n)),
                    (TodoPanelTab::Bookmarks, "Bookmarks", Some(bm_n)),
                ],
                &mut tab,
            );
            app.ext.todos.tab = tab;

            hairline(ui, &theme);

            match tab {
                TodoPanelTab::Todos => show_todos_tab(app, ui, &theme),
                TodoPanelTab::Bookmarks => show_bookmarks_tab(app, ui, &theme),
            }
        });
}

fn show_todos_tab(app: &mut OxideApp, ui: &mut Ui, theme: &Theme) {
    if app.workspace.is_none() {
        empty_state(
            ui,
            theme,
            ci::CHECKLIST,
            "No Workspace Open",
            "Open a project folder to automatically scan for TODO, FIXME, BUG, HACK, and NOTE markers.",
        );
        return;
    }

    let w = ui.available_width();
    search_input(
        ui,
        theme,
        "todo-filter",
        &mut app.ext.todos.query,
        "Filter TODOs or file paths…",
        Some(ci::FILTER),
        w,
    );

    // Count per tag
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for item in &app.ext.todos.items {
        *counts.entry(item.tag.clone()).or_insert(0) += 1;
    }

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
        if filter_chip(
            ui,
            theme,
            &format!("All ({})", app.ext.todos.items.len()),
            Some(theme.accent),
            app.ext.todos.tag_filter.is_none(),
        )
        .clicked()
        {
            app.ext.todos.tag_filter = None;
        }
        for tag in ALL_TAGS {
            let n = counts.get(tag).copied().unwrap_or(0);
            if n == 0 {
                continue;
            }
            let active = app.ext.todos.tag_filter.as_deref() == Some(tag);
            if filter_chip(
                ui,
                theme,
                &format!("{tag} {n}"),
                Some(tag_color(tag, theme)),
                active,
            )
            .clicked()
            {
                app.ext.todos.tag_filter = if active { None } else { Some(tag.to_string()) };
            }
        }
    });

    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Group:").size(11.0).color(theme.dim));
        if filter_chip(
            ui,
            theme,
            "By File",
            Some(theme.accent),
            app.ext.todos.group_mode == GroupMode::ByFile,
        )
        .clicked()
        {
            app.ext.todos.group_mode = GroupMode::ByFile;
        }
        if filter_chip(
            ui,
            theme,
            "By Tag",
            Some(theme.accent),
            app.ext.todos.group_mode == GroupMode::ByTag,
        )
        .clicked()
        {
            app.ext.todos.group_mode = GroupMode::ByTag;
        }
    });

    hairline(ui, theme);

    let q = app.ext.todos.query.trim().to_lowercase();
    let tag_filter = app.ext.todos.tag_filter.clone();
    let filtered: Vec<TodoItem> = app
        .ext
        .todos
        .items
        .iter()
        .filter(|it| tag_filter.as_deref().is_none_or(|t| it.tag == t))
        .filter(|it| {
            q.is_empty()
                || it.text.to_lowercase().contains(&q)
                || it.rel.to_lowercase().contains(&q)
                || it.tag.to_lowercase().contains(&q)
        })
        .cloned()
        .collect();

    if filtered.is_empty() && !app.ext.todos.scanning {
        empty_state(
            ui,
            theme,
            ci::CHECK,
            "No Matching Markers",
            "Your workspace has no matching TODO/FIXME/BUG comments.",
        );
        return;
    }

    let mut groups: BTreeMap<String, Vec<TodoItem>> = BTreeMap::new();
    for item in filtered {
        let key = match app.ext.todos.group_mode {
            GroupMode::ByFile => item.rel.clone(),
            GroupMode::ByTag => item.tag.clone(),
        };
        groups.entry(key).or_default().push(item);
    }

    let mut jump: Option<(PathBuf, usize, usize)> = None;
    egui::ScrollArea::vertical()
        .id_salt("todo-tree-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for (group_key, items) in groups {
                let mut open = !app.ext.todos.collapsed_groups.contains(&group_key);
                let icon = match app.ext.todos.group_mode {
                    GroupMode::ByFile => ci::FILE_CODE,
                    GroupMode::ByTag => ci::TAG,
                };
                section_header(
                    ui,
                    theme,
                    &format!("todo-grp-{group_key}"),
                    Some(icon),
                    &truncate_str(&group_key, 26),
                    Some(items.len()),
                    &mut open,
                    |_ui| {},
                );
                if open {
                    app.ext.todos.collapsed_groups.remove(&group_key);
                    for it in items {
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 24.0),
                            Sense::click(),
                        );
                        let resp = resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!("{}:{}\n{}", it.rel, it.line, it.text));
                        let p = ui.painter();
                        if resp.hovered() {
                            p.rect_filled(rect, 5.0, row_hover_fill(theme));
                        }
                        let col = tag_color(&it.tag, theme);
                        let tag_g = p.layout_no_wrap(it.tag.clone(), FontId::monospace(9.5), col);
                        let tw = tag_g.size().x + 8.0;
                        let tr = Rect::from_min_size(
                            Pos2::new(rect.left() + 14.0, rect.center().y - 7.5),
                            Vec2::new(tw, 15.0),
                        );
                        p.rect_filled(tr, 4.0, crate::ext::ui_shared::with_alpha(col, 0.16));
                        p.galley(
                            Pos2::new(tr.left() + 4.0, tr.center().y - tag_g.size().y / 2.0),
                            tag_g,
                            col,
                        );

                        let loc = format!(":{}", it.line);
                        let lg = p.layout_no_wrap(loc, FontId::monospace(10.0), theme.dim);
                        let lx = rect.right() - lg.size().x - 6.0;
                        p.galley(
                            Pos2::new(lx, rect.center().y - lg.size().y / 2.0),
                            lg,
                            theme.dim,
                        );

                        let label_txt = match app.ext.todos.group_mode {
                            GroupMode::ByFile => it.text.clone(),
                            GroupMode::ByTag => {
                                let fname = it
                                    .path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                format!("{fname} · {}", it.text)
                            }
                        };
                        let mut job = egui::text::LayoutJob::simple_singleline(
                            label_txt,
                            FontId::proportional(11.5),
                            theme.text,
                        );
                        job.wrap = egui::text::TextWrapping::truncate_at_width(
                            (lx - tr.right() - 10.0).max(16.0),
                        );
                        let g = p.layout_job(job);
                        p.galley(
                            Pos2::new(tr.right() + 6.0, rect.center().y - g.size().y / 2.0),
                            g,
                            theme.text,
                        );
                        if resp.clicked() {
                            jump = Some((it.path, it.line, it.col));
                        }
                    }
                } else {
                    app.ext.todos.collapsed_groups.insert(group_key);
                }
            }
        });

    if let Some((path, line, col)) = jump {
        app.goto_location_col(&path, line, col);
    }
}

fn show_bookmarks_tab(app: &mut OxideApp, ui: &mut Ui, theme: &Theme) {
    let can_toggle = app.active.is_some();
    ui.horizontal(|ui| {
        if pill_button(
            ui,
            theme,
            "Toggle Current Line",
            Some(ci::BOOKMARK),
            true,
            can_toggle,
        )
        .on_hover_text("Add or remove a bookmark at the active editor cursor line (Ctrl+Alt+K)")
        .clicked()
        {
            app.toggle_bookmark_at_cursor();
        }
        if !app.ext.todos.bookmarks.is_empty()
            && icon_btn(
                ui,
                theme,
                ci::CLEAR_ALL,
                "Clear all bookmarks",
                Some(theme.error),
            )
            .clicked()
        {
            app.ext.todos.bookmarks.clear();
            app.save_config();
        }
    });

    if app.ext.todos.bookmarks.is_empty() {
        empty_state(
            ui,
            theme,
            ci::BOOKMARK,
            "No Bookmarks Yet",
            "Press Ctrl+Alt+K or click Toggle Current Line to bookmark key lines across your project.",
        );
        return;
    }

    let mut jump: Option<(PathBuf, usize)> = None;
    let mut remove: Option<usize> = None;
    let mut label_changed = false;

    egui::ScrollArea::vertical()
        .id_salt("bookmarks-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            for (idx, bm) in app.ext.todos.bookmarks.iter_mut().enumerate() {
                let fname = bm
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| bm.path.display().to_string());
                let editing =
                    app.ext.todos.editing_label.as_ref() == Some(&(bm.path.clone(), bm.line));
                egui::Frame::NONE
                    .fill(card_fill(theme))
                    .stroke(egui::Stroke::new(1.0_f32, card_border(theme)))
                    .corner_radius(6.0)
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            icons::codicon(
                                ui.painter(),
                                ui.cursor().left_top() + Vec2::new(6.0, 8.0),
                                ci::BOOKMARK,
                                13.0,
                                theme.accent,
                            );
                            ui.add_space(14.0);
                            if ui
                                .selectable_label(
                                    false,
                                    egui::RichText::new(format!("{fname}:{}", bm.line))
                                        .strong()
                                        .size(11.5),
                                )
                                .clicked()
                            {
                                jump = Some((bm.path.clone(), bm.line));
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icon_btn(
                                        ui,
                                        theme,
                                        ci::TRASH,
                                        "Remove bookmark",
                                        Some(theme.error),
                                    )
                                    .clicked()
                                    {
                                        remove = Some(idx);
                                    }
                                    if icon_btn(ui, theme, ci::EDIT, "Edit bookmark label", None)
                                        .clicked()
                                    {
                                        if editing {
                                            app.ext.todos.editing_label = None;
                                        } else {
                                            app.ext.todos.editing_label =
                                                Some((bm.path.clone(), bm.line));
                                        }
                                    }
                                },
                            );
                        });
                        if editing {
                            let iw = ui.available_width();
                            let r = search_input(
                                ui,
                                theme,
                                &format!("bm-lbl-{idx}"),
                                &mut bm.label,
                                "Optional note…",
                                None,
                                iw,
                            );
                            if r.changed() {
                                label_changed = true;
                            }
                            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                app.ext.todos.editing_label = None;
                            }
                        } else if !bm.label.is_empty() {
                            badge_pill(ui, &bm.label, theme.accent, theme.dark);
                        }
                        if !bm.preview.is_empty() {
                            ui.label(
                                egui::RichText::new(truncate_str(&bm.preview, 44))
                                    .font(FontId::monospace(10.5))
                                    .color(theme.dim),
                            );
                        }
                    });
            }
        });

    if let Some(i) = remove {
        app.ext.todos.bookmarks.remove(i);
        app.save_config();
    } else if label_changed {
        app.save_config();
    }
    if let Some((path, line)) = jump {
        app.goto_location_col(&path, line, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_multiple_comment_styles_and_tags() {
        let re = todo_regex();
        let src = "// TODO: add pagination\n# FIXME(auth) check token expiry\n/* BUG: off-by-one */\nlet x = 1; // NOTE: keeps order\n";
        let items = scan_text_todos(src, Path::new("/repo/a.rs"), "a.rs", &re);
        assert_eq!(items.len(), 4);
        assert_eq!(items[0].tag, "TODO");
        assert_eq!(items[0].text, "add pagination");
        assert_eq!(items[1].tag, "FIXME");
        assert_eq!(items[2].tag, "BUG");
        assert_eq!(items[3].tag, "NOTE");
    }

    #[test]
    fn toggles_and_cycles_bookmarks() {
        let mut st = TodoBookmarksState::new(egui::Context::default());
        let p = PathBuf::from("/repo/main.rs");
        assert!(st.toggle_bookmark(p.clone(), 42, "fn main()".into()));
        assert!(st.is_bookmarked(&p, 42));
        assert!(st.toggle_bookmark(p.clone(), 10, "use std;".into()));
        assert_eq!(st.next_bookmark(Some(&p), 10).unwrap().line, 42);
        assert_eq!(st.next_bookmark(Some(&p), 42).unwrap().line, 10);
        assert!(!st.toggle_bookmark(p.clone(), 42, String::new()));
        assert!(!st.is_bookmarked(&p, 42));
    }
}
