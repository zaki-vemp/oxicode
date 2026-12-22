//! Native right-side ACP Agent Chat & Harness panel.
//!
//! Renders inside Horizon's Right Live Inspector as the `Agent` tab, and as a
//! dedicated right-side panel/island in Classic and Studio layouts. Supports:
//! - Switching between Claude, Antigravity, Codex, OpenCode, and Devin CLI
//! - Real model, reasoning effort, and execution mode selection per agent
//! - Structured context attachments (files, editor selection, pasted text, notes)
//! - Live streaming Thinking blocks, Tool Calls, Plans, and Permission prompts
//! - Inline file change diff cards with per-file and bulk Accept / Reject
//! - Modal dialogs for custom context, agent settings, and protocol log

mod composer;
mod dialogs;

pub use dialogs::show_dialogs;

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Rect, Response, Sense, Stroke, Vec2,
};

use crate::acp::options::OptionCategory;
use crate::acp::{
    AgentKind, AppliedFileOp, ChangeStatus, ComposerPopup, ConnectionState, FileChange,
    FileChangeKind, MessageRole, ToolStatus, TurnPart,
};
use crate::app::OxideApp;
use crate::diff::DiffTag;
use crate::git::GitDiff;
use crate::highlight::{tokenize_line, Tok};
use crate::icons::{self, ci};
use crate::languages::Language;
use crate::theme::{mix, Theme};
use crate::ui_menu;

pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("bold".into()))
}

pub(super) fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

pub(super) fn on_accent(theme: &Theme) -> Color32 {
    let lum = theme.accent.r() as u16 * 3 + theme.accent.g() as u16 * 6 + theme.accent.b() as u16;
    if lum > 1580 {
        Color32::from_rgb(16, 16, 18)
    } else {
        Color32::WHITE
    }
}

pub(super) fn hover_t(ui: &egui::Ui, resp: &Response) -> f32 {
    ui.ctx()
        .animate_bool_with_time(resp.id.with("ag-hover"), resp.hovered(), 0.12)
}

pub(super) fn pressed_rect(rect: Rect, resp: &Response) -> Rect {
    if resp.is_pointer_button_down_on() {
        rect.shrink(0.8)
    } else {
        rect
    }
}

pub(super) fn radius(app: &OxideApp) -> f32 {
    if app.layout.is_elevated() {
        10.0
    } else {
        6.0
    }
}

pub(super) fn surface_card(theme: &Theme) -> Color32 {
    if theme.dark {
        mix(theme.sidebar, theme.raised(), 0.52)
    } else {
        theme.bg
    }
}

pub(super) fn surface_subtle(theme: &Theme) -> Color32 {
    if theme.dark {
        mix(theme.sidebar, theme.ground(), 0.42)
    } else {
        mix(theme.sidebar, theme.text, 0.035)
    }
}

pub(super) fn edge_color(theme: &Theme) -> Color32 {
    if theme.dark {
        with_alpha(theme.text, 0.10)
    } else {
        with_alpha(theme.text, 0.13)
    }
}

pub(super) fn status_dot_color(conn: &ConnectionState, available: bool, theme: &Theme) -> Color32 {
    match conn {
        ConnectionState::Ready { .. } => theme.git_added,
        ConnectionState::Connecting | ConnectionState::Running => theme.warning,
        ConnectionState::Error(_) | ConnectionState::NotInstalled => theme.error,
        ConnectionState::Idle => {
            if available {
                theme.git_added
            } else {
                theme.error
            }
        }
    }
}

pub(super) fn monogram_badge(
    p: &egui::Painter,
    center: egui::Pos2,
    size: f32,
    kind: AgentKind,
    active: bool,
    theme: &Theme,
) {
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    let rad = (size * 0.28).clamp(3.5, 9.0);
    let bg = if active {
        with_alpha(theme.accent, 0.18)
    } else {
        with_alpha(theme.text, 0.08)
    };
    let fg = if active { theme.accent } else { theme.text };
    p.rect_filled(rect, rad, bg);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        kind.short_badge(),
        FontId::monospace((size * 0.44).clamp(7.5, 13.0)),
        fg,
    );
}

/// Render the standalone right-side Agent panel in Classic and Studio layouts.
pub fn show_side_panel(app: &mut OxideApp, ctx: &egui::Context) {
    let studio = app.layout.is_studio();
    if !studio && !app.agent_open {
        return;
    }
    let theme = app.theme.clone();
    let max_w = (ctx.screen_rect().width() * 0.48).max(360.0);
    let default_w = if ctx.screen_rect().width() < 1200.0 {
        336.0
    } else {
        380.0
    };
    let frame = if studio {
        crate::studio::island(
            &theme,
            theme.sidebar,
            Margin {
                left: crate::studio::GAP,
                right: crate::studio::EDGE,
                top: 0,
                bottom: crate::studio::EDGE,
            },
        )
    } else {
        egui::Frame::side_top_panel(&ctx.style())
            .fill(theme.sidebar)
            .inner_margin(Margin::ZERO)
            .stroke(Stroke::new(1.0_f32, theme.border))
    };

    let open = app.agent_open;
    let panel = egui::SidePanel::right("oxide_agent_panel")
        .resizable(true)
        .default_width(default_w)
        .min_width(290.0)
        .max_width(max_w)
        .show_separator_line(!studio)
        .frame(frame);

    if studio {
        let fade = crate::studio::entrance(app, ctx, 0.14);
        panel.show_animated(ctx, open, |ui| {
            ui.multiply_opacity(fade);
            show_contents(app, ui, &theme, true);
        });
    } else {
        panel.show(ctx, |ui| {
            show_contents(app, ui, &theme, true);
        });
    }
}

/// Render the Agent harness maximized across the entire editor workspace.
pub fn show_maximized(app: &mut OxideApp, ctx: &egui::Context) {
    let theme = app.theme.clone();
    let horizon = app.layout.is_horizon();
    let studio = app.layout.is_studio();
    let frame = if horizon {
        crate::horizon::plane_frame(
            &theme,
            theme.sidebar,
            Margin {
                left: crate::horizon::OUTER,
                right: crate::horizon::OUTER,
                top: 0,
                bottom: 0,
            },
        )
    } else if studio {
        crate::studio::island(
            &theme,
            theme.sidebar,
            Margin {
                left: crate::studio::EDGE,
                right: crate::studio::EDGE,
                top: 0,
                bottom: crate::studio::EDGE,
            },
        )
    } else {
        egui::Frame::central_panel(&ctx.style())
            .fill(theme.sidebar)
            .inner_margin(Margin::ZERO)
    };

    egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
        if horizon {
            let outer_top = ui.max_rect();
            crate::horizon::paint_top_highlight(
                ui.painter(),
                outer_top,
                &theme,
                crate::horizon::RADIUS as f32,
            );
        }
        show_contents_mode(app, ui, &theme, !horizon, true);
    });
}

/// Render the Agent harness body inside a docked right-side container.
pub fn show_contents(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme, show_close: bool) {
    show_contents_mode(app, ui, theme, show_close, false);
}

fn show_contents_mode(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    theme: &Theme,
    show_close: bool,
    maximized: bool,
) {
    // Auto-connect the selected ACP agent once so model/effort/mode lists populate.
    app.agent.ensure_connected();

    let rad = radius(app);
    ui.spacing_mut().item_spacing = Vec2::ZERO;

    // 1. Minimal 34px header bar.
    header_bar(app, ui, theme, show_close, maximized);

    // 2. Measure the bottom dock stack dynamically via previous-frame temp height
    //    so auto-growing input, wrapping context chips, notice banners, and the
    //    pending review bar never clip or leave dead vertical gaps.
    let dock_h_id = egui::Id::new(("agent-dock-h", maximized));
    let avail = ui.available_rect_before_wrap();
    let est_dock_h = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(dock_h_id))
        .unwrap_or(if maximized { 126.0 } else { 112.0 })
        .clamp(80.0, (avail.height() * 0.62).max(160.0));
    let feed_h = (avail.height() - est_dock_h).max(110.0);
    let feed_rect = Rect::from_min_size(avail.min, Vec2::new(avail.width(), feed_h));
    let dock_rect = Rect::from_min_max(egui::pos2(avail.left(), feed_rect.bottom()), avail.max);

    // 3. Conversation timeline or calm centered empty state.
    let mut feed_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(feed_rect)
            .id_salt(("agent-feed-area", maximized)),
    );
    feed_ui.shrink_clip_rect(feed_rect);
    conversation_feed(app, &mut feed_ui, theme, rad, maximized);

    // 4. Bottom dock: natural top-to-bottom order (notice -> review bar -> composer).
    let mut dock_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(dock_rect)
            .id_salt(("agent-dock-area", maximized))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    dock_ui.shrink_clip_rect(dock_rect);

    let pending_count = app.agent.pending_changes_count();
    let mut actual_h = 0.0;
    centered_column(&mut dock_ui, maximized, |ui| {
        let side_pad = if maximized { 14 } else { 10 };
        let resp = egui::Frame::NONE
            .inner_margin(Margin {
                left: side_pad,
                right: side_pad,
                top: 4,
                bottom: 10,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;

                if app.agent.notice.is_some() {
                    notice_banner(app, ui, theme);
                    ui.add_space(6.0);
                }
                if pending_count > 0 {
                    pending_review_bar(app, ui, theme, rad);
                }
                let ctx = ui.ctx().clone();
                composer::show(app, ui, &ctx, theme, rad, maximized, pending_count > 0);
            });
        actual_h = resp.response.rect.height();
    });

    if (actual_h - est_dock_h).abs() > 1.5 && actual_h > 40.0 {
        ui.ctx().data_mut(|d| d.insert_temp(dock_h_id, actual_h));
        ui.ctx().request_repaint();
    } else if actual_h > 40.0 {
        ui.ctx().data_mut(|d| d.insert_temp(dock_h_id, actual_h));
    }

    if app.agent.is_busy() || app.agent.options_loading(app.agent.selected_agent()) {
        let (focused, minimized) = ui.ctx().input(|i| {
            (
                i.viewport().focused.unwrap_or(true),
                i.viewport().minimized.unwrap_or(false),
            )
        });
        if !minimized {
            let delay = if focused { 100 } else { 250 };
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(delay));
        }
    }
}

