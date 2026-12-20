//! Native Source Control view. Coordinates are logical pixels at 100% zoom.

use crate::app::OxideApp;
use crate::git::{GitEntry, GitSnapshot};
use crate::icons::{self, ci};
use crate::theme::Theme;
use crate::ui_menu;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Response, Sense, Ui};

mod graph;

const ROW: f32 = 22.0;
const HEADER: f32 = 27.0;

#[derive(Clone, Default)]
struct View {
    changes_closed: bool,
    graph_closed: bool,
    staged_closed: bool,
    unstaged_closed: bool,
    graph_height: Option<f32>,
    hide_authors: bool,
    first_parent: bool,
    expanded_commit: Option<String>,
    compare_to_head: bool,
}

fn bold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("scm-bold".into()))
}

fn row(ui: &mut Ui, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover())
        .0
}

// Measure actual glyphs, including wide filenames, and never paint under actions.
fn label(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32) -> f32 {
    if rect.width() <= 0.0 || text.is_empty() {
        return rect.left();
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let p = ui.painter_at(rect);
    let galley = p.layout_job(job);
    let width = galley.size().x;
    p.galley(
        pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    rect.left() + width.min(rect.width())
}

// Reserve buttons from the right so their hit areas never compete with row clicks.
fn tool(ui: &Ui, rect: &mut Rect, glyph: char, tip: &str, theme: &Theme) -> Response {
    let r = Rect::from_center_size(pos2(rect.right() - 11.0, rect.center().y), vec2(22.0, 22.0));
    rect.max.x -= 23.0;
    let response = ui
        .interact(r, ui.id().with(tip), Sense::click())
        .on_hover_text(tip);
    if response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(r.shrink(1.0), 4.0, theme.list_active);
    }
    icons::codicon(ui.painter(), r.center(), glyph, 16.0, theme.text);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn section(ui: &Ui, mut area: Rect, title: &str, closed: &mut bool, theme: &Theme) {
    let response = ui.interact(area, ui.id().with(title), Sense::click());
    if response.clicked() {
        *closed = !*closed;
    }
    icons::codicon(
        ui.painter(),
        area.left_center() + vec2(10.0, 0.0),
        if *closed {
            ci::CHEVRON_RIGHT
        } else {
            ci::CHEVRON_DOWN
        },
        16.0,
        theme.text,
    );
    area.min.x += 20.0;
    label(ui, area, title, bold(12.0), theme.text);
}

pub(super) fn show(app: &mut OxideApp, ui: &mut Ui) {
    let theme = &app.theme.clone();
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let id = ui.id().with("scm-view");
    let mut view = ui.data(|d| d.get_temp::<View>(id)).unwrap_or_default();
    let mut title = row(ui, 30.0);
    title.min.x += 11.0;
    title.max.x -= 4.0;
    label(ui, title, "Source Control", bold(12.0), theme.text);
    let Some(snap) = app.git.snapshot.clone() else {
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(16, 10))
            .show(ui, |ui| {
                let msg = match (&app.workspace, app.git.last_error.as_deref()) {
                    (None, _) => "Open a folder to use source control.",
                    (_, None) => "Scanning for Git repositories…",
                    (_, Some("not a git repository")) => {
                        "The folder currently open does not have a Git repository."
                    }
                    (_, Some(error)) => error,
                };
                ui.label(msg);
                if app.workspace.is_some() && app.git.last_error.is_none() {
                    return;
                }
                ui.add_space(10.0);
                if ui
                    .add_sized(
                        [ui.available_width(), 26.0],
                        egui::Button::new(
                            egui::RichText::new("Open Folder…").color(Color32::WHITE),
                        )
                        .fill(theme.accent),
                    )
                    .clicked()
                {
                    app.pick(crate::app::Picker::Folder);
                }
            });
        return;
    };

    let more = tool(
        ui,
        &mut title,
        ci::ELLIPSIS,
        "Views and More Actions",
        theme,
    );
    ui_menu::popup_menu_end(&more, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_min_width(196.0);
        if ui_menu::check_item(ui, theme, !view.changes_closed, "Changes", "").clicked() {
            view.changes_closed = !view.changes_closed;
            ui.close();
        }
        if ui_menu::check_item(ui, theme, !view.graph_closed, "Graph", "").clicked() {
            view.graph_closed = !view.graph_closed;
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::item(ui, theme, Some(ci::REFRESH), "Reset View Sizes", "", true).clicked() {
            view.graph_height = None;
            ui.close();
        }
    });
    let mut area = ui.available_rect_before_wrap();
    area.max.y -= 8.0;
    let mut top = area;
    top.max.y = if view.changes_closed {
        area.top() + HEADER
    } else if view.graph_closed {
        area.bottom() - HEADER
    } else {
        let height = view
            .graph_height
            .unwrap_or(area.height() / 2.0)
            .clamp(HEADER + ROW, (area.height() - 155.0).max(HEADER + ROW));
        area.bottom() - height
    };
    let mut bottom = area;
    bottom.min.y = top.bottom();
    let mut changes = ui.new_child(egui::UiBuilder::new().max_rect(top).id_salt("changes"));
    changes.shrink_clip_rect(top);
    changes_view(app, &mut changes, &snap, &mut view, theme);
    let mut graph_ui = ui.new_child(egui::UiBuilder::new().max_rect(bottom).id_salt("graph"));
    graph_ui.shrink_clip_rect(bottom);
    graph::show(app, &mut graph_ui, &snap, &mut view, theme);
    let mut color = theme.border;
    if !view.graph_closed && !view.changes_closed {
        let grip = Rect::from_center_size(bottom.center_top(), vec2(area.width(), 6.0));
        let drag = ui
            .interact(grip, id.with("divider"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::ResizeVertical);
        if drag.hovered() || drag.dragged() {
            color = theme.focus_border;
        }
        if drag.dragged() {
            view.graph_height = Some(bottom.height() - drag.drag_delta().y);
        } else if drag.double_clicked() {
            view.graph_height = None;
        }
    }
    ui.painter().hline(
        area.left() + 8.0..=area.right() - 8.0,
        top.bottom(),
        (1.0_f32, color),
    );
    ui.data_mut(|d| d.insert_temp(id, view));
}

fn changes_view(
    app: &mut OxideApp,
    ui: &mut Ui,
    snap: &GitSnapshot,
    view: &mut View,
    theme: &Theme,
) {
    let mut header = row(ui, HEADER).shrink2(vec2(7.0, 0.0));
    let more = tool(ui, &mut header, ci::ELLIPSIS, "More Actions", theme);
    if tool(ui, &mut header, ci::REFRESH, "Refresh", theme).clicked() {
        app.git.request_status(snap.root.clone());
    }
    let commit = tool(ui, &mut header, ci::CHECK, "Commit", theme).clicked();
    section(ui, header, "Changes", &mut view.changes_closed, theme);
    let staged: Vec<_> = snap.staged().collect();
    let changed: Vec<_> = snap.changed().collect();
    ui_menu::popup_menu_end(&more, theme).show(|ui| {
        crate::git_menu::more_menu(app, ui, snap, theme);
        ui_menu::separator(ui, theme);
        if ui_menu::item(ui, theme, Some(ci::COLLAPSE_ALL), "Collapse All", "", true).clicked() {
            view.staged_closed = true;
            view.unstaged_closed = true;
            ui.close();
        }
        if ui_menu::item(ui, theme, Some(ci::LIST_TREE), "Expand All", "", true).clicked() {
            view.staged_closed = false;
            view.unstaged_closed = false;
            ui.close();
        }
    });
    if commit {
        view.changes_closed = false;
    }
    if view.changes_closed {
        return;
    }
    commit_editor(app, ui, snap, theme, !staged.is_empty(), commit);

    // Existing screenshot hook opens one real diff per launch.
    if let Ok(which) = std::env::var("OXIDE_DIFF") {
        let done = ui.id().with("oxdiff-done");
        if app.git_diff.is_none() && !ui.data(|d| d.get_temp::<bool>(done).unwrap_or(false)) {
            // "staged", "unstaged", or a path suffix (unstaged side first).
            let found = match which.as_str() {
                "staged" => staged.first().map(|e| (*e, true)),
                "unstaged" => changed.first().map(|e| (*e, false)),
                suffix => changed
                    .iter()
                    .map(|e| (*e, false))
                    .chain(staged.iter().map(|e| (*e, true)))
                    .find(|(e, _)| e.path.ends_with(suffix)),
            };
            if let Some((e, is_staged)) = found {
                app.git
                    .request_diff(&snap.root, e, is_staged, snap.head.is_some());
                ui.data_mut(|d| d.insert_temp(done, true));
            }
        }
    }
    egui::ScrollArea::vertical()
        .id_salt("scm-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            group(app, ui, snap, &staged, true, &mut view.staged_closed, theme);
            group(
                app,
                ui,
                snap,
                &changed,
                false,
                &mut view.unstaged_closed,
                theme,
            );
            if staged.is_empty() && changed.is_empty() {
                let area = row(ui, 32.0).shrink2(vec2(12.0, 0.0));
                label(
                    ui,
                    area,
                    "No changes detected.",
                    FontId::proportional(13.0),
                    theme.dim,
                );
            }
        });
}

fn commit_editor(
    app: &mut OxideApp,
    ui: &mut Ui,
    snap: &GitSnapshot,
    theme: &Theme,
    has_staged: bool,
    mut commit: bool,
) {
    let message_id = ui.id().with("commit-message");
    let shortcut = if cfg!(target_os = "macos") {
        "⌘Enter"
    } else {
        "Ctrl+Enter"
    };
    if ui.memory(|m| m.has_focus(message_id))
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter))
    {
        commit = true;
    }
    let hint = format!("Message ({shortcut} to commit on \"{}\")", snap.branch);
    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(11, 5))
        .show(ui, |ui| {
            let height = (ui.available_height() - 126.0).clamp(26.0, 112.0);
            let edit = egui::ScrollArea::vertical()
                .id_salt("message-scroll")
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.visuals_mut().selection.stroke.color = theme.focus_border;
                    ui.visuals_mut().widgets.inactive.corner_radius = egui::CornerRadius::same(4);
                    ui.add(
                        egui::TextEdit::multiline(&mut app.scm_msg)
                            .id(message_id)
                            .font(FontId::proportional(13.0))
                            .margin(egui::Margin::symmetric(6, 4))
                            .desired_width(f32::INFINITY)
                            .desired_rows(1)
                            .min_size(vec2(0.0, 26.0)),
                    )
                })
                .inner;
            if app.scm_msg.is_empty() {
                let mut r = edit.rect.shrink2(vec2(7.0, 0.0));
                r.max.y = r.top() + 26.0;
                label(ui, r, &hint, FontId::proportional(13.0), theme.dim);
                edit.on_hover_text(hint);
            }
            ui.add_space(9.0);
            let (clicked, menu) = commit_button(ui, theme, message_id, app.git.action_pending());
            commit |= clicked;
            if let Some(menu) = menu {
                ui_menu::popup_menu_end(&menu, theme).show(|ui| {
                    ui_menu::apply_style(ui, theme);
                    ui.set_min_width(208.0);
                    crate::git_menu::commit_entries(app, ui, snap, theme);
                    ui_menu::separator(ui, theme);
                    if ui_menu::item(ui, theme, Some(ci::EDIT), "Edit Commit Message", "", true)
                        .clicked()
                    {
                        ui.memory_mut(|m| m.request_focus(message_id));
                        ui.close();
                    }
                });
            }
            crate::git_menu::sync_bar(app, ui, snap, theme);
        });
    if commit && !app.git.action_pending() {
        if !has_staged || app.scm_msg.trim().is_empty() {
            ui.memory_mut(|m| m.request_focus(message_id));
            if !has_staged {
                app.status("Stage changes before committing.".into());
            }
        } else {
            app.git.commit(&snap.root, app.scm_msg.clone());
        }
    }
}

