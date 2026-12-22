//! Horizon Right Live Inspector ("Pulse Wing"):
//! - Git: Repo Pulse card, commit composer, staged/working changes, curved-lane history graph
//! - Symbols: Live code map with cursor tracking, filter, and active-file diagnostics
//! - Checks: LSP health card with 1-click restart, quick Cargo task grid, workspace problems

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Rect, Response, Sense, Stroke, Vec2,
};

use crate::app::{OxideApp, Picker};
use crate::diagnostics::Severity;
use crate::git::{Commit, GitEntry, GitSnapshot};
use crate::icons::{self, ci};
use crate::theme::{mix, Theme};
use crate::ui_menu;

use super::{
    entrance, hover_t, on_accent, paint_top_highlight, plane_edge, plane_frame, pressed_rect,
    with_alpha, InspectorTab, GAP, OUTER, RADIUS,
};

const ROW_H: f32 = 25.0;
const SEC_H: f32 = 26.0;

#[derive(Clone, Default)]
struct GitPanelState {
    staged_closed: bool,
    changes_closed: bool,
    graph_closed: bool,
    graph_height: Option<f32>,
    hide_authors: bool,
    first_parent: bool,
    expanded_commit: Option<String>,
    compare_to_head: bool,
    selected_commit_file: Option<(String, bool, PathBuf)>,
}

fn bold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("scm-bold".into()))
}

pub fn show(app: &mut OxideApp, ctx: &egui::Context) {
    let theme = app.theme.clone();
    let fade = entrance(app, ctx, 0.10);
    let screen_w = ctx.screen_rect().width();
    let default_w = if screen_w < 1120.0 { 290.0 } else { 356.0 };
    let frame = plane_frame(
        &theme,
        theme.sidebar,
        Margin {
            left: GAP,
            right: OUTER,
            top: 0,
            bottom: 0,
        },
    );
    let open = app.inspector_open;
    egui::SidePanel::right("horizon_inspector")
        .default_width(default_w)
        .min_width(268.0)
        .max_width(580.0)
        .show_separator_line(false)
        .frame(frame)
        .show_animated(ctx, open, |ui| {
            ui.multiply_opacity(fade);
            let outer_top = ui.max_rect();
            paint_top_highlight(ui.painter(), outer_top, &theme, RADIUS as f32);
            inspector_mode_bar(app, ui, &theme);
            match app.inspector_tab {
                InspectorTab::Git => show_git(app, ui, &theme),
                InspectorTab::Symbols => show_symbols(app, ui, &theme),
                InspectorTab::Checks => show_checks(app, ui, &theme),
                InspectorTab::Agent => {
                    if !app.agent_is_maximized() {
                        crate::ui_agent::show_contents(app, ui, &theme, false);
                    }
                }
            }
        });
}

fn inspector_mode_bar(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme) {
    let changes = app
        .git
        .snapshot
        .as_ref()
        .map(|s| s.entries.len())
        .unwrap_or(0);
    let sym_count = app.active_symbols().len();
    let diag_count = app.diagnostics.len();
    let agent_pending = app.agent.pending_changes_count();

    let tabs: [(InspectorTab, &str, usize); 4] = [
        (InspectorTab::Git, "Git", changes),
        (InspectorTab::Symbols, "Symbols", sym_count),
        (InspectorTab::Checks, "Checks", diag_count),
        (InspectorTab::Agent, "Agent", agent_pending),
    ];

    let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover());
    let inner = bar.shrink2(Vec2::new(8.0, 6.0));
    let p = ui.painter();
    p.rect_filled(
        inner,
        8.0,
        mix(
            theme.sidebar,
            theme.ground(),
            if theme.dark { 0.45 } else { 0.35 },
        ),
    );

    let slot_w = (inner.width() - 4.0) / tabs.len() as f32;
    let active_idx = tabs
        .iter()
        .position(|(t, _, _)| *t == app.inspector_tab)
        .unwrap_or(0);
    let target_x = inner.left() + 2.0 + active_idx as f32 * slot_w;
    let slide_x = ui
        .ctx()
        .animate_value_with_time(ui.id().with("hz-insp-slide"), target_x, 0.16);
    let pill = Rect::from_min_size(
        egui::pos2(slide_x, inner.top() + 2.0),
        Vec2::new(slot_w, inner.height() - 4.0),
    );
    p.rect_filled(
        pill,
        6.5,
        if theme.dark { theme.raised() } else { theme.bg },
    );
    if !theme.dark {
        icons::rect_outline(p, pill, plane_edge(theme), 1.0, 6.5);
    }

    for (i, (tab, label, count)) in tabs.iter().enumerate() {
        let r = Rect::from_min_size(
            egui::pos2(inner.left() + 2.0 + i as f32 * slot_w, inner.top() + 2.0),
            Vec2::new(slot_w, inner.height() - 4.0),
        );
        let resp = ui
            .interact(r, ui.id().with(("hz-insp-tab", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let ht = hover_t(ui, &resp);
        let selected = *tab == app.inspector_tab;
        let fg = if selected {
            theme.text
        } else {
            mix(theme.dim, theme.text, ht)
        };
        let label_g = p.layout_no_wrap((*label).to_string(), FontId::proportional(11.5), fg);
        let badge_w = if *count > 0 { 20.0 } else { 0.0 };
        let total = label_g.size().x + if *count > 0 { 4.0 + badge_w } else { 0.0 };
        let x0 = r.center().x - total / 2.0;
        p.galley(
            egui::pos2(x0, r.center().y - label_g.size().y / 2.0),
            label_g.clone(),
            fg,
        );
        if *count > 0 {
            let btxt = if *count > 99 {
                "99+".to_string()
            } else {
                count.to_string()
            };
            let bc = egui::pos2(x0 + label_g.size().x + 4.0 + badge_w / 2.0, r.center().y);
            let br = Rect::from_center_size(bc, Vec2::new(badge_w, 14.0));
            let badge_fill = if selected {
                with_alpha(theme.accent, 0.24)
            } else {
                with_alpha(theme.text, 0.08)
            };
            let badge_fg = if selected { theme.accent } else { theme.dim };
            p.rect_filled(br, 7.0, badge_fill);
            p.text(
                br.center(),
                Align2::CENTER_CENTER,
                btxt,
                FontId::proportional(9.5),
                badge_fg,
            );
        }
        if resp.clicked() {
            app.inspector_tab = *tab;
        }
    }

    p.line_segment(
        [
            egui::pos2(bar.left() + 10.0, bar.bottom() - 0.5),
            egui::pos2(bar.right() - 10.0, bar.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, with_alpha(theme.text, 0.06)),
    );
}

// ---------- Git Tab ----------

fn show_git(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    if app.ext.is_enabled(crate::ext::ExtensionId::GitLens) {
        let mode_id = ui.id().with("hz-git-submode");
        let mut gitlens_mode = ui.data(|d| d.get_temp::<bool>(mode_id).unwrap_or(false));
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                crate::ext::ui_shared::segmented_tabs(
                    ui,
                    theme,
                    "hz-git-scm-gl-tabs",
                    &[(false, "Source Control", None), (true, "GitLens", None)],
                    &mut gitlens_mode,
                );
            });
        ui.data_mut(|d| d.insert_temp(mode_id, gitlens_mode));
        if gitlens_mode {
            crate::ext::gitlens::show_sidebar(app, ui);
            return;
        }
    }
    let Some(snap) = app.git.snapshot.clone() else {
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(14, 14))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let msg = match (&app.workspace, app.git.last_error.as_deref()) {
                    (None, _) => "Open a workspace folder to inspect Git status and history.",
                    (_, None) => "Scanning repository state…",
                    (_, Some("not a git repository")) => {
                        "This folder does not contain a Git repository."
                    }
                    (_, Some(err)) => err,
                };
                ui.label(egui::RichText::new(msg).color(theme.dim).size(12.5));
                if app.workspace.is_none() {
                    if ui
                        .add_sized(
                            [ui.available_width(), 28.0],
                            egui::Button::new(
                                egui::RichText::new("Open Folder…").color(on_accent(theme)),
                            )
                            .fill(theme.accent)
                            .corner_radius(7.0),
                        )
                        .clicked()
                    {
                        app.pick(Picker::Folder);
                    }
                } else if app.git.last_error.is_some()
                    && ui.button("Switch to Symbols Map").clicked()
                {
                    app.inspector_tab = InspectorTab::Symbols;
                }
            });
        return;
    };

    let id = ui.id().with("hz-git-state");
    let mut state = ui
        .data(|d| d.get_temp::<GitPanelState>(id))
        .unwrap_or_default();

    let staged: Vec<&GitEntry> = snap.staged().collect();
    let changed: Vec<&GitEntry> = snap.changed().collect();

    // Repository Pulse Card at the top.
    repo_pulse_card(app, ui, &snap, &staged, &changed, theme);

    // Existing screenshot/diff env hook support (accepts "staged", "unstaged", or a path suffix).
    if let Ok(which) = std::env::var("OXIDE_DIFF") {
        let done = ui.id().with("hz-oxdiff-done");
        if app.git_diff.is_none() && !ui.data(|d| d.get_temp::<bool>(done).unwrap_or(false)) {
            let (is_staged, picked) = if which == "staged" {
                (true, staged.first().copied())
            } else if which == "unstaged" {
                (false, changed.first().copied())
            } else {
                (
                    false,
                    changed
                        .iter()
                        .chain(staged.iter())
                        .find(|e| e.path.to_string_lossy().ends_with(&which))
                        .copied(),
                )
            };
            if let Some(e) = picked {
                app.git
                    .request_diff(&snap.root, e, is_staged, snap.head.is_some());
                ui.data_mut(|d| d.insert_temp(done, true));
            }
        }
    }

    // Split remaining height between Changes/Commit (top) and Curved History Graph (bottom).
    let mut area = ui.available_rect_before_wrap();
    area.max.y -= 6.0;
    let min_top = 152.0;
    let graph_h = if state.graph_closed {
        SEC_H + 4.0
    } else {
        state
            .graph_height
            .unwrap_or((area.height() * 0.42).clamp(130.0, 260.0))
            .clamp(SEC_H + ROW_H, (area.height() - min_top).max(SEC_H + ROW_H))
    };
    let top_rect = Rect::from_min_max(area.min, egui::pos2(area.right(), area.bottom() - graph_h));
    let bot_rect = Rect::from_min_max(egui::pos2(area.left(), top_rect.bottom()), area.max);

    let mut top_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(top_rect)
            .id_salt("hz-scm-top"),
    );
    top_ui.shrink_clip_rect(top_rect);
    commit_composer(app, &mut top_ui, &snap, theme, staged.len());

    egui::ScrollArea::vertical()
        .id_salt("hz-scm-changes-scroll")
        .auto_shrink([false, false])
        .show(&mut top_ui, |ui| {
            change_group(
                app,
                ui,
                &snap,
                &staged,
                true,
                &mut state.staged_closed,
                theme,
            );
            change_group(
                app,
                ui,
                &snap,
                &changed,
                false,
                &mut state.changes_closed,
                theme,
            );
            if staged.is_empty() && changed.is_empty() {
                let (r, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::hover());
                ui.painter().text(
                    egui::pos2(r.left() + 14.0, r.center().y),
                    Align2::LEFT_CENTER,
                    "Working tree clean.",
                    FontId::proportional(12.5),
                    theme.dim,
                );
            }
        });

    // Draggable horizontal splitter between Changes and History Graph.
    let mut sep_col = with_alpha(theme.text, 0.08);
    if !state.graph_closed {
        let grip = Rect::from_center_size(bot_rect.center_top(), Vec2::new(area.width(), 7.0));
        let drag = ui
            .interact(grip, id.with("hz-git-split"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::ResizeVertical);
        if drag.hovered() || drag.dragged() {
            sep_col = theme.accent;
        }
        if drag.dragged() {
            state.graph_height = Some(bot_rect.height() - drag.drag_delta().y);
        } else if drag.double_clicked() {
            state.graph_height = None;
        }
    }
    ui.painter().line_segment(
        [
            egui::pos2(area.left() + 10.0, top_rect.bottom()),
            egui::pos2(area.right() - 10.0, top_rect.bottom()),
        ],
        Stroke::new(1.0_f32, sep_col),
    );

    let mut bot_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bot_rect)
            .id_salt("hz-scm-graph"),
    );
    bot_ui.shrink_clip_rect(bot_rect);
    curved_history_graph(app, &mut bot_ui, &snap, &mut state, theme);

    ui.data_mut(|d| d.insert_temp(id, state));
}