/// Center content in a comfortable 820px reading column when maximized.
pub(super) fn centered_column(
    ui: &mut egui::Ui,
    maximized: bool,
    body: impl FnOnce(&mut egui::Ui),
) {
    if !maximized {
        body(ui);
        return;
    }
    let avail = ui.available_width();
    let col_w = avail.min(820.0);
    let side = ((avail - col_w) * 0.5).max(0.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        if side > 0.0 {
            ui.add_space(side);
        }
        ui.allocate_ui_with_layout(
            Vec2::new(col_w, ui.available_height()),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(col_w);
                body(ui);
            },
        );
    });
}

// ---------- Header Bar (34px) ----------

fn header_bar(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    theme: &Theme,
    show_close: bool,
    maximized: bool,
) {
    let bar_h = 34.0;
    let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), bar_h), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(bar.left(), bar.bottom() - 0.5),
            egui::pos2(bar.right(), bar.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, with_alpha(theme.text, 0.07)),
    );

    let pad_x = if maximized { 16.0 } else { 10.0 };
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar.shrink2(Vec2::new(pad_x, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 4.0;

    // Right toolbar icons width reservation so title truncates cleanly.
    let btn_count = if show_close { 4.0 } else { 3.0 };
    let right_reserve = btn_count * 26.0 + 8.0;
    let title_max_w = (row.available_width() - right_reserve).max(40.0);

    let (title_text, title_col) = app
        .agent
        .messages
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
        .map(|t| (t, theme.text))
        .unwrap_or_else(|| ("New chat".to_string(), theme.dim));

    let mut job = egui::text::LayoutJob::simple_singleline(title_text, bold(12.0), title_col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(title_max_w);
    let g = row.painter().layout_job(job);
    let (tr, _) = row.allocate_exact_size(Vec2::new(title_max_w, bar_h), Sense::hover());
    row.painter().galley(
        egui::pos2(tr.left() + 2.0, tr.center().y - g.size().y / 2.0),
        g,
        title_col,
    );

    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if show_close
            && tool_icon_btn(ui, theme, "ag-close", ci::CLOSE, "Close Agent Panel", false).clicked()
        {
            app.agent_open = false;
            app.agent_maximized = false;
            app.save_config();
        }
        let max_glyph = if maximized {
            ci::SCREEN_NORMAL
        } else {
            ci::SCREEN_FULL
        };
        let max_tip = if maximized {
            "Restore split view (Ctrl+Shift+L)"
        } else {
            "Maximize Agent (Ctrl+Shift+L)"
        };
        if tool_icon_btn(ui, theme, "ag-maximize", max_glyph, max_tip, false).clicked() {
            app.toggle_agent_maximized();
        }

        let more_open = app.agent.ui.open_popup == Some(ComposerPopup::More);
        let more_resp = tool_icon_btn(
            ui,
            theme,
            "ag-more",
            ci::ELLIPSIS,
            "More actions",
            more_open,
        );
        if more_resp.clicked() {
            app.agent.ui.open_popup = if more_open {
                None
            } else {
                Some(ComposerPopup::More)
            };
        }

        let popup_resp = ui_menu::popup_menu_end(&more_resp, theme)
            .id(egui::Id::new("agent-more-menu"))
            .open(app.agent.ui.open_popup == Some(ComposerPopup::More))
            .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
            .show(|ui| {
                ui_menu::apply_style(ui, theme);
                ui.set_min_width(196.0);
                if ui_menu::item(
                    ui,
                    theme,
                    Some(ci::SETTINGS_GEAR),
                    "Agent settings...",
                    "",
                    true,
                )
                .clicked()
                {
                    app.agent.ui.settings_open = true;
                    app.agent.ui.open_popup = None;
                }
                if ui_menu::item(ui, theme, Some(ci::TERMINAL), "Protocol log...", "", true)
                    .clicked()
                {
                    app.agent.ui.log_open = true;
                    app.agent.ui.open_popup = None;
                }
                if ui_menu::item(ui, theme, Some(ci::REFRESH), "Redetect CLIs", "", true).clicked()
                {
                    app.agent.refresh_detection();
                    app.agent.ui.open_popup = None;
                }
                ui_menu::separator(ui, theme);
                if ui_menu::danger_item(
                    ui,
                    theme,
                    ci::DISCARD,
                    "Clear conversation",
                    !app.agent.messages.is_empty(),
                )
                .clicked()
                {
                    app.agent.new_chat();
                    app.agent.ui.open_popup = None;
                }
            });
        if let Some(inner) = popup_resp {
            let outside_click = inner.response.clicked_elsewhere() && !more_resp.clicked();
            if outside_click {
                app.agent.ui.open_popup = None;
            }
        }

        if tool_icon_btn(ui, theme, "ag-new-chat", ci::ADD, "New chat", false).clicked() {
            app.agent.new_chat();
        }
    });
}

fn notice_banner(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme) {
    let Some(msg) = app.agent.notice.clone() else {
        return;
    };
    let mut dismiss = false;
    egui::Frame::NONE
        .fill(with_alpha(theme.warning, 0.10))
        .corner_radius(CornerRadius::same(7))
        .stroke(Stroke::new(1.0_f32, with_alpha(theme.warning, 0.36)))
        .inner_margin(Margin::symmetric(9, 6))
        .show(ui, |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.x = 6.0;
                let (ir, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
                icons::codicon(ui.painter(), ir.center(), ci::WARNING, 12.5, theme.warning);
                let text_w = (ui.available_width() - 22.0).max(40.0);
                ui.add_sized(
                    [text_w, 0.0],
                    egui::Label::new(egui::RichText::new(msg).size(11.0).color(theme.text)).wrap(),
                );
                let (cr, cresp) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::click());
                let cresp = cresp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Dismiss");
                icons::codicon(
                    ui.painter(),
                    cr.center(),
                    ci::CLOSE,
                    11.0,
                    if cresp.hovered() {
                        theme.text
                    } else {
                        theme.dim
                    },
                );
                if cresp.clicked() {
                    dismiss = true;
                }
            });
        });
    if dismiss {
        app.agent.notice = None;
    }
}

// ---------- Conversation Feed ----------

