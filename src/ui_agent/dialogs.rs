//! Centered modal dialogs for the Agent harness:
//! - Add / Edit custom or pasted context text
//! - Agent settings (connection status, custom command, npx adapter, active file)
//! - Protocol log viewer

use eframe::egui::{self, Align2, FontId, Vec2};

use crate::acp::context::ContextItem;
use crate::acp::ConnectionState;
use crate::app::OxideApp;
use crate::icons::ci;
use crate::theme::Theme;
use crate::ui_menu::{self, BtnKind};

use super::{bold, status_dot_color, with_alpha};

/// Render any open Agent modal dialogs above the main workspace.
pub fn show_dialogs(app: &mut OxideApp, ctx: &egui::Context) {
    let theme = app.theme.clone();
    if app.agent.ui.custom_dialog.is_some() {
        custom_context_dialog(app, ctx, &theme);
    } else if app.agent.ui.settings_open {
        settings_dialog(app, ctx, &theme);
    } else if app.agent.ui.log_open {
        protocol_log_dialog(app, ctx, &theme);
    }
}

fn apply_dialog_input_visuals(ui: &mut egui::Ui, theme: &Theme) {
    ui_menu::dialog_input_style(ui, theme);
    let v = &mut ui.style_mut().visuals;
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, theme.text);
    v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, theme.text);
    v.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, theme.text);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, theme.text);
}

fn custom_context_dialog(app: &mut OxideApp, ctx: &egui::Context, theme: &Theme) {
    let backdrop_clicked = ui_menu::dialog_backdrop(ctx, "agent-custom-backdrop", theme);
    let mut close = backdrop_clicked;
    let mut save = false;
    let mut paste_err: Option<String> = None;

    let is_editing = app
        .agent
        .ui
        .custom_dialog
        .as_ref()
        .is_some_and(|d| d.editing.is_some());
    let title_str = if is_editing {
        "Edit context"
    } else {
        "Add context"
    };

    ui_menu::dialog_window("agent-custom-dialog", theme, ctx)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .min_width(520.0)
        .max_width(520.0)
        .show(ctx, |ui| {
            apply_dialog_input_visuals(ui, theme);
            if ui_menu::dialog_header(ui, theme, Some(ci::COMMENT), title_str, false) {
                close = true;
            }
            ui.add_space(4.0);

            let Some(dlg) = app.agent.ui.custom_dialog.as_mut() else {
                return;
            };
            ui.spacing_mut().item_spacing.y = 7.0;

            ui.label(
                egui::RichText::new("Title (optional)")
                    .font(bold(11.5))
                    .color(theme.dim),
            );
            ui.add(
                egui::TextEdit::singleline(&mut dlg.title)
                    .text_color(theme.text)
                    .hint_text("e.g. Error log, API contract, Constraint")
                    .font(FontId::proportional(12.5))
                    .desired_width(f32::INFINITY),
            );

            ui.add_space(2.0);
            ui.label(
                egui::RichText::new("Content")
                    .font(bold(11.5))
                    .color(theme.dim),
            );
            egui::ScrollArea::vertical()
                .id_salt("agent-custom-body-scroll")
                .min_scrolled_height(180.0)
                .max_height(260.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut dlg.text)
                            .text_color(theme.text)
                            .hint_text("Paste logs, stack traces, specs, or instructions...")
                            .font(FontId::monospace(12.0))
                            .desired_width(f32::INFINITY)
                            .desired_rows(10),
                    );
                });

            let lines = if dlg.text.is_empty() {
                0
            } else {
                dlg.text.lines().count()
            };
            let chars = dlg.text.chars().count();
            let can_save = !dlg.text.trim().is_empty();

            ui_menu::dialog_footer_space(ui, theme);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if ui_menu::dialog_button(ui, theme, "Paste clipboard", BtnKind::Secondary)
                    .clicked()
                {
                    match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
                        Ok(text) => dlg.text = text,
                        Err(err) => paste_err = Some(format!("Could not read clipboard: {err}")),
                    }
                }
                ui.label(
                    egui::RichText::new(format!("{lines} lines · {chars} chars"))
                        .size(11.0)
                        .color(theme.dim),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let save_lbl = if is_editing { "Save" } else { "Add to chat" };
                    ui.add_enabled_ui(can_save, |ui| {
                        if ui_menu::dialog_button(ui, theme, save_lbl, BtnKind::Primary).clicked() {
                            save = true;
                        }
                    });
                    if ui_menu::dialog_button(ui, theme, "Cancel", BtnKind::Secondary).clicked() {
                        close = true;
                    }
                });
            });
        });

    if let Some(err) = paste_err {
        app.agent.notice = Some(err);
    }
    if save {
        if let Some(dlg) = app.agent.ui.custom_dialog.take() {
            if let Some(idx) = dlg.editing {
                if let Some(slot) = app.agent.context.get_mut(idx) {
                    let was_pasted = matches!(slot, ContextItem::Pasted { .. });
                    *slot = if was_pasted && dlg.title.trim().is_empty() {
                        ContextItem::Pasted { text: dlg.text }
                    } else {
                        ContextItem::Custom {
                            title: dlg.title.trim().to_string(),
                            text: dlg.text,
                        }
                    };
                }
            } else {
                app.agent.context.push(ContextItem::Custom {
                    title: dlg.title.trim().to_string(),
                    text: dlg.text,
                });
            }
        }
    } else if close {
        app.agent.ui.custom_dialog = None;
    }
}

