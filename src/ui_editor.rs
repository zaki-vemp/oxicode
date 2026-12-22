//! Center editor: VS Code-style tabs, breadcrumbs, line-number gutter,
//! current-line border highlight, GitLens inline blame, minimap,
//! side-by-side split view (same file, read-only), and local diff view.

use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;

use crate::app::OxideApp;
use crate::highlight;
use crate::icons::{self, ci};
use crate::theme::Theme;
use crate::ui_menu;
use std::path::Path;

pub fn show(app: &mut OxideApp, ctx: &egui::Context) {
    let studio = app.layout.is_studio();
    let horizon = app.layout.is_horizon();
    let frame = if horizon {
        crate::horizon::plane_frame(
            &app.theme,
            app.theme.bg,
            egui::Margin {
                left: if app.sidebar_open {
                    0
                } else {
                    crate::horizon::OUTER
                },
                right: if app.inspector_open {
                    0
                } else {
                    crate::horizon::OUTER
                },
                top: 0,
                bottom: 0,
            },
        )
    } else if studio {
        use crate::studio::EDGE;
        crate::studio::island(
            &app.theme,
            app.theme.bg,
            egui::Margin {
                left: if app.sidebar_open { 0 } else { EDGE },
                right: if app.agent_open { 0 } else { EDGE },
                top: 0,
                bottom: if app.bottom_open { 0 } else { EDGE },
            },
        )
    } else {
        egui::Frame::central_panel(&ctx.style())
            .fill(app.theme.bg)
            .inner_margin(egui::Margin::ZERO)
    };
    let fade = if horizon {
        crate::horizon::entrance(app, ctx, 0.09)
    } else if studio {
        crate::studio::entrance(app, ctx, 0.12)
    } else {
        1.0
    };
    egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
        ui.multiply_opacity(fade);
        if studio {
            egui::TopBottomPanel::bottom("studio_footer")
                .exact_height(crate::studio::FOOTER_H)
                .show_separator_line(false)
                .frame(egui::Frame::NONE)
                .show_inside(ui, |ui| crate::studio::footer(app, ui));
        }
        let studio_inline_tabs = studio
            && !crate::studio::header_showed_tabs(ctx)
            && (!app.tabs.is_empty() || app.terminal_tab_open || app.git_diff.is_some());
        // A Git diff is independent of any editable file — render it
        // even with no editor open (e.g. a deleted file), keeping the
        // tab/action bar visible so revision navigation stays accessible.
        if app.git_diff.is_some() {
            let prev_y = ui.spacing().item_spacing.y;
            ui.spacing_mut().item_spacing.y = 0.0;
            if horizon {
                crate::horizon::stage_header(app, ui);
            } else if !studio || studio_inline_tabs {
                show_tabs(app, ui);
            }
            ui.spacing_mut().item_spacing.y = prev_y;
            show_git_diff(app, ui);
            return;
        }
        if app.ext.active_workbench.is_some() {
            let prev_y = ui.spacing().item_spacing.y;
            ui.spacing_mut().item_spacing.y = 0.0;
            if horizon {
                crate::horizon::stage_header(app, ui);
            } else if !studio || studio_inline_tabs {
                show_tabs(app, ui);
            }
            ui.spacing_mut().item_spacing.y = prev_y;
            crate::ext::show_active_workbench(app, ui);
            return;
        }
        if app.terminal_in_editor_tab() {
            let prev_y = ui.spacing().item_spacing.y;
            ui.spacing_mut().item_spacing.y = 0.0;
            if studio_inline_tabs {
                show_tabs(app, ui);
            }
            ui.spacing_mut().item_spacing.y = prev_y;
            crate::ui_bottom::show_editor_terminal(app, ui);
            return;
        }
        if app.active.is_none() {
            if studio_inline_tabs {
                show_tabs(app, ui);
            }
            if horizon {
                crate::horizon::launchpad(app, ui);
            } else if studio {
                crate::studio::welcome(app, ui);
            } else {
                show_watermark(app, ui);
            }
            return;
        }
        let prev_y = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.0;
        if horizon {
            crate::horizon::stage_header(app, ui);
            crate::horizon::file_context_ribbon(app, ui);
        } else if studio {
            if studio_inline_tabs {
                show_tabs(app, ui);
            } else {
                // Tabs live in the Studio title bar; leave room under the
                // island's rounded top edge.
                ui.add_space(4.0);
            }
            show_breadcrumbs(app, ui);
        } else {
            show_tabs(app, ui);
            show_breadcrumbs(app, ui);
        }
        ui.spacing_mut().item_spacing.y = prev_y;
        if let Some(active) = app.active.clone() {
            if app.active_language() == crate::languages::Language::Json {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut app.json_view.tree, false, "Source");
                    ui.selectable_value(&mut app.json_view.tree, true, "JSON Tree");
                    if ui.button("Beautify JSON").clicked() {
                        app.format_json(false);
                    }
                    if ui.button("Minify JSON").clicked() {
                        app.format_json(true);
                    }
                });
                if app.json_view.tree {
                    if let Some(buffer) = app.workspace.as_ref().and_then(|w| w.get(&active)) {
                        app.json_view
                            .show(ui, active.clone(), buffer.revision(), &buffer.text());
                    }
                    return;
                }
            }
            if app.preview.wants_preview(&active) {
                let source = app
                    .workspace
                    .as_ref()
                    .and_then(|w| w.get(&active))
                    .map(|b| b.text());
                if app.preview.show(ctx, ui, &active, source) {
                    app.preview.source_paths.insert(active.clone());
                    app.open_file(&active);
                }
                return;
            }
            if crate::preview::has_source(&active) && ui.button("Open Preview").clicked() {
                app.preview.source_paths.remove(&active);
                app.preview.invalidate();
                return;
            }
        }
        if app.diff_mode {
            show_diff(app, ui);
        } else if app.split_open {
            ui.columns(2, |cols| {
                show_editor(app, ctx, &mut cols[0]);
                show_split_pane(app, &mut cols[1]);
            });
        } else {
            show_editor(app, ctx, ui);
        }
    });
}

/// VS Code "watermark": a centered list of commands with key pills.
fn show_watermark(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    let has_folder = app.workspace.is_some();
    let rows: &[(&str, &str)] = if has_folder {
        &[
            ("Show All Commands", "Ctrl+Shift+P"),
            ("Open File…", "Ctrl+O"),
            ("Open Folder…", "Ctrl+K Ctrl+O"),
            ("Go to File", "Ctrl+P"),
            ("Find in Files", "Ctrl+Shift+F"),
            ("Toggle Terminal", "Ctrl+`"),
        ]
    } else {
        &[
            ("Open File…", "Ctrl+O"),
            ("Open Folder…", "Ctrl+K Ctrl+O"),
            ("Show All Commands", "Ctrl+Shift+P"),
            ("Toggle Terminal", "Ctrl+`"),
        ]
    };
    let row_h = 26.0;
    let block_h = rows.len() as f32 * row_h;
    ui.add_space(((ui.available_height() - block_h) * 0.42).max(40.0));
    for (label, keys) in rows {
        ui.horizontal(|ui| {
            let label_g = ui.painter().layout_no_wrap(
                label.to_string(),
                egui::FontId::proportional(13.0),
                theme.dim,
            );
            let pill_w = key_pill_w(ui, keys);
            let total = label_g.size().x + 16.0 + pill_w;
            ui.add_space(((ui.available_width() - total) * 0.5).max(0.0));
            let (lr, lresp) =
                ui.allocate_exact_size(egui::vec2(label_g.size().x, row_h), egui::Sense::click());
            ui.painter().galley(
                egui::pos2(lr.left(), lr.center().y - label_g.size().y / 2.0),
                label_g,
                theme.dim,
            );
            ui.add_space(16.0);
            if !keys.is_empty() {
                key_pill(ui, keys, row_h);
            } else {
                ui.allocate_exact_size(egui::vec2(pill_w, row_h), egui::Sense::hover());
            }
            if lresp.clicked() {
                watermark_click(app, label);
            }
        });
    }
}

fn key_pill_w(ui: &mut egui::Ui, keys: &str) -> f32 {
    if keys.is_empty() {
        return 0.0;
    }
    keys.split(['+', ' '])
        .map(|k| {
            let g = ui.painter().layout_no_wrap(
                k.trim().to_string(),
                egui::FontId::proportional(11.0),
                egui::Color32::WHITE,
            );
            g.size().x + 12.0
        })
        .sum::<f32>()
        + 4.0 * keys.matches(['+', ' ']).count() as f32
}

fn key_pill(ui: &mut egui::Ui, keys: &str, row_h: f32) {
    let n = keys.split(['+', ' ']).count();
    for (i, k) in keys.split(['+', ' ']).enumerate() {
        let k = k.trim();
        let g = ui.painter().layout_no_wrap(
            k.to_string(),
            egui::FontId::proportional(11.0),
            egui::Color32::from_rgb(0xcc, 0xcc, 0xcc),
        );
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(g.size().x + 12.0, row_h - 8.0),
            egui::Sense::hover(),
        );
        let p = ui.painter_at(rect);
        p.rect_filled(
            rect,
            3.0,
            egui::Color32::from_rgba_unmultiplied(128, 128, 128, 43),
        );
        icons::rect_outline(
            &p,
            rect,
            egui::Color32::from_rgba_unmultiplied(51, 51, 51, 153),
            1.0,
            3.0,
        );
        p.galley(
            egui::pos2(rect.left() + 6.0, rect.center().y - g.size().y / 2.0),
            g,
            egui::Color32::from_rgb(0xcc, 0xcc, 0xcc),
        );
        if i + 1 < n {
            ui.add_space(4.0);
        }
    }
}

fn watermark_click(app: &mut OxideApp, label: &str) {
    match label {
        "Show All Commands" => app.open_palette(">"),
        "Go to File" => app.quick_open(),
        "Open File…" => app.pick(crate::app::Picker::Files),
        "Find in Files" => {
            app.activity = crate::app::Activity::Search;
            app.sidebar_open = true;
        }
        "Toggle Terminal" => app.toggle_terminal(),
        "Open Folder…" => {
            app.pick(crate::app::Picker::Folder);
        }
        _ => {}
    }
}

// ---------- Tabs + breadcrumbs ----------