fn conversation_feed(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    maximized: bool,
) {
    if app.agent.messages.is_empty() {
        empty_welcome(app, ui, theme, rad, maximized);
        return;
    }

    let mut toggle_thinking: Option<(u64, usize)> = None;
    let mut toggle_tool: Option<(u64, usize)> = None;
    let mut toggle_change_expand: Option<u64> = None;
    let mut accept_change: Option<u64> = None;
    let mut reject_change: Option<u64> = None;
    let mut reapply_change: Option<u64> = None;
    let mut open_diff_change: Option<u64> = None;
    let mut open_file_path: Option<PathBuf> = None;
    let mut answer_perm: Option<(u64, usize, Option<String>)> = None;
    let mut insert_snippet: Option<String> = None;
    let mut copy_snippet: Option<String> = None;

    let scroll = egui::ScrollArea::vertical()
        .id_salt(("agent-timeline-scroll", maximized))
        .auto_shrink([false, false])
        .stick_to_bottom(app.agent.scroll_to_bottom || app.agent.is_busy());

    scroll.show(ui, |ui| {
        centered_column(ui, maximized, |ui| {
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(if maximized { 16 } else { 10 }, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 14.0;

                    for msg in &app.agent.messages {
                        match msg.role {
                            MessageRole::User => render_user_message(ui, theme, rad, msg),
                            MessageRole::Assistant => {
                                render_assistant_message(
                                    app,
                                    ui,
                                    theme,
                                    rad,
                                    maximized,
                                    msg,
                                    &mut toggle_thinking,
                                    &mut toggle_tool,
                                    &mut toggle_change_expand,
                                    &mut accept_change,
                                    &mut reject_change,
                                    &mut reapply_change,
                                    &mut open_diff_change,
                                    &mut open_file_path,
                                    &mut answer_perm,
                                    &mut insert_snippet,
                                    &mut copy_snippet,
                                );
                            }
                        }
                    }
                    ui.add_space(6.0);
                });
        });
    });

    app.agent.scroll_to_bottom = false;

    if let Some((msg_id, p_idx)) = toggle_thinking {
        if let Some(m) = app.agent.messages.iter_mut().find(|m| m.id == msg_id) {
            if let Some(TurnPart::Thinking { collapsed, .. }) = m.parts.get_mut(p_idx) {
                *collapsed = !*collapsed;
            }
        }
    }
    if let Some((msg_id, p_idx)) = toggle_tool {
        if let Some(m) = app.agent.messages.iter_mut().find(|m| m.id == msg_id) {
            if let Some(TurnPart::ToolCall { expanded, .. }) = m.parts.get_mut(p_idx) {
                *expanded = !*expanded;
            }
        }
    }
    if let Some(cid) = toggle_change_expand {
        if let Some(ch) = app.agent.change_by_id_mut(cid) {
            ch.expanded = !ch.expanded;
        }
    }
    if let Some(cid) = accept_change {
        if let Some(op) = app.agent.accept_change(cid) {
            let rel = op.rel_path.clone();
            apply_file_ops(app, vec![op]);
            app.status(format!("Accepted changes to {rel}"));
        }
    }
    if let Some(cid) = reject_change {
        if let Some(op) = app.agent.reject_change(cid) {
            let rel = op.rel_path.clone();
            apply_file_ops(app, vec![op]);
            app.status(format!("Reverted changes to {rel}"));
        }
    }
    if let Some(cid) = reapply_change {
        if let Some(op) = app.agent.reapply_change(cid) {
            let rel = op.rel_path.clone();
            apply_file_ops(app, vec![op]);
            app.status(format!("Re-applied proposal to {rel}"));
        }
    }
    if let Some(cid) = open_diff_change {
        app.agent_maximized = false;
        open_change_in_diff_view(app, cid);
    }
    if let Some(path) = open_file_path {
        if path.exists() {
            app.agent_maximized = false;
            app.open_file(&path);
        }
    }
    if let Some((msg_id, p_idx, opt_id)) = answer_perm {
        app.agent.answer_permission(msg_id, p_idx, opt_id);
    }
    if let Some(code) = copy_snippet {
        ui.ctx().copy_text(code);
        app.status("Copied code snippet".into());
    }
    if let Some(code) = insert_snippet {
        insert_code_into_active_editor(app, &code);
    }
}

// ---------- Calm Centered Empty State ----------

fn empty_welcome(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme, rad: f32, maximized: bool) {
    let selected = app.agent.selected_agent();
    let detected = app.agent.selected_detected().cloned();
    let avail = detected.as_ref().is_some_and(|d| d.available());
    let has_active = app.active.is_some();
    let model_name = app
        .agent
        .effective_display(selected, OptionCategory::Model)
        .filter(|s| !s.is_empty());
    let mode_name = app
        .agent
        .effective_display(selected, OptionCategory::Mode)
        .filter(|s| !s.is_empty());

    let mut chosen_prompt: Option<String> = None;
    let avail_h = ui.available_height();
    let top_pad = (avail_h * 0.18).max(20.0);

    egui::ScrollArea::vertical()
        .id_salt(("agent-welcome-scroll", maximized))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let full_w = ui.available_width();
            let col_w = full_w.min(420.0);
            let side = ((full_w - col_w) * 0.5).max(0.0);
            ui.add_space(top_pad);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                if side > 0.0 {
                    ui.add_space(side);
                }
                ui.allocate_ui_with_layout(
                    Vec2::new(col_w, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Center),
                    |ui| {
                        ui.set_width(col_w);
                        ui.spacing_mut().item_spacing.y = 8.0;

                        // 36x36 agent monogram badge.
                        let (badge_r, _) =
                            ui.allocate_exact_size(Vec2::new(36.0, 36.0), Sense::hover());
                        monogram_badge(ui.painter(), badge_r.center(), 36.0, selected, true, theme);
                        ui.add_space(4.0);

                        ui.label(
                            egui::RichText::new(format!("What should {} work on?", selected.name()))
                                .font(bold(15.0))
                                .color(theme.text),
                        );

                        let sub = if !avail {
                            format!("{} is not installed on PATH.", selected.name())
                        } else {
                            let prefix = match (model_name.as_deref(), mode_name.as_deref()) {
                                (Some(m), Some(md)) => format!("{m} · {md}. "),
                                (Some(m), None) => format!("{m}. "),
                                (None, Some(md)) => format!("{md}. "),
                                (None, None) => {
                                    if app.agent.options_loading(selected) {
                                        "Loading models and modes. ".to_string()
                                    } else {
                                        String::new()
                                    }
                                }
                            };
                            format!("{prefix}Edits stay pending until you accept them.")
                        };

                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(sub)
                                    .size(11.5)
                                    .color(if avail { theme.dim } else { theme.error }),
                            )
                            .wrap(),
                        );

                        // Not-installed card with Configure / Redetect actions.
                        if !avail {
                            ui.add_space(6.0);
                            egui::Frame::NONE
                                .fill(with_alpha(theme.error, 0.08))
                                .corner_radius(CornerRadius::same(rad.min(8.0) as u8))
                                .stroke(Stroke::new(1.0_f32, with_alpha(theme.error, 0.32)))
                                .inner_margin(Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.set_width((col_w - 28.0).max(160.0));
                                    ui.spacing_mut().item_spacing.y = 8.0;
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(selected.install_hint())
                                                .size(11.0)
                                                .color(theme.text),
                                        )
                                        .wrap(),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if small_pill_btn(ui, theme, rad, "Configure", true)
                                            .clicked()
                                        {
                                            app.agent.ui.settings_open = true;
                                        }
                                        if small_pill_btn(ui, theme, rad, "Redetect", false)
                                            .clicked()
                                        {
                                            app.agent.refresh_detection();
                                        }
                                    });
                                });
                        }

                        ui.add_space(12.0);

                        // 3 borderless 30px suggestion rows.
                        let starters: [(char, &str, &str); 3] = if has_active {
                            [
                                (
                                    ci::CODE,
                                    "Explain this file",
                                    "Explain the architecture and key responsibilities of the active file.",
                                ),
                                (
                                    ci::LIGHTBULB,
                                    "Find bugs and edge cases",
                                    "Review the active file for bugs, subtle edge cases, and error handling issues.",
                                ),
                                (
                                    ci::EDIT_CODE,
                                    "Add unit tests",
                                    "Write focused unit tests covering the core logic in the active file.",
                                ),
                            ]
                        } else {
                            [
                                (
                                    ci::REPO,
                                    "Summarize this codebase",
                                    "Summarize the architecture, key modules, and build commands of this workspace.",
                                ),
                                (
                                    ci::LIGHTBULB,
                                    "Audit recent changes",
                                    "Inspect the workspace for potential bugs or improvements.",
                                ),
                                (
                                    ci::TOOLS,
                                    "Run tests and fix failures",
                                    "Check the test suite and diagnose any build or test failures.",
                                ),
                            ]
                        };
                        let row_w = (col_w - 24.0).max(160.0);
                        for (glyph, title, prompt) in starters {
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::new(row_w, 30.0), Sense::click());
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let ht = hover_t(ui, &resp);
                            let p = ui.painter();
                            if ht > 0.0 {
                                p.rect_filled(r, 6.0, with_alpha(theme.text, 0.055 * ht));
                            }
                            icons::codicon(
                                p,
                                egui::pos2(r.left() + 14.0, r.center().y),
                                glyph,
                                13.0,
                                mix(theme.dim, theme.accent, ht),
                            );
                            p.text(
                                egui::pos2(r.left() + 28.0, r.center().y),
                                Align2::LEFT_CENTER,
                                title,
                                FontId::proportional(12.0),
                                mix(theme.dim, theme.text, 0.72 + 0.28 * ht),
                            );
                            if ht > 0.01 {
                                icons::codicon(
                                    p,
                                    egui::pos2(r.right() - 12.0, r.center().y),
                                    ci::ARROW_RIGHT,
                                    11.5,
                                    with_alpha(theme.dim, ht),
                                );
                            }
                            if resp.clicked() {
                                chosen_prompt = Some(prompt.to_string());
                            }
                        }
                    },
                );
            });
        });

    if let Some(prompt) = chosen_prompt {
        submit_prompt(app, prompt);
    }
}

// ---------- Message Rendering ----------

