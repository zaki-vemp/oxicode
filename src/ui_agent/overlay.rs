//! Full-window floating Agent Overlay inspired by T3 Code and Antigravity.
//!
//! Renders over the live code editor (all layouts) with a dimmed backdrop,
//! rounded elevated frame, and a three-pane layout:
//! - Left inbox sidebar: workspace header, New Thread, search, Pinned / Active / Settled threads
//! - Center stage: thread header, reading-column conversation feed or welcome canvas, floating composer
//! - Right inspector: live Changes (with inline diff preview), Context chips, and Protocol Log

use std::time::SystemTime;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Rect, Sense, Stroke, Vec2,
};

use crate::acp::context::ContextItem;
use crate::acp::options::OptionCategory;
use crate::acp::{
    AgentKind, ChangeStatus, CustomDialog, FileChangeKind, OverlayInspectorTab, ThreadSummary,
};
use crate::app::OxideApp;
use crate::icons::{self, ci};
use crate::theme::{mix, Theme};
use crate::ui_menu;

use super::{
    apply_file_ops, bold, centered_column, composer, conversation_feed, edge_color, ghost_btn,
    hover_t, monogram_badge, notice_banner, open_change_in_diff_view, pending_review_bar,
    pressed_rect, render_inline_diff_preview, semantic_action_btn, status_dot_color, submit_prompt,
    surface_card, tool_icon_btn, with_alpha,
};

const WINDOW_RAD: u8 = 14;
const SIDEBAR_W: f32 = 256.0;
const INSPECTOR_W: f32 = 336.0;
const HEADER_H: f32 = 44.0;