pub(crate) fn show_tabs(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    let tabs = app.tabs.clone();
    let studio = app.layout.is_studio();
    let (bar_rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), if studio { 40.0 } else { 35.0 }),
        egui::Sense::hover(),
    );
    let bp = ui.painter_at(bar_rect);
    if studio {
        // Tabs sit in the Studio title bar on the ground: no bar fill.
    } else {
        bp.rect_filled(bar_rect, 0.0, theme.tab_bg);
        bp.line_segment(
            [
                egui::pos2(bar_rect.left(), bar_rect.bottom() - 0.5),
                egui::pos2(bar_rect.right(), bar_rect.bottom() - 0.5),
            ],
            egui::Stroke::new(1.0_f32, theme.border),
        );
    }

    // Right-side controls region (GitLens + Compare + Split + More), then tabs scroll area.
    let (right_rect, tabs_rect) = {
        let lock_w: f32 = if app.group_locked { 24.0 } else { 0.0 };
        let w = (224.0 + lock_w).min(bar_rect.width() * 0.62);
        (
            egui::Rect::from_min_max(
                egui::pos2(bar_rect.right() - w, bar_rect.top()),
                bar_rect.max,
            ),
            egui::Rect::from_min_max(
                bar_rect.min,
                egui::pos2(bar_rect.right() - w, bar_rect.bottom()),
            ),
        )
    };

    let tabs_rect = if studio {
        tabs_rect.with_min_x(tabs_rect.left() + 6.0)
    } else {
        tabs_rect
    };
    // Keep the ScrollArea top-aligned to `tabs_rect` and center items inside
    // it; wrapping a ScrollArea in `left_to_right(Center)` shifts the tabs down.
    let mut tabs_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(tabs_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    tabs_ui.shrink_clip_rect(tabs_rect);
    egui::ScrollArea::horizontal()
        .id_salt("tabs-scroll")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, false])
        .show(&mut tabs_ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for tab in &tabs {
                    tab_widget(app, ui, tab, &theme);
                }
                if studio && app.terminal_tab_open {
                    terminal_tab_widget(app, ui, &theme);
                }
            });
        });

    let mut right_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(right_rect.shrink2(egui::vec2(6.0, 0.0)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    right_ui.spacing_mut().item_spacing.x = 2.0;
    editor_actions_strip(app, &mut right_ui, &theme, 24.0);
}

fn action_btn(
    ui: &mut egui::Ui,
    size: f32,
    tip: &str,
    active: bool,
    enabled: bool,
    theme: &Theme,
    paint: impl FnOnce(&egui::Painter, egui::Pos2, egui::Color32),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(size, size),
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
    if active {
        p.rect_filled(
            rect,
            6.0,
            egui::Color32::from_rgba_unmultiplied(
                theme.accent.r(),
                theme.accent.g(),
                theme.accent.b(),
                if theme.dark { 46 } else { 32 },
            ),
        );
    } else if enabled && resp.hovered() {
        p.rect_filled(
            rect,
            6.0,
            egui::Color32::from_rgba_unmultiplied(
                theme.text.r(),
                theme.text.g(),
                theme.text.b(),
                if theme.dark { 22 } else { 15 },
            ),
        );
    }
    let fg = if !enabled {
        egui::Color32::from_rgba_unmultiplied(theme.dim.r(), theme.dim.g(), theme.dim.b(), 115)
    } else if active {
        theme.accent
    } else if resp.hovered() {
        theme.text
    } else {
        theme.dim
    };
    paint(p, rect.center(), fg);
    resp.on_hover_text(tip)
}

/// Active repo-relative path for the current editor or open diff.
fn current_file_context(app: &OxideApp) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let snap = app.git.snapshot.as_ref()?;
    let abs = app
        .git_diff
        .as_ref()
        .map(|d| d.path.clone())
        .or_else(|| app.active.clone())?;
    let rel = abs.strip_prefix(&snap.root).ok()?.to_path_buf();
    Some((abs, rel))
}