/// The Commit button and its options arrow (whose menu the caller fills).
fn commit_button(
    ui: &mut Ui,
    theme: &Theme,
    _message_id: egui::Id,
    busy: bool,
) -> (bool, Option<Response>) {
    let r = row(ui, 26.0);
    let mut main = r;
    main.max.x -= 26.0;
    let mut arrow = r;
    arrow.min.x = main.right();
    let button = ui
        .interact(main, ui.id().with("commit"), Sense::click())
        .on_hover_text("Commit Staged Changes")
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let menu = ui
        .interact(arrow, ui.id().with("options"), Sense::click())
        .on_hover_text("Commit Actions")
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    let bg = if busy {
        theme.accent.gamma_multiply(0.6)
    } else {
        theme.accent
    };
    p.rect_filled(r, 4.0, bg);
    for response in [&button, &menu] {
        if response.hovered() || response.has_focus() {
            p.with_clip_rect(response.rect)
                .rect_filled(r, 4.0, Color32::from_black_alpha(23));
        }
    }
    let fg = if bg.r() as u16 * 3 + bg.g() as u16 * 6 + bg.b() as u16 > 1600 {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    icons::codicon(p, main.center() - vec2(26.0, 0.0), ci::CHECK, 16.0, fg);
    p.text(
        main.center() + vec2(9.0, 0.0),
        Align2::CENTER_CENTER,
        "Commit",
        FontId::proportional(13.0),
        fg,
    );
    p.vline(
        main.right(),
        r.top() + 5.0..=r.bottom() - 5.0,
        (1.0_f32, fg.gamma_multiply(0.4)),
    );
    icons::codicon(p, arrow.center(), ci::CHEVRON_DOWN, 16.0, fg);
    (button.clicked(), Some(menu))
}

fn stage_action(staged: bool, all: bool) -> (char, &'static str) {
    match (staged, all) {
        (true, true) => (ci::REMOVE, "Unstage All Changes"),
        (true, false) => (ci::REMOVE, "Unstage Changes"),
        (false, true) => (ci::ADD, "Stage All Changes"),
        (false, false) => (ci::ADD, "Stage Changes"),
    }
}

fn stage(app: &mut OxideApp, snap: &GitSnapshot, entries: &[&GitEntry], staged: bool) {
    let paths = entries
        .iter()
        .flat_map(|e| std::iter::once(&e.path).chain(&e.original_path))
        .cloned()
        .collect();
    if staged {
        app.git.unstage(&snap.root, paths, snap.head.is_some());
    } else {
        app.git.stage(&snap.root, paths);
    }
}

fn group(
    app: &mut OxideApp,
    ui: &mut Ui,
    snap: &GitSnapshot,
    entries: &[&GitEntry],
    staged: bool,
    closed: &mut bool,
    theme: &Theme,
) {
    if entries.is_empty() {
        return;
    }
    let title = if staged { "Staged Changes" } else { "Changes" };
    let r = row(ui, ROW).shrink2(vec2(4.0, 0.0));
    let hover = ui.rect_contains_pointer(r);
    if hover {
        ui.painter().rect_filled(r, 4.0, theme.list_hover);
    }
    let width = (entries.len().to_string().len() as f32 * 6.0 + 9.0).max(18.0);
    let badge = Rect::from_center_size(
        pos2(r.right() - 7.0 - width / 2.0, r.center().y),
        vec2(width, 18.0),
    );
    ui.painter().rect_filled(badge, 9.0, theme.badge_bg);
    ui.painter().text(
        badge.center(),
        Align2::CENTER_CENTER,
        entries.len(),
        FontId::proportional(11.0),
        if theme.dark {
            Color32::WHITE
        } else {
            theme.text
        },
    );
    let mut area = r;
    area.max.x = badge.left() - 4.0;
    if hover {
        let (glyph, tip) = stage_action(staged, true);
        if tool(ui, &mut area, glyph, tip, theme).clicked() {
            stage(app, snap, entries, staged);
        }
    }
    if ui
        .interact(area, ui.id().with(("group", staged)), Sense::click())
        .clicked()
    {
        *closed = !*closed;
    }
    icons::codicon(
        ui.painter(),
        r.left_center() + vec2(17.0, 0.0),
        if *closed {
            ci::CHEVRON_RIGHT
        } else {
            ci::CHEVRON_DOWN
        },
        16.0,
        theme.text,
    );
    area.min.x += 28.0;
    label(ui, area, title, FontId::proportional(13.0), theme.text);
    if *closed {
        return;
    }

    let list = row(ui, ROW * entries.len() as f32);
    let start = ((ui.clip_rect().top() - list.top()) / ROW).floor() as usize;
    let end = ((ui.clip_rect().bottom() - list.top()) / ROW).ceil() as usize;
    for (i, entry) in entries.iter().enumerate().take(end).skip(start) {
        let rect = Rect::from_min_size(
            list.min + vec2(0.0, ROW * i as f32),
            vec2(list.width(), ROW),
        )
        .shrink2(vec2(4.0, 0.0));
        let row_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .id_salt((staged, &entry.path)),
        );
        file_row(app, &row_ui, snap, entry, staged, theme);
    }
}