/// Render the floating T3 Code / Antigravity-style Agent window above the code editor.
pub fn show_overlay(app: &mut OxideApp, ctx: &egui::Context) {
    app.agent.ensure_connected();

    let theme = app.theme.clone();
    let screen = ctx.screen_rect();

    // 1. Full-viewport dimmed scrim behind the floating window.
    let scrim_alpha = if theme.dark { 156 } else { 76 };
    egui::Area::new(egui::Id::new("agent-overlay-backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .constrain(false)
        .show(ctx, |ui| {
            let (r, _resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(r, 0.0, Color32::from_black_alpha(scrim_alpha));
        });

    // 2. Floating rounded window inset from the viewport edges.
    let inset_x = if screen.width() < 920.0 { 8.0 } else { 18.0 };
    let inset_y = if screen.height() < 640.0 { 8.0 } else { 16.0 };
    let win_w = (screen.width() - inset_x * 2.0).clamp(360.0, 1680.0);
    let win_h = (screen.height() - inset_y * 2.0).max(320.0);
    let win_rect = Rect::from_center_size(screen.center(), Vec2::new(win_w, win_h));

    let shell_bg = if theme.dark {
        mix(theme.ground(), theme.sidebar, 0.35)
    } else {
        mix(theme.bg, theme.sidebar, 0.6)
    };
    let stage_bg = if theme.dark {
        mix(theme.sidebar, theme.bg, 0.25)
    } else {
        theme.bg
    };
    let divider = if theme.dark {
        with_alpha(theme.text, 0.08)
    } else {
        with_alpha(theme.text, 0.11)
    };
    let shadow = egui::Shadow {
        offset: [0, 16],
        blur: 40,
        spread: 0,
        color: Color32::from_black_alpha(if theme.dark { 150 } else { 52 }),
    };

    let show_sidebar = app.agent.ui.overlay_sidebar_open && win_w >= 760.0;
    let show_inspector = app.agent.ui.overlay_inspector_open && win_w >= 1080.0;

    egui::Area::new(egui::Id::new("agent-overlay-window"))
        .order(egui::Order::Middle)
        .fixed_pos(win_rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            let frame = egui::Frame::NONE
                .fill(stage_bg)
                .corner_radius(CornerRadius::same(WINDOW_RAD))
                .stroke(Stroke::new(1.0_f32, edge_color(&theme)))
                .shadow(shadow)
                .inner_margin(Margin::ZERO);
            frame.show(ui, |ui| {
                let (full_rect, _) = ui.allocate_exact_size(win_rect.size(), Sense::click());
                let p = ui.painter();

                let side_w = if show_sidebar { SIDEBAR_W } else { 0.0 };
                let insp_w = if show_inspector { INSPECTOR_W } else { 0.0 };
                let main_w = (full_rect.width() - side_w - insp_w).max(320.0);

                let side_rect =
                    Rect::from_min_size(full_rect.min, Vec2::new(side_w, full_rect.height()));
                let main_rect = Rect::from_min_size(
                    egui::pos2(side_rect.right(), full_rect.top()),
                    Vec2::new(main_w, full_rect.height()),
                );
                let insp_rect = Rect::from_min_size(
                    egui::pos2(main_rect.right(), full_rect.top()),
                    Vec2::new(insp_w, full_rect.height()),
                );

                // Left & right pane tinted backgrounds matched to window corners.
                if show_sidebar {
                    p.rect_filled(
                        side_rect,
                        CornerRadius {
                            nw: WINDOW_RAD,
                            sw: WINDOW_RAD,
                            ne: 0,
                            se: 0,
                        },
                        shell_bg,
                    );
                    p.line_segment(
                        [
                            egui::pos2(side_rect.right() - 0.5, side_rect.top() + 1.0),
                            egui::pos2(side_rect.right() - 0.5, side_rect.bottom() - 1.0),
                        ],
                        Stroke::new(1.0_f32, divider),
                    );
                }
                if show_inspector {
                    p.rect_filled(
                        insp_rect,
                        CornerRadius {
                            nw: 0,
                            sw: 0,
                            ne: WINDOW_RAD,
                            se: WINDOW_RAD,
                        },
                        shell_bg,
                    );
                    p.line_segment(
                        [
                            egui::pos2(insp_rect.left() + 0.5, insp_rect.top() + 1.0),
                            egui::pos2(insp_rect.left() + 0.5, insp_rect.bottom() - 1.0),
                        ],
                        Stroke::new(1.0_f32, divider),
                    );
                }

                // Pane 1: Inbox Sidebar.
                if show_sidebar {
                    let mut side_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(side_rect.shrink2(Vec2::new(1.0, 1.0)))
                            .id_salt("agent-overlay-sidebar")
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    side_ui.shrink_clip_rect(side_rect);
                    render_sidebar(app, &mut side_ui, &theme, divider);
                }

                // Pane 2: Center Main Stage.
                let mut main_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(main_rect)
                        .id_salt("agent-overlay-main")
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                main_ui.shrink_clip_rect(main_rect);
                render_main_stage(
                    app,
                    &mut main_ui,
                    ctx,
                    &theme,
                    divider,
                    show_sidebar,
                    show_inspector,
                );

                // Pane 3: Right Inspector (Changes / Context / Log).
                if show_inspector {
                    let mut insp_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(insp_rect.shrink2(Vec2::new(1.0, 1.0)))
                            .id_salt("agent-overlay-inspector")
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    insp_ui.shrink_clip_rect(insp_rect);
                    render_inspector(app, &mut insp_ui, ctx, &theme, divider);
                }
            });
        });
}

// ---------- Left Pane: T3 Code Inbox Sidebar ----------

fn render_sidebar(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme, divider: Color32) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let footer_h = 40.0;
    let body_h = (ui.available_height() - footer_h).max(120.0);

    // Top workspace bar.
    let (hdr, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), HEADER_H), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(hdr.left(), hdr.bottom() - 0.5),
            egui::pos2(hdr.right(), hdr.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, divider),
    );
    let project_name = app
        .workspace
        .as_ref()
        .and_then(|w| w.root.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "Workspace".into());
    let branch = app
        .git
        .snapshot
        .as_ref()
        .map(|s| s.branch.clone())
        .unwrap_or_default();

    let mut hdr_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(hdr.shrink2(Vec2::new(10.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    hdr_ui.spacing_mut().item_spacing.x = 7.0;
    let (mark_r, _) = hdr_ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
    hdr_ui
        .painter()
        .rect_filled(mark_r, 6.0, with_alpha(theme.accent, 0.16));
    icons::codicon(
        hdr_ui.painter(),
        mark_r.center(),
        ci::CHAT_SPARKLE,
        13.0,
        theme.accent,
    );
    let label_max = (hdr_ui.available_width() - 28.0).max(40.0);
    let (lr, _) = hdr_ui.allocate_exact_size(Vec2::new(label_max, 28.0), Sense::hover());
    let mut name_job =
        egui::text::LayoutJob::simple_singleline(project_name, bold(12.0), theme.text);
    name_job.wrap = egui::text::TextWrapping::truncate_at_width(label_max);
    let ng = hdr_ui.painter().layout_job(name_job);
    if branch.is_empty() {
        hdr_ui.painter().galley(
            egui::pos2(lr.left(), lr.center().y - ng.size().y / 2.0),
            ng,
            theme.text,
        );
    } else {
        hdr_ui
            .painter()
            .galley(egui::pos2(lr.left(), lr.top()), ng, theme.text);
        let mut br_job =
            egui::text::LayoutJob::simple_singleline(branch, FontId::proportional(10.0), theme.dim);
        br_job.wrap = egui::text::TextWrapping::truncate_at_width(label_max);
        let bg = hdr_ui.painter().layout_job(br_job);
        hdr_ui.painter().galley(
            egui::pos2(lr.left(), lr.bottom() - bg.size().y),
            bg,
            theme.dim,
        );
    }
    hdr_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if tool_icon_btn(
            ui,
            theme,
            "ov-side-hide",
            ci::LAYOUT_SIDEBAR_LEFT_OFF,
            "Hide threads sidebar",
            false,
        )
        .clicked()
        {
            app.agent.ui.overlay_sidebar_open = false;
        }
    });

    // Body area (New Thread + Search + Inbox sections).
    let list_top = ui.cursor().top();
    let list_rect = Rect::from_min_size(
        egui::pos2(ui.max_rect().left(), list_top),
        Vec2::new(ui.available_width(), (body_h - HEADER_H).max(60.0)),
    );
    let mut list_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(list_rect)
            .id_salt("agent-ov-side-body")
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    list_ui.shrink_clip_rect(list_rect);

    let mut do_new_thread = false;
    let mut switch_to: Option<u64> = None;
    let mut toggle_pin: Option<u64> = None;
    let mut toggle_settle: Option<u64> = None;
    let mut delete_id: Option<u64> = None;

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(&mut list_ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 7.0;

            // Primary "+ New thread" button.
            let (nb_r, nb_resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
            let nb_resp = nb_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Start a new thread");
            let ht = hover_t(ui, &nb_resp);
            let nr = pressed_rect(nb_r, &nb_resp);
            ui.painter().rect_filled(
                nr,
                8.0,
                mix(surface_card(theme), theme.accent, 0.08 + 0.08 * ht),
            );
            icons::rect_outline(
                ui.painter(),
                nr,
                mix(edge_color(theme), theme.accent, 0.25 + 0.25 * ht),
                1.0,
                8.0,
            );
            icons::codicon(
                ui.painter(),
                egui::pos2(nr.left() + 14.0, nr.center().y),
                ci::ADD,
                13.0,
                theme.accent,
            );
            ui.painter().text(
                egui::pos2(nr.left() + 28.0, nr.center().y),
                Align2::LEFT_CENTER,
                "New thread",
                bold(11.5),
                theme.text,
            );
            if nb_resp.clicked() {
                do_new_thread = true;
            }

            // Search box.
            ui_menu::dialog_input_style(ui, theme);
            ui.add(
                egui::TextEdit::singleline(&mut app.agent.ui.thread_query)
                    .id(egui::Id::new("agent-ov-thread-search"))
                    .hint_text("Search threads...")
                    .text_color(theme.text)
                    .font(FontId::proportional(11.5))
                    .margin(Margin::symmetric(8, 5))
                    .desired_width(f32::INFINITY),
            );
        });

    let query = app.agent.ui.thread_query.trim().to_ascii_lowercase();
    let summaries = app.agent.thread_summaries();
    let matches_query = |t: &ThreadSummary| {
        query.is_empty()
            || t.title.to_ascii_lowercase().contains(&query)
            || t.agent.name().to_ascii_lowercase().contains(&query)
            || t.model_label
                .as_deref()
                .is_some_and(|m| m.to_ascii_lowercase().contains(&query))
    };

    let pinned: Vec<&ThreadSummary> = summaries
        .iter()
        .filter(|t| t.pinned && !t.settled && matches_query(t))
        .collect();
    let active: Vec<&ThreadSummary> = summaries
        .iter()
        .filter(|t| !t.pinned && !t.settled && matches_query(t))
        .collect();
    let settled: Vec<&ThreadSummary> = summaries
        .iter()
        .filter(|t| t.settled && matches_query(t))
        .collect();

    let scroll_h = (list_ui.available_height() - 2.0).max(40.0);
    egui::ScrollArea::vertical()
        .id_salt("agent-ov-threads-scroll")
        .max_height(scroll_h)
        .auto_shrink([false, false])
        .show(&mut list_ui, |ui| {
            egui::Frame::NONE
                .inner_margin(Margin {
                    left: 8,
                    right: 8,
                    top: 0,
                    bottom: 8,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 3.0;

                    if !pinned.is_empty() {
                        section_heading(ui, theme, "PINNED", pinned.len());
                        for t in pinned {
                            render_thread_card(
                                ui,
                                theme,
                                t,
                                &mut switch_to,
                                &mut toggle_pin,
                                &mut toggle_settle,
                                &mut delete_id,
                            );
                        }
                        ui.add_space(6.0);
                    }

                    section_heading(ui, theme, "WORKING", active.len());
                    for t in active {
                        render_thread_card(
                            ui,
                            theme,
                            t,
                            &mut switch_to,
                            &mut toggle_pin,
                            &mut toggle_settle,
                            &mut delete_id,
                        );
                    }

                    if !settled.is_empty() {
                        ui.add_space(8.0);
                        let (sr, sresp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 22.0),
                            Sense::click(),
                        );
                        let sresp = sresp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        let chev = if app.agent.ui.overlay_settled_open {
                            ci::CHEVRON_DOWN
                        } else {
                            ci::CHEVRON_RIGHT
                        };
                        icons::codicon(
                            ui.painter(),
                            egui::pos2(sr.left() + 8.0, sr.center().y),
                            chev,
                            11.0,
                            theme.dim,
                        );
                        ui.painter().text(
                            egui::pos2(sr.left() + 19.0, sr.center().y),
                            Align2::LEFT_CENTER,
                            format!("SETTLED · {}", settled.len()),
                            bold(9.5),
                            theme.dim,
                        );
                        if sresp.clicked() {
                            app.agent.ui.overlay_settled_open = !app.agent.ui.overlay_settled_open;
                        }
                        if app.agent.ui.overlay_settled_open {
                            for t in settled {
                                render_thread_card(
                                    ui,
                                    theme,
                                    t,
                                    &mut switch_to,
                                    &mut toggle_pin,
                                    &mut toggle_settle,
                                    &mut delete_id,
                                );
                            }
                        }
                    }

                    if !query.is_empty()
                        && summaries.iter().filter(|t| matches_query(t)).count() == 0
                    {
                        ui.add_space(16.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new("No matching threads")
                                    .size(11.5)
                                    .color(theme.dim),
                            );
                        });
                    }
                });
        });

    // Footer bar (status dot + agent + quick actions).
    let foot_rect = Rect::from_min_size(
        egui::pos2(ui.max_rect().left(), ui.max_rect().bottom() - footer_h),
        Vec2::new(ui.available_width(), footer_h),
    );
    ui.painter().line_segment(
        [
            egui::pos2(foot_rect.left(), foot_rect.top() + 0.5),
            egui::pos2(foot_rect.right(), foot_rect.top() + 0.5),
        ],
        Stroke::new(1.0_f32, divider),
    );
    let mut foot_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(foot_rect.shrink2(Vec2::new(10.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let sel_det = app.agent.selected_detected().cloned();
    let avail = sel_det.as_ref().is_some_and(|d| d.available());
    let dot_col = status_dot_color(&app.agent.connection, avail, theme);
    let (dr, _) = foot_ui.allocate_exact_size(Vec2::new(10.0, 10.0), Sense::hover());
    foot_ui.painter().circle_filled(dr.center(), 3.2, dot_col);
    foot_ui.add_space(5.0);
    let badge = sel_det
        .as_ref()
        .map(|d| d.transport.badge())
        .unwrap_or("CLI");
    foot_ui.label(
        egui::RichText::new(format!("{} · {badge}", app.agent.selected_agent().name()))
            .size(11.0)
            .color(theme.dim),
    );
    foot_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 1.0;
        if tool_icon_btn(
            ui,
            theme,
            "ov-settings",
            ci::SETTINGS_GEAR,
            "Agent settings...",
            false,
        )
        .clicked()
        {
            app.agent.ui.settings_open = true;
        }
        if tool_icon_btn(
            ui,
            theme,
            "ov-redetect",
            ci::REFRESH,
            "Redetect CLIs",
            false,
        )
        .clicked()
        {
            app.agent.refresh_detection();
        }
        if tool_icon_btn(ui, theme, "ov-log", ci::TERMINAL, "Protocol log...", false).clicked() {
            app.agent.ui.log_open = true;
        }
    });

    if do_new_thread {
        app.agent.new_thread();
        ui.ctx()
            .memory_mut(|m| m.request_focus(egui::Id::new("agent-composer-input")));
    }
    if let Some(id) = switch_to {
        app.agent.switch_thread(id);
    }
    if let Some(id) = toggle_pin {
        app.agent.toggle_thread_pin(id);
    }
    if let Some(id) = toggle_settle {
        app.agent.toggle_thread_settled(id);
    }
    if let Some(id) = delete_id {
        app.agent.delete_thread(id);
    }
}

