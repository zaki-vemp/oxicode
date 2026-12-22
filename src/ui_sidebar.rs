//! Left activity rail + side bar: Explorer (lazy file tree + outline),
//! Search, Source Control (Git), Run & Debug, Extensions Marketplace,
//! and Settings — matching VS Code Dark Modern.

mod scm;

use std::path::Path;

use eframe::egui;

use crate::app::{Activity, ExplorerEdit, ExplorerEditKind, OxideApp};
use crate::icons::{self, ci};
use crate::project::FileEntry;
use crate::theme::Theme;
use crate::ui_menu;

pub fn show(app: &mut OxideApp, ctx: &egui::Context) {
    let theme = app.theme.clone();

    let studio = app.layout.is_studio();
    let horizon = app.layout.is_horizon();
    let elevated = app.layout.is_elevated();
    if !elevated {
        // --- Activity rail (48px) ---
        egui::SidePanel::left("activity_rail")
            .exact_width(48.0)
            .resizable(false)
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(theme.activity)
                    .inner_margin(egui::Margin::ZERO)
                    .stroke(egui::Stroke::new(1.0_f32, theme.border)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                let modified = app
                    .workspace
                    .as_ref()
                    .map(|w| {
                        app.tabs
                            .iter()
                            .filter(|t| w.get(t).is_some_and(|b| b.is_dirty()))
                            .count()
                    })
                    .unwrap_or(0);
                let changed = app
                    .git
                    .snapshot
                    .as_ref()
                    .map(|s| s.entries.len())
                    .unwrap_or(0);
                let git_badge = if changed > 0 {
                    changed.to_string()
                } else {
                    String::new()
                };
                let _ = modified;

                ui.vertical(|ui| {
                    rail_icon(
                        ui,
                        &theme,
                        Activity::Explorer,
                        app,
                        "",
                        ci::FILES,
                        "Explorer (Ctrl+Shift+E)",
                    );
                    rail_icon(
                        ui,
                        &theme,
                        Activity::Search,
                        app,
                        "",
                        ci::SEARCH,
                        "Search (Ctrl+Shift+F)",
                    );
                    rail_icon(
                        ui,
                        &theme,
                        Activity::Git,
                        app,
                        &git_badge,
                        ci::SOURCE_CONTROL,
                        "Source Control (Ctrl+Shift+G)",
                    );
                    rail_icon(
                        ui,
                        &theme,
                        Activity::Debug,
                        app,
                        "",
                        ci::DEBUG_ALT,
                        "Run and Debug (Ctrl+Shift+D)",
                    );
                    rail_icon(
                        ui,
                        &theme,
                        Activity::Extensions,
                        app,
                        "",
                        ci::EXTENSIONS,
                        "Extensions Hub (Ctrl+Shift+X)",
                    );

                    // Divider + enabled native extension views (VS Code Activity Bar style)
                    let enabled_ext = app.ext.enabled_sidebar();
                    if !enabled_ext.is_empty() {
                        let (sep_r, _) =
                            ui.allocate_exact_size(egui::vec2(48.0, 9.0), egui::Sense::hover());
                        ui.painter().hline(
                            sep_r.left() + 10.0..=sep_r.right() - 10.0,
                            sep_r.center().y,
                            egui::Stroke::new(1.0_f32, theme.border),
                        );
                        for ext_id in enabled_ext {
                            if let Some(act) = ext_id.activity() {
                                let count = app.ext.badge_for(ext_id);
                                let badge = if count > 99 {
                                    "99+".to_string()
                                } else if count > 0 {
                                    count.to_string()
                                } else {
                                    String::new()
                                };
                                rail_icon(
                                    ui,
                                    &theme,
                                    act,
                                    app,
                                    &badge,
                                    ext_id.icon(),
                                    ext_id.tooltip(),
                                );
                            }
                        }
                    }

                    // Bottom cluster: account + manage gear
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                        ui.add_space(6.0);
                        rail_bottom(
                            ui,
                            ci::SETTINGS_GEAR,
                            "Manage",
                            |app| {
                                app.activity = Activity::Settings;
                                app.sidebar_open = true;
                            },
                            app,
                        );
                        rail_bottom(ui, ci::ACCOUNT, "Accounts", |_| {}, app);
                    });
                });
            });
    }

    if !elevated && !app.sidebar_open {
        return;
    }

    let wide_activity = matches!(
        app.activity,
        Activity::Git
            | Activity::GitLens
            | Activity::Docker
            | Activity::Extensions
            | Activity::RestClient
            | Activity::Database
    );
    let (panel_id, width) = if horizon {
        let w = if ctx.screen_rect().width() < 1120.0 {
            240.0
        } else if wide_activity {
            286.0
        } else {
            258.0
        };
        ("horizon_nav", w)
    } else if wide_activity {
        ("scm_sidebar", 300.0)
    } else {
        ("side_bar", 256.0)
    };
    let frame = if horizon {
        crate::horizon::plane_frame(
            &theme,
            theme.sidebar,
            egui::Margin {
                left: crate::horizon::OUTER,
                right: crate::horizon::GAP,
                top: 0,
                bottom: 0,
            },
        )
    } else if studio {
        crate::studio::island(
            &theme,
            theme.sidebar,
            egui::Margin {
                left: crate::studio::EDGE,
                right: crate::studio::GAP,
                top: 0,
                bottom: crate::studio::EDGE,
            },
        )
    } else {
        egui::Frame::side_top_panel(&ctx.style())
            .fill(theme.sidebar)
            .inner_margin(egui::Margin::ZERO)
            .stroke(egui::Stroke::new(1.0_f32, theme.border))
    };
    let fade = if horizon {
        crate::horizon::entrance(app, ctx, 0.06)
    } else if studio {
        crate::studio::entrance(app, ctx, 0.08)
    } else {
        1.0
    };
    let open = app.sidebar_open;
    let panel = egui::SidePanel::left(panel_id)
        .default_width(width)
        .min_width(210.0)
        .max_width(440.0)
        .show_separator_line(!elevated)
        .frame(frame);
    let body = |ui: &mut egui::Ui| {
        ui.multiply_opacity(fade);
        if horizon {
            crate::horizon::left_mode_bar(app, ui);
            match app.activity {
                Activity::Explorer | Activity::Git => show_explorer(app, ui),
                Activity::Search => show_search(app, ui),
                Activity::Debug => show_debug(app, ui),
                Activity::Extensions => crate::ext::ui_hub::show_hub(app, ui),
                Activity::GitLens => crate::ext::gitlens::show_sidebar(app, ui),
                Activity::Docker => crate::ext::docker::show_sidebar(app, ui),
                Activity::RestClient => crate::ext::rest_client::show_sidebar(app, ui),
                Activity::Todos => crate::ext::todo_bookmarks::show_sidebar(app, ui),
                Activity::Tasks => crate::ext::tasks_ports::show_sidebar(app, ui),
                Activity::Database => crate::ext::sqlite::show_sidebar(app, ui),
                Activity::Settings => show_settings(app, ui),
            }
        } else {
            if studio {
                crate::studio::nav_switch(app, ui);
            }
            match app.activity {
                Activity::Explorer => show_explorer(app, ui),
                Activity::Search => show_search(app, ui),
                Activity::Git => scm::show(app, ui),
                Activity::Debug => show_debug(app, ui),
                Activity::Extensions => crate::ext::ui_hub::show_hub(app, ui),
                Activity::GitLens => crate::ext::gitlens::show_sidebar(app, ui),
                Activity::Docker => crate::ext::docker::show_sidebar(app, ui),
                Activity::RestClient => crate::ext::rest_client::show_sidebar(app, ui),
                Activity::Todos => crate::ext::todo_bookmarks::show_sidebar(app, ui),
                Activity::Tasks => crate::ext::tasks_ports::show_sidebar(app, ui),
                Activity::Database => crate::ext::sqlite::show_sidebar(app, ui),
                Activity::Settings => show_settings(app, ui),
            }
        }
    };
    if elevated {
        panel.show_animated(ctx, open, body);
    } else {
        panel.show(ctx, body);
    }
}

