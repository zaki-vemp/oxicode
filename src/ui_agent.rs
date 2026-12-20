//! Native right-side ACP Agent Chat & Harness panel.
//!
//! Renders inside Horizon's Right Live Inspector as the `Agent` tab, and as a
//! dedicated right-side panel/island in Classic and Studio layouts. Supports:
//! - Switching between Claude, Antigravity, Codex, OpenCode, and Devin CLI
//! - Live streaming Thinking blocks, Tool Calls, Plans, and Permission prompts
//! - Syntax-highlighted Markdown + fenced code blocks
//! - Inline file change diff cards with per-file and bulk Accept / Reject
//! - One-click handoff to OxideCode's center side-by-side Diff View

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Rect, Response, Sense, Stroke, Vec2,
};

use crate::acp::{
    AgentKind, AppliedFileOp, ChangeStatus, ConnectionState, FileChange, FileChangeKind,
    MessageRole, ToolStatus, TurnPart,
};
use crate::app::OxideApp;
use crate::diff::DiffTag;
use crate::git::GitDiff;
use crate::highlight::{tokenize_line, Tok};
use crate::icons::{self, ci};
use crate::languages::Language;
use crate::theme::{mix, Theme};
use crate::ui_menu;

fn bold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("bold".into()))
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

fn on_accent(theme: &Theme) -> Color32 {
    let lum = theme.accent.r() as u16 * 3 + theme.accent.g() as u16 * 6 + theme.accent.b() as u16;
    if lum > 1580 {
        Color32::from_rgb(16, 16, 18)
    } else {
        Color32::WHITE
    }
}

fn hover_t(ui: &egui::Ui, resp: &Response) -> f32 {
    ui.ctx()
        .animate_bool_with_time(resp.id.with("ag-hover"), resp.hovered(), 0.12)
}

fn pressed_rect(rect: Rect, resp: &Response) -> Rect {
    if resp.is_pointer_button_down_on() {
        rect.shrink(0.8)
    } else {
        rect
    }
}

fn radius(app: &OxideApp) -> f32 {
    if app.layout.is_elevated() {
        8.0
    } else {
        5.0
    }
}

fn surface_card(theme: &Theme) -> Color32 {
    if theme.dark {
        mix(theme.sidebar, theme.raised(), 0.55)
    } else {
        theme.bg
    }
}

fn surface_subtle(theme: &Theme) -> Color32 {
    if theme.dark {
        mix(theme.sidebar, theme.ground(), 0.42)
    } else {
        mix(theme.sidebar, theme.text, 0.035)
    }
}

fn edge_color(theme: &Theme) -> Color32 {
    if theme.dark {
        with_alpha(theme.text, 0.10)
    } else {
        with_alpha(theme.text, 0.13)
    }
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
        330.0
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

/// Render the Agent harness maximized across the entire editor workspace
/// (Antigravity / full-screen focus mode), with a centered reading column.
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
    let rad = radius(app);
    ui.spacing_mut().item_spacing = Vec2::ZERO;

    // 1. Top Agent Switcher & Toolbar (full width).
    header_bar(app, ui, theme, rad, show_close, maximized);

    // 2. Optional inline Settings or Protocol Logs drawer (centered when maximized).
    if app.agent.show_settings {
        centered_column(ui, maximized, |ui| settings_drawer(app, ui, theme, rad));
    }
    if app.agent.show_logs {
        centered_column(ui, maximized, |ui| logs_drawer(app, ui, theme, rad));
    }

    // 3. Allocate remaining vertical area: scrollable conversation + bottom composer stack.
    let pending_count = app.agent.pending_changes_count();
    let review_h = if pending_count > 0 {
        let extra = if app.agent.review_expanded {
            (pending_count.min(4) as f32) * 24.0 + 8.0
        } else {
            0.0
        };
        40.0 + extra
    } else {
        0.0
    };
    let attach_picker_h = if app.agent.show_attach_picker {
        142.0
    } else {
        0.0
    };
    let composer_h = (if maximized { 132.0 } else { 118.0 }) + review_h + attach_picker_h;

    let avail = ui.available_rect_before_wrap();
    let feed_h = (avail.height() - composer_h).max(120.0);
    let feed_rect = Rect::from_min_size(avail.min, Vec2::new(avail.width(), feed_h));
    let dock_rect = Rect::from_min_max(egui::pos2(avail.left(), feed_rect.bottom()), avail.max);

    // Conversation timeline / welcome.
    let mut feed_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(feed_rect)
            .id_salt(("agent-feed-area", maximized)),
    );
    feed_ui.shrink_clip_rect(feed_rect);
    conversation_feed(app, &mut feed_ui, theme, rad, maximized);

    // Bottom docked stack: Pending Review Bar + optional Attach Picker + Composer.
    let mut dock_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(dock_rect)
            .id_salt(("agent-dock-area", maximized)),
    );
    dock_ui.shrink_clip_rect(dock_rect);
    centered_column(&mut dock_ui, maximized, |ui| {
        if pending_count > 0 {
            pending_review_bar(app, ui, theme, rad);
        }
        if app.agent.show_attach_picker {
            attach_file_drawer(app, ui, theme, rad);
        }
        composer_box(app, ui, theme, rad, maximized);
    });

    // Keep repainting smoothly while thinking/streaming so timers stay live.
    if app.agent.is_busy() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(80));
    }
}