fn section_heading(ui: &mut egui::Ui, theme: &Theme, title: &str, count: usize) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
    ui.painter().text(
        egui::pos2(r.left() + 6.0, r.center().y),
        Align2::LEFT_CENTER,
        format!("{title} · {count}"),
        bold(9.5),
        theme.dim,
    );
}

fn render_thread_card(
    ui: &mut egui::Ui,
    theme: &Theme,
    t: &ThreadSummary,
    switch_to: &mut Option<u64>,
    toggle_pin: &mut Option<u64>,
    toggle_settle: &mut Option<u64>,
    delete_id: &mut Option<u64>,
) {
    let card_h = 50.0;
    let (rect, card_resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), card_h), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let card_resp = card_resp.on_hover_cursor(egui::CursorIcon::PointingHand);

    let p = ui.painter();
    if t.is_active {
        p.rect_filled(rect, 8.0, mix(surface_card(theme), theme.accent, 0.08));
        icons::rect_outline(p, rect, with_alpha(theme.accent, 0.28), 1.0, 8.0);
        // Subtle T3 Code accent spine on the active thread.
        let bar = Rect::from_min_size(
            egui::pos2(rect.left() + 2.5, rect.top() + 10.0),
            Vec2::new(2.5, rect.height() - 20.0),
        );
        p.rect_filled(bar, 2.0, theme.accent);
    } else if hovered {
        p.rect_filled(rect, 8.0, with_alpha(theme.text, 0.05));
    }

    // Status dot.
    let dot_c = egui::pos2(rect.left() + 13.0, rect.top() + 16.0);
    if t.is_running {
        let active_window = ui.ctx().input(|i| {
            i.viewport().focused.unwrap_or(true) && !i.viewport().minimized.unwrap_or(false)
        });
        let phase = (ui.ctx().input(|i| i.time) % 1.4) as f32 / 1.4;
        p.circle_stroke(
            dot_c,
            3.0 + phase * 4.0,
            Stroke::new(1.1_f32, with_alpha(theme.warning, (1.0 - phase) * 0.65)),
        );
        p.circle_filled(dot_c, 3.0, theme.warning);
        if active_window {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(66));
        }
    } else if t.is_active {
        p.circle_filled(dot_c, 2.8, theme.accent);
    } else if t.pending_changes > 0 {
        p.circle_filled(dot_c, 2.8, theme.git_added);
    } else {
        p.circle_filled(dot_c, 2.4, with_alpha(theme.dim, 0.55));
    }

    let action_reserve = if hovered { 56.0 } else { 0.0 };
    let title_left = rect.left() + 23.0;
    let title_w = (rect.right() - title_left - 8.0 - action_reserve).max(40.0);
    let mut job = egui::text::LayoutJob::simple_singleline(
        t.title.clone(),
        if t.is_active {
            bold(11.5)
        } else {
            FontId::proportional(11.5)
        },
        if t.settled { theme.dim } else { theme.text },
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(title_w);
    let tg = p.layout_job(job);
    p.galley(
        egui::pos2(title_left, rect.top() + 9.0),
        tg,
        if t.settled { theme.dim } else { theme.text },
    );

    // Bottom metadata row: monogram + model/agent + diff stats + relative time.
    let meta_y = rect.top() + 34.0;
    monogram_badge(
        p,
        egui::pos2(rect.left() + 18.0, meta_y),
        14.0,
        t.agent,
        t.is_active,
        theme,
    );
    let label_text = t.model_label.as_deref().unwrap_or_else(|| t.agent.name());
    let time_str = relative_time(t.updated_at);
    let time_g = p.layout_no_wrap(time_str, FontId::proportional(9.5), theme.dim);
    let time_left = rect.right() - 8.0 - time_g.size().x;
    p.galley(
        egui::pos2(time_left, meta_y - time_g.size().y / 2.0),
        time_g,
        theme.dim,
    );

    let mut diff_reserve = 0.0;
    if t.added_lines > 0 || t.removed_lines > 0 {
        let diff_str = format!("+{} -{}", t.added_lines, t.removed_lines);
        let dg = p.layout_no_wrap(diff_str, FontId::monospace(9.5), theme.git_added);
        diff_reserve = dg.size().x + 8.0;
        let dx = time_left - diff_reserve;
        let add_g = p.layout_no_wrap(
            format!("+{}", t.added_lines),
            FontId::monospace(9.5),
            theme.added_text,
        );
        let aw = add_g.size().x;
        p.galley(
            egui::pos2(dx, meta_y - add_g.size().y / 2.0),
            add_g,
            theme.added_text,
        );
        let rem_g = p.layout_no_wrap(
            format!("-{}", t.removed_lines),
            FontId::monospace(9.5),
            theme.removed_text,
        );
        p.galley(
            egui::pos2(dx + aw + 3.0, meta_y - rem_g.size().y / 2.0),
            rem_g,
            theme.removed_text,
        );
    }

    let meta_left = rect.left() + 29.0;
    let meta_max = (time_left - diff_reserve - meta_left - 6.0).max(20.0);
    let mut mjob = egui::text::LayoutJob::simple_singleline(
        label_text.to_string(),
        FontId::proportional(10.0),
        theme.dim,
    );
    mjob.wrap = egui::text::TextWrapping::truncate_at_width(meta_max);
    let mg = p.layout_job(mjob);
    p.galley(
        egui::pos2(meta_left, meta_y - mg.size().y / 2.0),
        mg,
        theme.dim,
    );

    // Quick hover actions (Pin / Settle / Delete).
    let mut action_hit = false;
    if hovered {
        let btns = [
            (
                ("pin", t.id),
                if t.pinned { ci::PINNED } else { ci::PIN },
                if t.pinned { "Unpin" } else { "Pin" },
                0,
            ),
            (
                ("settle", t.id),
                if t.settled { ci::HISTORY } else { ci::ARCHIVE },
                if t.settled { "Restore" } else { "Settle" },
                1,
            ),
            (("del", t.id), ci::CLOSE, "Delete", 2),
        ];
        for (salt, glyph, tip, idx) in btns {
            let bx = rect.right() - 8.0 - (2 - idx) as f32 * 18.0 - 16.0;
            let br = Rect::from_min_size(egui::pos2(bx, rect.top() + 7.0), Vec2::splat(16.0));
            let bresp = ui
                .interact(br, ui.id().with(("ov-th-act", salt)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tip);
            if bresp.hovered() {
                ui.painter()
                    .rect_filled(br, 4.0, with_alpha(theme.text, 0.12));
            }
            icons::codicon(
                ui.painter(),
                br.center(),
                glyph,
                10.5,
                if bresp.hovered() {
                    if idx == 2 {
                        theme.error
                    } else {
                        theme.text
                    }
                } else {
                    theme.dim
                },
            );
            if bresp.clicked() {
                action_hit = true;
                match idx {
                    0 => *toggle_pin = Some(t.id),
                    1 => *toggle_settle = Some(t.id),
                    _ => *delete_id = Some(t.id),
                }
            }
        }
    }

    if card_resp.clicked() && !action_hit {
        *switch_to = Some(t.id);
    }
}

fn relative_time(ts: SystemTime) -> String {
    let secs = SystemTime::now()
        .duration_since(ts)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if secs < 45 {
        "now".into()
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h", secs / 3600)
    } else {
        format!("{}d", secs / 86_400)
    }
}

// ---------- Center Pane: Main Stage ----------

fn render_main_stage(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    theme: &Theme,
    divider: Color32,
    sidebar_visible: bool,
    inspector_visible: bool,
) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;

    // 1. Header bar.
    let (bar, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), HEADER_H), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(bar.left(), bar.bottom() - 0.5),
            egui::pos2(bar.right(), bar.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, divider),
    );
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar.shrink2(Vec2::new(14.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 6.0;

    if !sidebar_visible
        && tool_icon_btn(
            &mut row,
            theme,
            "ov-side-show",
            ci::LAYOUT_SIDEBAR_LEFT,
            "Show threads sidebar",
            false,
        )
        .clicked()
    {
        app.agent.ui.overlay_sidebar_open = true;
    }

    let pending_count = app.agent.pending_changes_count();
    let (pending_add, pending_rem) = app.agent.pending_diff_totals();
    let has_msgs = !app.agent.messages.is_empty();
    let right_reserve = 26.0 * 4.0 + if pending_count > 0 { 96.0 } else { 12.0 };
    let title_max = (row.available_width() - right_reserve).max(60.0);

    let title_text = app.agent.active_thread_title();
    let title_col = if has_msgs { theme.text } else { theme.dim };
    let mut job = egui::text::LayoutJob::simple_singleline(title_text, bold(12.5), title_col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(title_max.min(340.0));
    let tg = row.painter().layout_job(job);
    let (tr, _) = row.allocate_exact_size(Vec2::new(tg.size().x + 4.0, HEADER_H), Sense::hover());
    row.painter().galley(
        egui::pos2(tr.left(), tr.center().y - tg.size().y / 2.0),
        tg,
        title_col,
    );

    // Subtle model pill next to the thread title when space allows.
    let sel_agent = app.agent.selected_agent();
    let model_name = app
        .agent
        .effective_display(sel_agent, OptionCategory::Model)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| sel_agent.name().into());
    if row.available_width() > right_reserve + 110.0 {
        let mg = row
            .painter()
            .layout_no_wrap(model_name, FontId::proportional(10.5), theme.dim);
        let pill_w = (mg.size().x + 14.0).min(150.0);
        let (pr, _) = row.allocate_exact_size(Vec2::new(pill_w, 20.0), Sense::hover());
        row.painter()
            .rect_filled(pr, 99.0, with_alpha(theme.text, 0.06));
        row.painter()
            .galley(pr.center() - mg.size() / 2.0, mg, theme.dim);
    }

    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        if tool_icon_btn(
            ui,
            theme,
            "ov-close",
            ci::CLOSE,
            "Close Agent Window (Esc)",
            false,
        )
        .clicked()
        {
            app.agent_maximized = false;
        }
        if tool_icon_btn(
            ui,
            theme,
            "ov-restore",
            ci::SCREEN_NORMAL,
            "Back to split view (Ctrl+Shift+L)",
            false,
        )
        .clicked()
        {
            app.agent_maximized = false;
        }
        let insp_glyph = if inspector_visible {
            ci::LAYOUT_SIDEBAR_RIGHT
        } else {
            ci::LAYOUT_SIDEBAR_RIGHT_OFF
        };
        if tool_icon_btn(
            ui,
            theme,
            "ov-insp-toggle",
            insp_glyph,
            "Toggle changes inspector",
            inspector_visible,
        )
        .clicked()
        {
            app.agent.ui.overlay_inspector_open = !app.agent.ui.overlay_inspector_open;
        }
        if has_msgs {
            let active_id = app.agent.active_thread_id();
            let active_pinned = app
                .agent
                .thread_summaries()
                .iter()
                .any(|t| t.id == active_id && t.pinned);
            if tool_icon_btn(
                ui,
                theme,
                "ov-pin-cur",
                if active_pinned { ci::PINNED } else { ci::PIN },
                if active_pinned {
                    "Unpin thread"
                } else {
                    "Pin thread"
                },
                active_pinned,
            )
            .clicked()
            {
                app.agent.toggle_thread_pin(active_id);
            }
        }
        if pending_count > 0 {
            let (cr, cresp) = ui.allocate_exact_size(Vec2::new(82.0, 22.0), Sense::click());
            let cresp = cresp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Review pending file changes");
            ui.painter()
                .rect_filled(cr, 99.0, with_alpha(theme.git_added, 0.14));
            icons::rect_outline(
                ui.painter(),
                cr,
                with_alpha(theme.git_added, 0.35),
                1.0,
                99.0,
            );
            ui.painter().text(
                cr.center(),
                Align2::CENTER_CENTER,
                format!("+{pending_add} -{pending_rem}"),
                FontId::monospace(10.0),
                theme.git_added,
            );
            if cresp.clicked() {
                app.agent.ui.overlay_inspector_open = true;
                app.agent.ui.overlay_tab = OverlayInspectorTab::Changes;
            }
        }
    });

    // 2. Dynamic feed + bottom composer dock.
    let dock_h_id = egui::Id::new("agent-overlay-dock-h");
    let avail = ui.available_rect_before_wrap();
    let est_dock_h = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(dock_h_id))
        .unwrap_or(132.0)
        .clamp(88.0, (avail.height() * 0.56).max(160.0));
    let feed_h = (avail.height() - est_dock_h).max(120.0);
    let feed_rect = Rect::from_min_size(avail.min, Vec2::new(avail.width(), feed_h));
    let dock_rect = Rect::from_min_max(egui::pos2(avail.left(), feed_rect.bottom()), avail.max);

    let mut feed_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(feed_rect)
            .id_salt("agent-overlay-feed"),
    );
    feed_ui.shrink_clip_rect(feed_rect);
    if app.agent.messages.is_empty() {
        overlay_welcome(app, &mut feed_ui, theme);
    } else {
        conversation_feed(app, &mut feed_ui, theme, 10.0, true);
    }

    let mut dock_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(dock_rect)
            .id_salt("agent-overlay-dock")
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    dock_ui.shrink_clip_rect(dock_rect);

    let mut actual_h = 0.0;
    centered_column(&mut dock_ui, true, |ui| {
        let resp = egui::Frame::NONE
            .inner_margin(Margin {
                left: 16,
                right: 16,
                top: 4,
                bottom: 14,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                if app.agent.notice.is_some() {
                    notice_banner(app, ui, theme);
                    ui.add_space(6.0);
                }
                if pending_count > 0 {
                    pending_review_bar(app, ui, theme, 12.0);
                }
                composer::show(app, ui, ctx, theme, 12.0, true, pending_count > 0);
            });
        actual_h = resp.response.rect.height();
    });
    if actual_h > 40.0 {
        ui.ctx().data_mut(|d| d.insert_temp(dock_h_id, actual_h));
    }
}