fn repo_pulse_card(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    snap: &GitSnapshot,
    staged: &[&GitEntry],
    changed: &[&GitEntry],
    theme: &Theme,
) {
    let (slot, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::hover());
    let card = slot.shrink2(Vec2::new(10.0, 6.0));
    let p = ui.painter();
    p.rect_filled(
        card,
        9.0,
        mix(
            theme.sidebar,
            theme.raised(),
            if theme.dark { 0.45 } else { 0.35 },
        ),
    );
    icons::rect_outline(p, card, with_alpha(theme.text, 0.08), 1.0, 9.0);

    // Branch icon + name on top left.
    icons::codicon(
        p,
        egui::pos2(card.left() + 14.0, card.top() + 14.0),
        ci::GIT_BRANCH,
        13.5,
        theme.accent,
    );
    let mut bjob =
        egui::text::LayoutJob::simple_singleline(snap.branch.clone(), bold(12.5), theme.text);
    bjob.wrap = egui::text::TextWrapping::truncate_at_width((card.width() - 140.0).max(40.0));
    let bg = p.layout_job(bjob);
    p.galley(
        egui::pos2(card.left() + 26.0, card.top() + 14.0 - bg.size().y / 2.0),
        bg,
        theme.text,
    );

    // Summary stat row underneath.
    let mut summary = format!("{} staged  ·  {} unstaged", staged.len(), changed.len());
    if snap.upstream.is_some() {
        summary.push_str(&format!("  ·  {}↓ {}↑", snap.behind, snap.ahead));
    }
    p.text(
        egui::pos2(card.left() + 11.0, card.bottom() - 10.0),
        Align2::LEFT_CENTER,
        summary,
        FontId::proportional(10.5),
        theme.dim,
    );

    // Right action pills: More, Push, Pull, Fetch, Refresh, Stage All.
    let mut right_x = card.right() - 6.0;
    let more_r = Rect::from_center_size(
        egui::pos2(right_x - 11.0, card.top() + 14.0),
        Vec2::new(22.0, 22.0),
    );
    let more = small_tool_btn(
        ui,
        more_r,
        "hz-git-more",
        ci::ELLIPSIS,
        "Git Actions",
        theme,
    );
    ui_menu::popup_menu_end(&more, theme)
        .show(|ui| crate::git_menu::more_menu(app, ui, snap, theme));
    let mut gx = more_r.left() - 2.0;
    for (glyph, tip, cmd) in crate::git_menu::header_glyphs().into_iter().rev() {
        let r = Rect::from_center_size(
            egui::pos2(gx - 11.0, card.top() + 14.0),
            Vec2::new(22.0, 22.0),
        );
        gx -= 24.0;
        if small_tool_btn(ui, r, ("hz-git", tip), glyph, tip, theme).clicked() {
            crate::git_menu::run(app, cmd);
        }
    }
    let _ = gx;
    let refresh_r = Rect::from_center_size(
        egui::pos2(right_x - 11.0, card.bottom() - 12.0),
        Vec2::new(22.0, 22.0),
    );
    right_x -= 24.0;
    if small_tool_btn(
        ui,
        refresh_r,
        "hz-git-refresh",
        ci::REFRESH,
        "Refresh Git Status",
        theme,
    )
    .clicked()
    {
        app.git.request_status(snap.root.clone());
        app.git.request_history(snap, true);
    }
    if !changed.is_empty() {
        let stage_r = Rect::from_center_size(
            egui::pos2(right_x - 11.0, card.bottom() - 12.0),
            Vec2::new(22.0, 22.0),
        );
        if small_tool_btn(
            ui,
            stage_r,
            "hz-git-stage-all",
            ci::ADD,
            "Stage All Changes",
            theme,
        )
        .clicked()
        {
            stage_entries(app, snap, changed, false);
        }
    }
}

fn small_tool_btn(
    ui: &egui::Ui,
    rect: Rect,
    id_salt: impl std::hash::Hash,
    glyph: char,
    tip: &str,
    theme: &Theme,
) -> Response {
    let resp = ui
        .interact(rect, ui.id().with(id_salt), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip);
    let ht = hover_t(ui, &resp);
    let r = pressed_rect(rect, &resp);
    let p = ui.painter();
    if ht > 0.0 {
        p.rect_filled(r, 6.0, with_alpha(theme.raised(), ht));
    }
    icons::codicon(p, r.center(), glyph, 14.0, mix(theme.dim, theme.text, ht));
    resp
}