fn rail_icon(
    ui: &mut egui::Ui,
    theme: &Theme,
    tab: Activity,
    app: &mut OxideApp,
    badge: &str,
    glyph: char,
    tip: &str,
) {
    let active = app.sidebar_open && app.activity == tab;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::click());
    if active {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, egui::vec2(2.0, rect.height())),
            0.0,
            theme.accent,
        );
    }
    let color = if active || resp.hovered() {
        theme.activity_fg
    } else {
        theme.activity_dim
    };
    icons::codicon(ui.painter(), rect.center(), glyph, 24.0, color);
    if !badge.is_empty() {
        let width = (badge.len() as f32 * 6.0 + 6.0).max(16.0);
        let bc = egui::pos2(rect.right() - 7.0 - width / 2.0, rect.bottom() - 14.0);
        ui.painter().rect_filled(
            egui::Rect::from_center_size(bc, egui::vec2(width, 16.0)),
            8.0,
            theme.accent,
        );
        ui.painter().text(
            bc,
            egui::Align2::CENTER_CENTER,
            badge,
            egui::FontId::proportional(10.0),
            egui::Color32::WHITE,
        );
    }
    if resp.clicked() {
        if app.activity == tab && app.sidebar_open {
            app.sidebar_open = false;
        } else {
            app.activity = tab;
            app.sidebar_open = true;
        }
    }
    resp.on_hover_text(tip);
}

fn rail_bottom(
    ui: &mut egui::Ui,
    glyph: char,
    tip: &str,
    on_click: impl FnOnce(&mut OxideApp),
    app: &mut OxideApp,
) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::click());
    let color = if resp.hovered() {
        app.theme.activity_fg
    } else {
        app.theme.activity_dim
    };
    icons::codicon(ui.painter(), rect.center(), glyph, 24.0, color);
    if resp.clicked() {
        on_click(app);
    }
    resp.on_hover_text(tip);
}

/// View title row: 35px, 11px uppercase label, left padding 20px.
fn sidebar_top_bar(
    ui: &mut egui::Ui,
    theme: &Theme,
    title: &str,
    right_actions: impl FnOnce(&mut egui::Ui),
) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 35.0), egui::Sense::hover());
    let mut bar = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(egui::Rect::from_min_max(
                egui::pos2(rect.left() + 20.0, rect.top()),
                rect.max,
            ))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    bar.label(egui::RichText::new(title).color(theme.dim).size(11.0));
    bar.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add_space(8.0);
        right_actions(ui);
    });
}

// ---------- Explorer ----------

fn show_explorer(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    let horizon = app.layout.is_horizon();
    if !horizon {
        sidebar_top_bar(ui, &theme, "EXPLORER", |_ui| {});
    } else {
        crate::horizon::working_set(app, ui);
    }

    if app.workspace.is_none() {
        egui::Frame::default()
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new("You have not yet opened a folder.")
                        .color(theme.dim)
                        .size(13.0),
                );
                ui.add_space(8.0);
                let btn = ui.add_sized(
                    [ui.available_width(), 28.0],
                    egui::Button::new(
                        egui::RichText::new("Open Folder")
                            .color(egui::Color32::WHITE)
                            .size(13.0),
                    )
                    .fill(theme.accent)
                    .corner_radius(2.0),
                );
                if btn.clicked() {
                    app.pick(crate::app::Picker::Folder);
                }
            });
        return;
    }

    let section_id = ui.make_persistent_id("explorer-section-open");
    let mut section_open = ui.data_mut(|d| *d.get_persisted_mut_or(section_id, true));
    if app.explorer_edit.is_some() && !section_open {
        section_open = true;
        ui.data_mut(|d| d.insert_persisted(section_id, true));
    }
    let folder_name = app.workspace_name().to_uppercase();

    // 22px section header: chevron + FOLDER NAME, hover reveals 4 actions.
    let (hrect, hresp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::click());
    let hp = ui.painter_at(hrect);
    let section_hover = hrect.contains(
        ui.ctx()
            .pointer_hover_pos()
            .unwrap_or(egui::pos2(-1.0, -1.0)),
    );
    icons::codicon(
        &hp,
        egui::pos2(hrect.left() + 10.0, hrect.center().y),
        if section_open {
            ci::CHEVRON_DOWN
        } else {
            ci::CHEVRON_RIGHT
        },
        14.0,
        theme.text,
    );
    hp.text(
        egui::pos2(hrect.left() + 20.0, hrect.center().y),
        egui::Align2::LEFT_CENTER,
        &folder_name,
        egui::FontId::new(11.0, egui::FontFamily::Name("bold".into())),
        theme.text,
    );

    // Hover actions as real widgets; being added after the header rect,
    // they win clicks that land on them.
    if section_hover {
        let mut actions = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(egui::Rect::from_min_max(
                    egui::pos2(hrect.right() - 92.0, hrect.top()),
                    hrect.max,
                ))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        actions.spacing_mut().item_spacing.x = 0.0;
        if icons::icon_button(
            &mut actions,
            ci::COLLAPSE_ALL,
            "Collapse Folders in Explorer",
            &theme,
        )
        .clicked()
        {
            app.expanded_dirs.clear();
        }
        if icons::icon_button(&mut actions, ci::REFRESH, "Refresh Explorer", &theme).clicked() {
            if let Some(ws) = app.workspace.as_mut() {
                ws.refresh();
            }
        }
        if icons::icon_button(&mut actions, ci::NEW_FOLDER, "New Folder…", &theme).clicked() {
            start_edit(app, ExplorerEditKind::NewFolder);
        }
        if icons::icon_button(&mut actions, ci::NEW_FILE, "New File…", &theme).clicked() {
            start_edit(app, ExplorerEditKind::NewFile);
        }
    }
    if hresp.clicked() {
        section_open = !section_open;
        ui.data_mut(|d| d.insert_persisted(section_id, section_open));
    }

    if section_open {
        let root = app.cwd();
        let outline_h = if horizon {
            6.0
        } else if app.layout.is_studio() {
            32.0
        } else {
            26.0
        };
        egui::ScrollArea::vertical()
            .id_salt("tree-scroll")
            .max_height((ui.available_height() - outline_h).max(120.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                render_dir(app, ui, &root, 0);
                // Empty-area context menu (rest of the tree space).
                let rest = ui.available_rect_before_wrap();
                if rest.height() > 4.0 {
                    let resp = ui.interact(
                        rest,
                        ui.id().with("explorer-empty-ctx"),
                        egui::Sense::click(),
                    );
                    explorer_context_menu(app, resp, None, &theme);
                }
            });
    }

    if !horizon {
        show_outline(app, ui);
        if app.layout.is_studio() {
            ui.add_space(6.0);
        }
    }
}