fn file_row(
    app: &mut OxideApp,
    ui: &Ui,
    snap: &GitSnapshot,
    e: &GitEntry,
    staged: bool,
    theme: &Theme,
) {
    let r = ui.max_rect();
    let abs = snap.root.join(&e.path);
    let selected = app
        .git_diff
        .as_ref()
        .is_some_and(|diff| diff.labels.is_none() && diff.path == abs && diff.staged == staged);
    let hover = ui.rect_contains_pointer(r);
    if selected || hover {
        ui.painter().rect_filled(
            r,
            4.0,
            if selected {
                theme.list_active
            } else {
                theme.list_hover
            },
        );
    }
    let letter = if staged { e.index } else { e.worktree };
    let (status, color, description) = match letter {
        _ if e.is_conflicted() => ('!', theme.error, "Conflict"),
        '?' => ('U', theme.git_untracked_fg, "Untracked"),
        'A' => ('A', theme.git_untracked_fg, "Added"),
        'D' => ('D', theme.git_deleted_fg, "Deleted"),
        'R' => ('R', theme.git_untracked_fg, "Renamed"),
        'C' => ('C', theme.git_untracked_fg, "Copied"),
        _ => (letter, theme.git_modified_fg, "Modified"),
    };
    ui.painter().text(
        r.right_center() - vec2(16.0, 0.0),
        Align2::CENTER_CENTER,
        status,
        bold(10.5),
        color,
    );
    let mut area = r;
    area.max.x -= 28.0;
    let (glyph, tip) = stage_action(staged, false);
    let discard = !staged
        && !e.is_untracked()
        && !e.is_conflicted()
        && !e.path.components().any(|part| part.as_os_str() == ".git");
    let can_open = e.worktree != 'D' && e.index != 'D';
    if hover {
        if tool(ui, &mut area, glyph, tip, theme).clicked() {
            stage(app, snap, &[e], staged);
        }
        if discard && tool(ui, &mut area, ci::DISCARD, "Discard Changes", theme).clicked() {
            app.confirm_discard = Some(e.path.clone());
        }
        if can_open && tool(ui, &mut area, ci::GO_TO_FILE, "Open File", theme).clicked() {
            app.open_file(&abs);
        }
    }
    let response = ui.interact(area, ui.id().with("diff"), Sense::click());
    let name = e.path.file_name().unwrap_or_default().to_string_lossy();
    icons::scm_file_icon(
        ui.painter(),
        r.left_center() + vec2(24.0, 0.0),
        &name,
        theme.dark,
    );
    area.min.x += 36.0;
    area.max.x -= 3.0;
    let left = area.left();
    let mut end = label(ui, area, &name, FontId::proportional(13.0), theme.text);
    area.min.x = end + 6.0;
    if area.width() > 10.0 {
        let dir = e
            .path
            .parent()
            .map(|p| p.to_string_lossy())
            .unwrap_or_default();
        if !dir.is_empty() {
            end = label(ui, area, &dir, FontId::proportional(12.0), theme.dim);
        }
    }
    if status == 'D' {
        ui.painter()
            .hline(left..=end, r.center().y, (1.0_f32, theme.text));
    }
    let mut open_diff = response.clicked();
    ui_menu::context_menu(&response, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_min_width(196.0);
        if ui_menu::item(ui, theme, Some(ci::DIFF), "Open Changes", "", true).clicked() {
            open_diff = true;
            ui.close();
        }
        if ui_menu::item(ui, theme, Some(ci::GO_TO_FILE), "Open File", "", can_open).clicked() {
            app.open_file(&abs);
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::item(ui, theme, Some(glyph), tip, "", true).clicked() {
            stage(app, snap, &[e], staged);
            ui.close();
        }
        if discard
            && ui_menu::danger_item(ui, theme, ci::DISCARD, "Discard Changes", true).clicked()
        {
            app.confirm_discard = Some(e.path.clone());
            ui.close();
        }
    });
    if open_diff {
        app.git
            .request_diff(&snap.root, e, staged, snap.head.is_some());
    }
    response.on_hover_text(format!("{} • {}", abs.display(), description));
}