fn commit_composer(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    snap: &GitSnapshot,
    theme: &Theme,
    staged_count: usize,
) {
    let message_id = ui.id().with("hz-commit-message");
    let mut do_commit = false;
    if ui.memory(|m| m.has_focus(message_id))
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter))
    {
        do_commit = true;
    }

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            egui::ScrollArea::vertical()
                .id_salt("hz-commit-msg-scroll")
                .max_height(68.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.visuals_mut().widgets.inactive.corner_radius = CornerRadius::same(8);
                    ui.visuals_mut().widgets.hovered.corner_radius = CornerRadius::same(8);
                    ui.add(
                        egui::TextEdit::multiline(&mut app.scm_msg)
                            .id(message_id)
                            .hint_text(format!("Commit message on {} (Ctrl+Enter)", snap.branch))
                            .font(FontId::proportional(12.5))
                            .margin(Margin::symmetric(8, 6))
                            .desired_width(f32::INFINITY)
                            .desired_rows(2)
                            .min_size(Vec2::new(0.0, 38.0)),
                    );
                });

            // Tactile full-width Commit button.
            let (btn_r, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
            let resp = resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Commit staged changes (Ctrl+Enter)");
            let ht = hover_t(ui, &resp);
            let r = pressed_rect(btn_r, &resp);
            let busy = app.git.action_pending();
            let ready = staged_count > 0 && !app.scm_msg.trim().is_empty() && !busy;
            let fill = if busy {
                theme.accent.gamma_multiply(0.6)
            } else if ready {
                mix(theme.accent, theme.text, 0.08 * ht)
            } else {
                mix(theme.raised(), theme.accent, 0.24 + 0.12 * ht)
            };
            let fg = if ready || busy {
                on_accent(theme)
            } else {
                theme.text
            };
            let p = ui.painter();
            p.rect_filled(r, 8.0, fill);
            if !ready {
                icons::rect_outline(p, r, with_alpha(theme.accent, 0.35), 1.0, 8.0);
            }
            let label = if busy {
                "Committing…".to_string()
            } else if staged_count > 0 {
                format!("Commit {staged_count} staged")
            } else {
                "Commit".to_string()
            };
            let g = p.layout_no_wrap(label, bold(12.0), fg);
            let total_w = 16.0 + 4.0 + g.size().x;
            let x0 = r.center().x - total_w / 2.0;
            icons::codicon(p, egui::pos2(x0 + 7.0, r.center().y), ci::CHECK, 14.0, fg);
            p.galley(
                egui::pos2(x0 + 18.0, r.center().y - g.size().y / 2.0),
                g,
                fg,
            );
            if resp.clicked() {
                do_commit = true;
            }
            ui_menu::context_menu(&resp, theme).show(|ui| {
                ui_menu::apply_style(ui, theme);
                ui.set_min_width(204.0);
                crate::git_menu::commit_entries(app, ui, snap, theme);
            });
            crate::git_menu::sync_bar(app, ui, snap, theme);
        });

    if do_commit && !app.git.action_pending() {
        if staged_count == 0 {
            app.status("Stage changes before committing.".into());
        } else if app.scm_msg.trim().is_empty() {
            ui.memory_mut(|m| m.request_focus(message_id));
            app.status("Enter a commit message first.".into());
        } else {
            app.git.commit(&snap.root, app.scm_msg.clone());
        }
    }
}

fn stage_entries(app: &mut OxideApp, snap: &GitSnapshot, entries: &[&GitEntry], unstage: bool) {
    let paths = entries
        .iter()
        .flat_map(|e| std::iter::once(&e.path).chain(&e.original_path))
        .cloned()
        .collect();
    if unstage {
        app.git.unstage(&snap.root, paths, snap.head.is_some());
    } else {
        app.git.stage(&snap.root, paths);
    }
}

fn change_group(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    snap: &GitSnapshot,
    entries: &[&GitEntry],
    staged: bool,
    closed: &mut bool,
    theme: &Theme,
) {
    if entries.is_empty() {
        return;
    }
    let title = if staged { "STAGED" } else { "CHANGES" };
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), SEC_H), Sense::hover());
    let inner = r.shrink2(Vec2::new(8.0, 0.0));
    let hover = ui.rect_contains_pointer(inner);

    let count_s = entries.len().to_string();
    let bw = (count_s.len() as f32 * 6.0 + 10.0).max(18.0);
    let badge = Rect::from_center_size(
        egui::pos2(inner.right() - bw / 2.0 - 4.0, inner.center().y),
        Vec2::new(bw, 16.0),
    );
    ui.painter().rect_filled(
        badge,
        8.0,
        if staged {
            with_alpha(theme.git_added, 0.22)
        } else {
            with_alpha(theme.text, 0.09)
        },
    );
    ui.painter().text(
        badge.center(),
        Align2::CENTER_CENTER,
        count_s,
        FontId::proportional(10.0),
        if staged { theme.git_added } else { theme.dim },
    );

    let mut toggle_area = inner;
    toggle_area.max.x = badge.left() - 6.0;
    if hover {
        let act_r = Rect::from_center_size(
            egui::pos2(toggle_area.right() - 10.0, toggle_area.center().y),
            Vec2::new(20.0, 20.0),
        );
        toggle_area.max.x -= 24.0;
        let (glyph, tip) = if staged {
            (ci::REMOVE, "Unstage All")
        } else {
            (ci::ADD, "Stage All")
        };
        if small_tool_btn(ui, act_r, ("hz-grp-act", staged), glyph, tip, theme).clicked() {
            stage_entries(app, snap, entries, staged);
        }
    }
    if ui
        .interact(
            toggle_area,
            ui.id().with(("hz-grp-hdr", staged)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        *closed = !*closed;
    }
    icons::codicon(
        ui.painter(),
        egui::pos2(inner.left() + 8.0, inner.center().y),
        if *closed {
            ci::CHEVRON_RIGHT
        } else {
            ci::CHEVRON_DOWN
        },
        13.0,
        theme.dim,
    );
    ui.painter().text(
        egui::pos2(inner.left() + 20.0, inner.center().y),
        Align2::LEFT_CENTER,
        title,
        bold(10.0),
        theme.dim,
    );
    if *closed {
        return;
    }

    for entry in entries {
        git_file_row(app, ui, snap, entry, staged, theme);
    }
}