fn render_user_message(ui: &mut egui::Ui, theme: &Theme, rad: f32, msg: &crate::acp::ChatMessage) {
    egui::Frame::NONE
        .fill(surface_card(theme))
        .corner_radius(CornerRadius::same(rad.min(8.0) as u8))
        .stroke(Stroke::new(1.0_f32, edge_color(theme)))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            for part in &msg.parts {
                if let TurnPart::Markdown { text } = part {
                    ui.add(
                        egui::Label::new(egui::RichText::new(text).size(12.5).color(theme.text))
                            .wrap(),
                    );
                }
            }
            if !msg.attached_files.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                    for label in &msg.attached_files {
                        let glyph = if label.starts_with("Pasted text") {
                            ci::COPY
                        } else if label.contains('.') && !label.contains(' ') {
                            ci::FILE_CODE
                        } else {
                            ci::COMMENT
                        };
                        let max_w = 160.0;
                        let mut job = egui::text::LayoutJob::simple_singleline(
                            label.clone(),
                            FontId::proportional(10.5),
                            theme.dim,
                        );
                        job.wrap = egui::text::TextWrapping::truncate_at_width(max_w - 26.0);
                        let g = ui.painter().layout_job(job);
                        let w = (g.size().x + 24.0).min(max_w);
                        let (r, _) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
                        let p = ui.painter();
                        p.rect_filled(r, 6.0, with_alpha(theme.text, 0.06));
                        icons::codicon(
                            p,
                            egui::pos2(r.left() + 9.0, r.center().y),
                            glyph,
                            10.5,
                            theme.dim,
                        );
                        p.galley(
                            egui::pos2(r.left() + 18.0, r.center().y - g.size().y / 2.0),
                            g,
                            theme.dim,
                        );
                    }
                });
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_assistant_message(
    app: &OxideApp,
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    maximized: bool,
    msg: &crate::acp::ChatMessage,
    toggle_thinking: &mut Option<(u64, usize)>,
    toggle_tool: &mut Option<(u64, usize)>,
    toggle_change_expand: &mut Option<u64>,
    accept_change: &mut Option<u64>,
    reject_change: &mut Option<u64>,
    reapply_change: &mut Option<u64>,
    open_diff_change: &mut Option<u64>,
    open_file_path: &mut Option<PathBuf>,
    answer_perm: &mut Option<(u64, usize, Option<String>)>,
    insert_snippet: &mut Option<String>,
    copy_snippet: &mut Option<String>,
) {
    ui.vertical(|ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 7.0;

        // Assistant header: 16px monogram + agent name + dim " · {model}".
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (badge_r, _) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::hover());
            monogram_badge(ui.painter(), badge_r.center(), 16.0, msg.agent, true, theme);
            ui.label(
                egui::RichText::new(msg.agent.name())
                    .font(bold(11.5))
                    .color(theme.text),
            );
            let model_txt = msg.model_label.as_deref().or_else(|| {
                app.agent
                    .options_for(msg.agent)
                    .and_then(|o| o.model.as_ref())
                    .and_then(|m| m.current.as_deref())
                    .filter(|s| !s.is_empty())
            });
            if let Some(m) = model_txt {
                ui.label(
                    egui::RichText::new(format!("· {m}"))
                        .size(11.0)
                        .color(theme.dim),
                );
            }
            if msg.in_progress {
                let pulse = (ui.input(|i| i.time) * 3.5).sin() as f32 * 0.5 + 0.5;
                let (dot_r, _) = ui.allocate_exact_size(Vec2::new(10.0, 14.0), Sense::hover());
                ui.painter().circle_filled(
                    dot_r.center(),
                    3.0,
                    with_alpha(theme.accent, 0.35 + 0.65 * pulse),
                );
                ui.label(
                    egui::RichText::new("Working...")
                        .size(11.0)
                        .color(theme.dim),
                );
            }
        });

        if msg.parts.is_empty() && msg.in_progress {
            let (sk_r, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
            let pulse = (ui.input(|i| i.time) * 2.8).sin() as f32 * 0.5 + 0.5;
            let p = ui.painter();
            let bar1 = Rect::from_min_size(sk_r.min, Vec2::new(sk_r.width() * 0.72, 8.0));
            let bar2 = Rect::from_min_size(
                egui::pos2(sk_r.left(), sk_r.top() + 13.0),
                Vec2::new(sk_r.width() * 0.45, 8.0),
            );
            let sk_col = with_alpha(theme.text, 0.06 + 0.05 * pulse);
            p.rect_filled(bar1, 4.0, sk_col);
            p.rect_filled(bar2, 4.0, sk_col);
        }

        for (p_idx, part) in msg.parts.iter().enumerate() {
            match part {
                TurnPart::Thinking {
                    text,
                    collapsed,
                    started_at,
                    duration_secs,
                    finished,
                } => {
                    let secs = if *finished {
                        *duration_secs
                    } else {
                        started_at.elapsed().as_secs_f32()
                    };
                    if render_thinking_block(ui, theme, rad, text, *collapsed, secs, *finished) {
                        *toggle_thinking = Some((msg.id, p_idx));
                    }
                }
                TurnPart::ToolCall {
                    title,
                    kind,
                    status,
                    detail,
                    expanded,
                    ..
                } => {
                    if render_tool_call(
                        ui,
                        theme,
                        rad,
                        title,
                        kind,
                        *status,
                        detail.as_deref(),
                        *expanded,
                    ) {
                        *toggle_tool = Some((msg.id, p_idx));
                    }
                }
                TurnPart::Plan { entries } => {
                    render_plan_card(ui, theme, rad, entries);
                }
                TurnPart::Markdown { text } => {
                    render_markdown(
                        ui,
                        theme,
                        rad,
                        text,
                        app.active.is_some(),
                        copy_snippet,
                        insert_snippet,
                    );
                }
                TurnPart::CodeChange { change_id } => {
                    if let Some(change) = app.agent.change_by_id(*change_id) {
                        render_code_change_card(
                            ui,
                            theme,
                            rad,
                            maximized,
                            change,
                            toggle_change_expand,
                            accept_change,
                            reject_change,
                            reapply_change,
                            open_diff_change,
                            open_file_path,
                        );
                    }
                }
                TurnPart::Permission {
                    title,
                    detail,
                    options,
                    resolved,
                    ..
                } => {
                    if let Some(choice) = render_permission_card(
                        ui,
                        theme,
                        rad,
                        title,
                        detail.as_deref(),
                        options,
                        resolved.as_deref(),
                    ) {
                        *answer_perm = Some((msg.id, p_idx, choice));
                    }
                }
            }
        }

        if let Some(err) = &msg.error {
            egui::Frame::NONE
                .fill(with_alpha(theme.error, 0.10))
                .corner_radius(CornerRadius::same(rad.min(8.0) as u8))
                .stroke(Stroke::new(1.0_f32, with_alpha(theme.error, 0.35)))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (ir, _) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::hover());
                        icons::codicon(ui.painter(), ir.center(), ci::ERROR, 13.5, theme.error);
                        ui.add(
                            egui::Label::new(egui::RichText::new(err).size(11.5).color(theme.text))
                                .wrap(),
                        );
                    });
                });
        }
    });
}

// ---------- Thinking Block ----------