fn overlay_welcome(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme) {
    let selected = app.agent.selected_agent();
    let detected = app.agent.detected.clone();
    let project_name = app
        .workspace
        .as_ref()
        .and_then(|w| w.root.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "No folder opened".into());
    let branch = app
        .git
        .snapshot
        .as_ref()
        .map(|s| s.branch.clone())
        .filter(|b| !b.is_empty());
    let has_active = app.active.is_some();

    let mut pick_agent: Option<AgentKind> = None;
    let mut chosen_prompt: Option<String> = None;
    let avail_h = ui.available_height();
    let top_pad = (avail_h * 0.14).max(20.0);

    egui::ScrollArea::vertical()
        .id_salt("agent-ov-welcome-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let full_w = ui.available_width();
            let col_w = (full_w - 32.0).clamp(260.0, 620.0);
            let side = ((full_w - col_w) * 0.5).max(0.0);
            ui.add_space(top_pad);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(side);
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Center),
                    |ui| {
                        ui.set_width(col_w);
                        ui.spacing_mut().item_spacing.y = 10.0;

                        // Haloed agent monogram.
                        let (hr, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                        ui.painter()
                            .circle_filled(hr.center(), 30.0, with_alpha(theme.accent, 0.08));
                        ui.painter().circle_stroke(
                            hr.center(),
                            30.0,
                            Stroke::new(1.0_f32, with_alpha(theme.accent, 0.22)),
                        );
                        monogram_badge(ui.painter(), hr.center(), 40.0, selected, true, theme);

                        ui.label(
                            egui::RichText::new("What should we build?")
                                .font(bold(21.0))
                                .color(theme.text),
                        );

                        let sub_text = match branch {
                            Some(ref b) => format!("{project_name} · {b}"),
                            None => project_name.clone(),
                        };
                        ui.label(
                            egui::RichText::new(sub_text)
                                .font(FontId::proportional(12.0))
                                .color(theme.dim),
                        );

                        ui.add_space(4.0);

                        // One-click agent switcher pills (centered when fitting on one row).
                        let pill_widths: Vec<f32> = detected
                            .iter()
                            .map(|det| {
                                let g = ui.painter().layout_no_wrap(
                                    det.kind.name().to_string(),
                                    FontId::proportional(11.0),
                                    theme.text,
                                );
                                10.0 + 16.0 + 6.0 + g.size().x + 12.0
                            })
                            .collect();
                        let row_gap = 6.0;
                        let total_pw: f32 = pill_widths.iter().sum::<f32>()
                            + row_gap * pill_widths.len().saturating_sub(1) as f32;
                        let pill_pad = ((ui.available_width() - total_pw) * 0.5).max(0.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(row_gap, 6.0);
                            if total_pw <= col_w && pill_pad > 0.0 {
                                ui.add_space(pill_pad);
                            }
                            for (det, pw) in detected.iter().zip(pill_widths.iter().copied()) {
                                let is_sel = det.kind == selected;
                                let text = det.kind.name();
                                let (pr, presp) =
                                    ui.allocate_exact_size(Vec2::new(pw, 28.0), Sense::click());
                                let presp = presp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(if det.available() {
                                        format!("{} · {}", det.kind.vendor(), det.transport.badge())
                                    } else {
                                        format!("{} · Not installed", det.kind.name())
                                    });
                                let ht = hover_t(ui, &presp);
                                let bg = if is_sel {
                                    with_alpha(theme.accent, 0.14)
                                } else {
                                    with_alpha(theme.text, 0.04 + 0.04 * ht)
                                };
                                let border = if is_sel {
                                    with_alpha(theme.accent, 0.48)
                                } else {
                                    edge_color(theme)
                                };
                                ui.painter().rect_filled(pr, 99.0, bg);
                                icons::rect_outline(ui.painter(), pr, border, 1.0, 99.0);
                                let dot = if det.available() {
                                    theme.git_added
                                } else {
                                    with_alpha(theme.dim, 0.5)
                                };
                                ui.painter()
                                    .circle_filled(egui::pos2(pr.left() + 10.0, pr.center().y), 2.8, dot);
                                ui.painter().text(
                                    egui::pos2(pr.left() + 19.0, pr.center().y),
                                    Align2::LEFT_CENTER,
                                    text,
                                    if is_sel {
                                        bold(11.0)
                                    } else {
                                        FontId::proportional(11.0)
                                    },
                                    if is_sel { theme.accent } else { theme.text },
                                );
                                if presp.clicked() {
                                    pick_agent = Some(det.kind);
                                }
                            }
                        });

                        ui.add_space(10.0);

                        // 2x2 starter prompt cards.
                        let cards: [(char, &str, &str, &str); 4] = [
                            (
                                ci::REPO,
                                "Explain architecture",
                                "Map modules, entry points & data flow",
                                "Explain the architecture of this repository, its main entry points, and how state flows between modules.",
                            ),
                            (
                                ci::DIFF,
                                "Review current changes",
                                "Inspect git diff for bugs & edge cases",
                                "Review my current uncommitted git changes and highlight any bugs, regressions, or simplifications.",
                            ),
                            (
                                ci::BUG,
                                "Audit active file",
                                if has_active {
                                    "Find bugs or risky paths in the open tab"
                                } else {
                                    "Spot edge cases & error handling gaps"
                                },
                                if has_active {
                                    "Audit the active file for bugs, unhandled edge cases, and simpler ways to express the logic."
                                } else {
                                    "Inspect the core modules in this repository for subtle bugs, panics, or missing error handling."
                                },
                            ),
                            (
                                ci::LIST_TREE,
                                "Draft a plan",
                                "Break a feature down step by step",
                                "Help me plan the smallest clean implementation for a new feature in this codebase. Ask what I want to build.",
                            ),
                        ];

                        let two_cols = col_w >= 460.0;
                        let gap = 10.0;
                        let card_w = if two_cols {
                            (col_w - gap) * 0.5
                        } else {
                            col_w
                        };

                        for chunk in cards.chunks(if two_cols { 2 } else { 1 }) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for &(glyph, title, desc, prompt) in chunk {
                                    let (cr, cresp) = ui.allocate_exact_size(
                                        Vec2::new(card_w, 64.0),
                                        Sense::click(),
                                    );
                                    let cresp =
                                        cresp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    let ht = hover_t(ui, &cresp);
                                    let r = pressed_rect(cr, &cresp);
                                    ui.painter().rect_filled(
                                        r,
                                        10.0,
                                        mix(surface_card(theme), theme.accent, 0.05 * ht),
                                    );
                                    icons::rect_outline(
                                        ui.painter(),
                                        r,
                                        mix(edge_color(theme), theme.accent, 0.35 * ht),
                                        1.0,
                                        10.0,
                                    );
                                    let icon_r = Rect::from_min_size(
                                        egui::pos2(r.left() + 12.0, r.top() + 12.0),
                                        Vec2::splat(24.0),
                                    );
                                    ui.painter().rect_filled(
                                        icon_r,
                                        6.0,
                                        with_alpha(theme.accent, 0.12),
                                    );
                                    icons::codicon(
                                        ui.painter(),
                                        icon_r.center(),
                                        glyph,
                                        12.5,
                                        theme.accent,
                                    );
                                    ui.painter().text(
                                        egui::pos2(icon_r.right() + 10.0, r.top() + 18.0),
                                        Align2::LEFT_TOP,
                                        title,
                                        bold(11.5),
                                        theme.text,
                                    );
                                    let mut dj = egui::text::LayoutJob::simple_singleline(
                                        desc.to_string(),
                                        FontId::proportional(10.5),
                                        theme.dim,
                                    );
                                    dj.wrap = egui::text::TextWrapping::truncate_at_width(
                                        (r.right() - icon_r.right() - 20.0).max(40.0),
                                    );
                                    let dg = ui.painter().layout_job(dj);
                                    ui.painter().galley(
                                        egui::pos2(icon_r.right() + 10.0, r.top() + 36.0),
                                        dg,
                                        theme.dim,
                                    );
                                    if cresp.clicked() {
                                        chosen_prompt = Some(prompt.to_string());
                                    }
                                }
                            });
                        }
                    },
                );
            });
        });

    if let Some(kind) = pick_agent {
        app.agent.select_agent(kind);
        app.save_config();
    }
    if let Some(prompt) = chosen_prompt {
        submit_prompt(app, prompt);
    }
}