fn git_file_row(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    snap: &GitSnapshot,
    entry: &GitEntry,
    staged: bool,
    theme: &Theme,
) {
    let (slot, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::hover());
    if !ui.is_rect_visible(slot) {
        return;
    }
    let r = slot.shrink2(Vec2::new(6.0, 1.0));
    let abs = snap.root.join(&entry.path);
    let selected = app
        .git_diff
        .as_ref()
        .is_some_and(|d| d.labels.is_none() && d.path == abs && d.staged == staged);
    let hover = ui.rect_contains_pointer(r);
    let p = ui.painter();
    if selected {
        p.rect_filled(r, 7.0, theme.list_active);
        p.rect_filled(
            Rect::from_min_size(
                egui::pos2(r.left() + 2.0, r.top() + 5.0),
                Vec2::new(2.5, r.height() - 10.0),
            ),
            1.5,
            theme.accent,
        );
    } else if hover {
        p.rect_filled(r, 7.0, theme.list_hover);
    }

    let letter = if staged { entry.index } else { entry.worktree };
    let (status_ch, status_col, desc) = match letter {
        _ if entry.is_conflicted() => ('!', theme.error, "Conflict"),
        '?' => ('U', theme.git_untracked_fg, "Untracked"),
        'A' => ('A', theme.git_untracked_fg, "Added"),
        'D' => ('D', theme.git_deleted_fg, "Deleted"),
        'R' => ('R', theme.git_untracked_fg, "Renamed"),
        'C' => ('C', theme.git_untracked_fg, "Copied"),
        _ => ('M', theme.git_modified_fg, "Modified"),
    };
    let badge_r = Rect::from_center_size(
        egui::pos2(r.right() - 13.0, r.center().y),
        Vec2::new(17.0, 16.0),
    );
    p.rect_filled(badge_r, 4.5, with_alpha(status_col, 0.15));
    p.text(
        badge_r.center(),
        Align2::CENTER_CENTER,
        status_ch,
        bold(10.0),
        status_col,
    );

    let mut area = r;
    area.max.x = badge_r.left() - 4.0;
    let can_discard = !staged
        && !entry.is_untracked()
        && !entry.is_conflicted()
        && !entry.path.components().any(|c| c.as_os_str() == ".git");
    let can_open = entry.worktree != 'D' && entry.index != 'D';
    let (act_glyph, act_tip) = if staged {
        (ci::REMOVE, "Unstage File")
    } else {
        (ci::ADD, "Stage File")
    };
    if hover {
        let b1 = Rect::from_center_size(
            egui::pos2(area.right() - 10.0, area.center().y),
            Vec2::new(20.0, 20.0),
        );
        area.max.x -= 21.0;
        if small_tool_btn(
            ui,
            b1,
            ("hz-gf-st", staged, &entry.path),
            act_glyph,
            act_tip,
            theme,
        )
        .clicked()
        {
            stage_entries(app, snap, &[entry], staged);
        }
        if can_discard {
            let b2 = Rect::from_center_size(
                egui::pos2(area.right() - 10.0, area.center().y),
                Vec2::new(20.0, 20.0),
            );
            area.max.x -= 21.0;
            if small_tool_btn(
                ui,
                b2,
                ("hz-gf-dis", staged, &entry.path),
                ci::DISCARD,
                "Discard Changes",
                theme,
            )
            .clicked()
            {
                app.confirm_discard = Some(entry.path.clone());
            }
        }
        if can_open {
            let b3 = Rect::from_center_size(
                egui::pos2(area.right() - 10.0, area.center().y),
                Vec2::new(20.0, 20.0),
            );
            area.max.x -= 21.0;
            if small_tool_btn(
                ui,
                b3,
                ("hz-gf-op", staged, &entry.path),
                ci::GO_TO_FILE,
                "Open File",
                theme,
            )
            .clicked()
            {
                app.open_file(&abs);
            }
        }
    }

    let resp = ui
        .interact(
            area,
            ui.id().with(("hz-gf-row", staged, &entry.path)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let name = entry.path.file_name().unwrap_or_default().to_string_lossy();
    icons::scm_file_icon(
        ui.painter(),
        egui::pos2(r.left() + 17.0, r.center().y),
        &name,
        theme.dark,
    );

    let text_left = r.left() + 29.0;
    let text_w = (area.right() - text_left - 2.0).max(16.0);
    let mut name_job = egui::text::LayoutJob::simple_singleline(
        name.to_string(),
        FontId::proportional(12.5),
        theme.text,
    );
    name_job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
    let ng = ui.painter().layout_job(name_job);
    let nw = ng.size().x;
    ui.painter().galley(
        egui::pos2(text_left, r.center().y - ng.size().y / 2.0),
        ng,
        theme.text,
    );

    let rem_w = text_w - nw - 6.0;
    if rem_w > 22.0 {
        if let Some(dir) = entry.path.parent().map(|d| d.to_string_lossy()) {
            if !dir.is_empty() {
                let mut djob = egui::text::LayoutJob::simple_singleline(
                    dir.to_string(),
                    FontId::proportional(11.0),
                    theme.dim,
                );
                djob.wrap = egui::text::TextWrapping::truncate_at_width(rem_w);
                let dg = ui.painter().layout_job(djob);
                ui.painter().galley(
                    egui::pos2(text_left + nw + 6.0, r.center().y - dg.size().y / 2.0),
                    dg,
                    theme.dim,
                );
            }
        }
    }

    let mut open_diff = resp.clicked();
    ui_menu::context_menu(&resp, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_min_width(190.0);
        if ui_menu::item(ui, theme, Some(ci::DIFF), "Open Diff", "", true).clicked() {
            open_diff = true;
            ui.close();
        }
        if ui_menu::item(ui, theme, Some(ci::GO_TO_FILE), "Open File", "", can_open).clicked() {
            app.open_file(&abs);
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::item(ui, theme, Some(act_glyph), act_tip, "", true).clicked() {
            stage_entries(app, snap, &[entry], staged);
            ui.close();
        }
        if can_discard
            && ui_menu::danger_item(ui, theme, ci::DISCARD, "Discard Changes", true).clicked()
        {
            app.confirm_discard = Some(entry.path.clone());
            ui.close();
        }
    });
    if open_diff {
        app.git
            .request_diff(&snap.root, entry, staged, snap.head.is_some());
    }
    resp.on_hover_text(format!("{} · {desc}", entry.path.display()));
}

// ---------- Curved Bézier Commit History Graph ----------

#[derive(Default)]
struct Lanes<'a>(Vec<&'a str>);

impl<'a> Lanes<'a> {
    fn advance(&mut self, id: &str, parents: &'a [String]) -> (usize, Vec<(usize, usize)>) {
        let lane = self
            .0
            .iter()
            .position(|&next| next == id)
            .unwrap_or(self.0.len());
        let mut next = self.0.clone();
        if lane < next.len() {
            next.remove(lane);
        }
        for parent in parents.iter().rev() {
            if !next.contains(&parent.as_str()) {
                next.insert(lane, parent);
            }
        }
        let mut edges = Vec::new();
        for (to, target) in next.iter().enumerate() {
            if let Some(from) = self.0.iter().position(|id| id == target) {
                edges.push((from, to));
            }
            if parents.iter().any(|p| p == target) {
                edges.push((lane, to));
            }
        }
        self.0 = next;
        (lane, edges)
    }
}

fn visible_commits(commits: &[Commit], first_parent: bool) -> Vec<&Commit> {
    let mut next = commits.first().map(|c| &c.id);
    commits
        .iter()
        .filter(|c| {
            if first_parent && next != Some(&c.id) {
                return false;
            }
            next = c.parents.first();
            true
        })
        .collect()
}

fn curved_history_graph(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    snap: &GitSnapshot,
    state: &mut GitPanelState,
    theme: &Theme,
) {
    let (hdr, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), SEC_H + 2.0), Sense::hover());
    let inner = hdr.shrink2(Vec2::new(8.0, 0.0));
    let mut left_area = inner;
    let opt_r = Rect::from_center_size(
        egui::pos2(left_area.right() - 10.0, left_area.center().y),
        Vec2::new(20.0, 20.0),
    );
    left_area.max.x -= 22.0;
    let opt_resp = small_tool_btn(
        ui,
        opt_r,
        "hz-hist-opts",
        ci::ELLIPSIS,
        "Graph Options",
        theme,
    );
    ui_menu::popup_menu_end(&opt_resp, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_min_width(196.0);
        if ui_menu::check_item(ui, theme, !state.first_parent, "All Parents (Graph)", "").clicked()
        {
            state.first_parent = false;
            ui.close();
        }
        if ui_menu::check_item(ui, theme, state.first_parent, "First Parent Only", "").clicked() {
            state.first_parent = true;
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::check_item(ui, theme, !state.hide_authors, "Show Authors", "").clicked() {
            state.hide_authors = !state.hide_authors;
            ui.close();
        }
    });

    if ui
        .interact(left_area, ui.id().with("hz-hist-toggle"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        state.graph_closed = !state.graph_closed;
    }
    icons::codicon(
        ui.painter(),
        egui::pos2(inner.left() + 8.0, inner.center().y),
        if state.graph_closed {
            ci::CHEVRON_RIGHT
        } else {
            ci::CHEVRON_DOWN
        },
        13.0,
        theme.dim,
    );
    ui.painter().text(
        egui::pos2(inner.left() + 20.0, inner.center().y),
        Align2::LEFT_CENTER,
        "TIMELINE",
        bold(10.0),
        theme.dim,
    );
    if state.graph_closed {
        return;
    }

    app.git.request_history(snap, false);
    let commits = match &app.git.history {
        Some(Ok(c)) => c,
        other => {
            let msg = match other {
                Some(Err(e)) => e.as_str(),
                _ if snap.head.is_none() => "No commits yet.",
                _ => "Loading commit history…",
            };
            let (r, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::hover());
            ui.painter().text(
                egui::pos2(r.left() + 14.0, r.center().y),
                Align2::LEFT_CENTER,
                msg,
                FontId::proportional(12.0),
                theme.dim,
            );
            return;
        }
    };

    let list = visible_commits(commits, state.first_parent);
    // Collect owned metadata for the currently expanded commit so we can draw
    // without borrowing `app.git.history` while requesting files/diffs.
    let expanded_id = state.expanded_commit.clone();
    let head_id = snap.head.clone().unwrap_or_default();
    let idle = !app.git.action_pending();
    // Palette strictly violet-free (accent, teal, amber, emerald).
    let lane_colors = [theme.accent, theme.typ, theme.warning, theme.git_added];

    struct DrawRow {
        id: String,
        parents: Vec<String>,
        subject: String,
        author: String,
        date: String,
        time: i64,
        lane: usize,
        edges: Vec<(usize, usize)>,
        lane_count: usize,
        active_lanes: Vec<usize>,
        max_lane: usize,
    }
    let mut rows: Vec<DrawRow> = Vec::with_capacity(list.len());
    {
        let mut lanes = Lanes::default();
        for c in &list {
            let parents = if state.first_parent {
                &c.parents[..c.parents.len().min(1)]
            } else {
                &c.parents
            };
            let (lane, edges) = lanes.advance(&c.id, parents);
            let max_lane = edges
                .iter()
                .flat_map(|&(f, t)| [f, t])
                .fold(lane.max(lanes.0.len().saturating_sub(1)), usize::max);
            let active_lanes: Vec<usize> = (0..lanes.0.len()).collect();
            rows.push(DrawRow {
                id: c.id.clone(),
                parents: c.parents.clone(),
                subject: c.subject.clone(),
                author: c.author.clone(),
                date: c.date.clone(),
                time: c.time,
                lane,
                edges,
                lane_count: lanes.0.len(),
                active_lanes,
                max_lane,
            });
        }
    }

    if let Some(ref cid) = expanded_id {
        let is_head = cid == &head_id;
        let to_head = state.compare_to_head && !is_head;
        app.git.request_commit_files(&snap.root, cid, to_head);
    }

    let mut pending_act: Option<crate::git_menu::CommitAct> = None;
    let mut pending_diff: Option<(crate::git::Commit, crate::git::CommitFile, bool)> = None;
    let mut pending_open: Option<PathBuf> = None;
    let mut toggle_expand: Option<String> = None;
    let mut set_mode: Option<bool> = None;

    egui::ScrollArea::vertical()
        .id_salt("hz-history-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, row) in rows.iter().enumerate() {
                let is_head = row.id == head_id;
                let is_expanded = expanded_id.as_deref() == Some(row.id.as_str());
                let (slot, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::hover());
                if ui.is_rect_visible(slot) {
                    let r = slot.shrink2(Vec2::new(6.0, 0.5));
                    let resp = ui
                        .interact(r, ui.id().with(("hz-commit", &row.id)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let hov = resp.hovered();
                    let p = ui.painter_at(r);
                    if is_expanded {
                        p.rect_filled(r, 6.0, theme.list_active);
                    } else if hov {
                        p.rect_filled(r, 6.0, theme.list_hover);
                    }

                    let lane_x = |n: usize| r.left() + 12.0 + 13.0 * n as f32;
                    let mid = r.center().y;
                    let col = lane_colors[row.lane % lane_colors.len()];

                    if i > 0 {
                        p.line_segment(
                            [
                                egui::pos2(lane_x(row.lane), r.top()),
                                egui::pos2(lane_x(row.lane), mid),
                            ],
                            Stroke::new(1.75_f32, col),
                        );
                    }
                    for &(from, to) in &row.edges {
                        let ec = lane_colors[to % lane_colors.len()];
                        let start_y = if from == row.lane { mid } else { r.top() };
                        let p0 = egui::pos2(lane_x(from), start_y);
                        let p3 = egui::pos2(lane_x(to), r.bottom());
                        if from == to {
                            p.line_segment([p0, p3], Stroke::new(1.75_f32, ec));
                        } else {
                            let cy = (start_y + r.bottom()) * 0.5;
                            let curve = egui::epaint::CubicBezierShape::from_points_stroke(
                                [p0, egui::pos2(p0.x, cy), egui::pos2(p3.x, cy), p3],
                                false,
                                Color32::TRANSPARENT,
                                Stroke::new(1.75_f32, ec),
                            );
                            p.add(curve);
                        }
                    }
                    let dot = egui::pos2(lane_x(row.lane), mid);
                    if i == 0 {
                        p.circle_filled(dot, 7.0, with_alpha(col, 0.22));
                        p.circle(dot, 4.4, theme.sidebar, Stroke::new(2.0_f32, col));
                    } else {
                        p.circle_filled(dot, 3.6, col);
                    }

                    let mut tx = lane_x(row.max_lane) + 12.0;
                    let mut tright = r.right() - 6.0;

                    if i == 0 {
                        let bname = "HEAD";
                        let bg = p.layout_no_wrap(bname.into(), bold(9.5), on_accent(theme));
                        let bw = bg.size().x + 12.0;
                        let br = Rect::from_center_size(
                            egui::pos2(tright - bw / 2.0, mid),
                            Vec2::new(bw, 16.0),
                        );
                        p.rect_filled(br, 8.0, theme.accent);
                        p.galley(
                            egui::pos2(br.center().x - bg.size().x / 2.0, mid - bg.size().y / 2.0),
                            bg,
                            on_accent(theme),
                        );
                        tright = br.left() - 6.0;
                    }

                    if hov || is_expanded {
                        let chev = if is_expanded {
                            ci::CHEVRON_DOWN
                        } else {
                            ci::CHEVRON_RIGHT
                        };
                        icons::codicon(
                            &p,
                            egui::pos2(tx + 4.0, mid),
                            chev,
                            11.5,
                            if is_expanded { theme.accent } else { theme.dim },
                        );
                        tx += 12.0;
                    }

                    let subj_w = (tright - tx).max(20.0);
                    let mut sjob = egui::text::LayoutJob::simple_singleline(
                        row.subject.clone(),
                        if i == 0 || is_expanded {
                            bold(12.0)
                        } else {
                            FontId::proportional(12.0)
                        },
                        if i == 0 || is_expanded {
                            theme.text
                        } else {
                            mix(theme.text, theme.dim, 0.15)
                        },
                    );
                    sjob.wrap = egui::text::TextWrapping::truncate_at_width(subj_w);
                    let sg = p.layout_job(sjob);
                    let sw = sg.size().x;
                    p.galley(egui::pos2(tx, mid - sg.size().y / 2.0), sg, theme.text);
                    tx += sw + 6.0;

                    if !state.hide_authors && tright - tx > 32.0 {
                        let mut ajob = egui::text::LayoutJob::simple_singleline(
                            row.author.clone(),
                            FontId::proportional(11.0),
                            theme.dim,
                        );
                        ajob.wrap = egui::text::TextWrapping::truncate_at_width(tright - tx);
                        let ag = p.layout_job(ajob);
                        p.galley(egui::pos2(tx, mid - ag.size().y / 2.0), ag, theme.dim);
                    }

                    if resp.clicked() {
                        toggle_expand = Some(row.id.clone());
                    }

                    ui_menu::context_menu(&resp, theme).show(|ui| {
                        ui_menu::apply_style(ui, theme);
                        ui.set_width(256.0);
                        let short_id: String = row.id.chars().take(12).collect();
                        let sub = format!("{} · {}", row.author, row.date);
                        ui_menu::info_header(ui, theme, &row.subject, Some(&sub), Some(&short_id));
                        ui_menu::separator(ui, theme);
                        if ui_menu::item(
                            ui,
                            theme,
                            Some(ci::GIT_COMMIT),
                            "Commit & PR Details…",
                            "",
                            true,
                        )
                        .clicked()
                        {
                            app.git.request_commit_details(&snap.root, &row.id);
                            app.gitlens_commit = Some(row.id.clone());
                            ui.close();
                        }
                        if ui_menu::item(
                            ui,
                            theme,
                            Some(ci::HISTORY),
                            "Surgical Un-Patch This Commit…",
                            "",
                            true,
                        )
                        .clicked()
                        {
                            crate::ui_patch::open_for_git_commit(app, &row.id);
                            ui.close();
                        }
                        if let Some(web) = crate::git_menu::repo_web_url(app) {
                            let c_url = crate::git_menu::commit_url(&web, &row.id);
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
                            let pr = app
                                .git
                                .commit_details(&row.id)
                                .and_then(|r| r.as_ref().ok())
                                .and_then(|d| d.pr_number)
                                .or_else(|| crate::git_menu::extract_pr_number(&row.subject, ""));
                            if let Some(n) = pr {
                                let p_url = crate::git_menu::pr_url(&web, n);
                                if ui_menu::item(
                                    ui,
                                    theme,
                                    Some(ci::GIT_PULL_REQUEST),
                                    &format!("Open Pull Request #{n}"),
                                    "",
                                    true,
                                )
                                .clicked()
                                {
                                    crate::git_menu::open_url(&p_url);
                                    ui.close();
                                }
                            }
                            if ui_menu::item(
                                ui,
                                theme,
                                Some(ci::COPY),
                                "Copy Commit Link",
                                "",
                                true,
                            )
                            .clicked()
                            {
                                ui.ctx().copy_text(c_url);
                                ui.close();
                            }
                        }
                        if !is_head
                            && ui_menu::item(
                                ui,
                                theme,
                                Some(ci::DIFF),
                                "Show Changes to Latest (HEAD)",
                                "",
                                true,
                            )
                            .clicked()
                        {
                            state.expanded_commit = Some(row.id.clone());
                            set_mode = Some(true);
                            ui.close();
                        }
                        if ui_menu::item(ui, theme, Some(ci::COPY), "Copy Commit Hash", "", true)
                            .clicked()
                        {
                            ui.ctx().copy_text(row.id.clone());
                            ui.close();
                        }
                        if ui_menu::item(ui, theme, Some(ci::COPY), "Copy Commit Subject", "", true)
                            .clicked()
                        {
                            ui.ctx().copy_text(row.subject.clone());
                            ui.close();
                        }
                        ui_menu::separator(ui, theme);
                        if let Some(act) = crate::git_menu::commit_menu(ui, theme, &row.id, idle) {
                            pending_act = Some(act);
                        }
                    });
                    resp.on_hover_text(format!(
                        "{}\n{} · {}\n{}\nClick to view changed files · Right-click for actions",
                        row.subject,
                        row.author,
                        row.date,
                        row.id.chars().take(12).collect::<String>()
                    ));
                }

                if is_expanded {
                    let to_head = state.compare_to_head && !is_head;
                    let gutter_x = 12.0 + 13.0 * row.lane_count.max(1) as f32 + 4.0;
                    let start_y = ui.cursor().top();
                    let full_w = ui.available_width();
                    let inner_x = (6.0 + gutter_x).min(full_w * 0.35);
                    let card_w = (full_w - inner_x - 8.0).max(80.0);

                    let commit_obj = crate::git::Commit {
                        id: row.id.clone(),
                        parents: row.parents.clone(),
                        subject: row.subject.clone(),
                        author: row.author.clone(),
                        date: row.date.clone(),
                        time: row.time,
                    };

                    let card_resp = ui.horizontal(|ui| {
                        ui.add_space(inner_x);
                        egui::Frame::NONE
                            .fill(mix(
                                theme.sidebar,
                                theme.raised(),
                                if theme.dark { 0.45 } else { 0.4 },
                            ))
                            .stroke(Stroke::new(1.0_f32, with_alpha(theme.text, 0.08)))
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(Margin::symmetric(6, 5))
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.set_width((card_w - 12.0).max(60.0));
                                    ui.spacing_mut().item_spacing.y = 3.0;

                                    // Meta line + optional "In Commit" / "To HEAD" toggle + web/PR link.
                                    let short_id = &row.id[..row.id.len().min(7)];
                                    let web_base = crate::git_menu::repo_web_url(app);
                                    let card_pr = app
                                        .git
                                        .commit_details(&row.id)
                                        .and_then(|r| r.as_ref().ok())
                                        .and_then(|d| d.pr_number)
                                        .or_else(|| {
                                            crate::git_menu::extract_pr_number(&row.subject, "")
                                        });
                                    app.git.request_commit_details(&snap.root, &row.id);
                                    ui.horizontal(|ui| {
                                        let meta_resp = ui
                                            .add(
                                                egui::Label::new(
                                                    egui::RichText::new(format!(
                                                        "{short_id} · {}",
                                                        row.date
                                                    ))
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(theme.dim),
                                                )
                                                .sense(Sense::click())
                                                .truncate(),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text("Show commit & PR details");
                                        if meta_resp.clicked() {
                                            app.gitlens_commit = Some(row.id.clone());
                                        }
                                        if let (Some(web), Some(pr)) = (&web_base, card_pr) {
                                            let g = ui.painter().layout_no_wrap(
                                                format!("#{pr}"),
                                                FontId::proportional(9.5),
                                                theme.accent,
                                            );
                                            let (prr, prresp) = ui.allocate_exact_size(
                                                Vec2::new(g.size().x + 8.0, 15.0),
                                                Sense::click(),
                                            );
                                            let prresp = prresp
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text(format!(
                                                    "Open Pull Request #{pr} on web"
                                                ));
                                            ui.painter().rect_filled(
                                                prr,
                                                4.0,
                                                with_alpha(
                                                    theme.accent,
                                                    if prresp.hovered() { 0.24 } else { 0.14 },
                                                ),
                                            );
                                            ui.painter().galley(
                                                egui::pos2(
                                                    prr.center().x - g.size().x / 2.0,
                                                    prr.center().y - g.size().y / 2.0,
                                                ),
                                                g,
                                                theme.accent,
                                            );
                                            if prresp.clicked() {
                                                crate::git_menu::open_url(
                                                    &crate::git_menu::pr_url(web, pr),
                                                );
                                            }
                                        }
                                        if !is_head {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.spacing_mut().item_spacing.x = 2.0;
                                                    for (label, mode) in
                                                        [("To HEAD", true), ("In Commit", false)]
                                                    {
                                                        let on = state.compare_to_head == mode;
                                                        let g = ui.painter().layout_no_wrap(
                                                            label.into(),
                                                            FontId::proportional(9.5),
                                                            if on {
                                                                theme.accent
                                                            } else {
                                                                theme.dim
                                                            },
                                                        );
                                                        let (pr, presp) = ui.allocate_exact_size(
                                                            Vec2::new(g.size().x + 10.0, 16.0),
                                                            Sense::click(),
                                                        );
                                                        let presp = presp.on_hover_cursor(
                                                            egui::CursorIcon::PointingHand,
                                                        );
                                                        if on {
                                                            ui.painter().rect_filled(
                                                                pr,
                                                                4.0,
                                                                with_alpha(theme.accent, 0.16),
                                                            );
                                                        } else if presp.hovered() {
                                                            ui.painter().rect_filled(
                                                                pr,
                                                                4.0,
                                                                theme.list_hover,
                                                            );
                                                        }
                                                        ui.painter().galley(
                                                            egui::pos2(
                                                                pr.center().x - g.size().x / 2.0,
                                                                pr.center().y - g.size().y / 2.0,
                                                            ),
                                                            g,
                                                            if on {
                                                                theme.accent
                                                            } else {
                                                                theme.dim
                                                            },
                                                        );
                                                        if presp.clicked() && !on {
                                                            set_mode = Some(mode);
                                                        }
                                                    }
                                                },
                                            );
                                        }
                                    });

                                    let (sep_r, _) = ui.allocate_exact_size(
                                        Vec2::new(ui.available_width(), 4.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().line_segment(
                                        [
                                            egui::pos2(sep_r.left(), sep_r.center().y),
                                            egui::pos2(sep_r.right(), sep_r.center().y),
                                        ],
                                        Stroke::new(1.0_f32, with_alpha(theme.text, 0.08)),
                                    );

                                    match app.git.commit_files(&row.id, to_head) {
                                        None => {
                                            ui.label(
                                                egui::RichText::new("Loading changed files…")
                                                    .size(11.0)
                                                    .color(theme.dim),
                                            );
                                        }
                                        Some(Err(err)) => {
                                            ui.label(
                                                egui::RichText::new(err.as_str())
                                                    .size(11.0)
                                                    .color(theme.error),
                                            );
                                        }
                                        Some(Ok(files)) if files.is_empty() => {
                                            ui.label(
                                                egui::RichText::new("No file changes.")
                                                    .size(11.0)
                                                    .color(theme.dim),
                                            );
                                        }
                                        Some(Ok(files)) => {
                                            const MAX_INLINE_FILES: usize = 30;
                                            let show_all_id =
                                                ui.id().with(("hz-commit-all", &row.id, to_head));
                                            let show_all = ui.data(|d| {
                                                d.get_temp::<bool>(show_all_id).unwrap_or(false)
                                            });
                                            let shown_len = if show_all {
                                                files.len()
                                            } else {
                                                files.len().min(MAX_INLINE_FILES)
                                            };
                                            let hidden = files.len().saturating_sub(shown_len);
                                            ui.spacing_mut().item_spacing.y = 1.0;
                                            for file in &files[..shown_len] {
                                                let (fslot, fresp) = ui.allocate_exact_size(
                                                    Vec2::new(ui.available_width(), 22.0),
                                                    Sense::click(),
                                                );
                                                let fresp = fresp.on_hover_cursor(
                                                    egui::CursorIcon::PointingHand,
                                                );
                                                let selected = state
                                                    .selected_commit_file
                                                    .as_ref()
                                                    .is_some_and(|(id, th, p)| {
                                                        id == &row.id
                                                            && *th == to_head
                                                            && p == &file.path
                                                    });
                                                let fp = ui.painter_at(fslot);
                                                if selected {
                                                    fp.rect_filled(fslot, 5.0, theme.list_active);
                                                } else if fresp.hovered() {
                                                    fp.rect_filled(fslot, 5.0, theme.list_hover);
                                                }
                                                let (sc, scol) = match file.status {
                                                    'A' => ('A', theme.git_untracked_fg),
                                                    'D' => ('D', theme.git_deleted_fg),
                                                    'R' => ('R', theme.git_untracked_fg),
                                                    'C' => ('C', theme.git_untracked_fg),
                                                    _ => ('M', theme.git_modified_fg),
                                                };
                                                let br = Rect::from_center_size(
                                                    egui::pos2(
                                                        fslot.right() - 10.0,
                                                        fslot.center().y,
                                                    ),
                                                    Vec2::new(15.0, 14.0),
                                                );
                                                fp.rect_filled(br, 3.5, with_alpha(scol, 0.15));
                                                fp.text(
                                                    br.center(),
                                                    Align2::CENTER_CENTER,
                                                    sc,
                                                    bold(9.0),
                                                    scol,
                                                );
                                                let fname = file
                                                    .path
                                                    .file_name()
                                                    .unwrap_or_default()
                                                    .to_string_lossy()
                                                    .into_owned();
                                                let icon_r = Rect::from_center_size(
                                                    egui::pos2(
                                                        fslot.left() + 10.0,
                                                        fslot.center().y,
                                                    ),
                                                    Vec2::new(12.0, 12.0),
                                                );
                                                icons::draw_file_icon(&fp, icon_r, &fname);
                                                let avail =
                                                    (br.left() - icon_r.right() - 10.0).max(20.0);
                                                let mut nj =
                                                    egui::text::LayoutJob::simple_singleline(
                                                        fname,
                                                        FontId::proportional(11.5),
                                                        if file.status == 'D' {
                                                            theme.dim
                                                        } else {
                                                            theme.text
                                                        },
                                                    );
                                                nj.wrap =
                                                    egui::text::TextWrapping::truncate_at_width(
                                                        avail,
                                                    );
                                                let ng = fp.layout_job(nj);
                                                let nw = ng.size().x;
                                                let tx = icon_r.right() + 5.0;
                                                fp.galley(
                                                    egui::pos2(
                                                        tx,
                                                        fslot.center().y - ng.size().y / 2.0,
                                                    ),
                                                    ng,
                                                    theme.text,
                                                );
                                                if let Some(dir) = file
                                                    .path
                                                    .parent()
                                                    .filter(|d| !d.as_os_str().is_empty())
                                                {
                                                    let dx = tx + nw + 5.0;
                                                    let dw = br.left() - dx - 4.0;
                                                    if dw > 24.0 {
                                                        let mut dj =
                                                        egui::text::LayoutJob::simple_singleline(
                                                            dir.to_string_lossy().into_owned(),
                                                            FontId::proportional(10.5),
                                                            theme.dim,
                                                        );
                                                        dj.wrap =
                                                        egui::text::TextWrapping::truncate_at_width(
                                                            dw,
                                                        );
                                                        let dg = fp.layout_job(dj);
                                                        fp.galley(
                                                            egui::pos2(
                                                                dx,
                                                                fslot.center().y
                                                                    - dg.size().y / 2.0,
                                                            ),
                                                            dg,
                                                            theme.dim,
                                                        );
                                                    }
                                                }
                                                if file.status == 'D' {
                                                    fp.hline(
                                                        tx..=(tx + nw).min(br.left() - 4.0),
                                                        fslot.center().y,
                                                        Stroke::new(1.0_f32, theme.dim),
                                                    );
                                                }
                                                if fresp.clicked() {
                                                    state.selected_commit_file = Some((
                                                        row.id.clone(),
                                                        to_head,
                                                        file.path.clone(),
                                                    ));
                                                    pending_diff = Some((
                                                        commit_obj.clone(),
                                                        file.clone(),
                                                        to_head,
                                                    ));
                                                }
                                                let abs = snap.root.join(&file.path);
                                                let tip = match &file.original_path {
                                                    Some(orig) => format!(
                                                        "{} → {}",
                                                        orig.display(),
                                                        file.path.display()
                                                    ),
                                                    None => file.path.display().to_string(),
                                                };
                                                ui_menu::context_menu(&fresp, theme).show(|ui| {
                                                    ui_menu::apply_style(ui, theme);
                                                    ui.set_min_width(214.0);
                                                    if ui_menu::item(
                                                        ui,
                                                        theme,
                                                        Some(ci::DIFF),
                                                        "Open Changes in Commit",
                                                        "",
                                                        true,
                                                    )
                                                    .clicked()
                                                    {
                                                        pending_diff = Some((
                                                            commit_obj.clone(),
                                                            file.clone(),
                                                            false,
                                                        ));
                                                        ui.close();
                                                    }
                                                    if !is_head
                                                        && ui_menu::item(
                                                            ui,
                                                            theme,
                                                            Some(ci::DIFF),
                                                            "Compare with Latest (HEAD)",
                                                            "",
                                                            true,
                                                        )
                                                        .clicked()
                                                    {
                                                        pending_diff = Some((
                                                            commit_obj.clone(),
                                                            file.clone(),
                                                            true,
                                                        ));
                                                        ui.close();
                                                    }
                                                    if ui_menu::item(
                                                        ui,
                                                        theme,
                                                        Some(ci::GO_TO_FILE),
                                                        "Open File",
                                                        "",
                                                        abs.is_file(),
                                                    )
                                                    .clicked()
                                                    {
                                                        pending_open = Some(abs.clone());
                                                        ui.close();
                                                    }
                                                });
                                                fresp.on_hover_text(tip);
                                            }
                                            if hidden > 0 {
                                                let (mrect, mresp) = ui.allocate_exact_size(
                                                    Vec2::new(ui.available_width(), 20.0),
                                                    Sense::click(),
                                                );
                                                let mresp = mresp.on_hover_cursor(
                                                    egui::CursorIcon::PointingHand,
                                                );
                                                if mresp.hovered() {
                                                    ui.painter().rect_filled(
                                                        mrect,
                                                        4.0,
                                                        theme.list_hover,
                                                    );
                                                }
                                                ui.painter().text(
                                                    egui::pos2(
                                                        mrect.left() + 8.0,
                                                        mrect.center().y,
                                                    ),
                                                    Align2::LEFT_CENTER,
                                                    format!("Show {hidden} more files…"),
                                                    FontId::proportional(10.5),
                                                    theme.accent,
                                                );
                                                if mresp.clicked() {
                                                    ui.data_mut(|d| {
                                                        d.insert_temp(show_all_id, true)
                                                    });
                                                }
                                            }
                                        }
                                    }
                                });
                            });
                    });
                    // Keep active lane lines continuous down through the expanded drawer.
                    let end_y = card_resp.response.rect.bottom() + 4.0;
                    ui.add_space(4.0);
                    let p = ui.painter();
                    let left_base = card_resp.response.rect.left() + 6.0;
                    for &li in &row.active_lanes {
                        let lx = left_base + 12.0 + 13.0 * li as f32;
                        p.line_segment(
                            [egui::pos2(lx, start_y - 0.5), egui::pos2(lx, end_y)],
                            Stroke::new(1.75_f32, lane_colors[li % lane_colors.len()]),
                        );
                    }
                }
            }
        });

    if let Some(mode) = set_mode {
        state.compare_to_head = mode;
        if let Some(ref cid) = state.expanded_commit {
            if cid != &head_id {
                app.git.request_commit_files(&snap.root, cid, mode);
            }
        }
    }
    if let Some(cid) = toggle_expand {
        if state.expanded_commit.as_deref() == Some(cid.as_str()) {
            state.expanded_commit = None;
        } else {
            let is_head = cid == head_id;
            app.git
                .request_commit_files(&snap.root, &cid, state.compare_to_head && !is_head);
            state.expanded_commit = Some(cid);
        }
    }
    if let Some((commit, file, to_head)) = pending_diff {
        crate::git_menu::open_commit_file_diff(app, snap, &commit, &file, to_head);
    }
    if let Some(abs) = pending_open {
        app.open_file(&abs);
    }
    if let Some(act) = pending_act {
        crate::git_menu::apply_commit_act(app, act);
    }
}