fn render_thinking_block(
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    text: &str,
    collapsed: bool,
    secs: f32,
    finished: bool,
) -> bool {
    let mut toggled = false;
    let rail_col = if finished {
        with_alpha(theme.dim, 0.55)
    } else {
        theme.accent
    };

    let resp_frame = egui::Frame::NONE
        .fill(surface_subtle(theme))
        .corner_radius(CornerRadius::same(rad.min(8.0) as u8))
        .stroke(Stroke::new(1.0_f32, with_alpha(theme.text, 0.06)))
        .inner_margin(Margin {
            left: 11,
            right: 9,
            top: 6,
            bottom: 6,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;

            let (hdr_r, hdr_resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::click());
            let hdr_resp = hdr_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let p = ui.painter();
            let chev = if collapsed {
                ci::CHEVRON_RIGHT
            } else {
                ci::CHEVRON_DOWN
            };
            icons::codicon(
                p,
                egui::pos2(hdr_r.left() + 6.0, hdr_r.center().y),
                chev,
                12.0,
                theme.dim,
            );
            icons::codicon(
                p,
                egui::pos2(hdr_r.left() + 21.0, hdr_r.center().y),
                ci::LIGHTBULB,
                12.5,
                if finished { theme.dim } else { theme.accent },
            );
            let label = if finished {
                format!("Thought for {secs:.1}s")
            } else {
                format!("Thinking... {secs:.1}s")
            };
            p.text(
                egui::pos2(hdr_r.left() + 33.0, hdr_r.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(11.5),
                if finished { theme.dim } else { theme.text },
            );
            if hdr_resp.clicked() {
                toggled = true;
            }

            if !collapsed && !text.trim().is_empty() {
                egui::ScrollArea::vertical()
                    .max_height(120.0)
                    .show(ui, |ui| {
                        let job =
                            layout_inline_markdown_colored(text.trim(), theme, 11.5, theme.dim);
                        ui.add(egui::Label::new(job).wrap());
                    });
            }
        });

    let fr = resp_frame.response.rect;
    ui.painter().rect_filled(
        Rect::from_min_size(
            egui::pos2(fr.left() + 2.0, fr.top() + 5.0),
            Vec2::new(2.5, (fr.height() - 10.0).max(6.0)),
        ),
        1.25,
        rail_col,
    );
    toggled
}

// ---------- Tool Call Row ----------

#[allow(clippy::too_many_arguments)]
fn render_tool_call(
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    title: &str,
    kind: &str,
    status: ToolStatus,
    detail: Option<&str>,
    expanded: bool,
) -> bool {
    let mut toggled = false;
    let kind_glyph = match kind {
        "read" => ci::FILE_CODE,
        "edit" | "delete" | "move" => ci::EDIT_CODE,
        "execute" => ci::TERMINAL,
        "search" | "fetch" => ci::SEARCH,
        _ => ci::TOOLS,
    };
    let (status_glyph, status_col) = match status {
        ToolStatus::Completed => (ci::PASS, theme.git_added),
        ToolStatus::Failed => (ci::ERROR, theme.error),
        ToolStatus::Pending | ToolStatus::Running => (ci::LOADING, theme.warning),
    };

    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ht = hover_t(ui, &resp);
    let p = ui.painter();
    if ht > 0.0 || expanded {
        p.rect_filled(
            r,
            rad.min(6.0),
            with_alpha(theme.raised(), if expanded { 0.55 } else { 0.5 * ht }),
        );
    }
    icons::codicon(
        p,
        egui::pos2(r.left() + 10.0, r.center().y),
        kind_glyph,
        12.5,
        theme.dim,
    );
    let max_title_w = (r.width() - 48.0).max(40.0);
    let mut job = egui::text::LayoutJob::simple_singleline(
        title.to_string(),
        FontId::monospace(11.0),
        theme.text,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_title_w);
    let g = p.layout_job(job);
    p.galley(
        egui::pos2(r.left() + 23.0, r.center().y - g.size().y / 2.0),
        g,
        theme.text,
    );
    icons::codicon(
        p,
        egui::pos2(r.right() - 12.0, r.center().y),
        status_glyph,
        12.5,
        status_col,
    );
    if resp.clicked() && detail.is_some() {
        toggled = true;
    }

    if expanded {
        if let Some(detail) = detail {
            egui::Frame::NONE
                .fill(surface_subtle(theme))
                .corner_radius(CornerRadius::same(rad.min(6.0) as u8))
                .inner_margin(Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(detail)
                                .font(FontId::monospace(10.5))
                                .color(theme.dim),
                        )
                        .wrap(),
                    );
                });
        }
    }
    toggled
}

// ---------- Plan Card ----------

fn render_plan_card(
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    entries: &[crate::acp::protocol::AcpPlanEntry],
) {
    egui::Frame::NONE
        .fill(surface_subtle(theme))
        .corner_radius(CornerRadius::same(rad.min(8.0) as u8))
        .stroke(Stroke::new(1.0_f32, with_alpha(theme.text, 0.07)))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(egui::RichText::new("PLAN").font(bold(9.5)).color(theme.dim));
            for entry in entries {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (glyph, col) = match entry.status.as_str() {
                        "completed" => (ci::PASS_FILLED, theme.git_added),
                        "in_progress" => (ci::CIRCLE_FILLED, theme.accent),
                        _ => (ci::PASS, theme.dim),
                    };
                    let (ir, _) = ui.allocate_exact_size(Vec2::new(13.0, 14.0), Sense::hover());
                    icons::codicon(ui.painter(), ir.center(), glyph, 11.5, col);
                    ui.add(
                        egui::Label::new(egui::RichText::new(&entry.content).size(11.5).color(
                            if entry.status == "completed" {
                                theme.dim
                            } else {
                                theme.text
                            },
                        ))
                        .wrap(),
                    );
                });
            }
        });
}

// ---------- Permission Card ----------

fn render_permission_card(
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    title: &str,
    detail: Option<&str>,
    options: &[crate::acp::protocol::AcpPermissionOption],
    resolved: Option<&str>,
) -> Option<Option<String>> {
    let mut chosen: Option<Option<String>> = None;
    let border = if resolved.is_some() {
        edge_color(theme)
    } else {
        with_alpha(theme.warning, 0.55)
    };
    egui::Frame::NONE
        .fill(if resolved.is_some() {
            surface_subtle(theme)
        } else {
            with_alpha(theme.warning, 0.08)
        })
        .corner_radius(CornerRadius::same(rad.min(8.0) as u8))
        .stroke(Stroke::new(1.0_f32, border))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (ir, _) = ui.allocate_exact_size(Vec2::new(15.0, 15.0), Sense::hover());
                icons::codicon(
                    ui.painter(),
                    ir.center(),
                    ci::SHIELD,
                    13.5,
                    if resolved.is_some() {
                        theme.dim
                    } else {
                        theme.warning
                    },
                );
                ui.label(
                    egui::RichText::new(title)
                        .font(bold(11.5))
                        .color(theme.text),
                );
            });
            if let Some(detail) = detail {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(detail)
                            .font(FontId::monospace(10.5))
                            .color(theme.dim),
                    )
                    .wrap(),
                );
            }
            if let Some(res) = resolved {
                ui.label(
                    egui::RichText::new(format!("Decision: {res}"))
                        .size(11.0)
                        .color(theme.dim),
                );
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                    for opt in options {
                        let primary = opt.kind.starts_with("allow");
                        if small_pill_btn(ui, theme, rad, &opt.name, primary).clicked() {
                            chosen = Some(Some(opt.option_id.clone()));
                        }
                    }
                    if small_pill_btn(ui, theme, rad, "Cancel", false).clicked() {
                        chosen = Some(None);
                    }
                });
            }
        });
    chosen
}

// ---------- Code Change Card (Inline Diff + Accept / Reject) ----------