/// Shared editor title-bar action strip matching VS Code + GitLens:
/// Compare | Swap | Prev Rev | Commit Info | Next Rev | GitLens | Split | More (…).
pub(crate) fn editor_actions_strip(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    theme: &Theme,
    size: f32,
) {
    let cmd_k = if cfg!(target_os = "macos") {
        "⌘K "
    } else {
        "Ctrl+K "
    };
    let snap = app.git.snapshot.clone();
    let file_ctx = current_file_context(app);

    // Lazily load file history so Previous/Info/Next states stay fresh.
    if let (Some(snap), Some((_, rel))) = (&snap, &file_ctx) {
        app.git
            .request_file_history(&snap.root, rel.clone(), snap.head.clone());
    }

    let git_entry = snap
        .as_ref()
        .zip(file_ctx.as_ref())
        .and_then(|(s, (_, rel))| s.entries.iter().find(|e| &e.path == rel).cloned());

    let revisions = snap
        .as_ref()
        .zip(file_ctx.as_ref())
        .and_then(|(s, (_, rel))| app.git.file_history(rel, s.head.as_deref()))
        .and_then(|r| r.as_ref().ok())
        .cloned()
        .unwrap_or_default();

    let current_rev_idx = app
        .commit_diff_meta
        .as_ref()
        .and_then(|m| revisions.iter().position(|r| r.commit.id == m.commit.id));

    let active_blame_commit = if app.git_diff.is_none() {
        app.blame
            .as_ref()
            .filter(|(p, _, _)| app.active.as_ref() == Some(p))
            .and_then(|(_, _, lines)| lines.get(app.cursor.0.saturating_sub(1)))
            .filter(|bl| !bl.is_uncommitted())
            .map(|bl| bl.commit.clone())
    } else {
        None
    };

    let inspect_commit = app
        .commit_diff_meta
        .as_ref()
        .map(|m| m.commit.id.clone())
        .or(active_blame_commit)
        .or_else(|| revisions.first().map(|r| r.commit.id.clone()));

    let has_prev = match current_rev_idx {
        Some(idx) => idx + 1 < revisions.len(),
        None => !revisions.is_empty(),
    };
    let has_next = current_rev_idx.is_some();
    let has_git_diff = app.git_diff.is_some();
    let has_file = app.active.is_some() || has_git_diff;

    // 8. More Actions (…)
    let more_resp = action_btn(
        ui,
        size,
        "More Actions…",
        false,
        true,
        theme,
        |p, c, fg| {
            icons::codicon(p, c, ci::ELLIPSIS, 16.0, fg);
        },
    );
    ui_menu::popup_menu_end(&more_resp, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_min_width(236.0);

        // Stage / Unstage Changes for the active file.
        if let (Some(snap), Some(entry)) = (&snap, &git_entry) {
            let mut paths = vec![entry.path.clone()];
            if let Some(orig) = &entry.original_path {
                paths.push(orig.clone());
            }
            let can_stage = entry.is_unstaged() || entry.is_untracked();
            let (label, icon, unstage) = if can_stage {
                ("Stage Changes", ci::ADD, false)
            } else {
                ("Unstage Changes", ci::REMOVE, true)
            };
            if ui_menu::item(ui, theme, Some(icon), label, "", true).clicked() {
                if unstage {
                    app.git.unstage(&snap.root, paths, snap.head.is_some());
                } else {
                    app.git.stage(&snap.root, paths);
                }
                ui.close();
            }
        } else {
            let _ = ui_menu::item(ui, theme, Some(ci::ADD), "Stage Changes", "", false);
        }

        ui_menu::separator(ui, theme);
        if ui_menu::item(
            ui,
            theme,
            Some(ci::FILES),
            "Show Opened Editors",
            "",
            !app.tabs.is_empty(),
        )
        .clicked()
        {
            app.show_opened_editors = true;
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::item(
            ui,
            theme,
            Some(ci::CLEAR_ALL),
            "Close All",
            &format!("{cmd_k}W"),
            !app.tabs.is_empty(),
        )
        .clicked()
        {
            app.close_diff();
            app.close_all();
            ui.close();
        }
        if ui_menu::item(
            ui,
            theme,
            None,
            "Close Saved",
            &format!("{cmd_k}U"),
            !app.tabs.is_empty(),
        )
        .clicked()
        {
            app.close_saved();
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::check_item(ui, theme, app.preview_editors, "Enable Preview Editors", "")
            .clicked()
        {
            app.preview_editors = !app.preview_editors;
            if !app.preview_editors {
                app.preview_tab = None;
            }
            app.save_config();
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::check_item(ui, theme, app.group_locked, "Lock Group", "").clicked() {
            app.group_locked = !app.group_locked;
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::item(
            ui,
            theme,
            Some(ci::HISTORY),
            "Surgical Timespan Un-Patch…",
            "",
            app.workspace.is_some(),
        )
        .clicked()
        {
            crate::ui_patch::open(app, crate::ui_patch::PatchSource::Local);
            ui.close();
        }
        if app.local_history.latest_rollback().is_some()
            && ui_menu::item(
                ui,
                theme,
                Some(ci::DISCARD),
                "Rollback Last Un-Patch",
                "",
                true,
            )
            .clicked()
        {
            crate::ui_patch::rollback_last(app);
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::item(
            ui,
            theme,
            Some(ci::SETTINGS_GEAR),
            "Configure Editors",
            "",
            true,
        )
        .clicked()
        {
            app.show_activity(crate::app::Activity::Settings);
            ui.close();
        }
    });

    // 7. Split Editor Right
    if action_btn(
        ui,
        size,
        "Split Editor Right (Ctrl+\\)",
        app.split_open,
        has_file,
        theme,
        |p, c, fg| {
            icons::codicon(p, c, ci::SPLIT_HORIZONTAL, 15.0, fg);
        },
    )
    .clicked()
    {
        app.split_open = !app.split_open;
    }

    // 6. GitLens (toggle inline blame on click; menu on right-click)
    let gl_resp = action_btn(
        ui,
        size,
        if app.gitlens_blame {
            "GitLens Inline Blame: On (click to toggle, right-click for actions)"
        } else {
            "GitLens Inline Blame: Off (click to toggle, right-click for actions)"
        },
        app.gitlens_blame,
        true,
        theme,
        icons::paint_gitlens,
    );
    if gl_resp.clicked() {
        app.gitlens_blame = !app.gitlens_blame;
        app.save_config();
    }
    let web_base = crate::git_menu::repo_web_url(app);
    ui_menu::context_menu(&gl_resp, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_min_width(236.0);
        if ui_menu::check_item(ui, theme, app.gitlens_blame, "Inline File Blame", "").clicked() {
            app.gitlens_blame = !app.gitlens_blame;
            app.save_config();
            ui.close();
        }
        if ui_menu::check_item(
            ui,
            theme,
            app.ext.settings.gitlens.gutter_blame,
            "Gutter Blame Annotations",
            "",
        )
        .clicked()
        {
            app.ext.set_enabled(crate::ext::ExtensionId::GitLens, true);
            app.ext.settings.gitlens.gutter_blame = !app.ext.settings.gitlens.gutter_blame;
            app.save_config();
            ui.close();
        }
        if ui_menu::check_item(
            ui,
            theme,
            app.ext.settings.gitlens.heatmap,
            "Gutter Age Heatmap",
            "",
        )
        .clicked()
        {
            app.ext.set_enabled(crate::ext::ExtensionId::GitLens, true);
            app.ext.settings.gitlens.heatmap = !app.ext.settings.gitlens.heatmap;
            app.save_config();
            ui.close();
        }
        if ui_menu::item(
            ui,
            theme,
            Some(ci::GIT_COMPARE),
            "Open GitLens Workbench",
            "",
            true,
        )
        .clicked()
        {
            app.ext.set_enabled(crate::ext::ExtensionId::GitLens, true);
            app.show_activity(crate::app::Activity::GitLens);
            ui.close();
        }
        if let Some(cid) = inspect_commit.clone() {
            let short = &cid[..cid.len().min(8)];
            let details = app
                .git
                .commit_details(&cid)
                .and_then(|r| r.as_ref().ok())
                .cloned();
            let pr_num = details.as_ref().and_then(|d| d.pr_number);
            ui_menu::separator(ui, theme);
            if ui_menu::item(
                ui,
                theme,
                Some(ci::GIT_COMMIT),
                &format!("Commit Details ({short})…"),
                "",
                true,
            )
            .clicked()
            {
                app.gitlens_commit = Some(cid.clone());
                if let Some(s) = &snap {
                    app.git.request_commit_details(&s.root, &cid);
                }
                ui.close();
            }
            if let Some(web) = &web_base {
                let c_url = crate::git_menu::commit_url(web, &cid);
                if ui_menu::item(
                    ui,
                    theme,
                    Some(ci::LINK_EXTERNAL),
                    "Open Commit on Web",
                    "",
                    true,
                )
                .clicked()
                {
                    crate::git_menu::open_url(&c_url);
                    ui.close();
                }
                if let Some(pr) = pr_num {
                    let p_url = crate::git_menu::pr_url(web, pr);
                    if ui_menu::item(
                        ui,
                        theme,
                        Some(ci::GIT_PULL_REQUEST),
                        &format!("Open Pull Request #{pr}"),
                        "",
                        true,
                    )
                    .clicked()
                    {
                        crate::git_menu::open_url(&p_url);
                        ui.close();
                    }
                }
            }
            if ui_menu::item(ui, theme, Some(ci::COPY), "Copy Commit Hash", "", true).clicked() {
                ui.ctx().copy_text(cid);
                ui.close();
            }
        }
        ui_menu::separator(ui, theme);
        if ui_menu::item(
            ui,
            theme,
            Some(ci::HISTORY),
            "Surgical Timespan Un-Patch…",
            "",
            app.workspace.is_some(),
        )
        .clicked()
        {
            crate::ui_patch::open(app, crate::ui_patch::PatchSource::Git);
            ui.close();
        }
        if app.local_history.latest_rollback().is_some()
            && ui_menu::item(
                ui,
                theme,
                Some(ci::DISCARD),
                "Rollback Last Un-Patch",
                "",
                true,
            )
            .clicked()
        {
            crate::ui_patch::rollback_last(app);
            ui.close();
        }
        if ui_menu::item(
            ui,
            theme,
            Some(ci::HISTORY),
            "Show Timeline / Graph",
            "",
            true,
        )
        .clicked()
        {
            if app.layout.is_horizon() {
                app.inspector_open = true;
                app.inspector_tab = crate::horizon::InspectorTab::Git;
            } else {
                app.show_activity(crate::app::Activity::Git);
            }
            ui.close();
        }
    });

    // 5. Open Next Revision (-○→)
    if action_btn(
        ui,
        size,
        if current_rev_idx == Some(0) {
            "Return to Working File"
        } else {
            "Open Next Revision"
        },
        false,
        has_next,
        theme,
        icons::paint_next_rev,
    )
    .clicked()
    {
        if let (Some(snap), Some(idx)) = (&snap, current_rev_idx) {
            if idx == 0 {
                let target = app.git_diff.as_ref().map(|d| d.path.clone());
                app.git_diff = None;
                app.commit_diff_meta = None;
                app.git.cancel_diff();
                if let Some(p) = target.filter(|p| p.is_file()) {
                    app.open_file(&p);
                }
            } else if let Some(rev) = revisions.get(idx - 1) {
                crate::git_menu::open_commit_file_diff(app, snap, &rev.commit, &rev.file, false);
            }
        }
    }

    // 4. Inspect Commit Details / Author / PR (-○-)
    if action_btn(
        ui,
        size,
        "Show Commit & PR Details",
        app.gitlens_commit.is_some(),
        inspect_commit.is_some(),
        theme,
        icons::paint_commit_info,
    )
    .clicked()
    {
        if let Some(cid) = inspect_commit {
            if let Some(s) = &snap {
                app.git.request_commit_details(&s.root, &cid);
            }
            app.gitlens_commit = Some(cid);
        }
    }

    // 3. Open Previous Revision (←○-)
    if action_btn(
        ui,
        size,
        "Open Previous Revision",
        false,
        has_prev,
        theme,
        icons::paint_prev_rev,
    )
    .clicked()
    {
        if let Some(snap) = &snap {
            let next_idx = match current_rev_idx {
                Some(idx) => idx + 1,
                None => 0,
            };
            if let Some(rev) = revisions.get(next_idx) {
                crate::git_menu::open_commit_file_diff(app, snap, &rev.commit, &rev.file, false);
            }
        }
    }

    // 2. Swap Staged/Unstaged or Toggle Diff vs Saved
    let can_swap_staged = app.git_diff.as_ref().is_some_and(|d| d.labels.is_none())
        && git_entry
            .as_ref()
            .is_some_and(|e| e.is_staged() && (e.is_unstaged() || e.is_untracked()));
    let swap_tip = if can_swap_staged {
        "Switch Staged / Unstaged Diff"
    } else if has_git_diff {
        "Open Working File"
    } else {
        "Toggle Diff vs Saved"
    };
    if action_btn(
        ui,
        size,
        swap_tip,
        app.diff_mode && !has_git_diff,
        has_file,
        theme,
        |p, c, fg| {
            icons::codicon(p, c, ci::ARROW_SWAP, 15.0, fg);
        },
    )
    .clicked()
    {
        if can_swap_staged {
            if let (Some(snap), Some(entry), Some(cur)) = (&snap, &git_entry, &app.git_diff) {
                app.commit_diff_meta = None;
                app.git
                    .request_diff(&snap.root, entry, !cur.staged, snap.head.is_some());
            }
        } else if has_git_diff {
            let target = app.git_diff.as_ref().map(|d| d.path.clone());
            app.git_diff = None;
            app.commit_diff_meta = None;
            app.git.cancel_diff();
            if let Some(p) = target.filter(|p| p.is_file()) {
                app.open_file(&p);
            }
        } else {
            app.diff_mode = !app.diff_mode;
        }
    }

    // 1. Open Changes / Open File (fork compare icon)
    let can_open_changes = git_entry.is_some() || !revisions.is_empty() || has_git_diff;
    let cmp_tip = if has_git_diff {
        "Open File"
    } else if git_entry.is_some() {
        "Open Changes"
    } else {
        "Open Latest Commit Diff"
    };
    if action_btn(
        ui,
        size,
        cmp_tip,
        has_git_diff,
        can_open_changes,
        theme,
        icons::paint_fork_compare,
    )
    .clicked()
    {
        if has_git_diff {
            let target = app.git_diff.as_ref().map(|d| d.path.clone());
            app.git_diff = None;
            app.commit_diff_meta = None;
            app.git.cancel_diff();
            if let Some(p) = target.filter(|p| p.is_file()) {
                app.open_file(&p);
            }
        } else if let Some(snap) = &snap {
            if let Some(entry) = &git_entry {
                app.commit_diff_meta = None;
                let staged = !entry.is_unstaged() && !entry.is_untracked() && entry.is_staged();
                app.git
                    .request_diff(&snap.root, entry, staged, snap.head.is_some());
            } else if let Some(rev) = revisions.first() {
                crate::git_menu::open_commit_file_diff(app, snap, &rev.commit, &rev.file, false);
            }
        }
    }

    // Subtle lock badge when editor group is locked (click to unlock).
    if app.group_locked
        && action_btn(
            ui,
            size - 2.0,
            "Editor Group Locked (click to unlock)",
            true,
            true,
            theme,
            |p, c, fg| {
                icons::codicon(p, c, ci::LOCK, 13.0, fg);
            },
        )
        .clicked()
    {
        app.group_locked = false;
    }
}

/// Modal GitLens commit inspection card: author, committer, date, stats,
/// detected Pull Request link, Commit web link, and copy/diff actions.
pub fn show_gitlens_dialog(app: &mut OxideApp, ctx: &egui::Context) {
    let Some(commit_id) = app.gitlens_commit.clone() else {
        return;
    };
    let theme = app.theme.clone();
    let snap = app.git.snapshot.clone();
    if let Some(s) = &snap {
        app.git.request_commit_details(&s.root, &commit_id);
    }
    let details_res = app.git.commit_details(&commit_id).cloned();
    let web_base = crate::git_menu::repo_web_url(app);
    let short_id = &commit_id[..commit_id.len().min(8)];

    let active_rel = snap.as_ref().and_then(|s| {
        app.active
            .as_ref()
            .and_then(|p| p.strip_prefix(&s.root).ok())
            .map(Path::to_path_buf)
    });

    let mut open = !ui_menu::dialog_backdrop(ctx, "gitlens-backdrop", &theme);
    let mut open_diff_for: Option<crate::git::Commit> = None;

    ui_menu::dialog_window("gitlens-dialog", &theme, ctx)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .fixed_size(egui::vec2(460.0, 0.0))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            if ui_menu::dialog_header(
                ui,
                &theme,
                Some(ci::GIT_COMMIT),
                &format!("Commit  {short_id}"),
                false,
            ) {
                open = false;
                return;
            }
            match details_res {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            egui::RichText::new("Loading commit details…")
                                .color(theme.dim)
                                .size(12.5),
                        );
                    });
                }
                Some(Err(err)) => {
                    ui.label(egui::RichText::new(err).color(theme.error).size(12.5));
                }
                Some(Ok(d)) => {
                    ui.label(
                        egui::RichText::new(&d.commit.subject)
                            .font(egui::FontId::new(
                                14.0,
                                egui::FontFamily::Name("bold".into()),
                            ))
                            .color(theme.text),
                    );
                    if !d.body.is_empty() {
                        let excerpt = truncate(&d.body, 400);
                        ui.label(egui::RichText::new(excerpt).color(theme.dim).size(12.0));
                    }
                    ui_menu::separator(ui, &theme);
                    // Author & Committer rows.
                    ui.horizontal(|ui| {
                        icons::codicon(
                            ui.painter(),
                            ui.cursor().left_top() + egui::vec2(8.0, 8.0),
                            ci::ACCOUNT,
                            14.0,
                            theme.accent,
                        );
                        ui.add_space(20.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let mail = if d.author_email.is_empty() {
                                String::new()
                            } else {
                                format!("  <{}>", d.author_email)
                            };
                            ui.label(
                                egui::RichText::new(format!(
                                    "Authored by {}{mail}",
                                    d.commit.author
                                ))
                                .color(theme.text)
                                .size(12.5),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "{}  ·  {}",
                                    rel_time(d.author_time),
                                    d.commit.date
                                ))
                                .color(theme.dim)
                                .size(11.5),
                            );
                            if !d.committer.is_empty() && d.committer != d.commit.author {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Committed by {}  ·  {}",
                                        d.committer, d.committer_date
                                    ))
                                    .color(theme.dim)
                                    .size(11.5),
                                );
                            }
                        });
                    });
                    if d.files_changed > 0 || d.insertions > 0 || d.deletions > 0 {
                        ui.horizontal(|ui| {
                            let files_label = if d.files_changed == 1 {
                                "1 file changed".to_owned()
                            } else {
                                format!("{} files changed", d.files_changed)
                            };
                            ui.label(egui::RichText::new(files_label).color(theme.dim).size(11.5));
                            ui.label(
                                egui::RichText::new(format!("+{}", d.insertions))
                                    .color(theme.git_added)
                                    .size(11.5),
                            );
                            ui.label(
                                egui::RichText::new(format!("−{}", d.deletions))
                                    .color(theme.git_deleted)
                                    .size(11.5),
                            );
                            if let Some(pr) = d.pr_number {
                                ui.label(
                                    egui::RichText::new(format!("·  PR #{pr}"))
                                        .color(theme.accent)
                                        .size(11.5),
                                );
                            }
                        });
                    }
                    ui_menu::dialog_footer_space(ui, &theme);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                        if let Some(web) = &web_base {
                            if let Some(pr) = d.pr_number {
                                let url = crate::git_menu::pr_url(web, pr);
                                if ui_menu::dialog_button(
                                    ui,
                                    &theme,
                                    &format!("Open PR #{pr}"),
                                    ui_menu::BtnKind::Primary,
                                )
                                .clicked()
                                {
                                    crate::git_menu::open_url(&url);
                                }
                            }
                            let c_url = crate::git_menu::commit_url(web, &commit_id);
                            let kind = if d.pr_number.is_some() {
                                ui_menu::BtnKind::Secondary
                            } else {
                                ui_menu::BtnKind::Primary
                            };
                            if ui_menu::dialog_button(ui, &theme, "Open Commit", kind).clicked() {
                                crate::git_menu::open_url(&c_url);
                            }
                        }
                        if active_rel.is_some()
                            && ui_menu::dialog_button(
                                ui,
                                &theme,
                                "View File Diff",
                                ui_menu::BtnKind::Secondary,
                            )
                            .clicked()
                        {
                            open_diff_for = Some(d.commit.clone());
                            open = false;
                        }
                        if ui_menu::dialog_button(
                            ui,
                            &theme,
                            "Copy Hash",
                            ui_menu::BtnKind::Secondary,
                        )
                        .clicked()
                        {
                            ctx.copy_text(commit_id.clone());
                            app.status(format!("Copied {short_id}"));
                        }
                        if ui_menu::dialog_button(ui, &theme, "Close", ui_menu::BtnKind::Secondary)
                            .clicked()
                        {
                            open = false;
                        }
                    });
                }
            }
        });

    if let (Some(commit), Some(snap), Some(rel)) = (open_diff_for, &snap, active_rel) {
        let file = crate::git::CommitFile {
            path: rel,
            original_path: None,
            status: 'M',
        };
        crate::git_menu::open_commit_file_diff(app, snap, &commit, &file, false);
    }
    if !open {
        app.gitlens_commit = None;
    }
}