/// Center content in a comfortable 860px reading column when maximized; full width when docked.
fn centered_column(ui: &mut egui::Ui, maximized: bool, body: impl FnOnce(&mut egui::Ui)) {
    if !maximized {
        body(ui);
        return;
    }
    let avail = ui.available_width();
    let col_w = avail.min(860.0);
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

// ---------- Header Bar & Agent Switcher ----------

fn header_bar(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    show_close: bool,
    maximized: bool,
) {
    let bar_h = if maximized { 46.0 } else { 40.0 };
    let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), bar_h), Sense::hover());
    let p = ui.painter();
    p.line_segment(
        [
            egui::pos2(bar.left() + 8.0, bar.bottom() - 0.5),
            egui::pos2(bar.right() - 8.0, bar.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, with_alpha(theme.text, 0.07)),
    );

    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar.shrink2(Vec2::new(if maximized { 16.0 } else { 10.0 }, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 6.0;

    // Agent Switcher dropdown pill.
    let selected = app.agent.selected_agent();
    let detected = app.agent.selected_detected().cloned();
    let dot_col = status_dot_color(
        &app.agent.connection,
        detected.as_ref().is_some_and(|d| d.available()),
        theme,
    );
    let transport_tag = detected
        .as_ref()
        .map(|d| d.transport.badge())
        .unwrap_or("ACP");

    let switcher = agent_switcher_pill(&mut row, theme, rad, selected, dot_col, transport_tag);
    ui_menu::popup_menu(&switcher, theme)
        .id(egui::Id::new("agent-switcher-menu"))
        .show(|ui| {
            ui_menu::apply_style(ui, theme);
            ui.set_min_width(248.0);
            ui.spacing_mut().item_spacing.y = 2.0;

            let heading_r = ui
                .allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover())
                .0;
            ui.painter().text(
                egui::pos2(heading_r.left() + 8.0, heading_r.center().y),
                Align2::LEFT_CENTER,
                "SELECT ACP AGENT",
                bold(10.0),
                theme.dim,
            );

            let detected_list = app.agent.detected.clone();
            let mut pick_agent: Option<AgentKind> = None;
            for det in &detected_list {
                let is_sel = det.kind == selected;
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let mp = ui.painter();
                if is_sel {
                    mp.rect_filled(r, 6.0, ui_menu::open_fill(theme));
                } else if resp.hovered() {
                    mp.rect_filled(r, 6.0, ui_menu::hover_fill(theme));
                }

                // 2-letter agent monogram badge.
                let chip_r = Rect::from_center_size(
                    egui::pos2(r.left() + 18.0, r.center().y),
                    Vec2::new(22.0, 20.0),
                );
                let chip_bg = if is_sel {
                    with_alpha(theme.accent, 0.22)
                } else {
                    with_alpha(theme.text, 0.08)
                };
                let chip_fg = if is_sel { theme.accent } else { theme.text };
                mp.rect_filled(chip_r, 5.0, chip_bg);
                mp.text(
                    chip_r.center(),
                    Align2::CENTER_CENTER,
                    det.kind.short_badge(),
                    FontId::monospace(9.5),
                    chip_fg,
                );

                // Name + vendor.
                mp.text(
                    egui::pos2(chip_r.right() + 8.0, r.center().y - 5.5),
                    Align2::LEFT_CENTER,
                    det.kind.name(),
                    bold(12.0),
                    theme.text,
                );
                let sub = if det.available() {
                    format!("{}  ·  {}", det.kind.vendor(), det.transport.badge())
                } else {
                    format!("{}  ·  Not found", det.kind.vendor())
                };
                mp.text(
                    egui::pos2(chip_r.right() + 8.0, r.center().y + 7.5),
                    Align2::LEFT_CENTER,
                    sub,
                    FontId::proportional(10.0),
                    theme.dim,
                );

                // Availability dot + active checkmark on right.
                let status_c = if det.available() {
                    theme.git_added
                } else {
                    with_alpha(theme.dim, 0.5)
                };
                mp.circle_filled(egui::pos2(r.right() - 28.0, r.center().y), 3.3, status_c);
                if is_sel {
                    icons::codicon(
                        mp,
                        egui::pos2(r.right() - 12.0, r.center().y),
                        ci::CHECK,
                        13.0,
                        theme.accent,
                    );
                }

                if resp.clicked() {
                    pick_agent = Some(det.kind);
                    ui.close();
                }
            }
            if let Some(kind) = pick_agent {
                app.agent.select_agent(kind);
                app.save_config();
            }

            ui_menu::separator(ui, theme);
            if ui_menu::item(
                ui,
                theme,
                Some(ci::SETTINGS_GEAR),
                "Configure Harness...",
                "",
                true,
            )
            .clicked()
            {
                app.agent.show_settings = true;
                ui.close();
            }
            if ui_menu::item(
                ui,
                theme,
                Some(ci::REFRESH),
                "Redetect Installed CLIs",
                "",
                true,
            )
            .clicked()
            {
                app.agent.refresh_detection();
                ui.close();
            }
        });

    if maximized {
        let ws_name = app.workspace_name();
        row.add_space(4.0);
        row.label(
            egui::RichText::new(format!("{ws_name}  ·  Full Screen"))
                .size(11.5)
                .color(theme.dim),
        );
    }

    // Right toolbar icons.
    row.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        if show_close
            && tool_icon_btn(ui, theme, "ag-close", ci::CLOSE, "Close Agent Panel", false).clicked()
        {
            app.agent_open = false;
            app.agent_maximized = false;
            app.save_config();
        }
        if maximized {
            if restore_split_btn(ui, theme, rad)
                .on_hover_text("Restore Split View (Ctrl+Shift+L)")
                .clicked()
            {
                app.toggle_agent_maximized();
            }
        } else if tool_icon_btn(
            ui,
            theme,
            "ag-maximize",
            ci::SCREEN_FULL,
            "Maximize Agent Full Screen (Ctrl+Shift+L)",
            false,
        )
        .clicked()
        {
            app.toggle_agent_maximized();
        }
        if tool_icon_btn(
            ui,
            theme,
            "ag-settings",
            ci::SETTINGS_GEAR,
            "ACP Harness Settings",
            app.agent.show_settings,
        )
        .clicked()
        {
            app.agent.show_settings = !app.agent.show_settings;
            if app.agent.show_settings {
                app.agent.show_logs = false;
            }
        }
        if tool_icon_btn(
            ui,
            theme,
            "ag-logs",
            ci::TERMINAL,
            "ACP Connection & Protocol Log",
            app.agent.show_logs,
        )
        .clicked()
        {
            app.agent.show_logs = !app.agent.show_logs;
            if app.agent.show_logs {
                app.agent.show_settings = false;
            }
        }
        if tool_icon_btn(ui, theme, "ag-new-chat", ci::ADD, "New Chat Session", false).clicked() {
            app.agent.new_chat();
        }
    });
}