pub(crate) fn start_edit(app: &mut OxideApp, kind: ExplorerEditKind) {
    let dir = app.explorer_target_dir();
    expand_to(app, &dir);
    app.explorer_edit = Some(ExplorerEdit {
        kind,
        target: dir,
        text: String::new(),
    });
}

/// Expand `dir` and its ancestors within the workspace root.
fn expand_to(app: &mut OxideApp, dir: &Path) {
    let root = app.cwd();
    let mut cur = Some(dir.to_path_buf());
    while let Some(d) = cur {
        if d.starts_with(&root) {
            app.expanded_dirs.insert(d.clone());
        }
        if d == root {
            break;
        }
        cur = d.parent().map(|p| p.to_path_buf());
    }
}

fn render_dir(app: &mut OxideApp, ui: &mut egui::Ui, dir: &Path, depth: usize) {
    // Inline "new item" edit row at the top of the target directory.
    if matches!(
        app.explorer_edit.as_ref().map(|e| (e.kind, &e.target)),
        Some((ExplorerEditKind::NewFile | ExplorerEditKind::NewFolder, t)) if t == dir
    ) {
        edit_row(app, ui, depth);
    }
    let entries = app
        .workspace
        .as_mut()
        .map(|ws| ws.children(dir))
        .unwrap_or_default();
    for entry in entries.iter() {
        if matches!(
            app.explorer_edit.as_ref().map(|e| (e.kind, &e.target)),
            Some((ExplorerEditKind::Rename, t)) if t == &entry.path
        ) {
            edit_row(app, ui, depth);
            continue;
        }
        if entry.is_dir {
            folder_row(app, ui, entry, depth);
        } else {
            file_row(app, ui, entry, depth);
        }
    }
}

fn edit_row(app: &mut OxideApp, ui: &mut egui::Ui, depth: usize) {
    let indent = 8.0 + depth as f32 * 8.0;
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover());
    let mut edit = app.explorer_edit.take().expect("edit row without edit");
    let inner = egui::Rect::from_min_max(
        egui::pos2(rect.left() + indent + 20.0, rect.top() + 1.0),
        egui::pos2(rect.right() - 4.0, rect.bottom() - 1.0),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let resp = child.add(
        egui::TextEdit::singleline(&mut edit.text)
            .desired_width(f32::INFINITY)
            .font(egui::FontId::proportional(13.0))
            .margin(egui::Margin::symmetric(4, 1)),
    );
    resp.request_focus();
    let commit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let cancel = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape));
    if commit {
        app.explorer_edit = Some(edit);
        app.commit_explorer_edit();
    } else if cancel || (resp.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Enter))) {
        app.explorer_edit = None;
    } else {
        app.explorer_edit = Some(edit);
    }
}

fn folder_row(app: &mut OxideApp, ui: &mut egui::Ui, entry: &FileEntry, depth: usize) {
    let theme = app.theme.clone();
    let is_open = app.expanded_dirs.contains(&entry.path);
    let indent = 8.0 + depth as f32 * 8.0;
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::click());
    if !ui.is_rect_visible(rect) && !resp.context_menu_opened() {
        if is_open {
            render_dir(app, ui, &entry.path, depth + 1);
        }
        return;
    }
    let painter = ui.painter_at(rect);
    let elevated = app.layout.is_elevated();
    if resp.hovered() {
        row_fill(&painter, rect, theme.list_hover, elevated);
    }
    icons::codicon(
        &painter,
        egui::pos2(rect.left() + indent + 8.0, rect.center().y),
        if is_open {
            ci::CHEVRON_DOWN
        } else {
            ci::CHEVRON_RIGHT
        },
        14.0,
        theme.text,
    );
    icons::codicon(
        &painter,
        egui::pos2(rect.left() + indent + 24.0, rect.center().y),
        if is_open {
            ci::FOLDER_OPENED
        } else {
            ci::FOLDER
        },
        15.0,
        theme.dim,
    );
    painter.text(
        egui::pos2(rect.left() + indent + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &entry.name,
        egui::FontId::proportional(13.0),
        theme.text,
    );
    if resp.clicked() {
        if is_open {
            app.expanded_dirs.remove(&entry.path);
        } else {
            app.expanded_dirs.insert(entry.path.clone());
        }
    }
    explorer_context_menu(app, resp, Some(entry), &theme);

    if is_open {
        render_dir(app, ui, &entry.path, depth + 1);
    }
}

/// Row highlight: edge to edge in Classic, an inset rounded pill in Studio.
fn row_fill(p: &egui::Painter, rect: egui::Rect, color: egui::Color32, studio: bool) {
    if studio {
        p.rect_filled(rect.shrink2(egui::vec2(6.0, 0.0)), 6.0, color);
    } else {
        p.rect_filled(rect, 0.0, color);
    }
}