#[allow(clippy::too_many_arguments)]
fn render_code_change_card(
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    maximized: bool,
    change: &FileChange,
    toggle_expand: &mut Option<u64>,
    accept_out: &mut Option<u64>,
    reject_out: &mut Option<u64>,
    reapply_out: &mut Option<u64>,
    open_diff_out: &mut Option<u64>,
    open_file_out: &mut Option<PathBuf>,
) {
    let cr = rad.min(8.0) as u8;
    let border_col = match change.status {
        ChangeStatus::Pending => with_alpha(theme.accent, 0.40),
        ChangeStatus::Accepted => with_alpha(theme.git_added, 0.42),
        ChangeStatus::Rejected => edge_color(theme),
    };

    egui::Frame::NONE
        .fill(theme.bg)
        .corner_radius(CornerRadius::same(cr))
        .stroke(Stroke::new(1.0_f32, border_col))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            let (hdr_r, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(
                hdr_r,
                CornerRadius {
                    nw: cr,
                    ne: cr,
                    sw: if change.expanded { 0 } else { cr },
                    se: if change.expanded { 0 } else { cr },
                },
                surface_card(theme),
            );

            let chev_r = Rect::from_min_size(hdr_r.min, Vec2::new(24.0, hdr_r.height()));
            let chev_resp = ui
                .interact(
                    chev_r,
                    ui.id().with(("ag-ch-exp", change.id)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            icons::codicon(
                ui.painter(),
                chev_r.center(),
                if change.expanded {
                    ci::CHEVRON_DOWN
                } else {
                    ci::CHEVRON_RIGHT
                },
                12.0,
                theme.dim,
            );
            if chev_resp.clicked() {
                *toggle_expand = Some(change.id);
            }

            let diff_r = Rect::from_center_size(
                egui::pos2(hdr_r.right() - 15.0, hdr_r.center().y),
                Vec2::new(22.0, 22.0),
            );
            let diff_resp = ui
                .interact(
                    diff_r,
                    ui.id().with(("ag-ch-diff", change.id)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Open side-by-side diff in editor");
            let dht = hover_t(ui, &diff_resp);
            if dht > 0.0 {
                ui.painter()
                    .rect_filled(diff_r, 5.0, with_alpha(theme.raised(), dht));
            }
            icons::codicon(
                ui.painter(),
                diff_r.center(),
                ci::DIFF,
                13.5,
                mix(theme.dim, theme.text, dht),
            );
            if diff_resp.clicked() {
                *open_diff_out = Some(change.id);
            }

            let mut rx = diff_r.left() - 6.0;
            if change.removed_lines > 0 {
                let s = format!("-{}", change.removed_lines);
                let g = ui
                    .painter()
                    .layout_no_wrap(s, FontId::monospace(10.5), theme.removed_text);
                rx -= g.size().x;
                ui.painter().galley(
                    egui::pos2(rx, hdr_r.center().y - g.size().y / 2.0),
                    g,
                    theme.removed_text,
                );
                rx -= 5.0;
            }
            if change.added_lines > 0 {
                let s = format!("+{}", change.added_lines);
                let g = ui
                    .painter()
                    .layout_no_wrap(s, FontId::monospace(10.5), theme.added_text);
                rx -= g.size().x;
                ui.painter().galley(
                    egui::pos2(rx, hdr_r.center().y - g.size().y / 2.0),
                    g,
                    theme.added_text,
                );
                rx -= 6.0;
            }

            let kind_col = match change.kind {
                FileChangeKind::Created => theme.git_added,
                FileChangeKind::Modified => theme.warning,
                FileChangeKind::Deleted => theme.error,
            };
            let kw = 28.0;
            let kr = Rect::from_center_size(
                egui::pos2(rx - kw / 2.0, hdr_r.center().y),
                Vec2::new(kw, 15.0),
            );
            ui.painter()
                .rect_filled(kr, 4.0, with_alpha(kind_col, 0.16));
            ui.painter().text(
                kr.center(),
                Align2::CENTER_CENTER,
                change.kind.badge(),
                FontId::monospace(8.5),
                kind_col,
            );
            rx = kr.left() - 6.0;

            let icon_r = Rect::from_center_size(
                egui::pos2(chev_r.right() + 7.0, hdr_r.center().y),
                Vec2::new(13.0, 13.0),
            );
            icons::draw_file_icon(ui.painter(), icon_r, &change.rel_path);
            let name_left = icon_r.right() + 6.0;
            let name_w = (rx - name_left).max(24.0);
            let name_r = Rect::from_min_size(
                egui::pos2(name_left, hdr_r.top()),
                Vec2::new(name_w, hdr_r.height()),
            );
            let name_resp = ui
                .interact(
                    name_r,
                    ui.id().with(("ag-ch-open", change.id)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(&change.rel_path);
            let mut job = egui::text::LayoutJob::simple_singleline(
                change.rel_path.clone(),
                bold(11.5),
                theme.text,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(name_w);
            let ng = ui.painter().layout_job(job);
            ui.painter().galley(
                egui::pos2(name_left, hdr_r.center().y - ng.size().y / 2.0),
                ng,
                theme.text,
            );
            if name_resp.clicked() {
                *open_file_out = Some(change.abs_path.clone());
            }

            if change.expanded {
                ui.painter().line_segment(
                    [
                        egui::pos2(hdr_r.left(), hdr_r.bottom()),
                        egui::pos2(hdr_r.right(), hdr_r.bottom()),
                    ],
                    Stroke::new(1.0_f32, with_alpha(theme.text, 0.06)),
                );
                render_inline_diff_preview(ui, theme, change, maximized, open_diff_out);
            }

            let (foot_r, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
            ui.painter().line_segment(
                [
                    egui::pos2(foot_r.left(), foot_r.top() + 0.5),
                    egui::pos2(foot_r.right(), foot_r.top() + 0.5),
                ],
                Stroke::new(1.0_f32, with_alpha(theme.text, 0.06)),
            );
            let mut fui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(foot_r.shrink2(Vec2::new(8.0, 0.0)))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            fui.spacing_mut().item_spacing.x = 6.0;

            match change.status {
                ChangeStatus::Pending => {
                    if semantic_action_btn(
                        &mut fui,
                        theme,
                        rad,
                        ci::CHECK,
                        "Accept",
                        theme.git_added,
                        true,
                    )
                    .clicked()
                    {
                        *accept_out = Some(change.id);
                    }
                    if semantic_action_btn(
                        &mut fui,
                        theme,
                        rad,
                        ci::DISCARD,
                        "Reject",
                        theme.error,
                        false,
                    )
                    .clicked()
                    {
                        *reject_out = Some(change.id);
                    }
                    fui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let lbl = if change.expanded { "Hide" } else { "Diff" };
                        if subtle_text_btn(ui, theme, lbl).clicked() {
                            *toggle_expand = Some(change.id);
                        }
                    });
                }
                ChangeStatus::Accepted => {
                    let (ir, _) = fui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
                    icons::codicon(
                        fui.painter(),
                        ir.center(),
                        ci::PASS_FILLED,
                        12.5,
                        theme.git_added,
                    );
                    fui.label(
                        egui::RichText::new("Accepted")
                            .font(bold(11.0))
                            .color(theme.git_added),
                    );
                    fui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if subtle_text_btn(ui, theme, "Revert").clicked() {
                            *reject_out = Some(change.id);
                        }
                    });
                }
                ChangeStatus::Rejected => {
                    let (ir, _) = fui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
                    icons::codicon(
                        fui.painter(),
                        ir.center(),
                        ci::CIRCLE_SLASH,
                        12.5,
                        theme.dim,
                    );
                    fui.label(
                        egui::RichText::new("Rejected")
                            .font(bold(11.0))
                            .color(theme.dim),
                    );
                    fui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if subtle_text_btn(ui, theme, "Re-apply").clicked() {
                            *reapply_out = Some(change.id);
                        }
                    });
                }
            }
        });
}

fn render_inline_diff_preview(
    ui: &mut egui::Ui,
    theme: &Theme,
    change: &FileChange,
    maximized: bool,
    open_diff_out: &mut Option<u64>,
) {
    let ctx_lines = if maximized { 2 } else { 1 };
    let rows = &change.diff_rows;
    let n = rows.len();
    let mut keep = vec![false; n];
    for (i, row) in rows.iter().enumerate() {
        if row.tag != DiffTag::Equal {
            let lo = i.saturating_sub(ctx_lines);
            let hi = (i + ctx_lines + 1).min(n);
            for slot in &mut keep[lo..hi] {
                *slot = true;
            }
        }
    }

    let max_preview_lines: usize = if maximized { 18 } else { 8 };
    let mut shown = 0usize;
    let mut hidden_after = 0usize;
    let mut skipped_run = 0usize;
    let font = FontId::monospace(10.5);
    let row_h = 16.5;
    let add_bg = mix(
        theme.bg,
        theme.added_text,
        if theme.dark { 0.14 } else { 0.15 },
    );
    let del_bg = mix(
        theme.bg,
        theme.removed_text,
        if theme.dark { 0.16 } else { 0.14 },
    );

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(0, 3))
        .show(ui, |ui| {
            for (i, row) in rows.iter().enumerate() {
                if !keep[i] {
                    skipped_run += 1;
                    continue;
                }
                if shown >= max_preview_lines {
                    hidden_after += 1;
                    continue;
                }
                if skipped_run > 0 && shown > 0 {
                    let (sr, _) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 15.0), Sense::hover());
                    ui.painter()
                        .rect_filled(sr, 0.0, with_alpha(theme.text, 0.03));
                    ui.painter().text(
                        egui::pos2(sr.left() + 10.0, sr.center().y),
                        Align2::LEFT_CENTER,
                        format!("... {skipped_run} unchanged lines ..."),
                        FontId::monospace(9.5),
                        theme.dim,
                    );
                }
                skipped_run = 0;
                shown += 1;

                let (r, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::hover());
                let p = ui.painter();
                let (bg, marker, fg) = match row.tag {
                    DiffTag::Insert => (Some(add_bg), "+", theme.added_text),
                    DiffTag::Delete => (Some(del_bg), "-", theme.removed_text),
                    DiffTag::Equal => (None, " ", theme.dim),
                };
                if let Some(bg) = bg {
                    p.rect_filled(r, 0.0, bg);
                }
                let ln = row
                    .new_no
                    .or(row.old_no)
                    .map(|v| format!("{:>3}", v + 1))
                    .unwrap_or_else(|| "   ".into());
                p.text(
                    egui::pos2(r.left() + 6.0, r.center().y),
                    Align2::LEFT_CENTER,
                    ln,
                    FontId::monospace(9.5),
                    with_alpha(theme.dim, 0.65),
                );
                p.text(
                    egui::pos2(r.left() + 28.0, r.center().y),
                    Align2::LEFT_CENTER,
                    marker,
                    font.clone(),
                    fg,
                );
                let code_x = r.left() + 38.0;
                let max_w = (r.right() - code_x - 6.0).max(20.0);
                let mut job = egui::text::LayoutJob::simple_singleline(
                    row.text.replace('\t', "    "),
                    font.clone(),
                    if row.tag == DiffTag::Equal {
                        theme.dim
                    } else {
                        theme.text
                    },
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width(max_w);
                let g = p.layout_job(job);
                p.galley(
                    egui::pos2(code_x, r.center().y - g.size().y / 2.0),
                    g,
                    theme.text,
                );
            }

            if hidden_after > 0 {
                let (tr, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.painter().text(
                    egui::pos2(tr.left() + 10.0, tr.center().y),
                    Align2::LEFT_CENTER,
                    format!("+{hidden_after} more lines · Open full diff ->"),
                    FontId::proportional(10.5),
                    theme.accent,
                );
                if resp.clicked() {
                    *open_diff_out = Some(change.id);
                }
            }
        });
}

// ---------- Markdown + Syntax-Highlighted Code Blocks ----------