fn agent_switcher_pill(
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    agent: AgentKind,
    dot_col: Color32,
    tag: &str,
) -> Response {
    let name_g = ui
        .painter()
        .layout_no_wrap(agent.name().to_string(), bold(12.0), theme.text);
    let tag_g = ui
        .painter()
        .layout_no_wrap(tag.to_string(), FontId::monospace(9.5), theme.accent);
    let w = 10.0 + 8.0 + 7.0 + name_g.size().x + 6.0 + tag_g.size().x + 10.0 + 18.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Switch active coding agent");
    let ht = hover_t(ui, &resp);
    let r = pressed_rect(rect, &resp);
    let p = ui.painter();
    let fill = mix(surface_card(theme), theme.raised(), 0.4 * ht);
    p.rect_filled(r, rad.min(7.0), fill);
    icons::rect_outline(
        p,
        r,
        mix(edge_color(theme), theme.accent, 0.45 * ht),
        1.0,
        rad.min(7.0),
    );

    let cy = r.center().y;
    let dot_c = egui::pos2(r.left() + 12.0, cy);
    p.circle_filled(dot_c, 5.5, with_alpha(dot_col, 0.22));
    p.circle_filled(dot_c, 3.1, dot_col);

    let nx = r.left() + 23.0;
    p.galley(
        egui::pos2(nx, cy - name_g.size().y / 2.0),
        name_g.clone(),
        theme.text,
    );

    let tag_x = nx + name_g.size().x + 6.0;
    let tag_r = Rect::from_min_size(
        egui::pos2(tag_x, cy - 8.0),
        Vec2::new(tag_g.size().x + 8.0, 16.0),
    );
    p.rect_filled(tag_r, 4.0, with_alpha(theme.accent, 0.16));
    p.galley(
        egui::pos2(tag_r.left() + 4.0, cy - tag_g.size().y / 2.0),
        tag_g,
        theme.accent,
    );

    icons::codicon(
        p,
        egui::pos2(r.right() - 10.0, cy),
        ci::CHEVRON_DOWN,
        12.0,
        theme.dim,
    );
    resp
}