fn settings_dialog(app: &mut OxideApp, ctx: &egui::Context, theme: &Theme) {
    let backdrop_clicked = ui_menu::dialog_backdrop(ctx, "agent-settings-backdrop", theme);
    let mut close = backdrop_clicked;
    let mut redetect = false;
    let mut reconnect = false;
    let mut changed_cfg = false;

    let selected = app.agent.selected_agent();
    let detected = app.agent.selected_detected().cloned();
    let avail = detected.as_ref().is_some_and(|d| d.available());
    let dot_col = status_dot_color(&app.agent.connection, avail, theme);
    let state_txt = match &app.agent.connection {
        ConnectionState::Ready { server_label } => format!("Connected · {server_label}"),
        ConnectionState::Connecting => "Connecting...".into(),
        ConnectionState::Running => "Running turn...".into(),
        ConnectionState::NotInstalled => "Not installed".into(),
        ConnectionState::Error(msg) => format!("Error: {msg}"),
        ConnectionState::Idle => {
            if avail {
                "Ready".into()
            } else {
                "Not installed".into()
            }
        }
    };

    ui_menu::dialog_window("agent-settings-dialog", theme, ctx)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .min_width(480.0)
        .max_width(480.0)
        .show(ctx, |ui| {
            apply_dialog_input_visuals(ui, theme);
            if ui_menu::dialog_header(
                ui,
                theme,
                Some(ci::SETTINGS_GEAR),
                &format!("{} Settings", selected.name()),
                false,
            ) {
                close = true;
            }
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 9.0;

            // Connection status summary card.
            egui::Frame::NONE
                .fill(with_alpha(theme.text, 0.045))
                .corner_radius(egui::CornerRadius::same(7))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (dr, _) =
                            ui.allocate_exact_size(Vec2::new(10.0, 14.0), egui::Sense::hover());
                        ui.painter().circle_filled(dr.center(), 3.5, dot_col);
                        if let Some(d) = detected.as_ref() {
                            ui.label(
                                egui::RichText::new(d.transport.badge())
                                    .font(FontId::monospace(10.0))
                                    .color(theme.accent),
                            );
                        }
                        ui.label(
                            egui::RichText::new(&state_txt)
                                .font(bold(11.5))
                                .color(theme.text),
                        );
                    });
                    let cmd_line = detected
                        .as_ref()
                        .map(|d| d.display_cmd.clone())
                        .unwrap_or_else(|| selected.install_hint().to_string());
                    ui.label(
                        egui::RichText::new(cmd_line)
                            .font(FontId::monospace(11.0))
                            .color(theme.dim),
                    );
                });

            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(
                    egui::RichText::new("Custom command override")
                        .font(bold(11.5))
                        .color(theme.dim),
                );
                let ovr = app.agent.override_mut(selected);
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut ovr.command)
                            .text_color(theme.text)
                            .hint_text("e.g. agy acp, opencode acp, claude-agent-acp")
                            .font(FontId::monospace(11.5))
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    changed_cfg = true;
                }
            });

            if let Some(pkg) = selected.npx_acp_package() {
                let ovr = app.agent.override_mut(selected);
                if ui
                    .checkbox(
                        &mut ovr.prefer_acp_adapter,
                        egui::RichText::new(format!("Use npx ACP adapter ({pkg})"))
                            .size(12.0)
                            .color(theme.text),
                    )
                    .changed()
                {
                    changed_cfg = true;
                }
            }

            if ui
                .checkbox(
                    &mut app.agent.settings.include_active_file,
                    egui::RichText::new("Include active editor file context")
                        .size(12.0)
                        .color(theme.text),
                )
                .changed()
            {
                changed_cfg = true;
            }

            ui_menu::dialog_footer_space(ui, theme);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui_menu::dialog_button(ui, theme, "Redetect", BtnKind::Secondary).clicked() {
                    redetect = true;
                }
                if ui_menu::dialog_button(ui, theme, "Reconnect", BtnKind::Secondary).clicked() {
                    reconnect = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui_menu::dialog_button(ui, theme, "Done", BtnKind::Primary).clicked() {
                        close = true;
                    }
                });
            });
        });

    if changed_cfg {
        app.agent.refresh_detection();
        app.save_config();
    }
    if redetect {
        app.agent.refresh_detection();
    }
    if reconnect {
        app.agent.reconnect();
    }
    if close {
        app.agent.ui.settings_open = false;
    }
}