// ---------- Right Pane: Changes / Context / Log Inspector ----------

fn render_inspector(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    theme: &Theme,
    divider: Color32,
) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;

    // Header segmented tab bar.
    let (hdr, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), HEADER_H), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(hdr.left(), hdr.bottom() - 0.5),
            egui::pos2(hdr.right(), hdr.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, divider),
    );
    let pending_n = app.agent.pending_changes_count();
    let ctx_n = app.agent.context.len();
    let tabs = [
        (OverlayInspectorTab::Changes, "Changes", pending_n),
        (OverlayInspectorTab::Context, "Context", ctx_n),
        (OverlayInspectorTab::Log, "Log", 0),
    ];
    let track = hdr.shrink2(Vec2::new(10.0, 8.0));
    ui.painter()
        .rect_filled(track, 8.0, with_alpha(theme.text, 0.05));
    let seg_w = (track.width() - 4.0) / tabs.len() as f32;
    for (i, (tab, label, badge)) in tabs.into_iter().enumerate() {
        let r = Rect::from_min_size(
            egui::pos2(track.left() + 2.0 + i as f32 * seg_w, track.top() + 2.0),
            Vec2::new(seg_w, track.height() - 4.0),
        );
        let resp = ui
            .interact(r, ui.id().with(("ov-insp-tab", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let active = app.agent.ui.overlay_tab == tab;
        if active {
            ui.painter().rect_filled(r, 6.0, surface_card(theme));
            icons::rect_outline(ui.painter(), r, edge_color(theme), 1.0, 6.0);
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(r, 6.0, with_alpha(theme.text, 0.04));
        }
        let text = if badge > 0 {
            format!("{label} {badge}")
        } else {
            label.to_string()
        };
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            text,
            if active {
                bold(11.0)
            } else {
                FontId::proportional(11.0)
            },
            if active { theme.text } else { theme.dim },
        );
        if resp.clicked() {
            app.agent.ui.overlay_tab = tab;
        }
    }

    let body_rect = Rect::from_min_max(
        egui::pos2(ui.max_rect().left(), hdr.bottom()),
        ui.max_rect().max,
    );
    let mut body_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(body_rect)
            .id_salt("agent-ov-insp-body")
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    body_ui.shrink_clip_rect(body_rect);

    match app.agent.ui.overlay_tab {
        OverlayInspectorTab::Changes => render_changes_tab(app, &mut body_ui, theme),
        OverlayInspectorTab::Context => render_context_tab(app, &mut body_ui, ctx, theme),
        OverlayInspectorTab::Log => render_log_tab(app, &mut body_ui, theme),
    }
}

fn render_changes_tab(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme) {
    if app.agent.changes.is_empty() {
        ui.add_space(48.0);
        ui.vertical_centered(|ui| {
            let (ir, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
            icons::codicon(
                ui.painter(),
                ir.center(),
                ci::DIFF,
                22.0,
                with_alpha(theme.dim, 0.6),
            );
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("No file changes yet")
                    .font(bold(12.0))
                    .color(theme.text),
            );
            ui.add_space(3.0);
            ui.label(
                egui::RichText::new("Agent edits show up here\nwith live inline diffs.")
                    .size(11.0)
                    .color(theme.dim),
            );
        });
        return;
    }

    let pending_n = app.agent.pending_changes_count();
    let (add_t, rem_t) = app.agent.pending_diff_totals();
    let mut do_accept_all = false;
    let mut do_reject_all = false;
    let mut accept_id: Option<u64> = None;
    let mut reject_id: Option<u64> = None;
    let mut open_diff_id: Option<u64> = None;

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    egui::RichText::new(format!("{} files", app.agent.changes.len()))
                        .font(bold(11.5))
                        .color(theme.text),
                );
                if add_t > 0 || rem_t > 0 {
                    ui.label(
                        egui::RichText::new(format!("+{add_t}"))
                            .font(FontId::monospace(10.5))
                            .color(theme.added_text),
                    );
                    ui.label(
                        egui::RichText::new(format!("-{rem_t}"))
                            .font(FontId::monospace(10.5))
                            .color(theme.removed_text),
                    );
                }
                if pending_n > 0 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if semantic_action_btn(
                            ui,
                            theme,
                            6.0,
                            ci::CHECK,
                            "Accept",
                            theme.git_added,
                            true,
                        )
                        .clicked()
                        {
                            do_accept_all = true;
                        }
                        if ghost_btn(ui, theme, "Reject").clicked() {
                            do_reject_all = true;
                        }
                    });
                }
            });
        });

    let valid_sel = app
        .agent
        .ui
        .selected_change_id
        .filter(|id| app.agent.changes.iter().any(|c| c.id == *id));
    let selected_id = valid_sel.or_else(|| app.agent.changes.first().map(|c| c.id));
    app.agent.ui.selected_change_id = selected_id;

    let mut select_id: Option<u64> = None;
    let changes_snapshot = app.agent.changes.clone();
    egui::ScrollArea::vertical()
        .id_salt("agent-ov-changes-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(Margin {
                    left: 8,
                    right: 8,
                    top: 0,
                    bottom: 10,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 6.0;

                    for ch in &changes_snapshot {
                        let is_sel = selected_id == Some(ch.id);
                        let (badge, badge_col) = match ch.kind {
                            FileChangeKind::Created => ("NEW", theme.added_text),
                            FileChangeKind::Deleted => ("DEL", theme.removed_text),
                            FileChangeKind::Modified => ("MOD", theme.warning),
                        };
                        let border_c = if is_sel {
                            with_alpha(theme.accent, 0.45)
                        } else {
                            edge_color(theme)
                        };
                        egui::Frame::NONE
                            .fill(surface_card(theme))
                            .corner_radius(CornerRadius::same(8))
                            .stroke(Stroke::new(1.0_f32, border_c))
                            .inner_margin(Margin::ZERO)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let (rr, rresp) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 32.0),
                                    Sense::click(),
                                );
                                let rresp = rresp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                let ir = Rect::from_center_size(
                                    egui::pos2(rr.left() + 14.0, rr.center().y),
                                    Vec2::splat(13.0),
                                );
                                icons::draw_file_icon(ui.painter(), ir, &ch.rel_path);
                                let right_x = rr.right() - 8.0;
                                let stats = format!("+{} -{}", ch.added_lines, ch.removed_lines);
                                let sg = ui.painter().layout_no_wrap(
                                    stats,
                                    FontId::monospace(9.5),
                                    theme.dim,
                                );
                                let sw = sg.size().x;
                                ui.painter().galley(
                                    egui::pos2(right_x - sw, rr.center().y - sg.size().y / 2.0),
                                    sg,
                                    theme.dim,
                                );
                                let bx = right_x - sw - 34.0;
                                let br = Rect::from_center_size(
                                    egui::pos2(bx + 12.0, rr.center().y),
                                    Vec2::new(26.0, 15.0),
                                );
                                ui.painter()
                                    .rect_filled(br, 4.0, with_alpha(badge_col, 0.16));
                                ui.painter().text(
                                    br.center(),
                                    Align2::CENTER_CENTER,
                                    badge,
                                    bold(8.5),
                                    badge_col,
                                );
                                let name_w = (bx - ir.right() - 10.0).max(40.0);
                                let mut job = egui::text::LayoutJob::simple_singleline(
                                    ch.rel_path.clone(),
                                    if is_sel {
                                        bold(11.0)
                                    } else {
                                        FontId::proportional(11.0)
                                    },
                                    theme.text,
                                );
                                job.wrap = egui::text::TextWrapping::truncate_at_width(name_w);
                                let ng = ui.painter().layout_job(job);
                                ui.painter().galley(
                                    egui::pos2(ir.right() + 7.0, rr.center().y - ng.size().y / 2.0),
                                    ng,
                                    theme.text,
                                );
                                if rresp.clicked() {
                                    select_id = Some(ch.id);
                                }

                                if is_sel {
                                    ui.painter().line_segment(
                                        [
                                            egui::pos2(rr.left() + 1.0, rr.bottom()),
                                            egui::pos2(rr.right() - 1.0, rr.bottom()),
                                        ],
                                        Stroke::new(1.0_f32, edge_color(theme)),
                                    );
                                    egui::ScrollArea::horizontal()
                                        .id_salt(("ov-diff-h", ch.id))
                                        .show(ui, |ui| {
                                            render_inline_diff_preview(
                                                ui,
                                                theme,
                                                ch,
                                                true,
                                                &mut open_diff_id,
                                            );
                                        });
                                    egui::Frame::NONE
                                        .inner_margin(Margin::symmetric(8, 6))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 5.0;
                                                if ch.status == ChangeStatus::Pending {
                                                    if semantic_action_btn(
                                                        ui,
                                                        theme,
                                                        6.0,
                                                        ci::CHECK,
                                                        "Accept",
                                                        theme.git_added,
                                                        true,
                                                    )
                                                    .clicked()
                                                    {
                                                        accept_id = Some(ch.id);
                                                    }
                                                    if semantic_action_btn(
                                                        ui,
                                                        theme,
                                                        6.0,
                                                        ci::DISCARD,
                                                        "Reject",
                                                        theme.error,
                                                        false,
                                                    )
                                                    .clicked()
                                                    {
                                                        reject_id = Some(ch.id);
                                                    }
                                                } else {
                                                    let st = match ch.status {
                                                        ChangeStatus::Accepted => "Accepted",
                                                        ChangeStatus::Rejected => "Reverted",
                                                        ChangeStatus::Pending => "",
                                                    };
                                                    ui.label(
                                                        egui::RichText::new(st)
                                                            .size(10.5)
                                                            .color(theme.dim),
                                                    );
                                                }
                                                if semantic_action_btn(
                                                    ui,
                                                    theme,
                                                    6.0,
                                                    ci::DIFF,
                                                    "Open diff",
                                                    theme.dim,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    open_diff_id = Some(ch.id);
                                                }
                                            });
                                        });
                                }
                            });
                    }
                });
        });

    if let Some(id) = select_id {
        app.agent.ui.selected_change_id = Some(id);
    }
    if do_accept_all {
        let ops = app.agent.accept_all();
        let n = ops.len();
        apply_file_ops(app, ops);
        app.status(format!("Accepted {n} agent file change(s)"));
    }
    if do_reject_all {
        let ops = app.agent.reject_all();
        let n = ops.len();
        apply_file_ops(app, ops);
        app.status(format!("Reverted {n} agent file change(s)"));
    }
    if let Some(cid) = accept_id {
        if let Some(op) = app.agent.accept_change(cid) {
            let rel = op.rel_path.clone();
            apply_file_ops(app, vec![op]);
            app.status(format!("Accepted changes to {rel}"));
        }
    }
    if let Some(cid) = reject_id {
        if let Some(op) = app.agent.reject_change(cid) {
            let rel = op.rel_path.clone();
            apply_file_ops(app, vec![op]);
            app.status(format!("Reverted changes to {rel}"));
        }
    }
    if let Some(cid) = open_diff_id {
        app.agent_maximized = false;
        open_change_in_diff_view(app, cid);
    }
}