fn render_markdown(
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    text: &str,
    can_insert: bool,
    copy_out: &mut Option<String>,
    insert_out: &mut Option<String>,
) {
    let mut lines = text.lines().peekable();
    let mut para_buf = Vec::new();

    let flush_para = |ui: &mut egui::Ui, buf: &mut Vec<String>| {
        if buf.is_empty() {
            return;
        }
        let joined = buf.join("\n");
        buf.clear();
        let job = layout_inline_markdown(&joined, theme, 12.5);
        ui.add(egui::Label::new(job).wrap());
    };

    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        if let Some(fence_rest) = trimmed.strip_prefix("```") {
            flush_para(ui, &mut para_buf);
            let lang_tag = fence_rest.trim().to_string();
            let mut code_lines = Vec::new();
            for next in lines.by_ref() {
                if next.trim_start().starts_with("```") {
                    break;
                }
                code_lines.push(next.to_string());
            }
            render_code_fence(
                ui,
                theme,
                rad,
                &lang_tag,
                &code_lines,
                can_insert,
                copy_out,
                insert_out,
            );
            continue;
        }
        if trimmed.is_empty() {
            flush_para(ui, &mut para_buf);
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("### ")
            .or_else(|| trimmed.strip_prefix("## "))
            .or_else(|| trimmed.strip_prefix("# "))
        {
            flush_para(ui, &mut para_buf);
            ui.add(
                egui::Label::new(egui::RichText::new(rest).font(bold(13.0)).color(theme.text))
                    .wrap(),
            );
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            flush_para(ui, &mut para_buf);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add_space(4.0);
                ui.label(egui::RichText::new("•").size(12.5).color(theme.accent));
                let job = layout_inline_markdown(rest, theme, 12.5);
                ui.add(egui::Label::new(job).wrap());
            });
            continue;
        }
        para_buf.push(line.to_string());
    }
    flush_para(ui, &mut para_buf);
}

fn layout_inline_markdown(text: &str, theme: &Theme, size: f32) -> egui::text::LayoutJob {
    layout_inline_markdown_colored(text, theme, size, theme.text)
}

fn layout_inline_markdown_colored(
    text: &str,
    theme: &Theme,
    size: f32,
    base_color: Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let normal = egui::TextFormat {
        font_id: FontId::proportional(size),
        color: base_color,
        ..Default::default()
    };
    let bold_fmt = egui::TextFormat {
        font_id: bold(size),
        color: base_color,
        ..Default::default()
    };
    let code_fmt = egui::TextFormat {
        font_id: FontId::monospace(size - 1.0),
        color: if base_color == theme.dim {
            mix(theme.text, theme.dim, 0.35)
        } else {
            theme.accent
        },
        background: with_alpha(theme.text, if theme.dark { 0.08 } else { 0.06 }),
        ..Default::default()
    };

    let bytes = text.as_bytes();
    let mut i = 0;
    let mut start = 0;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            if let Some(rel_end) = text[i + 1..].find('`') {
                if i > start {
                    job.append(&text[start..i], 0.0, normal.clone());
                }
                let inner = &text[i + 1..i + 1 + rel_end];
                job.append(inner, 0.0, code_fmt.clone());
                i = i + 2 + rel_end;
                start = i;
                continue;
            }
        } else if text[i..].starts_with("**") {
            if let Some(rel_end) = text[i + 2..].find("**") {
                if i > start {
                    job.append(&text[start..i], 0.0, normal.clone());
                }
                job.append(&text[i + 2..i + 2 + rel_end], 0.0, bold_fmt.clone());
                i = i + 4 + rel_end;
                start = i;
                continue;
            }
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
    if start < text.len() {
        job.append(&text[start..], 0.0, normal);
    }
    job
}

#[allow(clippy::too_many_arguments)]
fn render_code_fence(
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    lang_tag: &str,
    code_lines: &[String],
    can_insert: bool,
    copy_out: &mut Option<String>,
    insert_out: &mut Option<String>,
) {
    let lang = language_from_fence(lang_tag);
    let full_code = code_lines.join("\n");
    let cr = rad.min(8.0) as u8;

    egui::Frame::NONE
        .fill(theme.bg)
        .corner_radius(CornerRadius::same(cr))
        .stroke(Stroke::new(1.0_f32, edge_color(theme)))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            let (hdr_r, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
            ui.painter().rect_filled(
                hdr_r,
                CornerRadius {
                    nw: cr,
                    ne: cr,
                    sw: 0,
                    se: 0,
                },
                surface_subtle(theme),
            );
            let mut hui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(hdr_r.shrink2(Vec2::new(8.0, 0.0)))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let display_lang = if lang_tag.is_empty() {
                "code"
            } else {
                lang_tag
            };
            hui.label(
                egui::RichText::new(display_lang)
                    .font(FontId::monospace(10.0))
                    .color(theme.dim),
            );
            hui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if subtle_text_btn(ui, theme, "Copy").clicked() {
                    *copy_out = Some(full_code.clone());
                }
                if can_insert && subtle_text_btn(ui, theme, "Insert").clicked() {
                    *insert_out = Some(full_code.clone());
                }
            });

            egui::ScrollArea::horizontal()
                .id_salt(("ag-code", lang_tag, code_lines.len()))
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .inner_margin(Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            let mut job = egui::text::LayoutJob::default();
                            let font = FontId::monospace(11.0);
                            let mut in_block = None;
                            for (idx, line) in code_lines.iter().enumerate() {
                                if idx > 0 {
                                    job.append(
                                        "\n",
                                        0.0,
                                        egui::TextFormat::simple(font.clone(), theme.text),
                                    );
                                }
                                let tokens = tokenize_line(line, lang, &mut in_block);
                                let mut cursor = 0;
                                for (tok, range) in tokens {
                                    if range.start > cursor {
                                        job.append(
                                            &line[cursor..range.start],
                                            0.0,
                                            egui::TextFormat::simple(font.clone(), theme.text),
                                        );
                                    }
                                    let col = match tok {
                                        Tok::Keyword => theme.keyword,
                                        Tok::Type => theme.typ,
                                        Tok::Str => theme.string,
                                        Tok::Comment => theme.comment,
                                        Tok::Number => theme.number,
                                        Tok::Macro | Tok::Annotation => theme.macro_color,
                                        Tok::Punct | Tok::Ident | Tok::Whitespace => theme.text,
                                    };
                                    job.append(
                                        &line[range.clone()],
                                        0.0,
                                        egui::TextFormat::simple(font.clone(), col),
                                    );
                                    cursor = range.end;
                                }
                                if cursor < line.len() {
                                    job.append(
                                        &line[cursor..],
                                        0.0,
                                        egui::TextFormat::simple(font.clone(), theme.text),
                                    );
                                }
                            }
                            ui.label(job);
                        });
                });
        });
}

fn language_from_fence(tag: &str) -> Language {
    match tag.trim().to_ascii_lowercase().as_str() {
        "rs" | "rust" => Language::Rust,
        "py" | "python" => Language::Python,
        "js" | "javascript" | "jsx" => Language::JavaScript,
        "ts" | "typescript" | "tsx" => Language::TypeScript,
        "go" => Language::Go,
        "c" => Language::C,
        "cpp" | "c++" | "cc" => Language::Cpp,
        "json" => Language::Json,
        "toml" => Language::Toml,
        "yaml" | "yml" => Language::Yaml,
        "sh" | "bash" | "zsh" => Language::Shell,
        "sql" => Language::Sql,
        "html" => Language::Html,
        "css" => Language::Css,
        "md" | "markdown" => Language::Markdown,
        _ => Language::Plain,
    }
}

// ---------- Pending Review Bar (docked flush atop composer) ----------