fn file_row(app: &mut OxideApp, ui: &mut egui::Ui, entry: &FileEntry, depth: usize) {
    let theme = app.theme.clone();
    let selected = app.active.as_ref() == Some(&entry.path);
    let indent = 8.0 + depth as f32 * 8.0;
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::click());
    if !ui.is_rect_visible(rect) && !resp.context_menu_opened() {
        return;
    }
    let painter = ui.painter_at(rect);
    let elevated = app.layout.is_elevated();
    if selected {
        row_fill(&painter, rect, theme.list_active, elevated);
    } else if resp.hovered() {
        row_fill(&painter, rect, theme.list_hover, elevated);
    }

    let icon_r = egui::Rect::from_center_size(
        egui::pos2(rect.left() + indent + 24.0, rect.center().y),
        egui::vec2(14.0, 14.0),
    );
    icons::draw_file_icon(&painter, icon_r, &entry.name);
    // Explorer filename color reflects real git status.
    let name_color = app
        .git
        .snapshot
        .as_ref()
        .and_then(|s| s.entry(&entry.path))
        .map(|e| {
            if e.is_untracked() {
                theme.git_untracked_fg
            } else if e.worktree == 'D' || e.index == 'D' {
                theme.git_deleted_fg
            } else {
                theme.git_modified_fg
            }
        })
        .unwrap_or(theme.text);
    painter.text(
        egui::pos2(rect.left() + indent + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &entry.name,
        egui::FontId::proportional(13.0),
        name_color,
    );
    if resp.double_clicked() {
        let p = entry.path.clone();
        app.open_file(&p);
    } else if resp.clicked() {
        let p = entry.path.clone();
        app.open_preview(&p);
    }
    explorer_context_menu(app, resp, Some(entry), &theme);
}

fn explorer_context_menu(
    app: &mut OxideApp,
    resp: egui::Response,
    entry: Option<&FileEntry>,
    theme: &Theme,
) {
    ui_menu::context_menu(&resp, theme).show(|ui| {
        let entry = entry.cloned();
        ui_menu::apply_style(ui, theme);
        ui.set_min_width(214.0);
        let base_dir = match &entry {
            Some(e) if e.is_dir => e.path.clone(),
            Some(e) => e
                .path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| app.cwd()),
            None => app.cwd(),
        };
        if ui_menu::item(ui, theme, Some(ci::NEW_FILE), "New File…", "", true).clicked() {
            expand_to(app, &base_dir);
            app.explorer_edit = Some(ExplorerEdit {
                kind: ExplorerEditKind::NewFile,
                target: base_dir.clone(),
                text: String::new(),
            });
            ui.close();
        }
        if ui_menu::item(ui, theme, Some(ci::NEW_FOLDER), "New Folder…", "", true).clicked() {
            expand_to(app, &base_dir);
            app.explorer_edit = Some(ExplorerEdit {
                kind: ExplorerEditKind::NewFolder,
                target: base_dir.clone(),
                text: String::new(),
            });
            ui.close();
        }
        if let Some(e) = &entry {
            ui_menu::separator(ui, theme);
            if ui_menu::item(ui, theme, Some(ci::EDIT), "Rename…", "F2", true).clicked() {
                let text = e.name.clone();
                app.explorer_edit = Some(ExplorerEdit {
                    kind: ExplorerEditKind::Rename,
                    target: e.path.clone(),
                    text,
                });
                ui.close();
            }
            if ui_menu::danger_item(ui, theme, ci::TRASH, "Delete", true).clicked() {
                app.confirm_delete = Some(e.path.clone());
                ui.close();
            }
            ui_menu::separator(ui, theme);
            if ui_menu::item(ui, theme, Some(ci::COPY), "Copy Path", "", true).clicked() {
                ui.ctx().copy_text(e.path.to_string_lossy().into_owned());
                ui.close();
            }
            let rel = app
                .workspace
                .as_ref()
                .map(|w| w.rel_path(&e.path))
                .unwrap_or_default();
            if ui_menu::item(ui, theme, Some(ci::COPY), "Copy Relative Path", "", true).clicked() {
                ui.ctx().copy_text(rel);
                ui.close();
            }
        }
    });
}

fn show_outline(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    let id = ui.make_persistent_id("outline-open");
    let mut open = ui.data_mut(|d| *d.get_persisted_mut_or(id, false));
    let (hrect, hresp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::click());
    let hp = ui.painter_at(hrect);
    if hresp.hovered() {
        hp.rect_filled(hrect, 0.0, theme.list_hover);
    }
    icons::codicon(
        &hp,
        egui::pos2(hrect.left() + 10.0, hrect.center().y),
        if open {
            ci::CHEVRON_DOWN
        } else {
            ci::CHEVRON_RIGHT
        },
        14.0,
        theme.text,
    );
    hp.text(
        egui::pos2(hrect.left() + 20.0, hrect.center().y),
        egui::Align2::LEFT_CENTER,
        "OUTLINE",
        egui::FontId::new(11.0, egui::FontFamily::Name("bold".into())),
        theme.text,
    );
    if hresp.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_persisted(id, open));
    }
    if !open {
        return;
    }
    let syms = app.active_symbols();
    if syms.is_empty() {
        ui.label(
            egui::RichText::new("   No symbols found in document.")
                .color(theme.dim)
                .size(12.0),
        );
    }
    for (label, line) in syms.iter() {
        let glyph = if label.starts_with("fn ") {
            ci::SYMBOL_METHOD
        } else if label.starts_with("struct ") || label.starts_with("enum ") {
            ci::SYMBOL_STRUCT
        } else {
            ci::SYMBOL_VARIABLE
        };
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::click());
        let p = ui.painter_at(rect);
        if resp.hovered() {
            p.rect_filled(rect, 0.0, theme.list_hover);
        }
        icons::codicon(
            &p,
            egui::pos2(rect.left() + 26.0, rect.center().y),
            glyph,
            14.0,
            theme.dim,
        );
        p.text(
            egui::pos2(rect.left() + 36.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(13.0),
            theme.text,
        );
        if resp.clicked() {
            if let Some(active) = app.active.clone() {
                app.goto_location(&active, *line);
            }
        }
    }
}

// ---------- Shared panel controls ----------

fn panel_divider(ui: &mut egui::Ui, theme: &Theme) {
    let (r, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 12.0), egui::Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(r.left(), r.center().y),
            egui::pos2(r.right(), r.center().y),
        ],
        egui::Stroke::new(
            1.0_f32,
            crate::theme::mix(
                theme.sidebar,
                theme.text,
                if theme.dark { 0.09 } else { 0.1 },
            ),
        ),
    );
}

fn input_frame(theme: &Theme, focused: bool) -> egui::Frame {
    let fill = if theme.dark {
        crate::theme::mix(theme.sidebar, theme.bg, 0.55)
    } else {
        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 215)
    };
    let stroke_col = if focused {
        theme.accent
    } else {
        crate::theme::mix(theme.sidebar, theme.text, 0.14)
    };
    egui::Frame::NONE
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, stroke_col))
        .corner_radius(egui::CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(8, 0))
}