fn tab_widget(app: &mut OxideApp, ui: &mut egui::Ui, tab: &std::path::Path, theme: &Theme) {
    let name = tab
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dirty = app
        .workspace
        .as_ref()
        .and_then(|w| w.get(tab))
        .is_some_and(|b| b.is_dirty());
    let selected = !app.terminal_in_editor_tab() && app.active.as_deref() == Some(tab);

    let is_preview = app.preview_tab.as_deref() == Some(tab);
    let (rect, resp) = if app.layout.is_studio() {
        crate::studio::tab_pill(ui, theme, &name, selected, dirty, is_preview)
    } else {
        let name_g = ui.painter().layout_job({
            let mut j = egui::text::LayoutJob::default();
            j.append(
                &name,
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::proportional(13.0),
                    color: if selected {
                        theme.tab_active_fg
                    } else {
                        theme.tab_inactive_fg
                    },
                    italics: is_preview,
                    ..Default::default()
                },
            );
            j
        });
        let w = 10.0 + 16.0 + 6.0 + name_g.size().x + 6.0 + 20.0 + 4.0;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 35.0), egui::Sense::click());
        let painter = ui.painter_at(rect);
        let fill_rect = if selected {
            rect.with_max_y(rect.bottom() - 0.5)
        } else {
            rect.with_max_y(rect.bottom() - 1.0)
        };
        painter.rect_filled(
            fill_rect,
            0.0,
            if selected {
                theme.tab_active
            } else {
                theme.tab_bg
            },
        );
        painter.line_segment(
            [
                egui::pos2(rect.right() - 0.5, rect.top() + 6.0),
                egui::pos2(rect.right() - 0.5, rect.bottom() - 6.0),
            ],
            egui::Stroke::new(1.0_f32, theme.border),
        );
        if selected {
            painter.rect_filled(
                egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), 1.0)),
                0.0,
                theme.tab_border_top,
            );
        }
        let icon_rect = egui::Rect::from_center_size(
            egui::pos2(rect.left() + 18.0, rect.center().y),
            egui::vec2(14.0, 14.0),
        );
        icons::draw_file_icon(&painter, icon_rect, &name);
        ui.painter().galley(
            egui::pos2(
                icon_rect.right() + 6.0,
                rect.center().y - name_g.size().y / 2.0,
            ),
            name_g,
            if selected {
                theme.tab_active_fg
            } else {
                theme.tab_inactive_fg
            },
        );

        // Close slot: dirty dot, X on hover.
        let close_center = egui::pos2(rect.right() - 14.0, rect.center().y);
        if dirty && !resp.hovered() {
            icons::codicon(&painter, close_center, ci::CIRCLE_FILLED, 10.0, theme.dim);
        } else {
            icons::codicon(&painter, close_center, ci::CLOSE, 14.0, theme.dim);
        }
        (rect, resp)
    };

    if resp.middle_clicked() {
        app.close_tab(tab);
        return;
    }
    if resp.double_clicked() {
        app.pin_tab(tab);
    }
    if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if pos.x > rect.right() - 28.0 {
                app.close_tab(tab);
                return;
            }
        }
        app.terminal_tab_active = false;
        app.pty.unfocus();
        app.active = Some(tab.to_path_buf());
        app.editor_for = None;
        app.diff_mode = false;
    }
    let tab_path = tab.to_path_buf();
    ui_menu::context_menu(&resp, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_min_width(210.0);
        if ui_menu::item(ui, theme, Some(ci::CLOSE), "Close", "", true).clicked() {
            app.close_tab(&tab_path);
            ui.close();
        }
        if ui_menu::item(ui, theme, None, "Close Others", "", true).clicked() {
            app.close_others(&tab_path);
            ui.close();
        }
        if ui_menu::item(ui, theme, None, "Close to the Right", "", true).clicked() {
            app.close_to_right(&tab_path);
            ui.close();
        }
        if ui_menu::item(ui, theme, None, "Close Saved", "", true).clicked() {
            app.close_saved();
            ui.close();
        }
        if ui_menu::item(ui, theme, Some(ci::CLEAR_ALL), "Close All", "", true).clicked() {
            app.close_all();
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::item(ui, theme, Some(ci::COPY), "Copy Path", "", true).clicked() {
            ui.ctx().copy_text(tab_path.to_string_lossy().into_owned());
            ui.close();
        }
        let rel = app
            .workspace
            .as_ref()
            .map(|w| w.rel_path(&tab_path))
            .unwrap_or_default();
        if ui_menu::item(ui, theme, Some(ci::COPY), "Copy Relative Path", "", true).clicked() {
            ui.ctx().copy_text(rel);
            ui.close();
        }
    });
}

fn terminal_tab_widget(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme) {
    let selected = app.terminal_in_editor_tab();
    let title = app
        .pty
        .panes
        .target()
        .and_then(|id| app.pty.sessions().iter().find(|s| s.id == id))
        .map(|s| {
            if s.title.is_empty() || s.title.eq_ignore_ascii_case("terminal") {
                "Terminal".to_string()
            } else {
                format!("Terminal · {}", s.title)
            }
        })
        .unwrap_or_else(|| "Terminal".to_string());
    let (rect, resp) = crate::studio::terminal_tab_pill(ui, theme, &title, selected);
    if resp.middle_clicked() {
        app.close_terminal_tab();
        return;
    }
    if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if pos.x > rect.right() - 26.0 {
                app.close_terminal_tab();
                return;
            }
        }
        app.focus_terminal_tab();
    }
    ui_menu::context_menu(&resp, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_min_width(214.0);
        if ui_menu::item(
            ui,
            theme,
            Some(ci::LAYOUT_PANEL),
            "Dock Terminal to Bottom Panel",
            "",
            true,
        )
        .clicked()
        {
            app.dock_terminal_to_bottom();
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::item(ui, theme, Some(ci::ADD), "New Terminal", "", true).clicked() {
            app.pty.new_session();
            app.focus_terminal_tab();
            ui.close();
        }
        if ui_menu::item(
            ui,
            theme,
            Some(ci::SPLIT_HORIZONTAL),
            "Split Terminal",
            "",
            true,
        )
        .clicked()
        {
            app.pty.split_session();
            app.focus_terminal_tab();
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::item(ui, theme, Some(ci::CLOSE), "Close Terminal Tab", "", true).clicked() {
            app.close_terminal_tab();
            ui.close();
        }
    });
}

fn show_breadcrumbs(app: &mut OxideApp, ui: &mut egui::Ui) {
    let Some(active) = app.active.clone() else {
        return;
    };
    let theme = app.theme.clone();
    let rel = app
        .workspace
        .as_ref()
        .map(|w| w.rel_path(&active))
        .unwrap_or_default();
    let file_name = active
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let sym = app
        .active_symbols()
        .iter()
        .rfind(|(_, line)| *line <= app.cursor.0)
        .cloned();

    let (bc_rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), egui::Sense::hover());
    let bp = ui.painter_at(bc_rect);
    bp.rect_filled(bc_rect, 0.0, theme.bg);
    let crumb_fg = theme.breadcrumb_fg;

    let mut x = bc_rect.left() + 10.0;
    let mid = bc_rect.center().y;
    macro_rules! crumb {
        ($text:expr) => {{
            let g = bp.layout_no_wrap(
                $text.to_string(),
                egui::FontId::proportional(12.0),
                crumb_fg,
            );
            let w = g.size().x;
            bp.galley(egui::pos2(x, mid - g.size().y / 2.0), g, crumb_fg);
            x += w + 4.0;
        }};
    }
    macro_rules! sep {
        () => {{
            icons::codicon(
                &bp,
                egui::pos2(x + 4.0, mid),
                ci::CHEVRON_RIGHT,
                12.0,
                crumb_fg,
            );
            x += 12.0;
        }};
    }

    let segments: Vec<&str> = rel.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    for (i, seg) in segments.iter().enumerate() {
        let is_last = i + 1 == segments.len();
        if is_last {
            let ir = egui::Rect::from_center_size(egui::pos2(x + 8.0, mid), egui::vec2(14.0, 14.0));
            icons::draw_file_icon(&bp, ir, &file_name);
            x += 20.0;
            crumb!(seg);
        } else {
            crumb!(seg);
            sep!();
        }
    }

    if let Some((label, line)) = sym {
        sep!();
        let glyph = if label.starts_with("fn ") {
            ci::SYMBOL_METHOD
        } else if label.starts_with("struct ") || label.starts_with("enum ") {
            ci::SYMBOL_STRUCT
        } else {
            ci::SYMBOL_VARIABLE
        };
        icons::codicon(&bp, egui::pos2(x + 6.0, mid), glyph, 13.0, crumb_fg);
        x += 16.0;
        let g = bp.layout_no_wrap(label, egui::FontId::proportional(12.0), crumb_fg);
        let srect = egui::Rect::from_min_size(
            egui::pos2(x, bc_rect.top()),
            egui::vec2(g.size().x + 8.0, bc_rect.height()),
        );
        let sresp = ui.interact(srect, ui.id().with("crumb-sym"), egui::Sense::click());
        bp.galley(egui::pos2(x + 4.0, mid - g.size().y / 2.0), g, crumb_fg);
        if sresp.clicked() {
            app.goto_location(&active, line);
        }
    }
}

// ---------- Editor ----------