fn tool_icon_btn(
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

fn restore_split_btn(ui: &mut egui::Ui, theme: &Theme, rad: f32) -> Response {
    let g =
        ui.painter()
            .layout_no_wrap("Split View".into(), FontId::proportional(11.5), theme.text);
    let w = 8.0 + 14.0 + 5.0 + g.size().x + 9.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ht = hover_t(ui, &resp);
    let r = pressed_rect(rect, &resp);
    let p = ui.painter();
    p.rect_filled(
        r,
        rad.min(7.0),
        mix(surface_card(theme), theme.raised(), 0.55 * ht),
    );
    icons::rect_outline(
        p,
        r,
        mix(edge_color(theme), theme.accent, 0.5 * ht),
        1.0,
        rad.min(7.0),
    );
    icons::codicon(
        p,
        egui::pos2(r.left() + 14.0, r.center().y),
        ci::SCREEN_NORMAL,
        13.0,
        mix(theme.dim, theme.accent, ht),
    );
    p.galley(
        egui::pos2(r.left() + 26.0, r.center().y - g.size().y / 2.0),
        g,
        theme.text,
    );
    resp
}

fn status_dot_color(conn: &ConnectionState, available: bool, theme: &Theme) -> Color32 {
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

// ---------- Settings & Logs Drawers ----------

fn settings_drawer(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme, rad: f32) {
    let mut changed_cfg = false;
    let selected = app.agent.selected_agent();
    let detected = app.agent.selected_detected().cloned();

    egui::Frame::NONE
        .fill(surface_subtle(theme))
        .inner_margin(Margin::symmetric(12, 10))
        .stroke(Stroke::new(1.0_f32, with_alpha(theme.text, 0.07)))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 7.0;
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("{} Harness Configuration", selected.name()))
                        .font(bold(11.5))
                        .color(theme.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small_pill_btn(ui, theme, rad, "Done", false).clicked() {
                        app.agent.show_settings = false;
                    }
                });
            });

            // Detected command summary.
            let status_line = match &detected {
                Some(d) if d.available() => {
                    format!("Detected ({}): {}", d.transport.badge(), d.display_cmd)
                }
                _ => selected.install_hint().to_string(),
            };
            ui.label(
                egui::RichText::new(status_line)
                    .font(FontId::monospace(10.5))
                    .color(if detected.as_ref().is_some_and(|d| d.available()) {
                        theme.dim
                    } else {
                        theme.error
                    }),
            );

            if ui
                .checkbox(
                    &mut app.agent.settings.auto_approve_tools,
                    egui::RichText::new("Auto-approve ACP tool permissions")
                        .size(11.5)
                        .color(theme.text),
                )
                .changed()
            {
                changed_cfg = true;
            }
            if ui
                .checkbox(
                    &mut app.agent.settings.include_active_file,
                    egui::RichText::new("Include active editor file context")
                        .size(11.5)
                        .color(theme.text),
                )
                .changed()
            {
                changed_cfg = true;
            }

            if let Some(pkg) = selected.npx_acp_package() {
                let ovr = app.agent.override_mut(selected);
                if ui
                    .checkbox(
                        &mut ovr.prefer_acp_adapter,
                        egui::RichText::new(format!("Use npx ACP adapter ({pkg})"))
                            .size(11.5)
                            .color(theme.text),
                    )
                    .changed()
                {
                    changed_cfg = true;
                }
            }

            ui.label(
                egui::RichText::new("Custom ACP command override (optional)")
                    .size(11.0)
                    .color(theme.dim),
            );
            let ovr = app.agent.override_mut(selected);
            let cmd_resp = ui.add(
                egui::TextEdit::singleline(&mut ovr.command)
                    .hint_text("e.g. agy acp, opencode acp, claude-agent-acp")
                    .font(FontId::monospace(11.0))
                    .desired_width(f32::INFINITY),
            );
            if cmd_resp.changed() {
                changed_cfg = true;
            }

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if small_pill_btn(ui, theme, rad, "Redetect CLIs", false).clicked() {
                    app.agent.refresh_detection();
                }
                if small_pill_btn(ui, theme, rad, "Connect ACP", true).clicked() {
                    app.agent.disconnect();
                    app.agent.refresh_detection();
                    app.agent.connect_now();
                }
            });
        });

    if changed_cfg {
        app.agent.disconnect();
        app.agent.refresh_detection();
        app.save_config();
    }
}