fn panel_text_input(
    ui: &mut egui::Ui,
    theme: &Theme,
    id: impl std::hash::Hash,
    value: &mut String,
    hint: &str,
    icon: Option<char>,
    size: egui::Vec2,
) -> egui::Response {
    let focus_id = ui.id().with(("panel-in-focus", &id));
    let focused = ui.data(|d| d.get_temp::<bool>(focus_id).unwrap_or(false));
    let mut inner_resp: Option<egui::Response> = None;
    input_frame(theme, focused).show(ui, |ui| {
        let inner_w = (size.x - 16.0).max(24.0);
        ui.allocate_ui_with_layout(
            egui::vec2(inner_w, size.y),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_size(egui::vec2(inner_w, size.y));
                ui.set_max_size(egui::vec2(inner_w, size.y));
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some(glyph) = icon {
                    let (ir, _) =
                        ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    icons::codicon(ui.painter(), ir.center(), glyph, 13.5, theme.dim);
                }
                let r = ui.add(
                    egui::TextEdit::singleline(value)
                        .frame(false)
                        .hint_text(egui::RichText::new(hint).color(theme.dim).size(12.0))
                        .font(egui::FontId::proportional(12.0))
                        .text_color(theme.text)
                        .margin(egui::Margin::symmetric(0, 0))
                        .desired_width(ui.available_width()),
                );
                inner_resp = Some(r);
            },
        );
    });
    let resp = inner_resp.expect("input shown");
    let has_focus = resp.has_focus();
    ui.data_mut(|d| d.insert_temp(focus_id, has_focus));
    resp
}

fn panel_button(
    ui: &mut egui::Ui,
    theme: &Theme,
    label: &str,
    icon: Option<char>,
    size: egui::Vec2,
    primary: bool,
    enabled: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(size.x.max(24.0), size.y),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };
    let p = ui.painter();
    let (fill, border, fg) = if !enabled {
        (
            crate::theme::mix(
                theme.sidebar,
                theme.text,
                if theme.dark { 0.05 } else { 0.04 },
            ),
            crate::theme::mix(theme.sidebar, theme.text, 0.06),
            crate::theme::mix(theme.sidebar, theme.dim, 0.55),
        )
    } else if primary {
        let base = if resp.is_pointer_button_down_on() {
            crate::theme::mix(theme.accent, egui::Color32::BLACK, 0.14)
        } else if resp.hovered() {
            crate::theme::mix(theme.accent, theme.text, 0.1)
        } else {
            theme.accent
        };
        (base, base, ui_menu::ink_on(base))
    } else {
        let base = if resp.is_pointer_button_down_on() {
            crate::theme::mix(
                theme.sidebar,
                theme.text,
                if theme.dark { 0.13 } else { 0.1 },
            )
        } else if resp.hovered() {
            crate::theme::mix(
                theme.sidebar,
                theme.text,
                if theme.dark { 0.09 } else { 0.07 },
            )
        } else {
            crate::theme::mix(
                theme.sidebar,
                theme.text,
                if theme.dark { 0.055 } else { 0.035 },
            )
        };
        (
            base,
            crate::theme::mix(
                theme.sidebar,
                theme.text,
                if theme.dark { 0.14 } else { 0.13 },
            ),
            theme.text,
        )
    };
    p.rect_filled(rect, 7.0, fill);
    icons::rect_outline(p, rect, border, 1.0, 7.0);
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_owned(),
        egui::FontId::proportional(12.0),
        fg,
    );
    let icon_space = if icon.is_some() { 19.0 } else { 0.0 };
    job.wrap =
        egui::text::TextWrapping::truncate_at_width((rect.width() - 16.0 - icon_space).max(8.0));
    let g = p.layout_job(job);
    let content_w = icon_space + g.size().x;
    let start_x = rect.center().x - content_w / 2.0;
    if let Some(glyph) = icon {
        icons::codicon(
            p,
            egui::pos2(start_x + 7.0, rect.center().y),
            glyph,
            13.5,
            fg,
        );
    }
    p.galley(
        egui::pos2(start_x + icon_space, rect.center().y - g.size().y / 2.0),
        g,
        fg,
    );
    resp
}

fn toggle_chip(
    ui: &mut egui::Ui,
    theme: &Theme,
    label: &str,
    tip: &str,
    active: bool,
) -> egui::Response {
    let g = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::monospace(10.5),
        if active { theme.accent } else { theme.dim },
    );
    let w = (g.size().x + 12.0).max(26.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 22.0), egui::Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip);
    let p = ui.painter();
    if active {
        p.rect_filled(
            rect,
            5.0,
            egui::Color32::from_rgba_unmultiplied(
                theme.accent.r(),
                theme.accent.g(),
                theme.accent.b(),
                if theme.dark { 46 } else { 32 },
            ),
        );
        icons::rect_outline(
            p,
            rect,
            egui::Color32::from_rgba_unmultiplied(
                theme.accent.r(),
                theme.accent.g(),
                theme.accent.b(),
                130,
            ),
            1.0,
            5.0,
        );
    } else if resp.hovered() {
        p.rect_filled(
            rect,
            5.0,
            crate::theme::mix(
                theme.sidebar,
                theme.text,
                if theme.dark { 0.08 } else { 0.06 },
            ),
        );
        icons::rect_outline(
            p,
            rect,
            crate::theme::mix(theme.sidebar, theme.text, 0.12),
            1.0,
            5.0,
        );
    } else {
        icons::rect_outline(
            p,
            rect,
            crate::theme::mix(theme.sidebar, theme.text, 0.09),
            1.0,
            5.0,
        );
    }
    p.galley(
        egui::pos2(
            rect.center().x - g.size().x / 2.0,
            rect.center().y - g.size().y / 2.0,
        ),
        g,
        if active {
            theme.accent
        } else if resp.hovered() {
            theme.text
        } else {
            theme.dim
        },
    );
    resp
}