fn protocol_log_dialog(app: &mut OxideApp, ctx: &egui::Context, theme: &Theme) {
    let backdrop_clicked = ui_menu::dialog_backdrop(ctx, "agent-log-backdrop", theme);
    let mut close = backdrop_clicked;
    let mut clear = false;
    let mut copy_all = false;

    ui_menu::dialog_window("agent-log-dialog", theme, ctx)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .min_width(640.0)
        .max_width(640.0)
        .show(ctx, |ui| {
            if ui_menu::dialog_header(ui, theme, Some(ci::TERMINAL), "Protocol log", false) {
                close = true;
            }
            ui.add_space(4.0);

            egui::Frame::NONE
                .fill(theme.bg)
                .corner_radius(egui::CornerRadius::same(7))
                .stroke(egui::Stroke::new(1.0_f32, with_alpha(theme.text, 0.09)))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt("agent-log-modal-scroll")
                        .max_height(380.0)
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if app.agent.logs.is_empty() {
                                ui.label(
                                    egui::RichText::new("No protocol events yet.")
                                        .font(FontId::monospace(11.0))
                                        .color(theme.dim),
                                );
                            } else {
                                for line in &app.agent.logs {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(line)
                                                .font(FontId::monospace(11.0))
                                                .color(theme.dim),
                                        )
                                        .wrap(),
                                    );
                                }
                            }
                        });
                });

            ui_menu::dialog_footer_space(ui, theme);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui_menu::dialog_button(ui, theme, "Copy all", BtnKind::Secondary).clicked() {
                    copy_all = true;
                }
                if ui_menu::dialog_button(ui, theme, "Clear", BtnKind::Secondary).clicked() {
                    clear = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui_menu::dialog_button(ui, theme, "Close", BtnKind::Primary).clicked() {
                        close = true;
                    }
                });
            });
        });

    if copy_all {
        let joined = app
            .agent
            .logs
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        ctx.copy_text(joined);
        app.status("Copied protocol log".into());
    }
    if clear {
        app.agent.logs.clear();
    }
    if close {
        app.agent.ui.log_open = false;
    }
}