fn logs_drawer(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme, rad: f32) {
    egui::Frame::NONE
        .fill(surface_subtle(theme))
        .inner_margin(Margin::symmetric(12, 8))
        .stroke(Stroke::new(1.0_f32, with_alpha(theme.text, 0.07)))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("ACP Protocol Log")
                        .font(bold(11.5))
                        .color(theme.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if small_pill_btn(ui, theme, rad, "Hide", false).clicked() {
                        app.agent.show_logs = false;
                    }
                    if small_pill_btn(ui, theme, rad, "Clear", false).clicked() {
                        app.agent.logs.clear();
                    }
                });
            });
            egui::ScrollArea::vertical()
                .id_salt("agent-logs-scroll")
                .max_height(120.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if app.agent.logs.is_empty() {
                        ui.label(
                            egui::RichText::new("No protocol events recorded yet.")
                                .size(11.0)
                                .color(theme.dim),
                        );
                    } else {
                        for line in &app.agent.logs {
                            ui.label(
                                egui::RichText::new(line)
                                    .font(FontId::monospace(10.5))
                                    .color(theme.dim),
                            );
                        }
                    }
                });
        });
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

    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(("agent-chat-scroll", maximized))
        .auto_shrink([false, false]);
    if app.agent.scroll_to_bottom {
        scroll = scroll.stick_to_bottom(true);
    }

    // Deferred UI actions collected while rendering messages.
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

    let msg_count = app.agent.messages.len();
    scroll.show(ui, |ui| {
        centered_column(ui, maximized, |ui| {
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(10, if maximized { 18 } else { 10 }))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = if maximized { 14.0 } else { 10.0 };
                    for m_idx in 0..msg_count {
                        let msg = app.agent.messages[m_idx].clone();
                        match msg.role {
                            MessageRole::User => {
                                render_user_message(ui, theme, rad, &msg);
                            }
                            MessageRole::Assistant => {
                                render_assistant_message(
                                    app,
                                    ui,
                                    theme,
                                    rad,
                                    maximized,
                                    &msg,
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
                    ui.add_space(8.0);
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

fn empty_welcome(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme, rad: f32, maximized: bool) {
    let selected = app.agent.selected_agent();
    let detected = app.agent.selected_detected().cloned();
    let avail = detected.as_ref().is_some_and(|d| d.available());
    let has_active = app.active.is_some();

    let mut chosen_prompt: Option<String> = None;
    let mut pick_agent: Option<AgentKind> = None;

    egui::ScrollArea::vertical()
        .id_salt(("agent-welcome-scroll", maximized))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            centered_column(ui, maximized, |ui| {
                egui::Frame::NONE
                    .inner_margin(Margin::symmetric(14, if maximized { 56 } else { 18 }))
                    .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 12.0;

                    // Calm icon mark + title.
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let (mark_r, _) =
                            ui.allocate_exact_size(Vec2::new(34.0, 34.0), Sense::hover());
                        let p = ui.painter();
                        p.rect_filled(mark_r, rad, with_alpha(theme.accent, 0.14));
                        icons::rect_outline(p, mark_r, with_alpha(theme.accent, 0.35), 1.0, rad);
                        icons::codicon(p, mark_r.center(), ci::CHAT_SPARKLE, 18.0, theme.accent);

                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(
                                egui::RichText::new("ACP Agent Harness")
                                    .font(bold(14.0))
                                    .color(theme.text),
                            );
                            let sub = if avail {
                                let d = detected.as_ref().unwrap();
                                format!(
                                    "{} ready via {} ({})",
                                    selected.name(),
                                    d.transport.badge(),
                                    d.display_cmd
                                )
                            } else {
                                format!("{} CLI not detected on PATH", selected.name())
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(sub).size(11.5).color(if avail {
                                        theme.dim
                                    } else {
                                        theme.error
                                    }),
                                )
                                .wrap(),
                            );
                        });
                    });

                    // Missing binary hint card if unavailable.
                    if !avail {
                        egui::Frame::NONE
                            .fill(with_alpha(theme.error, 0.08))
                            .corner_radius(CornerRadius::same(rad as u8))
                            .stroke(Stroke::new(1.0_f32, with_alpha(theme.error, 0.32)))
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 6.0;
                                ui.label(
                                    egui::RichText::new(selected.install_hint())
                                        .size(11.5)
                                        .color(theme.text),
                                );
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if small_pill_btn(ui, theme, rad, "Configure Command", true)
                                        .clicked()
                                    {
                                        app.agent.show_settings = true;
                                    }
                                    if small_pill_btn(ui, theme, rad, "Redetect", false).clicked() {
                                        app.agent.refresh_detection();
                                    }
                                });
                            });
                    }

                    // Quick 5-Agent Selector Grid.
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.label(
                            egui::RichText::new("AGENTS")
                                .font(bold(10.0))
                                .color(theme.dim),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                            for det in &app.agent.detected {
                                let is_sel = det.kind == selected;
                                let g = ui.painter().layout_no_wrap(
                                    det.kind.name().to_string(),
                                    FontId::proportional(11.5),
                                    theme.text,
                                );
                                let w = 10.0 + 7.0 + 6.0 + g.size().x + 10.0;
                                let (r, resp) = ui.allocate_exact_size(
                                    Vec2::new(w, 26.0),
                                    Sense::click(),
                                );
                                let resp = resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(if det.available() {
                                        format!("{} ({})", det.display_cmd, det.transport.badge())
                                    } else {
                                        det.kind.install_hint().to_string()
                                    });
                                let ht = hover_t(ui, &resp);
                                let rr = pressed_rect(r, &resp);
                                let p = ui.painter();
                                let fill = if is_sel {
                                    with_alpha(theme.accent, 0.16)
                                } else {
                                    mix(surface_card(theme), theme.raised(), 0.5 * ht)
                                };
                                p.rect_filled(rr, rad.min(7.0), fill);
                                icons::rect_outline(
                                    p,
                                    rr,
                                    if is_sel {
                                        with_alpha(theme.accent, 0.6)
                                    } else {
                                        edge_color(theme)
                                    },
                                    1.0,
                                    rad.min(7.0),
                                );
                                let dot = if det.available() {
                                    theme.git_added
                                } else {
                                    with_alpha(theme.dim, 0.45)
                                };
                                p.circle_filled(egui::pos2(rr.left() + 11.0, rr.center().y), 3.0, dot);
                                p.galley(
                                    egui::pos2(rr.left() + 20.0, rr.center().y - g.size().y / 2.0),
                                    g,
                                    if is_sel { theme.text } else { mix(theme.dim, theme.text, 0.65 + 0.35 * ht) },
                                );
                                if resp.clicked() {
                                    pick_agent = Some(det.kind);
                                }
                            }
                        });
                    });

                    // Quick starter prompts.
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 5.0;
                        ui.label(
                            egui::RichText::new("QUICK ACTIONS")
                                .font(bold(10.0))
                                .color(theme.dim),
                        );
                        let starters: [(char, &str, &str); 3] = if has_active {
                            [
                                (
                                    ci::CODE,
                                    "Explain active file",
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
                        for (glyph, title, prompt) in starters {
                            let (r, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 32.0),
                                Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let ht = hover_t(ui, &resp);
                            let rr = pressed_rect(r, &resp);
                            let p = ui.painter();
                            p.rect_filled(
                                rr,
                                rad,
                                mix(surface_card(theme), theme.raised(), 0.5 * ht),
                            );
                            icons::rect_outline(
                                p,
                                rr,
                                mix(edge_color(theme), theme.accent, 0.4 * ht),
                                1.0,
                                rad,
                            );
                            icons::codicon(
                                p,
                                egui::pos2(rr.left() + 16.0, rr.center().y),
                                glyph,
                                13.5,
                                mix(theme.dim, theme.accent, ht),
                            );
                            p.text(
                                egui::pos2(rr.left() + 30.0, rr.center().y),
                                Align2::LEFT_CENTER,
                                title,
                                FontId::proportional(12.0),
                                theme.text,
                            );
                            icons::codicon(
                                p,
                                egui::pos2(rr.right() - 14.0, rr.center().y),
                                ci::ARROW_RIGHT,
                                12.0,
                                with_alpha(theme.dim, 0.4 + 0.6 * ht),
                            );
                            if resp.clicked() {
                                chosen_prompt = Some(prompt.to_string());
                            }
                        }
                    });
                });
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