// ---------- Symbols Tab (Live Code Map) ----------

fn show_symbols(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme) {
    let Some(active) = app.active.clone() else {
        egui::Frame::NONE
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Open a file to inspect its live symbol map.")
                        .color(theme.dim)
                        .size(12.5),
                );
            });
        return;
    };

    let filter_id = ui.id().with("hz-sym-filter");
    let mut filter = ui
        .data(|d| d.get_temp::<String>(filter_id))
        .unwrap_or_default();

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut filter)
                    .hint_text("Filter symbols in file…")
                    .desired_width(f32::INFINITY),
            );
        });
    ui.data_mut(|d| d.insert_temp(filter_id, filter.clone()));

    let syms = app.active_symbols();
    let cursor_line = app.cursor.0;
    // Enclosing symbol index (last symbol at or before cursor_line).
    let active_sym_idx = syms
        .iter()
        .enumerate()
        .rfind(|(_, (_, line))| *line <= cursor_line)
        .map(|(i, _)| i);

    let ql = filter.to_ascii_lowercase();
    let rel = app
        .workspace
        .as_ref()
        .map(|w| w.rel_path(&active))
        .unwrap_or_default();
    let file_diags: Vec<crate::diagnostics::Diagnostic> = app
        .diagnostics
        .iter()
        .filter(|d| d.file == rel || active.to_string_lossy().ends_with(d.file.as_str()))
        .cloned()
        .collect();
    let diag_reserve = if file_diags.is_empty() { 0.0 } else { 132.0 };

    egui::ScrollArea::vertical()
        .id_salt("hz-symbols-scroll")
        .max_height((ui.available_height() - diag_reserve).max(120.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if syms.is_empty() {
                egui::Frame::NONE
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("No outline symbols detected in this file.")
                                .color(theme.dim)
                                .size(12.0),
                        );
                    });
                return;
            }
            for (idx, (label, line)) in syms.iter().enumerate() {
                if !ql.is_empty() && !label.to_ascii_lowercase().contains(&ql) {
                    continue;
                }
                let is_cur = active_sym_idx == Some(idx);
                let (slot, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let ht = hover_t(ui, &resp);
                let r = slot.shrink2(Vec2::new(6.0, 1.0));
                let p = ui.painter();
                if is_cur {
                    p.rect_filled(r, 7.0, theme.list_active);
                    p.rect_filled(
                        Rect::from_min_size(
                            egui::pos2(r.left() + 2.0, r.top() + 5.0),
                            Vec2::new(2.5, r.height() - 10.0),
                        ),
                        1.5,
                        theme.accent,
                    );
                } else if ht > 0.0 {
                    p.rect_filled(r, 7.0, with_alpha(theme.list_hover, ht));
                }

                let (tag, col, clean_name) = symbol_badge(label, theme);
                let chip_r = Rect::from_center_size(
                    egui::pos2(r.left() + 18.0, r.center().y),
                    Vec2::new(20.0, 16.0),
                );
                p.rect_filled(chip_r, 4.5, with_alpha(col, 0.16));
                p.text(
                    chip_r.center(),
                    Align2::CENTER_CENTER,
                    tag,
                    FontId::monospace(9.0),
                    col,
                );

                let line_str = format!(":{line}");
                let lg = p.layout_no_wrap(line_str, FontId::monospace(10.5), theme.dim);
                let lw = lg.size().x;
                p.galley(
                    egui::pos2(r.right() - 8.0 - lw, r.center().y - lg.size().y / 2.0),
                    lg,
                    theme.dim,
                );

                let name_w = (r.right() - 14.0 - lw - (chip_r.right() + 7.0)).max(24.0);
                let mut job = egui::text::LayoutJob::simple_singleline(
                    clean_name.to_string(),
                    FontId::proportional(12.5),
                    if is_cur {
                        theme.text
                    } else {
                        mix(theme.text, theme.dim, 0.18)
                    },
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width(name_w);
                let ng = p.layout_job(job);
                p.galley(
                    egui::pos2(chip_r.right() + 7.0, r.center().y - ng.size().y / 2.0),
                    ng,
                    theme.text,
                );

                if resp.clicked() {
                    app.goto_location(&active, *line);
                }
            }
        });

    if !file_diags.is_empty() {
        ui.separator();
        egui::Frame::NONE
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!("FILE DIAGNOSTICS  ({})", file_diags.len()))
                        .color(theme.dim)
                        .font(bold(10.0)),
                );
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("hz-file-diags")
                    .max_height(96.0)
                    .show(ui, |ui| {
                        for d in &file_diags {
                            let (glyph, col) = match d.severity {
                                Severity::Error => (ci::ERROR, theme.error),
                                Severity::Warning => (ci::WARNING, theme.warning),
                                Severity::Info => (ci::INFO, theme.accent),
                            };
                            let (slot, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 24.0),
                                Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            if resp.hovered() {
                                ui.painter().rect_filled(slot, 6.0, theme.list_hover);
                            }
                            icons::codicon(
                                ui.painter(),
                                egui::pos2(slot.left() + 10.0, slot.center().y),
                                glyph,
                                13.0,
                                col,
                            );
                            let mut job = egui::text::LayoutJob::simple_singleline(
                                format!("L{}: {}", d.line, d.message),
                                FontId::proportional(11.5),
                                theme.text,
                            );
                            job.wrap = egui::text::TextWrapping::truncate_at_width(
                                (slot.width() - 26.0).max(20.0),
                            );
                            let g = ui.painter().layout_job(job);
                            ui.painter().galley(
                                egui::pos2(slot.left() + 22.0, slot.center().y - g.size().y / 2.0),
                                g,
                                theme.text,
                            );
                            if resp.clicked() {
                                app.goto_location(&active, d.line);
                            }
                        }
                    });
            });
    }
}