fn panel_checkbox(ui: &mut egui::Ui, theme: &Theme, value: &mut bool, label: &str) -> bool {
    let (row, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().min(148.0), 22.0),
        egui::Sense::click(),
    );
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        *value = !*value;
    }
    let p = ui.painter();
    let box_r = egui::Rect::from_center_size(
        egui::pos2(row.left() + 8.0, row.center().y),
        egui::vec2(15.0, 15.0),
    );
    if *value {
        p.rect_filled(box_r, 4.0, theme.accent);
        icons::codicon(
            p,
            box_r.center(),
            ci::CHECK,
            11.0,
            ui_menu::ink_on(theme.accent),
        );
    } else {
        let fill = if theme.dark {
            crate::theme::mix(theme.sidebar, theme.bg, 0.4)
        } else {
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 200)
        };
        p.rect_filled(box_r, 4.0, fill);
        icons::rect_outline(
            p,
            box_r,
            crate::theme::mix(
                theme.sidebar,
                theme.text,
                if resp.hovered() { 0.28 } else { 0.18 },
            ),
            1.0,
            4.0,
        );
    }
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_owned(),
        egui::FontId::proportional(11.5),
        theme.text,
    );
    job.wrap =
        egui::text::TextWrapping::truncate_at_width((row.right() - box_r.right() - 6.0).max(16.0));
    let g = p.layout_job(job);
    p.galley(
        egui::pos2(box_r.right() + 7.0, row.center().y - g.size().y / 2.0),
        g,
        theme.text,
    );
    resp.clicked()
}

// ---------- Search ----------

fn show_search(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    if !app.layout.is_horizon() {
        sidebar_top_bar(ui, &theme, "SEARCH", |_ui| {});
    }
    egui::Frame::default()
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 7.0);
            let full_w = ui.available_width();

            // Query field.
            let q = panel_text_input(
                ui,
                &theme,
                "search-query",
                &mut app.search_opts.query,
                "Search",
                Some(ci::SEARCH),
                egui::vec2(full_w, 30.0),
            );
            let mut fire = q.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

            // Match flags + Search button aligned on one balanced row.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (flag, tip, on) in [
                    ("Aa", "Match Case", app.search_opts.case_sensitive),
                    ("ab|", "Match Whole Word", app.search_opts.whole_word),
                    (".*", "Use Regular Expression", app.search_opts.regex),
                ] {
                    if toggle_chip(ui, &theme, flag, tip, on).clicked() {
                        match tip {
                            "Match Case" => {
                                app.search_opts.case_sensitive = !app.search_opts.case_sensitive
                            }
                            "Match Whole Word" => {
                                app.search_opts.whole_word = !app.search_opts.whole_word
                            }
                            _ => app.search_opts.regex = !app.search_opts.regex,
                        }
                        fire = true;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let btn_w = 72.0_f32.min(ui.available_width());
                    if app.search_running {
                        ui.spinner();
                    }
                    if panel_button(
                        ui,
                        &theme,
                        "Search",
                        None,
                        egui::vec2(btn_w, 24.0),
                        true,
                        true,
                    )
                    .clicked()
                        || fire
                    {
                        app.run_search();
                    }
                });
            });

            // Include / exclude filters.
            panel_text_input(
                ui,
                &theme,
                "search-include",
                &mut app.search_opts.include,
                "Files to include (e.g. src/**, *.rs)",
                None,
                egui::vec2(full_w, 28.0),
            );
            panel_text_input(
                ui,
                &theme,
                "search-exclude",
                &mut app.search_opts.exclude,
                "Files to exclude",
                None,
                egui::vec2(full_w, 28.0),
            );

            // Replace row: perfectly matched 30px height and flush right edge.
            let n = app
                .search_results
                .as_ref()
                .map(|r| r.total_matches())
                .unwrap_or(0);
            let blocked = app.search_running
                || app.search_error.is_some()
                || app.search_results.as_ref().is_some_and(|r| r.truncated);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let btn_w = 82.0_f32.min(full_w * 0.42);
                let input_w = (ui.available_width() - btn_w - 6.0).max(60.0);
                panel_text_input(
                    ui,
                    &theme,
                    "search-replace",
                    &mut app.replace_text,
                    "Replace",
                    Some(ci::REPLACE),
                    egui::vec2(input_w, 30.0),
                );
                if panel_button(
                    ui,
                    &theme,
                    "Replace All",
                    None,
                    egui::vec2(btn_w, 30.0),
                    false,
                    n > 0 && !blocked,
                )
                .clicked()
                {
                    app.replace_confirm = app
                        .search_results
                        .clone()
                        .map(|r| (r, app.replace_text.clone()));
                }
            });

            panel_checkbox(
                ui,
                &theme,
                &mut app.search_opts.use_ignore_files,
                "Use ignore files",
            );

            panel_divider(ui, &theme);

            let Some(res) = &app.search_results else {
                ui.label(
                    egui::RichText::new("Search files in the workspace. Press Enter to run.")
                        .color(theme.dim)
                        .size(11.5),
                );
                return;
            };
            if res.files.is_empty() && !app.search_running {
                ui.label(
                    egui::RichText::new("No results found.")
                        .color(theme.dim)
                        .size(12.0),
                );
            }
            if res.truncated {
                ui.label(
                    egui::RichText::new(format!(
                        "Result set limited to {} matches.",
                        crate::search::MAX_MATCHES
                    ))
                    .color(theme.dim)
                    .size(11.0),
                );
            }
            if res.skipped > 0 {
                ui.label(
                    egui::RichText::new(format!("{} files skipped (binary/large).", res.skipped))
                        .color(theme.dim)
                        .size(11.0),
                );
            }
            let files = res.files.clone();
            egui::ScrollArea::vertical()
                .id_salt("search-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let mut goto: Option<(std::path::PathBuf, usize, usize)> = None;
                    for f in &files {
                        let id = ui.make_persistent_id(("search-file", &f.path));
                        let mut open = ui.data_mut(|d| *d.get_persisted_mut_or(id, true));
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 24.0),
                            egui::Sense::click(),
                        );
                        let p = ui.painter_at(rect);
                        if resp.hovered() {
                            p.rect_filled(rect, 5.0, theme.list_hover);
                        }
                        icons::codicon(
                            &p,
                            egui::pos2(rect.left() + 8.0, rect.center().y),
                            if open {
                                ci::CHEVRON_DOWN
                            } else {
                                ci::CHEVRON_RIGHT
                            },
                            13.0,
                            theme.dim,
                        );
                        let name = f
                            .path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let ir = egui::Rect::from_center_size(
                            egui::pos2(rect.left() + 24.0, rect.center().y),
                            egui::vec2(13.0, 13.0),
                        );
                        icons::draw_file_icon(&p, ir, &name);
                        let mut fjob = egui::text::LayoutJob::simple_singleline(
                            format!("{name} ({})", f.matches.len()),
                            egui::FontId::proportional(12.0),
                            theme.text,
                        );
                        fjob.wrap = egui::text::TextWrapping::truncate_at_width(
                            (rect.right() - ir.right() - 10.0).max(16.0),
                        );
                        let fg = p.layout_job(fjob);
                        p.galley(
                            egui::pos2(ir.right() + 6.0, rect.center().y - fg.size().y / 2.0),
                            fg,
                            theme.text,
                        );
                        if resp.clicked() {
                            open = !open;
                            ui.data_mut(|d| d.insert_persisted(id, open));
                        }
                        if !open {
                            continue;
                        }
                        for m in &f.matches {
                            let (r2, resp2) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 22.0),
                                egui::Sense::click(),
                            );
                            let p2 = ui.painter_at(r2);
                            if resp2.hovered() {
                                p2.rect_filled(r2, 5.0, theme.list_hover);
                            }
                            let loc = format!("{}:{}", m.line, m.column);
                            let lg =
                                p2.layout_no_wrap(loc, egui::FontId::monospace(10.5), theme.dim);
                            let lx = r2.right() - lg.size().x - 6.0;
                            p2.galley(
                                egui::pos2(lx, r2.center().y - lg.size().y / 2.0),
                                lg,
                                theme.dim,
                            );
                            let mut pjob = egui::text::LayoutJob::simple_singleline(
                                m.preview.clone(),
                                egui::FontId::monospace(11.0),
                                theme.text,
                            );
                            pjob.wrap = egui::text::TextWrapping::truncate_at_width(
                                (lx - (r2.left() + 26.0) - 8.0).max(16.0),
                            );
                            let pg = p2.layout_job(pjob);
                            p2.galley(
                                egui::pos2(r2.left() + 26.0, r2.center().y - pg.size().y / 2.0),
                                pg,
                                theme.text,
                            );
                            if resp2.clicked() {
                                goto = Some((f.path.clone(), m.line, m.column));
                            }
                        }
                    }
                    if let Some((rel, line, col)) = goto {
                        let abs = app.cwd().join(&rel);
                        app.goto_location_col(&abs, line, col);
                    }
                });
        });
}