fn show_editor(app: &mut OxideApp, ctx: &egui::Context, ui: &mut egui::Ui) {
    let Some(active) = app.active.clone() else {
        return;
    };
    let theme = app.theme.clone();
    let lang = app.active_language();

    if app.editor_for.as_ref() != Some(&active) {
        if let Some(ws) = app.workspace.as_ref() {
            app.editor_text = ws.get(&active).map(|b| b.text()).unwrap_or_default();
            app.editor_for = Some(active.clone());
        }
    }

    let editor_id = egui::Id::new(("source-editor", &active));
    // Bound egui's per-file Undoer snapshot depth so large files do not retain
    // 100 full-file String copies in egui::Memory.
    if egui::TextEdit::load_state(ctx, editor_id).is_none() {
        let max_undos = if app.editor_text.len() > 128 * 1024 {
            12
        } else {
            32
        };
        let mut state = egui::widgets::text_edit::TextEditState::default();
        state.set_undoer(egui::util::undoer::Undoer::with_settings(
            egui::util::undoer::Settings {
                max_undos,
                ..Default::default()
            },
        ));
        state.store(ctx, editor_id);
    }
    if let Some(snippet) = app.pending_snippet.take() {
        let range = egui::TextEdit::load_state(ctx, editor_id).and_then(|s| s.cursor.char_range());
        let range = range.map(|r| r.as_sorted_char_range()).unwrap_or(0..0);
        let byte = |index| {
            app.editor_text
                .char_indices()
                .nth(index)
                .map(|(offset, _)| offset)
                .unwrap_or(app.editor_text.len())
        };
        let bytes = byte(range.start)..byte(range.end);
        match crate::snippets::expand(&snippet.body, &active, &app.editor_text[bytes.clone()]) {
            Ok(expansion) => {
                app.editor_text.replace_range(bytes, &expansion.text);
                if let Some(buffer) = app.workspace.as_mut().and_then(|w| w.get_mut(&active)) {
                    buffer.set_text(&app.editor_text);
                }
                app.pending_selection = Some((
                    active.clone(),
                    range.start + expansion.selection.start..range.start + expansion.selection.end,
                ));
            }
            Err(error) => app.status(format!("Cannot insert snippet: {error}")),
        }
    }

    let font_size = app.font_size;
    let syntax_opts = highlight::SyntaxOptions::from_settings(&app.font_prefs, &theme, font_size);
    crate::editor_find::show(app, ui);

    let rel = app
        .workspace
        .as_ref()
        .map(|w| w.rel_path(&active))
        .unwrap_or_default();
    let diag_lines: Vec<(usize, crate::diagnostics::Severity)> = app
        .diagnostics
        .iter()
        .filter(|d| d.file == rel || active.to_string_lossy().ends_with(d.file.as_str()))
        .map(|d| (d.line, d.severity))
        .collect();

    let gitlens_on = app.ext.is_enabled(crate::ext::ExtensionId::GitLens);
    let gutter_blame_on = gitlens_on && app.ext.settings.gitlens.gutter_blame;
    let heatmap_on = gitlens_on && app.ext.settings.gitlens.heatmap;
    if app.gitlens_blame || gutter_blame_on || heatmap_on {
        refresh_blame(app, &active);
    }

    // Gutter width tracks the digit count of the last line number (+ optional GitLens blame column).
    let line_count = app
        .workspace
        .as_ref()
        .and_then(|w| w.get(&active))
        .map(|b| b.line_count())
        .unwrap_or(1)
        .max(1);
    let digits = line_count.to_string().len();
    let blame_col_w = if gutter_blame_on { 58.0 } else { 0.0 };
    let gutter_w = ui.fonts(|f| {
        f.layout_no_wrap(
            "9".repeat(digits),
            egui::FontId::monospace(font_size),
            theme.gutter,
        )
        .size()
        .x + 26.0
            + blame_col_w
    });
    let total_h = ui.available_height();

    let intellisense_keys = crate::intellisense::take_keys(app, ctx);
    let mut text_output = None;
    let mut gutter_rect = egui::Rect::NOTHING;
    // The scroll viewport. TextEdit's own clip rect spans the whole
    // document, so painting against it would draw every line each frame.
    let mut viewport = egui::Rect::NOTHING;
    let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
        app.highlight_cache
            .layout(ui, buf.as_str(), lang, &theme, font_size, syntax_opts)
    };
    let mut scroll = egui::ScrollArea::vertical().id_salt(("editor-main-scroll", &active));
    if let Some((target, line)) = &app.pending_goto {
        if target == &active {
            let row_height = syntax_opts.line_height.unwrap_or_else(|| {
                ui.fonts(|fonts| fonts.row_height(&egui::FontId::monospace(font_size)))
            });
            scroll = scroll
                .vertical_scroll_offset((line.saturating_sub(4) as f32 * row_height).max(0.0));
        }
    }
    scroll.auto_shrink([false, false]).show(ui, |ui| {
        viewport = ui.clip_rect();
        ui.horizontal_top(|ui| {
            let (gr, _) = ui.allocate_exact_size(
                egui::vec2(gutter_w, total_h.max(600.0)),
                egui::Sense::hover(),
            );
            gutter_rect = gr;
            let output = egui::TextEdit::multiline(&mut app.editor_text)
                .id(editor_id)
                .code_editor()
                .frame(false)
                .desired_width(f32::INFINITY)
                .desired_rows(38)
                .layouter(&mut layouter)
                .show(ui);
            text_output = Some(output);
        });
    });
    let output = text_output.expect("editor shown");

    if output.response.changed() {
        app.pin_tab(&active);
        app.last_edit_at = Some(std::time::Instant::now());
        if let Some(ws) = app.workspace.as_mut() {
            if let Some(buf) = ws.get_mut(&active) {
                buf.set_text(&app.editor_text);
            }
        }
    }
    if let Some(range) = output.state.cursor.char_range() {
        let offset = range.primary.index;
        if let Some(ws) = app.workspace.as_ref() {
            if let Some(buf) = ws.get(&active) {
                let (l, c) = buf.line_col_from_offset(offset);
                app.cursor = (l + 1, c + 1);
            }
        }
    }

    let editor_id = output.response.id;
    let mut need_focus = false;
    if app.select_all_requested {
        app.select_all_requested = false;
        let len = app.editor_text.chars().count();
        if let Some(mut state) = egui::TextEdit::load_state(ctx, editor_id) {
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(len),
                )));
            state.store(ctx, editor_id);
            need_focus = true;
        }
    }
    if let Some((ref target, line)) = app.pending_goto.clone() {
        if *target == active {
            let col = app.pending_col.take().unwrap_or(1);
            if let Some(ws) = app.workspace.as_ref() {
                if let Some(buf) = ws.get(&active) {
                    let offset =
                        buf.offset_from_line_col(line.saturating_sub(1), col.saturating_sub(1));
                    if let Some(mut state) = egui::TextEdit::load_state(ctx, editor_id) {
                        let cc = egui::text::CCursor::new(offset);
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(cc)));
                        state.store(ctx, editor_id);
                        need_focus = !app.find.open;
                    }
                    app.cursor = (line, col);
                    let caret = output
                        .galley
                        .pos_from_cursor(egui::text::CCursor::new(offset));
                    ui.scroll_to_rect(
                        caret.translate(output.galley_pos.to_vec2()),
                        Some(egui::Align::Center),
                    );
                }
            }
            app.pending_goto = None;
        }
    }
    if let Some((target, selection)) = app.pending_selection.take() {
        if target == active {
            if let Some(mut state) = egui::TextEdit::load_state(ctx, editor_id) {
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(selection.start),
                        egui::text::CCursor::new(selection.end),
                    )));
                state.store(ctx, editor_id);
                need_focus = !app.find.open;
            }
        } else {
            app.pending_selection = Some((target, selection));
        }
    }
    if need_focus {
        output.response.request_focus();
    }

    let cursor_line = app.cursor.0;
    let cursor_char_idx = output.state.cursor.char_range().map(|r| r.primary.index);
    let view = output.text_clip_rect.intersect(viewport);
    if app.font_prefs.indent_guides {
        paint_indent_guides(
            ui,
            &output,
            view,
            &app.editor_text,
            app.tab_size.max(1),
            cursor_line,
            &theme,
            font_size,
            app.font_prefs.letter_spacing,
        );
    }
    if app.font_prefs.match_brackets {
        if let Some(cidx) = cursor_char_idx {
            paint_matching_bracket(ui, &output, view, &app.editor_text, cidx, &theme);
        }
    }
    paint_gutter(
        app,
        ui,
        &output,
        view,
        gutter_rect,
        cursor_line,
        &active,
        &rel,
        &diag_lines,
    );
    crate::editor_find::paint(&app.find, ui, &output, view, theme.find_match);
    if app.minimap_enabled {
        paint_minimap(app, ui, &output, view, &active, &diag_lines);
    }
    crate::intellisense::after_edit(
        app,
        ctx,
        ui,
        &output,
        view,
        &active,
        lang,
        intellisense_keys,
    );
}

fn show_split_pane(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    let split_rect = ui.available_rect_before_wrap();
    ui.painter().rect_filled(split_rect, 0.0, theme.bg);
    ui.painter().line_segment(
        [split_rect.left_top(), split_rect.left_bottom()],
        egui::Stroke::new(1.0_f32, theme.border),
    );
    let Some(active) = app.active.clone() else {
        return;
    };
    let lang = app.active_language();
    let font_size = app.font_size;
    let opts = highlight::SyntaxOptions::from_settings(&app.font_prefs, &theme, font_size);
    let galley = if app.editor_for.as_ref() == Some(&active) {
        app.highlight_cache
            .layout(ui, &app.editor_text, lang, &theme, font_size, opts)
    } else {
        let text = app
            .workspace
            .as_ref()
            .and_then(|w| w.get(&active))
            .map(|b| b.text())
            .unwrap_or_default();
        app.highlight_cache
            .layout(ui, &text, lang, &theme, font_size, opts)
    };
    egui::ScrollArea::vertical()
        .id_salt("split-scroll")
        .show(ui, |ui| {
            egui::Frame::default()
                .inner_margin(egui::Margin::symmetric(12, 4))
                .show(ui, |ui| {
                    ui.label(galley);
                });
        });
}