// ---------- Message Rendering ----------

fn render_user_message(ui: &mut egui::Ui, theme: &Theme, rad: f32, msg: &crate::acp::ChatMessage) {
    egui::Frame::NONE
        .fill(surface_card(theme))
        .corner_radius(CornerRadius::same(rad as u8))
        .stroke(Stroke::new(1.0_f32, edge_color(theme)))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;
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
                    for rel in &msg.attached_files {
                        let g = ui.painter().layout_no_wrap(
                            rel.clone(),
                            FontId::monospace(10.0),
                            theme.dim,
                        );
                        let (r, _) = ui.allocate_exact_size(
                            Vec2::new(g.size().x + 22.0, 18.0),
                            Sense::hover(),
                        );
                        let p = ui.painter();
                        p.rect_filled(r, 4.5, with_alpha(theme.text, 0.06));
                        icons::codicon(
                            p,
                            egui::pos2(r.left() + 9.0, r.center().y),
                            ci::FILE_CODE,
                            10.5,
                            theme.dim,
                        );
                        p.galley(
                            egui::pos2(r.left() + 17.0, r.center().y - g.size().y / 2.0),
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

        // Assistant header line: compact badge + agent name + live pulse if active.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (badge_r, _) = ui.allocate_exact_size(Vec2::new(20.0, 18.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(badge_r, 4.5, with_alpha(theme.accent, 0.18));
            p.text(
                badge_r.center(),
                Align2::CENTER_CENTER,
                msg.agent.short_badge(),
                FontId::monospace(9.0),
                theme.accent,
            );
            ui.label(
                egui::RichText::new(msg.agent.name())
                    .font(bold(11.5))
                    .color(theme.text),
            );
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

        // Empty streaming placeholder before the first token arrives.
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
                .corner_radius(CornerRadius::same(rad as u8))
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
        .corner_radius(CornerRadius::same(rad as u8))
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

    // Crisp 2.5px left accent rail.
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
        .corner_radius(CornerRadius::same(rad as u8))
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
        .corner_radius(CornerRadius::same(rad as u8))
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
    let border_col = match change.status {
        ChangeStatus::Pending => with_alpha(theme.accent, 0.40),
        ChangeStatus::Accepted => with_alpha(theme.git_added, 0.42),
        ChangeStatus::Rejected => edge_color(theme),
    };

    egui::Frame::NONE
        .fill(theme.bg)
        .corner_radius(CornerRadius::same(rad as u8))
        .stroke(Stroke::new(1.0_f32, border_col))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            // Header row.
            let (hdr_r, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(
                hdr_r,
                CornerRadius {
                    nw: rad as u8,
                    ne: rad as u8,
                    sw: if change.expanded { 0 } else { rad as u8 },
                    se: if change.expanded { 0 } else { rad as u8 },
                },
                surface_card(theme),
            );

            // Expand chevron button.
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

            // Right-side controls: Diff view icon + +N / -M + kind badge.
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

            // Kind chip (NEW / MOD / DEL).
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

            // File icon + clickable relative path.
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

            // Expanded inline diff preview.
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

            // Action footer row: Accept / Reject (or status + undo).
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
    // Select changed lines plus surrounding context.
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

// ---------- Lightweight Markdown + Syntax-Highlighted Code Blocks ----------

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

    egui::Frame::NONE
        .fill(theme.bg)
        .corner_radius(CornerRadius::same(rad as u8))
        .stroke(Stroke::new(1.0_f32, edge_color(theme)))
        .inner_margin(Margin::ZERO)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            // Code header strip: language + Copy / Insert buttons.
            let (hdr_r, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
            ui.painter().rect_filled(
                hdr_r,
                CornerRadius {
                    nw: rad as u8,
                    ne: rad as u8,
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

            // Syntax-highlighted code body.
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

// ---------- Pending Changes Sticky Review Bar ----------

fn pending_review_bar(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme, rad: f32) {
    let count = app.agent.pending_changes_count();
    let (added, removed) = app.agent.pending_diff_totals();
    let mut do_accept_all = false;
    let mut do_reject_all = false;
    let mut open_diff_id: Option<u64> = None;

    egui::Frame::NONE
        .fill(surface_card(theme))
        .stroke(Stroke::new(1.0_f32, with_alpha(theme.text, 0.08)))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let chev = if app.agent.review_expanded {
                    ci::CHEVRON_DOWN
                } else {
                    ci::CHEVRON_RIGHT
                };
                let label = format!("{count} file{} changed", if count == 1 { "" } else { "s" });
                let lg = ui.painter().layout_no_wrap(label, bold(11.5), theme.text);
                let (sr, sresp) =
                    ui.allocate_exact_size(Vec2::new(lg.size().x + 18.0, 24.0), Sense::click());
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
                    ui.spacing_mut().item_spacing.x = 5.0;
                    if semantic_action_btn(
                        ui,
                        theme,
                        rad,
                        ci::CHECK_ALL,
                        "Accept All",
                        theme.git_added,
                        true,
                    )
                    .clicked()
                    {
                        do_accept_all = true;
                    }
                    if semantic_action_btn(
                        ui,
                        theme,
                        rad,
                        ci::DISCARD,
                        "Reject All",
                        theme.error,
                        false,
                    )
                    .clicked()
                    {
                        do_reject_all = true;
                    }
                });
            });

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

// ---------- Attach Workspace File Drawer ----------

fn attach_file_drawer(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme, rad: f32) {
    if app.file_list.is_empty() {
        app.refresh_file_list();
    }
    let cwd = app.cwd();
    let mut pick_path: Option<PathBuf> = None;

    egui::Frame::NONE
        .fill(surface_subtle(theme))
        .stroke(Stroke::new(1.0_f32, with_alpha(theme.text, 0.08)))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut app.agent.attach_query)
                        .hint_text("Filter workspace files to attach...")
                        .font(FontId::proportional(11.5))
                        .desired_width((ui.available_width() - 52.0).max(80.0)),
                );
                if small_pill_btn(ui, theme, rad, "Close", false).clicked() {
                    app.agent.show_attach_picker = false;
                }
            });
            let q = app.agent.attach_query.trim().to_ascii_lowercase();
            let matches: Vec<PathBuf> = app
                .file_list
                .iter()
                .filter(|p| q.is_empty() || p.to_string_lossy().to_ascii_lowercase().contains(&q))
                .take(12)
                .cloned()
                .collect();
            egui::ScrollArea::vertical()
                .id_salt("agent-attach-scroll")
                .max_height(96.0)
                .show(ui, |ui| {
                    for rel in matches {
                        let label = rel.to_string_lossy().into_owned();
                        let (r, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 22.0),
                            Sense::click(),
                        );
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.hovered() {
                            ui.painter().rect_filled(r, 4.0, theme.list_hover);
                        }
                        let ir = Rect::from_center_size(
                            egui::pos2(r.left() + 10.0, r.center().y),
                            Vec2::new(12.0, 12.0),
                        );
                        icons::draw_file_icon(ui.painter(), ir, &label);
                        ui.painter().text(
                            egui::pos2(ir.right() + 6.0, r.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(11.0),
                            theme.text,
                        );
                        if resp.clicked() {
                            pick_path = Some(cwd.join(&rel));
                        }
                    }
                });
        });

    if let Some(path) = pick_path {
        if !app.agent.attached_files.contains(&path) {
            app.agent.attached_files.push(path);
        }
        app.agent.show_attach_picker = false;
        app.agent.attach_query.clear();
    }
}