fn show_debug(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    if !app.layout.is_horizon() {
        sidebar_top_bar(ui, &theme, "RUN AND DEBUG", |_ui| {});
    }
    egui::Frame::default()
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let w = ui.available_width();
            if panel_button(
                ui,
                &theme,
                "Run and Debug",
                Some(ci::PLAY),
                egui::vec2(w, 30.0),
                true,
                true,
            )
            .clicked()
            {
                app.run_cargo("run");
            }
            ui.label(
                egui::RichText::new("To customize Run and Debug, create a launch.json file.")
                    .color(theme.dim)
                    .size(11.5),
            );
        });
}

// ---------- Settings ----------

fn show_settings(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    if !app.layout.is_horizon() {
        sidebar_top_bar(ui, &theme, "SETTINGS", |_ui| {});
    }
    egui::Frame::default()
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("LAYOUT").color(theme.dim).size(11.0));
                    ui.add_space(4.0);
                    crate::studio::layout_picker(app, ui);
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("COLOR THEME")
                                .color(theme.dim)
                                .size(11.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&app.theme.name)
                                        .color(theme.accent)
                                        .size(10.5),
                                )
                                .truncate(),
                            );
                        });
                    });
                    ui.add_space(4.0);
                    crate::studio::theme_picker(app, ui);
                    let mut selected = None;
                    for ext in &app.extensions {
                        for t in &ext.themes {
                            if ui
                                .radio(app.extension_theme.as_ref() == Some(&t.id), &t.label)
                                .clicked()
                            {
                                selected = Some(t.id.clone());
                            }
                        }
                    }
                    if let Some(id) = selected {
                        app.select_extension_theme(id);
                    }
                    ui.add_space(10.0);
                    ui.separator();
                    ui.label(
                        egui::RichText::new("FONTS & TYPOGRAPHY")
                            .color(theme.dim)
                            .size(11.0),
                    );
                    ui.add_space(4.0);
                    show_font_preview(app, ui, &theme);
                    ui.add_space(6.0);

                    let cat = crate::fonts::catalog();
                    let mut font_changed = false;

                    // Editor font family dropdown.
                    ui.label(
                        egui::RichText::new("Editor Font")
                            .color(theme.dim)
                            .size(11.5),
                    );
                    egui::ComboBox::from_id_salt("settings-editor-font")
                        .selected_text(&app.font_prefs.editor_font)
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut app.font_prefs.editor_font,
                                    crate::fonts::DEFAULT_EDITOR_FONT.to_string(),
                                    crate::fonts::DEFAULT_EDITOR_FONT,
                                )
                                .changed()
                            {
                                app.font_prefs.editor_weight = "Regular".to_string();
                                font_changed = true;
                            }
                            for entry in &cat.mono {
                                if ui
                                    .selectable_value(
                                        &mut app.font_prefs.editor_font,
                                        entry.name.clone(),
                                        &entry.name,
                                    )
                                    .changed()
                                {
                                    app.font_prefs.editor_weight = "Regular".to_string();
                                    font_changed = true;
                                }
                            }
                            if ui
                                .selectable_value(
                                    &mut app.font_prefs.editor_font,
                                    crate::fonts::CUSTOM_FONT_LABEL.to_string(),
                                    crate::fonts::CUSTOM_FONT_LABEL,
                                )
                                .changed()
                            {
                                font_changed = true;
                            }
                        });

                    if app.font_prefs.editor_font == crate::fonts::CUSTOM_FONT_LABEL {
                        ui.horizontal(|ui| {
                            let label = app
                                .font_prefs
                                .editor_font_custom_path
                                .as_ref()
                                .and_then(|p| p.file_name())
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| "No file selected".into());
                            ui.label(egui::RichText::new(label).color(theme.dim).size(11.0));
                            if ui.button("Browse…").clicked() {
                                app.pick(crate::app::Picker::FontFile);
                            }
                        });
                    }

                    // Font weight dropdown (shown only when multiple weights exist on disk).
                    let weights = crate::fonts::weights_for_editor_font(&app.font_prefs);
                    if weights.len() > 1 {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Weight").color(theme.dim).size(11.5));
                            egui::ComboBox::from_id_salt("settings-editor-weight")
                                .selected_text(&app.font_prefs.editor_weight)
                                .width(120.0)
                                .show_ui(ui, |ui| {
                                    for w in &weights {
                                        if ui
                                            .selectable_value(
                                                &mut app.font_prefs.editor_weight,
                                                w.clone(),
                                                w,
                                            )
                                            .changed()
                                        {
                                            font_changed = true;
                                        }
                                    }
                                });
                        });
                    }

                    // UI font family dropdown.
                    ui.label(egui::RichText::new("UI Font").color(theme.dim).size(11.5));
                    egui::ComboBox::from_id_salt("settings-ui-font")
                        .selected_text(&app.font_prefs.ui_font)
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut app.font_prefs.ui_font,
                                    crate::fonts::DEFAULT_UI_FONT.to_string(),
                                    crate::fonts::DEFAULT_UI_FONT,
                                )
                                .changed()
                            {
                                font_changed = true;
                            }
                            for entry in &cat.ui {
                                if ui
                                    .selectable_value(
                                        &mut app.font_prefs.ui_font,
                                        entry.name.clone(),
                                        &entry.name,
                                    )
                                    .changed()
                                {
                                    font_changed = true;
                                }
                            }
                        });

                    // Terminal font family dropdown.
                    ui.label(
                        egui::RichText::new("Terminal Font")
                            .color(theme.dim)
                            .size(11.5),
                    );
                    egui::ComboBox::from_id_salt("settings-term-font")
                        .selected_text(&app.font_prefs.terminal_font)
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut app.font_prefs.terminal_font,
                                    crate::fonts::SAME_AS_EDITOR.to_string(),
                                    crate::fonts::SAME_AS_EDITOR,
                                )
                                .changed()
                            {
                                font_changed = true;
                            }
                            for entry in &cat.mono {
                                if ui
                                    .selectable_value(
                                        &mut app.font_prefs.terminal_font,
                                        entry.name.clone(),
                                        &entry.name,
                                    )
                                    .changed()
                                {
                                    font_changed = true;
                                }
                            }
                        });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Font size");
                        if ui
                            .add(egui::Slider::new(&mut app.font_size, 9.0..=24.0).step_by(1.0))
                            .changed()
                        {
                            font_changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Line height");
                        if ui
                            .add(
                                egui::Slider::new(&mut app.font_prefs.line_height, 1.0..=2.2)
                                    .step_by(0.05)
                                    .suffix("×"),
                            )
                            .changed()
                        {
                            font_changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Letter spacing");
                        if ui
                            .add(
                                egui::Slider::new(&mut app.font_prefs.letter_spacing, -1.0..=4.0)
                                    .step_by(0.1)
                                    .suffix("px"),
                            )
                            .changed()
                        {
                            font_changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Italic comments");
                        egui::ComboBox::from_id_salt("settings-comment-italics")
                            .selected_text(app.font_prefs.comment_italics.label())
                            .width(122.0)
                            .show_ui(ui, |ui| {
                                for mode in crate::fonts::CommentItalics::ALL {
                                    if ui
                                        .selectable_value(
                                            &mut app.font_prefs.comment_italics,
                                            mode,
                                            mode.label(),
                                        )
                                        .changed()
                                    {
                                        font_changed = true;
                                    }
                                }
                            });
                    });
                    if ui.small_button("Reset Typography").clicked() {
                        app.font_prefs = crate::fonts::FontSettings::default();
                        app.font_size = 14.0;
                        font_changed = true;
                    }
                    if font_changed {
                        app.font_prefs.clamp();
                        app.save_config();
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.label(
                        egui::RichText::new("EDITOR & EXTENSIONS")
                            .color(theme.dim)
                            .size(11.0),
                    );
                    let mut changed = ui
                        .checkbox(
                            &mut app.font_prefs.bracket_colorization,
                            "Bracket Pair Colorization",
                        )
                        .changed();
                    changed |= ui
                        .checkbox(&mut app.font_prefs.indent_guides, "Indentation Guides")
                        .changed();
                    changed |= ui
                        .checkbox(
                            &mut app.font_prefs.match_brackets,
                            "Highlight Matching Brackets",
                        )
                        .changed();
                    ui.horizontal(|ui| {
                        ui.label("Line highlight");
                        egui::ComboBox::from_id_salt("settings-line-highlight")
                            .selected_text(app.font_prefs.line_highlight.label())
                            .width(96.0)
                            .show_ui(ui, |ui| {
                                for mode in crate::fonts::LineHighlight::ALL {
                                    changed |= ui
                                        .selectable_value(
                                            &mut app.font_prefs.line_highlight,
                                            mode,
                                            mode.label(),
                                        )
                                        .changed();
                                }
                            });
                    });
                    changed |= ui
                        .checkbox(&mut app.gitlens_blame, "GitLens: Inline Blame")
                        .changed();
                    changed |= ui
                        .checkbox(
                            &mut app.ext.settings.gitlens.gutter_blame,
                            "GitLens: Gutter Blame Annotations",
                        )
                        .changed();
                    changed |= ui
                        .checkbox(
                            &mut app.ext.settings.gitlens.heatmap,
                            "GitLens: Gutter Age Heatmap",
                        )
                        .changed();
                    let mut error_lens = app.ext.is_enabled(crate::ext::ExtensionId::ErrorLens);
                    if ui
                        .checkbox(&mut error_lens, "Error Lens: Inline Diagnostics")
                        .changed()
                    {
                        app.ext
                            .set_enabled(crate::ext::ExtensionId::ErrorLens, error_lens);
                        changed = true;
                    }
                    changed |= ui
                        .checkbox(&mut app.preview_editors, "Enable Preview Editors")
                        .changed();
                    changed |= ui
                        .checkbox(&mut app.minimap_enabled, "Editor Minimap")
                        .changed();
                    changed |= ui
                        .checkbox(&mut app.format_on_save, "Format on Save (rustfmt)")
                        .changed();
                    changed |= ui
                        .checkbox(&mut app.check_on_save, "Check on Save (cargo check)")
                        .changed();
                    if changed {
                        app.save_config();
                    }
                    ui.horizontal(|ui| {
                        ui.label("Tab size");
                        if ui
                            .add(egui::Slider::new(&mut app.tab_size, 2..=8))
                            .changed()
                        {
                            app.save_config();
                        }
                    });
                });
        });
}

fn show_font_preview(app: &OxideApp, ui: &mut egui::Ui, theme: &Theme) {
    const SAMPLE: &str = "// Comment preview\nconst fn = (x: T) => {\n  return x['a'] ?? 42;\n};";
    let size = app.font_size.clamp(10.0, 12.0);
    let opts = crate::highlight::SyntaxOptions::from_settings(&app.font_prefs, theme, size);
    let mut job = crate::highlight::layout_job_with_options(
        SAMPLE,
        crate::languages::Language::TypeScript,
        theme,
        size,
        opts,
    );
    job.wrap.max_width = f32::INFINITY;
    egui::Frame::NONE
        .fill(theme.bg)
        .stroke(egui::Stroke::new(1.0_f32, theme.border))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::horizontal()
                .id_salt("settings-font-preview-scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.label(job);
                });
        });
}