fn pending_review_bar(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme, rad: f32) {
    let count = app.agent.pending_changes_count();
    let (added, removed) = app.agent.pending_diff_totals();
    let mut do_accept_all = false;
    let mut do_reject_all = false;
    let mut open_diff_id: Option<u64> = None;
    let top_r = rad as u8;

    egui::Frame::NONE
        .fill(surface_card(theme))
        .corner_radius(CornerRadius {
            nw: top_r,
            ne: top_r,
            sw: 0,
            se: 0,
        })
        .stroke(Stroke::new(1.0_f32, edge_color(theme)))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;

            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 24.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let chev = if app.agent.review_expanded {
                        ci::CHEVRON_DOWN
                    } else {
                        ci::CHEVRON_RIGHT
                    };
                    let label =
                        format!("{count} file{} changed", if count == 1 { "" } else { "s" });
                    let lg = ui.painter().layout_no_wrap(label, bold(11.5), theme.text);
                    let (sr, sresp) =
                        ui.allocate_exact_size(Vec2::new(lg.size().x + 18.0, 22.0), Sense::click());
                    let sresp = sresp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    icons::codicon(
                        ui.painter(),
                        egui::pos2(sr.left() + 6.0, sr.center().y),
                        chev,
                        12.0,
                        theme.dim,
                    );
                    ui.painter().galley(
                        egui::pos2(sr.left() + 16.0, sr.center().y - lg.size().y / 2.0),
                        lg,
                        theme.text,
                    );
                    if sresp.clicked() {
                        app.agent.review_expanded = !app.agent.review_expanded;
                    }

                    if added > 0 {
                        ui.label(
                            egui::RichText::new(format!("+{added}"))
                                .font(FontId::monospace(10.5))
                                .color(theme.added_text),
                        );
                    }
                    if removed > 0 {
                        ui.label(
                            egui::RichText::new(format!("-{removed}"))
                                .font(FontId::monospace(10.5))
                                .color(theme.removed_text),
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if semantic_action_btn(
                            ui,
                            theme,
                            6.0,
                            ci::CHECK_ALL,
                            "Accept all",
                            theme.git_added,
                            true,
                        )
                        .clicked()
                        {
                            do_accept_all = true;
                        }
                        if ghost_btn(ui, theme, "Reject all").clicked() {
                            do_reject_all = true;
                        }
                    });
                },
            );

            if app.agent.review_expanded {
                let pending: Vec<(u64, String, usize, usize)> = app
                    .agent
                    .changes
                    .iter()
                    .filter(|c| c.status == ChangeStatus::Pending)
                    .map(|c| (c.id, c.rel_path.clone(), c.added_lines, c.removed_lines))
                    .collect();
                for (cid, rel, a, r) in pending.into_iter().take(4) {
                    let (row_r, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.hovered() {
                        ui.painter().rect_filled(row_r, 5.0, theme.list_hover);
                    }
                    let ir = Rect::from_center_size(
                        egui::pos2(row_r.left() + 10.0, row_r.center().y),
                        Vec2::new(12.0, 12.0),
                    );
                    icons::draw_file_icon(ui.painter(), ir, &rel);
                    ui.painter().text(
                        egui::pos2(ir.right() + 6.0, row_r.center().y),
                        Align2::LEFT_CENTER,
                        &rel,
                        FontId::proportional(11.0),
                        theme.text,
                    );
                    ui.painter().text(
                        egui::pos2(row_r.right() - 6.0, row_r.center().y),
                        Align2::RIGHT_CENTER,
                        format!("+{a} -{r}"),
                        FontId::monospace(10.0),
                        theme.dim,
                    );
                    if resp.clicked() {
                        open_diff_id = Some(cid);
                    }
                }
            }
        });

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
    if let Some(cid) = open_diff_id {
        app.agent_maximized = false;
        open_change_in_diff_view(app, cid);
    }
}

// ---------- Compact Reusable Primitives ----------

pub(super) fn tool_icon_btn(
    ui: &mut egui::Ui,
    theme: &Theme,
    salt: &str,
    glyph: char,
    tip: &str,
    active: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(24.0, 24.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip);
    let ht = hover_t(ui, &resp);
    let r = pressed_rect(rect, &resp);
    let p = ui.painter();
    if active {
        p.rect_filled(r, 6.0, with_alpha(theme.accent, 0.18));
    } else if ht > 0.0 {
        p.rect_filled(r, 6.0, with_alpha(theme.raised(), ht));
    }
    let col = if active {
        theme.accent
    } else {
        mix(theme.dim, theme.text, ht)
    };
    let _ = salt;
    icons::codicon(p, r.center(), glyph, 14.0, col);
    resp
}

pub(super) fn semantic_action_btn(
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    glyph: char,
    label: &str,
    color: Color32,
    solid: bool,
) -> Response {
    let fg = if solid { ui_menu::ink_on(color) } else { color };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), bold(11.0), fg);
    let w = 8.0 + 13.0 + 4.0 + g.size().x + 9.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ht = hover_t(ui, &resp);
    let r = pressed_rect(rect, &resp);
    let p = ui.painter();
    if solid {
        p.rect_filled(r, rad.min(6.0), mix(color, theme.text, 0.08 * ht));
    } else {
        p.rect_filled(r, rad.min(6.0), with_alpha(color, 0.10 + 0.08 * ht));
        icons::rect_outline(p, r, with_alpha(color, 0.45), 1.0, rad.min(6.0));
    }
    icons::codicon(
        p,
        egui::pos2(r.left() + 13.0, r.center().y),
        glyph,
        12.0,
        fg,
    );
    p.galley(
        egui::pos2(r.left() + 23.0, r.center().y - g.size().y / 2.0),
        g,
        fg,
    );
    resp
}

fn ghost_btn(ui: &mut egui::Ui, theme: &Theme, label: &str) -> Response {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(11.0), theme.dim);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 12.0, 22.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ht = hover_t(ui, &resp);
    let r = pressed_rect(rect, &resp);
    if ht > 0.0 {
        ui.painter()
            .rect_filled(r, 6.0, with_alpha(theme.text, 0.07 * ht));
    }
    let col = mix(theme.dim, theme.text, ht);
    ui.painter().galley(
        egui::pos2(
            r.center().x - g.size().x / 2.0,
            r.center().y - g.size().y / 2.0,
        ),
        g,
        col,
    );
    resp
}

pub(super) fn small_pill_btn(
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    label: &str,
    primary: bool,
) -> Response {
    let fg = if primary {
        on_accent(theme)
    } else {
        theme.text
    };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(11.0), fg);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 16.0, 24.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ht = hover_t(ui, &resp);
    let r = pressed_rect(rect, &resp);
    let p = ui.painter();
    if primary {
        p.rect_filled(r, rad.min(6.0), mix(theme.accent, theme.text, 0.10 * ht));
    } else {
        p.rect_filled(
            r,
            rad.min(6.0),
            mix(surface_card(theme), theme.raised(), 0.6 * ht),
        );
        icons::rect_outline(p, r, edge_color(theme), 1.0, rad.min(6.0));
    }
    p.galley(
        egui::pos2(
            r.center().x - g.size().x / 2.0,
            r.center().y - g.size().y / 2.0,
        ),
        g,
        fg,
    );
    resp
}

fn subtle_text_btn(ui: &mut egui::Ui, theme: &Theme, label: &str) -> Response {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(10.5), theme.dim);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 8.0, 18.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ht = hover_t(ui, &resp);
    let col = mix(theme.dim, theme.text, ht);
    ui.painter().galley(
        egui::pos2(
            r.center().x - g.size().x / 2.0,
            r.center().y - g.size().y / 2.0,
        ),
        g,
        col,
    );
    resp
}

// ---------- App Integration Helpers ----------

pub(super) fn submit_prompt(app: &mut OxideApp, prompt: String) {
    if prompt.trim().is_empty() && app.agent.context.is_empty() {
        return;
    }
    let active_file = app.active.clone().map(|path| {
        let rel = app
            .workspace
            .as_ref()
            .map(|w| w.rel_path(&path))
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        (path, rel, app.cursor.0)
    });
    let open_buffers = app
        .workspace
        .as_ref()
        .map(|ws| ws.buffer_snapshots())
        .unwrap_or_default();
    app.agent.send_prompt(prompt, active_file, &open_buffers);
}

fn open_change_in_diff_view(app: &mut OxideApp, change_id: u64) {
    let Some(ch) = app.agent.change_by_id(change_id).cloned() else {
        return;
    };
    app.commit_diff_meta = None;
    app.git_diff = Some(GitDiff {
        path: ch.abs_path,
        staged: false,
        old_text: ch.before,
        new_text: ch.after,
        error: None,
        labels: Some((
            "Before Agent".into(),
            format!("{} Proposal", ch.agent.name()),
        )),
    });
    app.git_diff_gen += 1;
}

fn insert_code_into_active_editor(app: &mut OxideApp, code: &str) {
    let Some(active) = app.active.clone() else {
        return;
    };
    if !app.editor_text.is_empty() && !app.editor_text.ends_with('\n') {
        app.editor_text.push('\n');
    }
    app.editor_text.push_str(code);
    if let Some(ws) = app.workspace.as_mut() {
        if let Some(buf) = ws.get_mut(&active) {
            buf.set_text(&app.editor_text);
        }
    }
    app.status("Inserted snippet into active editor".into());
}

/// Sync accepted or reverted agent file operations back into OxideCode's open
/// buffers, editor text, local timeline history, explorer tree, and Git status.
pub fn apply_file_ops(app: &mut OxideApp, ops: Vec<AppliedFileOp>) {
    if ops.is_empty() {
        return;
    }
    for op in &ops {
        match &op.new_content {
            Some(text) => {
                if let Some(ws) = app.workspace.as_mut() {
                    if let Some(buf) = ws.get_mut(&op.abs_path) {
                        buf.set_text(text);
                        buf.mark_saved();
                    }
                }
                if app.active.as_ref() == Some(&op.abs_path) {
                    app.editor_text = text.clone();
                    app.editor_for = Some(op.abs_path.clone());
                }
                if op.accepted {
                    app.local_history.record_edit(
                        Path::new(&op.rel_path),
                        text,
                        crate::local_history::SnapshotKind::Save,
                    );
                }
            }
            None => {
                app.tabs.retain(|p| p != &op.abs_path);
                if let Some(ws) = app.workspace.as_mut() {
                    ws.close_buffer(&op.abs_path);
                }
                if app.active.as_ref() == Some(&op.abs_path) {
                    app.active = app.tabs.last().cloned();
                    app.editor_for = None;
                    app.editor_text.clear();
                }
            }
        }
    }
    if let Some(ws) = app.workspace.as_mut() {
        ws.refresh();
        let root = ws.root.clone();
        app.git.request_status(root);
    }
}