fn render_context_tab(app: &mut OxideApp, ui: &mut egui::Ui, ctx: &egui::Context, theme: &Theme) {
    let has_active = app.active.is_some();
    let sel = composer::editor_selection(app, ctx);
    let mut remove_idx: Option<usize> = None;

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                if has_active
                    && semantic_action_btn(
                        ui,
                        theme,
                        6.0,
                        ci::FILE_CODE,
                        "Active file",
                        theme.dim,
                        false,
                    )
                    .clicked()
                {
                    if let Some(path) = app.active.clone() {
                        let rel = app
                            .workspace
                            .as_ref()
                            .map(|w| w.rel_path(&path))
                            .unwrap_or_else(|| {
                                path.file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default()
                            });
                        app.agent.context.push(ContextItem::File { path, rel });
                    }
                }
                if let Some(sel_item) = sel {
                    if semantic_action_btn(
                        ui,
                        theme,
                        6.0,
                        ci::EDIT_CODE,
                        "Selection",
                        theme.dim,
                        false,
                    )
                    .clicked()
                    {
                        app.agent.context.push(sel_item);
                    }
                }
                if semantic_action_btn(ui, theme, 6.0, ci::COMMENT, "Add note", theme.dim, false)
                    .clicked()
                {
                    app.agent.ui.custom_dialog = Some(CustomDialog::default());
                    app.agent.ui.open_popup = None;
                }
            });

            if app.agent.context.is_empty() {
                ui.add_space(28.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new("No attached context")
                            .font(bold(12.0))
                            .color(theme.text),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new(
                            "Attach files, selections, or notes\nfor the next prompt.",
                        )
                        .size(11.0)
                        .color(theme.dim),
                    );
                });
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("agent-ov-ctx-scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 5.0;
                        for (i, item) in app.agent.context.iter().enumerate() {
                            egui::Frame::NONE
                                .fill(surface_card(theme))
                                .corner_radius(CornerRadius::same(7))
                                .stroke(Stroke::new(1.0_f32, edge_color(theme)))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.set_width(ui.available_width());
                                        icons::codicon(
                                            ui.painter(),
                                            ui.cursor().left_top() + Vec2::new(7.0, 8.0),
                                            item.glyph(),
                                            12.0,
                                            theme.accent,
                                        );
                                        ui.add_space(18.0);
                                        let label_w = (ui.available_width() - 24.0).max(40.0);
                                        let mut job = egui::text::LayoutJob::simple_singleline(
                                            item.label(),
                                            FontId::proportional(11.0),
                                            theme.text,
                                        );
                                        job.wrap =
                                            egui::text::TextWrapping::truncate_at_width(label_w);
                                        let g = ui.painter().layout_job(job);
                                        let (lr, _) = ui.allocate_exact_size(
                                            Vec2::new(label_w, 16.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().galley(lr.min, g, theme.text);
                                        let (cr, cresp) = ui
                                            .allocate_exact_size(Vec2::splat(16.0), Sense::click());
                                        let cresp =
                                            cresp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                        icons::codicon(
                                            ui.painter(),
                                            cr.center(),
                                            ci::CLOSE,
                                            10.5,
                                            if cresp.hovered() {
                                                theme.text
                                            } else {
                                                theme.dim
                                            },
                                        );
                                        if cresp.clicked() {
                                            remove_idx = Some(i);
                                        }
                                    });
                                });
                        }
                    });
            }
        });

    if let Some(i) = remove_idx {
        if i < app.agent.context.len() {
            app.agent.context.remove(i);
        }
    }
}