// ---------- Composer Box ----------

fn composer_box(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme, rad: f32, maximized: bool) {
    let selected = app.agent.selected_agent();
    let busy = app.agent.is_busy();
    let input_id = ui.id().with("agent-composer-input");

    // Enter sends, Shift+Enter inserts a newline.
    let mut trigger_send = false;
    if !busy
        && ui.memory(|m| m.has_focus(input_id))
        && ui.input_mut(|i| {
            let enter = i.key_pressed(egui::Key::Enter) && !i.modifiers.shift;
            if enter {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
            }
            enter
        })
    {
        trigger_send = true;
    }

    let active_rel = app.active.as_ref().map(|p| {
        app.workspace
            .as_ref()
            .map(|w| w.rel_path(p))
            .unwrap_or_else(|| {
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
    });

    egui::Frame::NONE
        .inner_margin(Margin {
            left: 10,
            right: 10,
            top: 6,
            bottom: 10,
        })
        .show(ui, |ui| {
            let focused = ui.memory(|m| m.has_focus(input_id));
            egui::Frame::NONE
                .fill(theme.bg)
                .corner_radius(CornerRadius::same(rad as u8))
                .stroke(Stroke::new(
                    1.0_f32,
                    if focused {
                        theme.accent
                    } else {
                        edge_color(theme)
                    },
                ))
                .inner_margin(Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 5.0;

                    // Context chips row: @ Attach + active file pill + attached files.
                    let mut remove_idx: Option<usize> = None;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        if context_chip(
                            ui,
                            theme,
                            Some(ci::ADD),
                            "Context",
                            app.agent.show_attach_picker,
                            false,
                        )
                        .clicked()
                        {
                            app.agent.show_attach_picker = !app.agent.show_attach_picker;
                        }
                        if let Some(ref rel) = active_rel {
                            let short = rel.rsplit(['/', '\\']).next().unwrap_or(rel);
                            let active_on = app.agent.settings.include_active_file;
                            if context_chip(
                                ui,
                                theme,
                                Some(ci::FILE_CODE),
                                short,
                                active_on,
                                active_on,
                            )
                            .on_hover_text(if active_on {
                                format!("Active file attached: {rel} (click to exclude)")
                            } else {
                                format!("Click to attach active file: {rel}")
                            })
                            .clicked()
                            {
                                app.agent.settings.include_active_file = !active_on;
                            }
                        }
                        for (idx, path) in app.agent.attached_files.iter().enumerate() {
                            let short = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            if context_chip(ui, theme, Some(ci::FILE), &short, true, true)
                                .on_hover_text("Click to remove attached file")
                                .clicked()
                            {
                                remove_idx = Some(idx);
                            }
                        }
                    });
                    if let Some(idx) = remove_idx {
                        app.agent.attached_files.remove(idx);
                    }

                    // Multiline prompt text input.
                    egui::ScrollArea::vertical()
                        .id_salt(("agent-input-scroll", maximized))
                        .max_height(if maximized { 92.0 } else { 64.0 })
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut app.agent.input)
                                    .id(input_id)
                                    .frame(false)
                                    .hint_text(
                                        egui::RichText::new(format!(
                                            "Ask {} to edit, fix, or explain... (Enter to send)",
                                            selected.name()
                                        ))
                                        .color(with_alpha(theme.dim, 0.9)),
                                    )
                                    .font(FontId::proportional(if maximized { 13.0 } else { 12.5 }))
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(if maximized { 3 } else { 2 }),
                            );
                        });

                    // Bottom bar inside composer: status hint left, Send/Stop right.
                    ui.horizontal(|ui| {
                        let status_txt = match &app.agent.connection {
                            ConnectionState::Ready { server_label } => server_label.clone(),
                            ConnectionState::Connecting => "Connecting ACP...".into(),
                            ConnectionState::Running => format!("{} running...", selected.name()),
                            ConnectionState::NotInstalled => {
                                format!("{} not installed", selected.name())
                            }
                            ConnectionState::Error(_) => "Connection error".into(),
                            ConnectionState::Idle => {
                                let badge = app
                                    .agent
                                    .selected_detected()
                                    .map(|d| d.transport.badge())
                                    .unwrap_or("ACP");
                                format!("{} · {badge}", selected.name())
                            }
                        };
                        ui.label(egui::RichText::new(status_txt).size(10.5).color(theme.dim));

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if busy {
                                if semantic_action_btn(
                                    ui,
                                    theme,
                                    rad,
                                    ci::DEBUG_STOP,
                                    "Stop",
                                    theme.error,
                                    true,
                                )
                                .clicked()
                                {
                                    app.agent.cancel_turn();
                                }
                            } else {
                                let can_send = !app.agent.input.trim().is_empty();
                                let (btn_r, resp) =
                                    ui.allocate_exact_size(Vec2::new(62.0, 24.0), Sense::click());
                                let resp = resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Send prompt (Enter)");
                                let ht = hover_t(ui, &resp);
                                let r = pressed_rect(btn_r, &resp);
                                let p = ui.painter();
                                let fill = if can_send {
                                    mix(theme.accent, theme.text, 0.10 * ht)
                                } else {
                                    with_alpha(theme.text, 0.08)
                                };
                                let fg = if can_send {
                                    on_accent(theme)
                                } else {
                                    theme.dim
                                };
                                p.rect_filled(r, rad.min(6.0), fill);
                                icons::codicon(
                                    p,
                                    egui::pos2(r.left() + 14.0, r.center().y),
                                    ci::ARROW_UP,
                                    12.5,
                                    fg,
                                );
                                p.text(
                                    egui::pos2(r.left() + 24.0, r.center().y),
                                    Align2::LEFT_CENTER,
                                    "Send",
                                    bold(11.0),
                                    fg,
                                );
                                if resp.clicked() && can_send {
                                    trigger_send = true;
                                }
                            }
                        });
                    });
                });
        });

    if trigger_send {
        let prompt = std::mem::take(&mut app.agent.input);
        submit_prompt(app, prompt);
    }
}