fn refresh_blame(app: &mut OxideApp, active: &std::path::Path) {
    let Some((root, rel_str)) = app.git.snapshot.as_ref().and_then(|snap| {
        let rel = active.strip_prefix(&snap.root).ok()?;
        Some((snap.root.clone(), rel.to_string_lossy().into_owned()))
    }) else {
        return;
    };
    let sig = app
        .workspace
        .as_ref()
        .and_then(|w| w.get(active))
        .map(|b| b.saved_revision() as usize)
        .unwrap_or(0);
    let stale = match &app.blame {
        Some((p, s, _)) => p != active || *s != sig,
        None => true,
    };
    if stale {
        app.git
            .request_blame(&root, active.to_path_buf(), rel_str, sig);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_gutter(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    output: &egui::widgets::text_edit::TextEditOutput,
    clip: egui::Rect,
    gutter_rect: egui::Rect,
    cursor_line: usize,
    active: &Path,
    rel: &str,
    diag_lines: &[(usize, crate::diagnostics::Severity)],
) {
    let theme = app.theme.clone();
    let gutter_rect = gutter_rect.intersect(egui::Rect::from_x_y_ranges(
        gutter_rect.x_range(),
        clip.y_range(),
    ));
    let painter = ui.painter_at(clip.union(gutter_rect));
    painter.rect_filled(gutter_rect, 0.0, theme.bg);

    let galley = &output.galley;
    let origin = output.galley_pos;
    let font = egui::FontId::monospace(app.font_size);
    let minimap_w = if app.minimap_enabled { 84.0 } else { 0.0 };

    let gitlens_on = app.ext.is_enabled(crate::ext::ExtensionId::GitLens);
    let gutter_blame_on = gitlens_on && app.ext.settings.gitlens.gutter_blame;
    let heatmap_on = gitlens_on && app.ext.settings.gitlens.heatmap;
    let error_lens_on = app.ext.is_enabled(crate::ext::ExtensionId::ErrorLens);
    let error_lens_cfg = app.ext.settings.error_lens.clone();
    let bookmarks_on = app.ext.is_enabled(crate::ext::ExtensionId::TodoBookmarks);

    let mut error_lens_action: Option<crate::ext::error_lens::ErrorLensAction> = None;
    let mut clicked_commit: Option<String> = None;
    let mut request_details_commit: Option<String> = None;

    let blame_slice = app
        .blame
        .as_ref()
        .filter(|(p, _, _)| p.as_path() == active)
        .map(|(_, _, b)| b.as_slice());

    let mut line_no = 0usize;
    for (i, prow) in galley.rows.iter().enumerate() {
        let is_line_start = i == 0 || galley.rows[i - 1].row.ends_with_newline;
        if !is_line_start {
            continue;
        }
        line_no += 1;
        let row_top = origin.y + prow.pos.y;
        let row_h = prow.row.size.y;
        let row_center = row_top + row_h / 2.0;
        if row_top > clip.bottom() {
            break;
        }
        if row_top + row_h < clip.top() {
            continue;
        }
        let is_cursor = line_no == cursor_line;
        let hl_mode = app.font_prefs.line_highlight;
        let draw_line_hl = is_cursor
            && matches!(
                hl_mode,
                crate::fonts::LineHighlight::All | crate::fonts::LineHighlight::Line
            );
        let draw_gutter_hl = is_cursor
            && matches!(
                hl_mode,
                crate::fonts::LineHighlight::All | crate::fonts::LineHighlight::Gutter
            );
        if draw_line_hl {
            let hl = egui::Rect::from_min_max(
                egui::pos2(gutter_rect.right(), row_top),
                egui::pos2(clip.right() - minimap_w, row_top + row_h),
            );
            if app.layout.is_horizon() {
                // Soft architectural tonal wash + crisp 3px accent bar in the gutter.
                let wash = egui::Color32::from_rgba_unmultiplied(
                    theme.text.r(),
                    theme.text.g(),
                    theme.text.b(),
                    if theme.dark { 10 } else { 8 },
                );
                painter.rect_filled(hl, 0.0, wash);
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(gutter_rect.left() + 3.0, row_top + 2.0),
                        egui::pos2(gutter_rect.left() + 6.0, row_top + row_h - 2.0),
                    ),
                    1.5,
                    theme.accent,
                );
            } else {
                if theme.line_hi_bg.a() > 0 {
                    painter.rect_filled(hl, 0.0, theme.line_hi_bg);
                }
                // VS Code renders the current line as a subtle 2px outline.
                painter.rect_stroke(
                    hl,
                    0.0,
                    egui::Stroke::new(2.0_f32, theme.line_hi),
                    egui::StrokeKind::Inside,
                );
            }
        }

        // Borrow GitLens blame data directly without per-row String cloning.
        let line_blame = blame_slice.and_then(|b| b.get(line_no - 1));

        // GitLens Age Heatmap strip on the left gutter edge.
        if heatmap_on {
            if let Some(bl) = line_blame {
                let hc = crate::ext::gitlens::heatmap_color(bl.time, bl.is_uncommitted(), &theme);
                painter.rect_filled(
                    egui::Rect::from_min_max(
                        egui::pos2(gutter_rect.left(), row_top + 0.5),
                        egui::pos2(gutter_rect.left() + 2.5, row_top + row_h - 0.5),
                    ),
                    1.0,
                    hc,
                );
            }
        }

        // GitLens Gutter Blame compact column (`AL 3d`, clickable).
        if gutter_blame_on {
            if let Some(bl) = line_blame {
                let label = if bl.is_uncommitted() {
                    "WIP".to_owned()
                } else {
                    format!(
                        "{} {}",
                        crate::ext::gitlens::author_initials(&bl.author),
                        crate::ext::gitlens::short_age(bl.time)
                    )
                };
                let brect = egui::Rect::from_min_size(
                    egui::pos2(gutter_rect.left() + 5.0, row_top),
                    egui::vec2(52.0, row_h),
                );
                let bresp = if !bl.is_uncommitted() {
                    ui.interact(
                        brect,
                        ui.id().with(("gl-gutter-blame", line_no)),
                        egui::Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!(
                        "{}, {}\n{}\nClick for commit details",
                        bl.author,
                        rel_time(bl.time),
                        bl.summary
                    ))
                } else {
                    ui.interact(
                        brect,
                        ui.id().with(("gl-gutter-blame", line_no)),
                        egui::Sense::hover(),
                    )
                };
                let fg = if bresp.hovered() && !bl.is_uncommitted() {
                    theme.accent
                } else {
                    theme.dim
                };
                painter.text(
                    egui::pos2(brect.left() + 2.0, row_center),
                    egui::Align2::LEFT_CENTER,
                    label,
                    egui::FontId::monospace(10.0),
                    fg,
                );
                if bresp.clicked() && !bl.is_uncommitted() {
                    clicked_commit = Some(bl.commit.clone());
                }
            }
        }

        let icon_x = if gutter_blame_on {
            gutter_rect.left() + 62.0
        } else {
            gutter_rect.left() + 10.0
        };

        // Code Bookmark gutter ribbon icon.
        let has_bookmark = bookmarks_on && app.ext.todos.is_bookmarked(active, line_no);
        if has_bookmark {
            icons::codicon(
                &painter,
                egui::pos2(icon_x, row_center),
                ci::BOOKMARK,
                12.0,
                theme.accent,
            );
        }

        // Diagnostic squiggle marker in the gutter.
        let show_diag_icon = !error_lens_on || error_lens_cfg.show_gutter_icons;
        if show_diag_icon && !has_bookmark {
            if let Some((_, sev)) = diag_lines.iter().find(|(l, _)| *l == line_no) {
                icons::codicon(
                    &painter,
                    egui::pos2(icon_x, row_center),
                    match sev {
                        crate::diagnostics::Severity::Error => ci::ERROR,
                        crate::diagnostics::Severity::Warning => ci::WARNING,
                        crate::diagnostics::Severity::Info => ci::INFO,
                    },
                    12.0,
                    match sev {
                        crate::diagnostics::Severity::Error => theme.error,
                        crate::diagnostics::Severity::Warning => theme.warning,
                        crate::diagnostics::Severity::Info => theme.accent,
                    },
                );
            }
        }

        // Git gutter bar from the cached index baseline.
        if let Some(mark) = app
            .gutter_marks
            .as_ref()
            .and_then(|m| m.iter().find(|(l, _)| *l == line_no).map(|(_, c)| *c))
        {
            let c = match mark {
                'A' => {
                    if app.layout.is_horizon() {
                        theme.git_added
                    } else {
                        egui::Color32::from_rgb(0x58, 0x7c, 0x0c)
                    }
                }
                'D' => theme.git_deleted,
                _ => theme.git_modified,
            };
            let bar_w = if app.layout.is_horizon() { 3.0 } else { 2.0 };
            let r = if app.layout.is_horizon() { 1.5 } else { 0.0 };
            painter.rect_filled(
                egui::Rect::from_min_max(
                    egui::pos2(gutter_rect.right() - bar_w - 1.0, row_top + 1.0),
                    egui::pos2(gutter_rect.right() - 1.0, row_top + row_h - 1.0),
                ),
                r,
                c,
            );
        }
        let num_color = if draw_gutter_hl {
            theme.gutter_active
        } else {
            theme.gutter
        };
        painter.text(
            egui::pos2(gutter_rect.right() - 12.0, row_center),
            egui::Align2::RIGHT_CENTER,
            line_no.to_string(),
            font.clone(),
            num_color,
        );

        // Error Lens: soft row highlight + inline end-of-line diagnostic pill.
        let max_x = clip.right() - minimap_w - 6.0;
        let mut painted_error_lens = false;
        if error_lens_on {
            if let Some(summary) = crate::ext::error_lens::line_summary(
                &app.diagnostics,
                active,
                rel,
                line_no,
                &error_lens_cfg,
            ) {
                let (painted, act) = crate::ext::error_lens::paint_line_overlay(
                    ui,
                    &painter,
                    &theme,
                    &error_lens_cfg,
                    &summary,
                    line_no,
                    row_top,
                    row_h,
                    gutter_rect.right(),
                    origin.x + prow.row.size.x,
                    max_x,
                );
                painted_error_lens = painted;
                if act.is_some() {
                    error_lens_action = act;
                }
            }
        }

        // GitLens-style inline blame on the active line (async `git blame`, clickable).
        // Yields gracefully if Error Lens already rendered a diagnostic pill on this line.
        if app.gitlens_blame && is_cursor && !painted_error_lens {
            if let Some(bl) = line_blame {
                let mut pr_tag = String::new();
                if !bl.is_uncommitted() {
                    if let Some(Ok(d)) = app.git.commit_details(&bl.commit) {
                        if let Some(pr) = d.pr_number {
                            pr_tag = format!("  •  PR #{pr}");
                        }
                    } else {
                        request_details_commit = Some(bl.commit.clone());
                    }
                }
                let blame_text = if bl.is_uncommitted() {
                    "You, Uncommitted changes".to_owned()
                } else {
                    format!(
                        "{}, {} • {}{pr_tag}",
                        bl.author,
                        rel_time(bl.time),
                        truncate(&bl.summary, 42)
                    )
                };
                let x = origin.x + prow.row.size.x + 16.0;
                if x + 100.0 < max_x {
                    let mut bjob = egui::text::LayoutJob::simple_singleline(
                        blame_text,
                        egui::FontId::new(11.0, egui::FontFamily::Proportional),
                        theme.git_ignored_fg,
                    );
                    bjob.wrap = egui::text::TextWrapping::truncate_at_width((max_x - x).max(10.0));
                    let g = painter.layout_job(bjob);
                    let brect = egui::Rect::from_min_size(
                        egui::pos2(x, row_center - g.size().y / 2.0 - 1.0),
                        egui::vec2(g.size().x.min(max_x - x), g.size().y + 2.0),
                    );
                    let bresp = if !bl.is_uncommitted() {
                        ui.interact(
                            brect,
                            ui.id().with(("blame", line_no)),
                            egui::Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!(
                            "{} ({})\nClick for commit & PR details",
                            bl.summary,
                            &bl.commit[..bl.commit.len().min(8)]
                        ))
                    } else {
                        ui.interact(
                            brect,
                            ui.id().with(("blame", line_no)),
                            egui::Sense::hover(),
                        )
                    };
                    let fg = if bresp.hovered() && !bl.is_uncommitted() {
                        theme.accent
                    } else {
                        theme.git_ignored_fg
                    };
                    painter.galley(egui::pos2(x, row_center - g.size().y / 2.0), g, fg);
                    if bresp.clicked() && !bl.is_uncommitted() {
                        clicked_commit = Some(bl.commit.clone());
                    }
                }
            }
        }
    }

    if let Some(commit) = request_details_commit {
        if let Some(root) = app.git.snapshot.as_ref().map(|s| s.root.clone()) {
            app.git.request_commit_details(&root, &commit);
        }
    }
    if let Some(commit) = clicked_commit {
        app.gitlens_commit = Some(commit);
    }

    if let Some(act) = error_lens_action {
        match act {
            crate::ext::error_lens::ErrorLensAction::CopyMessage(msg) => {
                ui.ctx().copy_text(msg);
                app.status("Copied diagnostic message".into());
            }
            crate::ext::error_lens::ErrorLensAction::OpenProblems => {
                if app.layout.is_horizon() {
                    app.inspector_open = true;
                    app.inspector_tab = crate::horizon::InspectorTab::Checks;
                } else {
                    app.show_panel(crate::app::BottomTab::Problems);
                }
            }
        }
    }
}

fn leading_columns(line: &str, tab_size: usize) -> usize {
    let mut col = 0usize;
    for ch in line.chars() {
        match ch {
            ' ' => col += 1,
            '\t' => col = (col / tab_size + 1) * tab_size,
            _ => break,
        }
    }
    col
}