fn render_log_tab(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme) {
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("{} lines", app.agent.logs.len()))
                        .size(11.0)
                        .color(theme.dim),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if semantic_action_btn(
                        ui,
                        theme,
                        6.0,
                        ci::OPEN_PREVIEW,
                        "Full log",
                        theme.dim,
                        false,
                    )
                    .clicked()
                    {
                        app.agent.ui.log_open = true;
                        app.agent.ui.open_popup = None;
                    }
                    if semantic_action_btn(ui, theme, 6.0, ci::CLEAR_ALL, "Clear", theme.dim, false)
                        .clicked()
                    {
                        app.agent.logs.clear();
                    }
                });
            });
            ui.add_space(6.0);
            if app.agent.logs.is_empty() {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new("Protocol log is empty")
                            .size(11.5)
                            .color(theme.dim),
                    );
                });
            } else {
                let start = app.agent.logs.len().saturating_sub(160);
                egui::ScrollArea::vertical()
                    .id_salt("agent-ov-log-scroll")
                    .stick_to_bottom(true)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for line in app.agent.logs.iter().skip(start) {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(line)
                                        .font(FontId::monospace(10.0))
                                        .color(theme.dim),
                                )
                                .wrap(),
                            );
                        }
                    });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeKind;

    #[test]
    fn overlay_renders_welcome_and_demo_conversation_across_sizes_and_themes() {
        let ctx = egui::Context::default();
        let mut app = OxideApp::empty(&ctx);
        app.agent_open = true;
        app.agent_maximized = true;

        for theme_kind in [ThemeKind::DarkModern, ThemeKind::LightModern] {
            app.theme_kind = theme_kind;
            app.theme = theme_kind.colors();
            for (w, h) in [(1360.0_f32, 840.0_f32), (820.0, 600.0)] {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(w, h))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    show_overlay(&mut app, ctx);
                });
            }
        }

        // Now populate a conversation with changes and test all 3 inspector tabs.
        app.agent.seed_demo_conversation();
        app.theme_kind = ThemeKind::DarkModern;
        app.theme = app.theme_kind.colors();
        for tab in [
            OverlayInspectorTab::Changes,
            OverlayInspectorTab::Context,
            OverlayInspectorTab::Log,
        ] {
            app.agent.ui.overlay_tab = tab;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(1360.0, 840.0),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                show_overlay(&mut app, ctx);
            });
        }
    }
}