// ---------- Compact Reusable Primitives ----------

fn context_chip(
    ui: &mut egui::Ui,
    theme: &Theme,
    glyph: Option<char>,
    label: &str,
    active: bool,
    removable: bool,
) -> Response {
    let fg = if active { theme.text } else { theme.dim };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(10.5), fg);
    let icon_w = if glyph.is_some() { 14.0 } else { 0.0 };
    let rem_w = if removable { 12.0 } else { 0.0 };
    let w = 6.0 + icon_w + g.size().x + rem_w + 6.0;
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let ht = hover_t(ui, &resp);
    let p = ui.painter();
    let fill = if active {
        with_alpha(theme.accent, 0.14 + 0.06 * ht)
    } else {
        with_alpha(theme.text, 0.05 + 0.05 * ht)
    };
    p.rect_filled(r, 5.0, fill);
    if active {
        icons::rect_outline(p, r, with_alpha(theme.accent, 0.35), 1.0, 5.0);
    }
    let mut x = r.left() + 6.0;
    if let Some(gl) = glyph {
        icons::codicon(
            p,
            egui::pos2(x + 5.0, r.center().y),
            gl,
            11.0,
            if active { theme.accent } else { theme.dim },
        );
        x += 14.0;
    }
    p.galley(egui::pos2(x, r.center().y - g.size().y / 2.0), g, fg);
    if removable {
        icons::codicon(
            p,
            egui::pos2(r.right() - 8.0, r.center().y),
            ci::CLOSE,
            9.5,
            theme.dim,
        );
    }
    resp
}

fn semantic_action_btn(
    ui: &mut egui::Ui,
    theme: &Theme,
    rad: f32,
    glyph: char,
    label: &str,
    color: Color32,
    solid: bool,
) -> Response {
    let fg = if solid {
        let lum = color.r() as u16 * 3 + color.g() as u16 * 6 + color.b() as u16;
        if lum > 1580 {
            Color32::from_rgb(16, 16, 18)
        } else {
            Color32::WHITE
        }
    } else {
        color
    };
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

fn small_pill_btn(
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
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 16.0, 22.0), Sense::click());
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

fn submit_prompt(app: &mut OxideApp, prompt: String) {
    if prompt.trim().is_empty() {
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