/// Paint VS Code-style vertical indentation guides (and highlight the active
/// enclosing block's guide).
#[allow(clippy::too_many_arguments)]
fn paint_indent_guides(
    ui: &egui::Ui,
    output: &egui::widgets::text_edit::TextEditOutput,
    clip: egui::Rect,
    text: &str,
    tab_size: usize,
    cursor_line: usize,
    theme: &Theme,
    font_size: f32,
    letter_spacing: f32,
) {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.is_empty() {
        return;
    }
    let font = egui::FontId::monospace(font_size);
    let col_w = ui.fonts(|f| (f.glyph_width(&font, ' ') + letter_spacing).max(1.0));

    // Compute active block span around cursor line.
    let c_idx = cursor_line.saturating_sub(1).min(lines.len() - 1);
    let cur_line_str = lines[c_idx];
    let cur_trimmed = cur_line_str.trim();
    let cur_indent = if cur_trimmed.is_empty() {
        let up = lines[..c_idx]
            .iter()
            .rev()
            .take(64)
            .find(|l| !l.trim().is_empty())
            .map(|l| leading_columns(l, tab_size))
            .unwrap_or(0);
        let down = lines[c_idx + 1..]
            .iter()
            .take(64)
            .find(|l| !l.trim().is_empty())
            .map(|l| leading_columns(l, tab_size))
            .unwrap_or(0);
        up.max(down)
    } else {
        leading_columns(cur_line_str, tab_size)
    };
    let active_guide_col = if cur_indent >= tab_size {
        Some(((cur_indent - 1) / tab_size) * tab_size)
    } else {
        None
    };
    let (active_start, active_end) = if let Some(ag) = active_guide_col {
        let mut s = c_idx;
        let mut steps = 0;
        while s > 0 && steps < 400 {
            let prev = lines[s - 1];
            if !prev.trim().is_empty() && leading_columns(prev, tab_size) <= ag {
                break;
            }
            s -= 1;
            steps += 1;
        }
        let mut e = c_idx;
        steps = 0;
        while e + 1 < lines.len() && steps < 400 {
            let next = lines[e + 1];
            if !next.trim().is_empty() && leading_columns(next, tab_size) <= ag {
                break;
            }
            e += 1;
            steps += 1;
        }
        (s + 1, e + 1)
    } else {
        (0, 0)
    };

    let painter = ui.painter_at(clip);
    let galley = &output.galley;
    let origin = output.galley_pos;
    let mut line_no = 0usize;
    for (i, prow) in galley.rows.iter().enumerate() {
        let is_line_start = i == 0 || galley.rows[i - 1].row.ends_with_newline;
        if !is_line_start {
            continue;
        }
        line_no += 1;
        let row_top = origin.y + prow.pos.y;
        let row_h = prow.row.size.y;
        if row_top > clip.bottom() {
            break;
        }
        if row_top + row_h < clip.top() {
            continue;
        }
        let Some(raw) = lines.get(line_no - 1) else {
            break;
        };
        let indent = if raw.trim().is_empty() {
            let up = lines[..line_no - 1]
                .iter()
                .rev()
                .take(48)
                .find(|l| !l.trim().is_empty())
                .map(|l| leading_columns(l, tab_size))
                .unwrap_or(0);
            let down = lines[line_no..]
                .iter()
                .take(48)
                .find(|l| !l.trim().is_empty())
                .map(|l| leading_columns(l, tab_size))
                .unwrap_or(0);
            up.min(down)
        } else {
            leading_columns(raw, tab_size)
        };
        let mut col = tab_size;
        while col < indent {
            let x = (origin.x + col as f32 * col_w).floor() + 0.5;
            if x >= clip.left() && x <= clip.right() {
                let is_active = active_guide_col == Some(col)
                    && line_no >= active_start
                    && line_no <= active_end;
                let color = if is_active {
                    theme.indent_guide_active
                } else {
                    theme.indent_guide
                };
                painter.line_segment(
                    [egui::pos2(x, row_top), egui::pos2(x, row_top + row_h)],
                    egui::Stroke::new(1.0_f32, color),
                );
            }
            col += tab_size;
        }
    }
}

/// Highlight the matching `( )`, `[ ]`, or `{ }` pair adjacent to the caret.
fn paint_matching_bracket(
    ui: &egui::Ui,
    output: &egui::widgets::text_edit::TextEditOutput,
    clip: egui::Rect,
    text: &str,
    cursor_char_idx: usize,
    theme: &Theme,
) {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return;
    }
    let pair = |c: char| -> Option<(char, bool)> {
        match c {
            '(' => Some((')', true)),
            '[' => Some((']', true)),
            '{' => Some(('}', true)),
            ')' => Some(('(', false)),
            ']' => Some(('[', false)),
            '}' => Some(('{', false)),
            _ => None,
        }
    };
    let anchor = [cursor_char_idx, cursor_char_idx.saturating_sub(1)]
        .into_iter()
        .find(|&idx| chars.get(idx).and_then(|&c| pair(c)).is_some());
    let Some(a_idx) = anchor else {
        return;
    };
    let a_ch = chars[a_idx];
    let Some((target_ch, forward)) = pair(a_ch) else {
        return;
    };
    let mut depth = 0usize;
    let mut match_idx = None;
    if forward {
        for (offset, &ch) in chars[a_idx..].iter().take(20_000).enumerate() {
            if ch == a_ch {
                depth += 1;
            } else if ch == target_ch {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    match_idx = Some(a_idx + offset);
                    break;
                }
            }
        }
    } else {
        for (offset, &ch) in chars[..=a_idx].iter().rev().take(20_000).enumerate() {
            if ch == a_ch {
                depth += 1;
            } else if ch == target_ch {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    match_idx = Some(a_idx - offset);
                    break;
                }
            }
        }
    }
    let Some(b_idx) = match_idx else {
        return;
    };
    let painter = ui.painter_at(clip);
    let origin = output.galley_pos.to_vec2();
    for idx in [a_idx, b_idx] {
        let a = output
            .galley
            .pos_from_cursor(egui::text::CCursor::new(idx))
            .translate(origin);
        let b = output
            .galley
            .pos_from_cursor(egui::text::CCursor::new(idx + 1))
            .translate(origin);
        if (a.top() - b.top()).abs() > 2.0 {
            continue;
        }
        let rect = egui::Rect::from_min_max(a.left_top(), egui::pos2(b.left(), a.bottom()));
        if rect.width() < 2.0 || !rect.intersects(clip) {
            continue;
        }
        painter.rect_filled(rect, 0.0, theme.bracket_match_bg);
        painter.rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(1.0_f32, theme.bracket_match_border),
            egui::StrokeKind::Inside,
        );
    }
}

/// Map a diff of (index baseline, buffer) to per-line gutter markers:
/// 'A' added (green), 'M' modified hunk (blue), 'D' deleted (red edge on
/// the nearest surviving line).
pub fn gutter_markers(old: &[String], new: &[String]) -> Vec<(usize, char)> {
    let rows = crate::diff::diff_lines(old, new);
    let mut marks: Vec<(usize, char)> = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        match rows[i].tag {
            crate::diff::DiffTag::Insert => {
                let mut j = i;
                let mut had_del = false;
                while j > 0 && rows[j - 1].tag == crate::diff::DiffTag::Delete {
                    j -= 1;
                    had_del = true;
                }
                let line = rows[i].new_no.unwrap_or(0);
                if had_del {
                    marks.push((line, 'M'));
                } else {
                    marks.push((line, 'A'));
                }
                i += 1;
            }
            crate::diff::DiffTag::Delete => {
                // Standalone deletion (not followed by insert): red edge on
                // the next surviving new-side line (or last line).
                let is_hunk_del = rows
                    .get(i + 1)
                    .is_some_and(|r| r.tag == crate::diff::DiffTag::Insert)
                    || i > 0 && rows[i - 1].tag == crate::diff::DiffTag::Insert;
                if !is_hunk_del {
                    let nearest = rows
                        .iter()
                        .skip(i)
                        .find_map(|r| r.new_no)
                        .or_else(|| rows.iter().rev().find_map(|r| r.new_no))
                        .unwrap_or(0);
                    marks.push((nearest, 'D'));
                }
                i += 1;
            }
            crate::diff::DiffTag::Equal => i += 1,
        }
    }
    marks
}

fn rel_time(ts: i64) -> String {
    fn ago(n: i64, unit: &str) -> String {
        if n == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{n} {unit}s ago")
        }
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let d = (now - ts).max(0);
    if d < 3600 {
        ago((d / 60).max(1), "minute")
    } else if d < 86_400 {
        ago(d / 3600, "hour")
    } else if d < 86_400 * 30 {
        ago(d / 86_400, "day")
    } else if d < 86_400 * 365 {
        ago(d / (86_400 * 30), "month")
    } else {
        ago(d / (86_400 * 365), "year")
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        let mut t: String = s.chars().take(max).collect();
        t.push('…');
        t
    } else {
        s.to_string()
    }
}

fn paint_minimap(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    output: &egui::widgets::text_edit::TextEditOutput,
    clip: egui::Rect,
    active: &std::path::Path,
    diag_lines: &[(usize, crate::diagnostics::Severity)],
) {
    let Some(lines) = app
        .workspace
        .as_ref()
        .and_then(|ws| ws.get(active))
        .map(|b| b.lines())
    else {
        return;
    };
    let theme = &app.theme;
    let horizon = app.layout.is_horizon();
    let w = 80.0;
    let rect = egui::Rect::from_min_max(
        egui::pos2(clip.right() - w, clip.top()),
        egui::pos2(clip.right(), clip.bottom()),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme.bg);
    if horizon {
        painter.line_segment(
            [rect.left_top(), rect.left_bottom()],
            egui::Stroke::new(
                1.0_f32,
                egui::Color32::from_rgba_unmultiplied(
                    theme.text.r(),
                    theme.text.g(),
                    theme.text.b(),
                    14,
                ),
            ),
        );
    }
    if lines.is_empty() {
        return;
    }
    // Sample the whole file without allocating a copy of its lines each frame.
    let rows = lines
        .len()
        .min(((rect.height() - 12.0) / 3.2).max(1.0) as usize);
    for i in 0..rows {
        let line = &lines[i * lines.len() / rows];
        let y = rect.top() + 8.0 + i as f32 * 3.2;
        if y > rect.bottom() - 4.0 {
            break;
        }
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            continue;
        }
        let indent = ((line.len() - trimmed.len()) as f32 * 0.6).min(20.0);
        let len_px = (trimmed.chars().count() as f32 * 0.75).min(w - 14.0 - indent);
        let color = if trimmed.starts_with("//") {
            theme.comment.gamma_multiply(0.55)
        } else if trimmed.starts_with("use ")
            || trimmed.starts_with("mod ")
            || trimmed.starts_with("pub ")
            || trimmed.starts_with("fn ")
            || trimmed.starts_with("async ")
        {
            theme.keyword.gamma_multiply(0.6)
        } else {
            egui::Color32::from_rgba_unmultiplied(130, 135, 150, 140)
        };
        painter.rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(rect.left() + 8.0 + indent, y),
                egui::vec2(len_px.max(3.0), 1.8),
            ),
            0.5,
            color,
        );
    }

    // Horizon minimap radar: project Git hunks + diagnostics across the file rail.
    let map_h = (rows as f32 * 3.2).max(20.0);
    let total_lines = lines.len().max(1) as f32;
    if horizon {
        if let Some(marks) = &app.gutter_marks {
            for &(line_no, kind) in marks {
                let frac = (line_no.saturating_sub(1) as f32 / total_lines).clamp(0.0, 1.0);
                let y = rect.top() + 8.0 + frac * map_h;
                let c = match kind {
                    'A' => theme.git_added,
                    'D' => theme.git_deleted,
                    _ => theme.git_modified,
                };
                painter.rect_filled(
                    egui::Rect::from_min_size(
                        egui::pos2(rect.left() + 2.0, y),
                        egui::vec2(3.0, 3.0),
                    ),
                    1.0,
                    c,
                );
            }
        }
        for &(line_no, sev) in diag_lines {
            let frac = (line_no.saturating_sub(1) as f32 / total_lines).clamp(0.0, 1.0);
            let y = rect.top() + 8.0 + frac * map_h;
            let c = match sev {
                crate::diagnostics::Severity::Error => theme.error,
                crate::diagnostics::Severity::Warning => theme.warning,
                crate::diagnostics::Severity::Info => theme.accent,
            };
            painter.rect_filled(
                egui::Rect::from_min_size(egui::pos2(rect.right() - 5.0, y), egui::vec2(3.5, 3.5)),
                1.5,
                c,
            );
        }
    }

    // Scroll-accurate viewport thumb on the minimap.
    let doc_h = output.galley.size().y.max(clip.height()).max(1.0);
    let top_frac = ((clip.top() - output.galley_pos.y) / doc_h).clamp(0.0, 1.0);
    let vis_frac = (clip.height() / doc_h).clamp(0.08, 1.0);
    let thumb_h = (vis_frac * map_h).clamp(24.0, rect.height() - 12.0);
    let thumb_y = (rect.top() + 6.0 + top_frac * map_h)
        .min(rect.bottom() - thumb_h - 4.0)
        .max(rect.top() + 4.0);
    let vp_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 2.0, thumb_y),
        egui::vec2(w - 4.0, thumb_h),
    );
    painter.rect_filled(
        vp_rect,
        if horizon { 4.0 } else { 2.0 },
        if horizon {
            egui::Color32::from_rgba_unmultiplied(
                theme.text.r(),
                theme.text.g(),
                theme.text.b(),
                if theme.dark { 22 } else { 18 },
            )
        } else {
            egui::Color32::from_rgba_unmultiplied(100, 100, 120, 45)
        },
    );

    let resp = ui.interact(rect, ui.id().with("minimap"), egui::Sense::click_and_drag());
    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let frac = ((pos.y - rect.top()) / map_h.max(rect.height())).clamp(0.0, 1.0);
            let line = ((frac * lines.len() as f32) as usize + 1).clamp(1, lines.len());
            app.pending_goto = Some((active.to_path_buf(), line));
        }
    }
}