fn symbol_badge<'a>(label: &'a str, theme: &Theme) -> (&'static str, Color32, &'a str) {
    for (prefix, tag, col) in [
        ("fn ", "fn", theme.keyword),
        ("def ", "fn", theme.keyword),
        ("function ", "fn", theme.keyword),
        ("struct ", "T", theme.typ),
        ("class ", "T", theme.typ),
        ("interface ", "T", theme.typ),
        ("type ", "T", theme.typ),
        ("enum ", "E", theme.number),
        ("trait ", "I", theme.macro_color),
        ("impl ", "I", theme.macro_color),
        ("mod ", "M", theme.string),
        ("const ", "C", theme.number),
        ("static ", "C", theme.number),
    ] {
        if let Some(rest) = label.strip_prefix(prefix) {
            return (tag, col, rest);
        }
    }
    ("S", theme.dim, label)
}

// ---------- Checks Tab (LSP + Cargo + Workspace Problems) ----------

fn show_checks(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme) {
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 10))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;

            // 1. Language Server Status Card.
            ui.label(
                egui::RichText::new("LANGUAGE SERVER")
                    .color(theme.dim)
                    .font(bold(10.0)),
            );
            let lsp_info = app
                .active
                .as_ref()
                .and_then(|p| app.lsp.status(p).map(|s| (p.clone(), s, app.lsp.busy(p))));
            let (card_r, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 58.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(
                card_r,
                9.0,
                mix(
                    theme.sidebar,
                    theme.raised(),
                    if theme.dark { 0.45 } else { 0.35 },
                ),
            );
            icons::rect_outline(p, card_r, with_alpha(theme.text, 0.08), 1.0, 9.0);
            if let Some((_, status, busy)) = lsp_info {
                let (dot, state_txt) = match status.state {
                    crate::lsp::State::Ready if !busy => (theme.git_added, "Ready"),
                    crate::lsp::State::Dead => (theme.error, "Offline"),
                    _ => (theme.warning, "Indexing"),
                };
                let c = egui::pos2(card_r.left() + 14.0, card_r.top() + 17.0);
                p.circle_filled(c, 6.0, with_alpha(dot, 0.2));
                p.circle_filled(c, 3.3, dot);
                p.text(
                    egui::pos2(card_r.left() + 26.0, card_r.top() + 17.0),
                    Align2::LEFT_CENTER,
                    format!("{} · {state_txt}", status.name),
                    bold(12.0),
                    theme.text,
                );
                let mut djob = egui::text::LayoutJob::simple_singleline(
                    status.detail.clone(),
                    FontId::proportional(11.0),
                    theme.dim,
                );
                djob.wrap =
                    egui::text::TextWrapping::truncate_at_width((card_r.width() - 24.0).max(40.0));
                let dg = p.layout_job(djob);
                p.galley(
                    egui::pos2(
                        card_r.left() + 12.0,
                        card_r.bottom() - 14.0 - dg.size().y / 2.0,
                    ),
                    dg,
                    theme.dim,
                );
                let rr = Rect::from_center_size(
                    egui::pos2(card_r.right() - 16.0, card_r.top() + 17.0),
                    Vec2::new(22.0, 22.0),
                );
                if small_tool_btn(
                    ui,
                    rr,
                    "hz-lsp-restart",
                    ci::REFRESH,
                    "Restart Language Server",
                    theme,
                )
                .clicked()
                {
                    app.restart_language_server();
                }
            } else {
                p.text(
                    egui::pos2(card_r.left() + 12.0, card_r.center().y),
                    Align2::LEFT_CENTER,
                    "Open a source file to start its language server.",
                    FontId::proportional(11.5),
                    theme.dim,
                );
            }

            // 2. Quick Cargo Tasks Grid (when Cargo.toml exists).
            if app.cwd().join("Cargo.toml").is_file() {
                ui.label(
                    egui::RichText::new("CARGO TASKS")
                        .color(theme.dim)
                        .font(bold(10.0)),
                );
                let w = ((ui.available_width() - 6.0) / 2.0).max(80.0);
                for pair in [
                    [("Run", "run", ci::PLAY), ("Check", "check", ci::CHECK)],
                    [
                        ("Test", "test", ci::DEBUG_START),
                        ("Clippy", "clippy", ci::LIGHTBULB),
                    ],
                ] {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (lbl, task, glyph) in pair {
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let ht = hover_t(ui, &resp);
                            let rr = pressed_rect(r, &resp);
                            let p = ui.painter();
                            p.rect_filled(
                                rr,
                                8.0,
                                mix(mix(theme.sidebar, theme.raised(), 0.4), theme.raised(), ht),
                            );
                            icons::rect_outline(
                                p,
                                rr,
                                mix(with_alpha(theme.text, 0.08), theme.accent, 0.45 * ht),
                                1.0,
                                8.0,
                            );
                            icons::codicon(
                                p,
                                egui::pos2(rr.left() + 16.0, rr.center().y),
                                glyph,
                                13.5,
                                mix(theme.dim, theme.accent, 0.4 + 0.6 * ht),
                            );
                            p.text(
                                egui::pos2(rr.left() + 28.0, rr.center().y),
                                Align2::LEFT_CENTER,
                                lbl,
                                FontId::proportional(12.0),
                                theme.text,
                            );
                            if resp.clicked() {
                                app.run_cargo(task);
                            }
                        }
                    });
                }
            }

            // 3. Live Workspace Problems List.
            let diag_count = app.diagnostics.len();
            ui.label(
                egui::RichText::new(format!("PROBLEMS  ({diag_count})"))
                    .color(theme.dim)
                    .font(bold(10.0)),
            );
            let diags = app.diagnostics.clone();
            if diags.is_empty() {
                ui.label(
                    egui::RichText::new("No workspace problems detected.")
                        .color(theme.dim)
                        .size(12.0),
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("hz-checks-diags")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let root = app.cwd();
                        for (i, d) in diags.iter().enumerate() {
                            let (r, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 38.0),
                                Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let ht = hover_t(ui, &resp);
                            let rr = r.shrink2(Vec2::new(0.0, 2.0));
                            let p = ui.painter();
                            if ht > 0.0 {
                                p.rect_filled(rr, 7.0, with_alpha(theme.list_hover, ht));
                            }
                            let (glyph, col) = match d.severity {
                                Severity::Error => (ci::ERROR, theme.error),
                                Severity::Warning => (ci::WARNING, theme.warning),
                                Severity::Info => (ci::INFO, theme.accent),
                            };
                            icons::codicon(
                                p,
                                egui::pos2(rr.left() + 10.0, rr.top() + 11.0),
                                glyph,
                                13.0,
                                col,
                            );
                            let mut mjob = egui::text::LayoutJob::simple_singleline(
                                d.message.clone(),
                                FontId::proportional(12.0),
                                theme.text,
                            );
                            mjob.wrap = egui::text::TextWrapping::truncate_at_width(
                                (rr.width() - 26.0).max(20.0),
                            );
                            let mg = p.layout_job(mjob);
                            p.galley(
                                egui::pos2(rr.left() + 22.0, rr.top() + 11.0 - mg.size().y / 2.0),
                                mg,
                                theme.text,
                            );
                            let meta = format!("{}  ·  Ln {}", d.file, d.line);
                            let mut fjob = egui::text::LayoutJob::simple_singleline(
                                meta,
                                FontId::proportional(10.5),
                                theme.dim,
                            );
                            fjob.wrap = egui::text::TextWrapping::truncate_at_width(
                                (rr.width() - 26.0).max(20.0),
                            );
                            let fg = p.layout_job(fjob);
                            p.galley(
                                egui::pos2(rr.left() + 22.0, rr.bottom() - 9.0 - fg.size().y / 2.0),
                                fg,
                                theme.dim,
                            );
                            if resp.clicked() {
                                let abs: PathBuf = if Path::new(&d.file).is_absolute() {
                                    PathBuf::from(&d.file)
                                } else {
                                    root.join(&d.file)
                                };
                                app.goto_location(&abs, d.line);
                            }
                            let _ = i;
                        }
                    });
            }
        });
}