/// Git diff: HEAD -> index (staged) or index -> working tree.
fn show_git_diff(app: &mut OxideApp, ui: &mut egui::Ui) {
    use crate::diff_view::{self, Kind, Model, Spec};
    let Some(d) = app.git_diff.as_ref() else {
        return;
    };
    let root = app.git.snapshot.as_ref().map(|s| s.root.clone());
    let rel = root
        .as_ref()
        .and_then(|r| d.path.strip_prefix(r).ok())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| d.path.clone());
    let staged = d.staged;
    let labels = d.labels.as_ref().map(|(a, b)| (a.as_str(), b.as_str()));
    let is_commit = labels.is_some();
    let error = d.error.clone();
    let hunk_actions = !is_commit && d.new_text.is_some() && error.is_none();
    let can_discard = !is_commit && !staged && d.old_text.is_some();
    let lang = crate::languages::Language::from_path(&d.path.to_string_lossy());
    let model = app.diff_cache.get(app.git_diff_gen, || {
        Model::build(
            diff_view::lines(d.old_text.as_deref()),
            diff_view::lines(d.new_text.as_deref()),
            lang,
        )
    });
    let theme = app.theme.clone();
    let commit_meta = if is_commit {
        app.commit_diff_meta.clone()
    } else {
        None
    };
    let web_base = if is_commit {
        crate::git_menu::repo_web_url(app)
    } else {
        None
    };
    let pr_number = commit_meta.as_ref().and_then(|m| {
        if let Some(root) = app.git.snapshot.as_ref().map(|s| s.root.clone()) {
            app.git.request_commit_details(&root, &m.commit.id);
        }
        app.git
            .commit_details(&m.commit.id)
            .and_then(|r| r.as_ref().ok())
            .and_then(|d| d.pr_number)
    });
    let commit_url = commit_meta
        .as_ref()
        .zip(web_base.as_ref())
        .map(|(m, w)| crate::git_menu::commit_url(w, &m.commit.id));
    let pr_url = pr_number
        .zip(web_base.as_ref())
        .map(|(pr, w)| crate::git_menu::pr_url(w, pr));
    let author_label = commit_meta
        .as_ref()
        .map(|m| format!("{} · {}", m.commit.author, m.commit.date));
    let spec = Spec {
        id: egui::Id::new(("git-diff", &rel, staged, is_commit, labels)),
        rel: &rel,
        kind: if is_commit {
            Kind::Commit
        } else if staged {
            Kind::Staged
        } else {
            Kind::Unstaged
        },
        labels,
        hunk_actions,
        can_discard,
        error: error.as_deref(),
        commit_author: author_label.as_deref(),
        commit_pr: pr_number,
        has_commit_url: commit_url.is_some(),
    };
    let font_size = app.font_size;
    let syntax_opts = highlight::SyntaxOptions::from_settings(&app.font_prefs, &theme, font_size);
    if let Some(action) = diff_view::show_with_options(
        ui,
        &model,
        &theme,
        font_size,
        syntax_opts,
        &mut app.diff_prefs,
        &spec,
    ) {
        match action {
            diff_view::Action::OpenCommitWeb => {
                if let Some(url) = commit_url {
                    crate::git_menu::open_url(&url);
                }
            }
            diff_view::Action::OpenPrWeb => {
                if let Some(url) = pr_url {
                    crate::git_menu::open_url(&url);
                }
            }
            diff_view::Action::InspectCommit => {
                if let Some(m) = &commit_meta {
                    app.gitlens_commit = Some(m.commit.id.clone());
                }
            }
            other => git_diff_action(app, other, &model, &rel, staged),
        }
    }
}

fn git_diff_action(
    app: &mut OxideApp,
    action: crate::diff_view::Action,
    model: &crate::diff_view::Model,
    rel: &Path,
    staged: bool,
) {
    use crate::diff_view::Action;
    let Some(snap) = app.git.snapshot.clone() else {
        return;
    };
    let (base_old, base_new) = app
        .git_diff
        .as_ref()
        .map(|d| (d.old_text.clone(), d.new_text.clone()))
        .unwrap_or_default();
    let rel_buf = rel.to_path_buf();
    match action {
        Action::Close => {
            app.git_diff = None;
            app.commit_diff_meta = None;
            app.git.cancel_diff();
        }
        Action::OpenFile => {
            let abs = snap.root.join(rel);
            if abs.is_file() {
                app.git_diff = None;
                app.commit_diff_meta = None;
                app.git.cancel_diff();
                app.open_file(&abs);
            } else {
                app.status(format!(
                    "{} does not exist in the working tree.",
                    rel.display()
                ));
            }
        }
        action @ (Action::OpenCommitWeb | Action::OpenPrWeb | Action::InspectCommit) => {
            let _ = action;
        }
        Action::StageFile | Action::UnstageFile => {
            if let Some(e) = snap.entries.iter().find(|e| e.path == rel) {
                let mut paths = vec![e.path.clone()];
                if let Some(orig) = &e.original_path {
                    paths.push(orig.clone());
                }
                if staged {
                    app.git.unstage(&snap.root, paths, snap.head.is_some());
                } else {
                    app.git.stage(&snap.root, paths);
                }
                app.git_diff_follow = Some((rel_buf, !staged));
            }
        }
        Action::DiscardFile => {
            app.confirm_discard = Some(rel_buf.clone());
            app.git_diff_follow = Some((rel_buf, false));
        }
        Action::StageHunk(h) => {
            app.git
                .write_index(&snap.root, rel_buf.clone(), base_old, model.apply_hunk(h));
            app.git_diff_follow = Some((rel_buf, false));
        }
        Action::UnstageHunk(h) => {
            if let Some(base) = base_new {
                app.git.write_index(
                    &snap.root,
                    rel_buf.clone(),
                    Some(base),
                    model.revert_hunk(h),
                );
                app.git_diff_follow = Some((rel_buf, true));
            }
        }
        Action::RevertHunk(h) => {
            if let Some(base) = base_new {
                app.git
                    .write_worktree(&snap.root, rel_buf.clone(), base, model.revert_hunk(h));
                app.git_diff_follow = Some((rel_buf, false));
            }
        }
    }
}

// ---------- Diff against the last save ----------

fn show_diff(app: &mut OxideApp, ui: &mut egui::Ui) {
    use crate::diff_view::{self, Action, Kind, Model, Spec};
    use std::hash::{Hash, Hasher};
    let Some(active) = app.active.clone() else {
        return;
    };
    if app.editor_for.as_ref() == Some(&active) {
        if let Some(ws) = app.workspace.as_mut() {
            if let Some(buf) = ws.get_mut(&active) {
                buf.set_text(&app.editor_text);
            }
        }
    }
    let Some(buf) = app.workspace.as_ref().and_then(|w| w.get(&active)) else {
        return;
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    active.hash(&mut h);
    buf.saved_lines().hash(&mut h);
    buf.lines().hash(&mut h);
    let key = h.finish() | (1 << 63);
    let lang = crate::languages::Language::from_path(&active.to_string_lossy());
    let model = app.diff_cache.get(key, || {
        Model::build(buf.saved_lines().to_vec(), buf.lines().to_vec(), lang)
    });
    let rel = app
        .workspace
        .as_ref()
        .and_then(|w| active.strip_prefix(&w.root).ok())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| active.clone());
    let theme = app.theme.clone();
    let spec = Spec {
        id: egui::Id::new(("saved-diff", &active)),
        rel: &rel,
        kind: Kind::Saved,
        labels: None,
        hunk_actions: true,
        can_discard: true,
        error: None,
        commit_author: None,
        commit_pr: None,
        has_commit_url: false,
    };
    let font_size = app.font_size;
    let syntax_opts = highlight::SyntaxOptions::from_settings(&app.font_prefs, &theme, font_size);
    let Some(action) = diff_view::show_with_options(
        ui,
        &model,
        &theme,
        font_size,
        syntax_opts,
        &mut app.diff_prefs,
        &spec,
    ) else {
        return;
    };
    let Some(buf) = app.workspace.as_mut().and_then(|w| w.get_mut(&active)) else {
        return;
    };
    match action {
        Action::Close => app.diff_mode = false,
        Action::DiscardFile => {
            buf.revert();
            app.editor_text = buf.text();
        }
        Action::RevertHunk(h) => {
            let text = model.revert_hunk(h);
            buf.set_text(&text);
            app.editor_text = text;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::gutter_markers;

    fn lines(s: &str) -> Vec<String> {
        if s.is_empty() {
            vec![]
        } else {
            s.split('\n').map(|l| l.to_string()).collect()
        }
    }

    #[test]
    fn markers_insert_delete_modify() {
        // pure insert
        let m = gutter_markers(&lines("a\nb\n"), &lines("a\nx\nb\n"));
        assert!(m.contains(&(1, 'A')));
        // pure modify (delete+insert same hunk)
        let m = gutter_markers(&lines("a\nb\n"), &lines("a\nB\n"));
        assert!(m.contains(&(1, 'M')) && !m.iter().any(|(_, c)| *c == 'A'));
        // pure delete -> red edge on nearest surviving line
        let m = gutter_markers(&lines("a\nb\nc\n"), &lines("a\nc\n"));
        assert!(m.iter().any(|(_, c)| *c == 'D'));
    }
}
