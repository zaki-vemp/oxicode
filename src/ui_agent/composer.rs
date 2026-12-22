//! Windsurf Cascade / Devin-style unified composer with context chips,
//! auto-growing input, smart paste interception, single-row toolbar with
//! progressive compaction, and upward-opening Agent / Mode / Model / Context popups.

use std::path::PathBuf;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Popup, PopupCloseBehavior, Rect,
    RectAlign, Response, Sense, Stroke, Vec2,
};

use crate::acp::context::ContextItem;
use crate::acp::options::{OptionCategory, OptionItem};
use crate::acp::{AgentKind, ComposerPopup, CustomDialog};
use crate::app::OxideApp;
use crate::icons::{self, ci};
use crate::theme::{mix, Theme};
use crate::ui_menu;

use super::{
    bold, edge_color, hover_t, monogram_badge, on_accent, pressed_rect, status_dot_color,
    submit_prompt, with_alpha,
};

/// Render the unified composer box and its upward-opening popups.
pub(super) fn show(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    theme: &Theme,
    rad: f32,
    maximized: bool,
    has_review_bar: bool,
) {
    let input_id = egui::Id::new("agent-composer-input");
    let busy = app.agent.is_busy();
    let focused = ctx.memory(|m| m.has_focus(input_id));

    // Intercept large pastes (>=8 lines or >=800 bytes) into a Pasted chip
    // before the TextEdit consumes the event, only while the composer has focus.
    if focused {
        let mut big_pastes = Vec::new();
        ctx.input_mut(|i| {
            i.events.retain(|ev| {
                if let egui::Event::Paste(s) = ev {
                    if s.lines().count() >= 8 || s.len() >= 800 {
                        big_pastes.push(s.clone());
                        return false;
                    }
                }
                true
            });
        });
        for text in big_pastes {
            app.agent.context.push(ContextItem::Pasted { text });
        }
    }

    // Enter sends when focused and no popup is open; Shift+Enter inserts a newline.
    let mut trigger_send = false;
    if !busy
        && focused
        && app.agent.ui.open_popup.is_none()
        && ctx.input_mut(|i| {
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

    let bottom_r = rad as u8;
    let top_r = if has_review_bar { 0 } else { bottom_r };
    let border_col = if focused {
        theme.accent
    } else {
        edge_color(theme)
    };

    let mut add_resp_out: Option<Response> = None;
    let mut agent_resp_out: Option<Response> = None;
    let mut mode_resp_out: Option<Response> = None;
    let mut model_resp_out: Option<Response> = None;

    egui::Frame::NONE
        .fill(theme.bg)
        .corner_radius(CornerRadius {
            nw: top_r,
            ne: top_r,
            sw: bottom_r,
            se: bottom_r,
        })
        .stroke(Stroke::new(1.0_f32, border_col))
        .inner_margin(Margin {
            left: 9,
            right: 9,
            top: 8,
            bottom: 7,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;

            // Row 1: Context chips + trailing "+" button.
            add_resp_out = Some(render_chip_row(app, ui, theme, active_rel.as_deref()));

            // Row 2: Auto-growing frameless multiline input (1-8 rows).
            let font_size: f32 = if maximized { 13.5 } else { 13.0 };
            let line_h: f32 = font_size * 1.42;
            let prev_input_len = app.agent.input.len();
            egui::ScrollArea::vertical()
                .id_salt(("agent-input-scroll", maximized))
                .max_height((line_h * 8.0).ceil())
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let te = ui.add(
                        egui::TextEdit::multiline(&mut app.agent.input)
                            .id(input_id)
                            .frame(false)
                            .text_color(theme.text)
                            .hint_text(
                                egui::RichText::new("Ask anything, @ to add context")
                                    .color(with_alpha(theme.dim, 0.9)),
                            )
                            .font(FontId::proportional(font_size))
                            .desired_width(f32::INFINITY)
                            .desired_rows(1),
                    );
                    if te.changed() && app.agent.input.len() == prev_input_len + 1 {
                        if let Some(pos) = detect_at_trigger(ctx, input_id, &app.agent.input) {
                            app.agent.input.remove(pos);
                            app.agent.ui.open_popup = Some(ComposerPopup::Context);
                            app.agent.ui.popup_query.clear();
                            if app.file_list.is_empty() {
                                app.refresh_file_list();
                            }
                        }
                    }
                });

            // Row 3: Toolbar (Agent, Mode, Model pills left; Send/Stop circle right).
            let (a_resp, md_resp, ml_resp, send_clicked) = render_toolbar(
                app,
                ui,
                theme,
                busy,
                !app.agent.input.trim().is_empty() || !app.agent.context.is_empty(),
            );
            agent_resp_out = Some(a_resp);
            mode_resp_out = md_resp;
            model_resp_out = ml_resp;
            if send_clicked {
                trigger_send = true;
            }
        });

    // Anchor upward-opening popups to their toolbar pills / "+" button.
    if let Some(resp) = add_resp_out {
        context_popup(app, ctx, &resp, theme);
    }
    if let Some(resp) = agent_resp_out {
        agent_popup(app, ctx, &resp, theme);
    }
    if let Some(resp) = mode_resp_out {
        mode_popup(app, ctx, &resp, theme);
    }
    if let Some(resp) = model_resp_out {
        model_popup(app, ctx, &resp, theme);
    }

    if trigger_send {
        let prompt = std::mem::take(&mut app.agent.input);
        submit_prompt(app, prompt);
    }
}

fn detect_at_trigger(ctx: &egui::Context, input_id: egui::Id, text: &str) -> Option<usize> {
    let char_idx = egui::TextEdit::load_state(ctx, input_id)
        .and_then(|s| s.cursor.char_range())
        .map(|r| r.primary.index)?;
    if char_idx == 0 {
        return None;
    }
    let byte_at = text.char_indices().nth(char_idx - 1)?;
    if byte_at.1 != '@' {
        return None;
    }
    if byte_at.0 == 0 {
        return Some(0);
    }
    let prev_ch = text[..byte_at.0].chars().next_back()?;
    if prev_ch.is_whitespace() {
        Some(byte_at.0)
    } else {
        None
    }
}

// ---------- Chip Row ----------

fn render_chip_row(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    theme: &Theme,
    active_rel: Option<&str>,
) -> Response {
    let mut remove_idx: Option<usize> = None;
    let mut edit_idx: Option<usize> = None;
    let mut add_resp: Option<Response> = None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);

        if let Some(rel) = active_rel {
            let short = rel.rsplit(['/', '\\']).next().unwrap_or(rel);
            let active_on = app.agent.settings.include_active_file;
            let (body_clicked, _) = context_chip_widget(
                ui,
                theme,
                ci::FILE_CODE,
                short,
                active_on,
                false,
                if active_on {
                    format!("Active file: {rel} (click to exclude)")
                } else {
                    format!("Active file excluded: {rel} (click to include)")
                },
            );
            if body_clicked {
                app.agent.settings.include_active_file = !active_on;
                app.save_config();
            }
        }

        let ctx_items = app.agent.context.clone();
        for (idx, item) in ctx_items.iter().enumerate() {
            let editable = matches!(
                item,
                ContextItem::Pasted { .. } | ContextItem::Custom { .. }
            );
            let (body_clicked, close_clicked) = context_chip_widget(
                ui,
                theme,
                item.glyph(),
                &item.label(),
                true,
                true,
                item.tooltip(),
            );
            if close_clicked {
                remove_idx = Some(idx);
            } else if body_clicked && editable {
                edit_idx = Some(idx);
            }
        }

        let is_open = app.agent.ui.open_popup == Some(ComposerPopup::Context);
        let (pr, presp) = ui.allocate_exact_size(Vec2::new(20.0, 20.0), Sense::click());
        let presp = presp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Add context (@)");
        let ht = hover_t(ui, &presp);
        let p = ui.painter();
        if is_open {
            p.rect_filled(pr, 6.0, with_alpha(theme.accent, 0.18));
        } else if ht > 0.0 {
            p.rect_filled(pr, 6.0, with_alpha(theme.text, 0.08 * ht));
        }
        icons::codicon(
            p,
            pr.center(),
            ci::ADD,
            12.0,
            if is_open {
                theme.accent
            } else {
                mix(theme.dim, theme.text, ht)
            },
        );
        if presp.clicked() {
            if is_open {
                app.agent.ui.open_popup = None;
            } else {
                app.agent.ui.open_popup = Some(ComposerPopup::Context);
                app.agent.ui.popup_query.clear();
                if app.file_list.is_empty() {
                    app.refresh_file_list();
                }
            }
        }
        add_resp = Some(presp);
    });

    if let Some(idx) = remove_idx {
        app.agent.context.remove(idx);
    } else if let Some(idx) = edit_idx {
        if let Some(item) = app.agent.context.get(idx) {
            let (title, text) = match item {
                ContextItem::Pasted { text } => (String::new(), text.clone()),
                ContextItem::Custom { title, text } => (title.clone(), text.clone()),
                _ => (String::new(), String::new()),
            };
            app.agent.ui.custom_dialog = Some(CustomDialog {
                title,
                text,
                editing: Some(idx),
            });
        }
    }

    add_resp.expect("chip row always allocates + button")
}

/// Returns `(body_clicked, close_clicked)`.
fn context_chip_widget(
    ui: &mut egui::Ui,
    theme: &Theme,
    glyph: char,
    label: &str,
    active: bool,
    removable: bool,
    tip: String,
) -> (bool, bool) {
    let fg = if active { theme.text } else { theme.dim };
    let max_chip_w: f32 = 160.0;
    let icon_w: f32 = 14.0;
    let pad_l: f32 = 6.0;
    let pad_r: f32 = 6.0;
    let close_reserve: f32 = if removable { 14.0 } else { 0.0 };
    let mut job =
        egui::text::LayoutJob::simple_singleline(label.to_string(), FontId::proportional(10.5), fg);
    job.wrap = egui::text::TextWrapping::truncate_at_width(
        (max_chip_w - pad_l - icon_w - pad_r - close_reserve).max(20.0),
    );
    let g = ui.painter().layout_job(job);
    let w = (pad_l + icon_w + g.size().x + close_reserve + pad_r).min(max_chip_w);

    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip);
    let hovered = resp.hovered();
    let ht = hover_t(ui, &resp);
    let p = ui.painter();
    let fill = if active {
        with_alpha(theme.accent, 0.12 + 0.06 * ht)
    } else {
        with_alpha(theme.text, 0.05 + 0.05 * ht)
    };
    p.rect_filled(r, 6.0, fill);
    if active {
        icons::rect_outline(p, r, with_alpha(theme.accent, 0.30), 1.0, 6.0);
    }

    icons::codicon(
        p,
        egui::pos2(r.left() + pad_l + 5.0, r.center().y),
        glyph,
        11.0,
        if active { theme.accent } else { theme.dim },
    );
    p.galley(
        egui::pos2(r.left() + pad_l + icon_w, r.center().y - g.size().y / 2.0),
        g,
        fg,
    );

    let mut close_clicked = false;
    if removable && hovered {
        let close_r = Rect::from_center_size(
            egui::pos2(r.right() - 8.5, r.center().y),
            Vec2::new(14.0, 14.0),
        );
        let pointer_on_close = ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|pos| close_r.contains(pos));
        icons::codicon(
            p,
            close_r.center(),
            ci::CLOSE,
            9.5,
            if pointer_on_close {
                theme.text
            } else {
                theme.dim
            },
        );
        if resp.clicked() && pointer_on_close {
            close_clicked = true;
        }
    }

    let body_clicked = resp.clicked() && !close_clicked;
    (body_clicked, close_clicked)
}

// ---------- Toolbar & Progressive Compaction ----------

fn render_toolbar(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    theme: &Theme,
    busy: bool,
    can_send: bool,
) -> (Response, Option<Response>, Option<Response>, bool) {
    let selected = app.agent.selected_agent();
    let opts = app.agent.options_for(selected);
    let has_modes = opts
        .and_then(|o| o.mode.as_ref())
        .is_some_and(|m| !m.items.is_empty());
    let has_models = opts
        .and_then(|o| o.model.as_ref())
        .is_some_and(|m| !m.items.is_empty());
    let loading_opts = app.agent.options_loading(selected);

    let mode_val = app.agent.effective(selected, OptionCategory::Mode);
    let mode_label = mode_val
        .as_deref()
        .and_then(|v| {
            opts.and_then(|o| o.mode.as_ref())
                .map(|m| m.display_name(v))
        })
        .unwrap_or_default();
    let mode_glyph = mode_icon(mode_val.as_deref().unwrap_or(""), &mode_label);
    let mode_tip = mode_val
        .as_deref()
        .and_then(|v| {
            opts.and_then(|o| o.mode.as_ref())
                .and_then(|m| m.items.iter().find(|it| it.value == v))
                .and_then(|it| it.description.as_deref())
                .map(|d| format!("{mode_label} - {d}"))
        })
        .unwrap_or_else(|| {
            if mode_label.is_empty() {
                "Execution mode".into()
            } else {
                format!("Mode: {mode_label}")
            }
        });

    let model_label = app
        .agent
        .effective_display(selected, OptionCategory::Model)
        .unwrap_or_else(|| {
            if loading_opts {
                "Loading...".into()
            } else {
                String::new()
            }
        });
    let effort_val = app
        .agent
        .effective(selected, OptionCategory::Effort)
        .filter(|s| !s.is_empty());
    let effort_label = effort_val.as_deref().and_then(|v| {
        opts.and_then(|o| o.effort.as_ref())
            .map(|e| e.display_name(v))
    });
    let show_model_pill = has_models || loading_opts;
    let model_full_tip = match (&model_label, &effort_label) {
        (m, Some(e)) if !m.is_empty() => format!("{m} · {e} thinking"),
        (m, None) if !m.is_empty() => m.clone(),
        _ => "Select model".into(),
    };

    let avail_w = ui.available_width();
    let right_btn_w = 26.0;
    let avail_left = (avail_w - right_btn_w - 8.0).max(60.0);
    let gap = 4.0;

    let painter = ui.painter();
    let agent_name_w = painter
        .layout_no_wrap(
            selected.name().to_string(),
            FontId::proportional(11.0),
            theme.text,
        )
        .size()
        .x;
    let agent_full_w = 6.0 + 16.0 + 5.0 + agent_name_w + 14.0 + 4.0;
    let agent_compact_w = 6.0 + 16.0 + 14.0 + 2.0;

    let mode_text_w = painter
        .layout_no_wrap(mode_label.clone(), FontId::proportional(11.0), theme.text)
        .size()
        .x;
    let mode_full_w = if has_modes {
        6.0 + 13.0 + 4.0 + mode_text_w + 13.0 + 4.0
    } else {
        0.0
    };
    let mode_compact_w = if has_modes {
        6.0 + 13.0 + 13.0 + 4.0
    } else {
        0.0
    };

    let model_text_w = painter
        .layout_no_wrap(model_label.clone(), FontId::proportional(11.0), theme.text)
        .size()
        .x;
    let effort_suffix_w = effort_label
        .as_deref()
        .map(|e| {
            painter
                .layout_no_wrap(format!(" · {e}"), FontId::proportional(11.0), theme.dim)
                .size()
                .x
        })
        .unwrap_or(0.0);
    let model_full_w = if show_model_pill {
        7.0 + model_text_w + effort_suffix_w + 14.0 + 4.0
    } else {
        0.0
    };

    let n_gaps = (has_modes as usize + show_model_pill as usize) as f32 * gap;
    let mut mode_icon_only = false;
    let mut agent_compact = false;
    let mut total = agent_full_w + mode_full_w + model_full_w + n_gaps;
    if total > avail_left && has_modes {
        mode_icon_only = true;
        total = agent_full_w + mode_compact_w + model_full_w + n_gaps;
    }
    if total > avail_left {
        agent_compact = true;
        total = agent_compact_w + mode_compact_w + model_full_w + n_gaps;
    }
    let model_max_w = if show_model_pill {
        let used_others = (if agent_compact {
            agent_compact_w
        } else {
            agent_full_w
        }) + (if mode_icon_only {
            mode_compact_w
        } else {
            mode_full_w
        }) + n_gaps;
        let _ = total;
        (avail_left - used_others).max(64.0)
    } else {
        0.0
    };

    let mut agent_resp_out: Option<Response> = None;
    let mut mode_resp_out: Option<Response> = None;
    let mut model_resp_out: Option<Response> = None;
    let mut send_clicked = false;

    ui.allocate_ui_with_layout(
        Vec2::new(avail_w, 28.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // Agent pill
            let agent_open = app.agent.ui.open_popup == Some(ComposerPopup::Agent);
            let a_w = if agent_compact {
                agent_compact_w
            } else {
                agent_full_w
            };
            let (ar, aresp) = ui.allocate_exact_size(Vec2::new(a_w, 24.0), Sense::click());
            let aresp = aresp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(if agent_compact {
                    format!("Agent: {} (switch)", selected.name())
                } else {
                    "Switch coding agent".into()
                });
            paint_pill_bg(ui, ar, &aresp, theme, agent_open);
            monogram_badge(
                ui.painter(),
                egui::pos2(ar.left() + 14.0, ar.center().y),
                16.0,
                selected,
                true,
                theme,
            );
            if !agent_compact {
                ui.painter().text(
                    egui::pos2(ar.left() + 27.0, ar.center().y),
                    Align2::LEFT_CENTER,
                    selected.name(),
                    FontId::proportional(11.0),
                    theme.text,
                );
            }
            icons::codicon(
                ui.painter(),
                egui::pos2(ar.right() - 8.5, ar.center().y),
                ci::CHEVRON_DOWN,
                11.0,
                theme.dim,
            );
            if aresp.clicked() {
                toggle_popup(app, ComposerPopup::Agent);
            }
            agent_resp_out = Some(aresp);

            // Mode pill
            if has_modes {
                let mode_open = app.agent.ui.open_popup == Some(ComposerPopup::Mode);
                let md_w = if mode_icon_only {
                    mode_compact_w
                } else {
                    mode_full_w
                };
                let (mr, mresp) = ui.allocate_exact_size(Vec2::new(md_w, 24.0), Sense::click());
                let mresp = mresp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(mode_tip);
                paint_pill_bg(ui, mr, &mresp, theme, mode_open);
                icons::codicon(
                    ui.painter(),
                    egui::pos2(mr.left() + 12.0, mr.center().y),
                    mode_glyph,
                    12.0,
                    if mode_open { theme.accent } else { theme.dim },
                );
                if !mode_icon_only {
                    ui.painter().text(
                        egui::pos2(mr.left() + 22.0, mr.center().y),
                        Align2::LEFT_CENTER,
                        &mode_label,
                        FontId::proportional(11.0),
                        theme.text,
                    );
                }
                icons::codicon(
                    ui.painter(),
                    egui::pos2(mr.right() - 8.5, mr.center().y),
                    ci::CHEVRON_DOWN,
                    11.0,
                    theme.dim,
                );
                if mresp.clicked() {
                    toggle_popup(app, ComposerPopup::Mode);
                }
                mode_resp_out = Some(mresp);
            }

            // Model · Effort pill
            if show_model_pill {
                let model_open = app.agent.ui.open_popup == Some(ComposerPopup::Model);
                let ml_w = model_full_w.min(model_max_w).max(64.0);
                let (mr, mresp) = ui.allocate_exact_size(Vec2::new(ml_w, 24.0), Sense::click());
                let mresp = mresp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(model_full_tip);
                paint_pill_bg(ui, mr, &mresp, theme, model_open);

                let text_max = (mr.width() - 23.0).max(20.0);
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    &model_label,
                    0.0,
                    egui::TextFormat::simple(FontId::proportional(11.0), theme.text),
                );
                if let Some(ref e) = effort_label {
                    job.append(
                        &format!(" · {e}"),
                        0.0,
                        egui::TextFormat::simple(FontId::proportional(11.0), theme.dim),
                    );
                }
                job.wrap = egui::text::TextWrapping::truncate_at_width(text_max);
                let g = ui.painter().layout_job(job);
                ui.painter().galley(
                    egui::pos2(mr.left() + 7.0, mr.center().y - g.size().y / 2.0),
                    g,
                    theme.text,
                );
                icons::codicon(
                    ui.painter(),
                    egui::pos2(mr.right() - 8.5, mr.center().y),
                    ci::CHEVRON_DOWN,
                    11.0,
                    theme.dim,
                );
                if mresp.clicked() && !loading_opts {
                    toggle_popup(app, ComposerPopup::Model);
                }
                model_resp_out = Some(mresp);
            }

            // Right-aligned round Send / Stop button (26px).
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if busy {
                    let (br, bresp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                    let bresp = bresp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Stop turn");
                    let ht = hover_t(ui, &bresp);
                    let r = pressed_rect(br, &bresp);
                    ui.painter().circle_filled(
                        r.center(),
                        r.width() * 0.5,
                        with_alpha(theme.error, 0.16 + 0.12 * ht),
                    );
                    icons::codicon(ui.painter(), r.center(), ci::DEBUG_STOP, 13.0, theme.error);
                    if bresp.clicked() {
                        app.agent.cancel_turn();
                    }
                } else {
                    let (br, bresp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                    let bresp = bresp
                        .on_hover_cursor(if can_send {
                            egui::CursorIcon::PointingHand
                        } else {
                            egui::CursorIcon::Default
                        })
                        .on_hover_text("Send (Enter)");
                    let ht = hover_t(ui, &bresp);
                    let r = pressed_rect(br, &bresp);
                    let fill = if can_send {
                        mix(theme.accent, theme.text, 0.10 * ht)
                    } else {
                        with_alpha(theme.text, 0.09)
                    };
                    let fg = if can_send {
                        on_accent(theme)
                    } else {
                        theme.dim
                    };
                    ui.painter()
                        .circle_filled(r.center(), r.width() * 0.5, fill);
                    icons::codicon(ui.painter(), r.center(), ci::ARROW_UP, 13.5, fg);
                    if bresp.clicked() && can_send {
                        send_clicked = true;
                    }
                }
            });
        },
    );

    (
        agent_resp_out.expect("agent pill allocated"),
        mode_resp_out,
        model_resp_out,
        send_clicked,
    )
}

fn toggle_popup(app: &mut OxideApp, popup: ComposerPopup) {
    if app.agent.ui.open_popup == Some(popup) {
        app.agent.ui.open_popup = None;
    } else {
        app.agent.ui.open_popup = Some(popup);
        app.agent.ui.popup_query.clear();
    }
}

fn paint_pill_bg(ui: &egui::Ui, rect: Rect, resp: &Response, theme: &Theme, open: bool) {
    let ht = hover_t(ui, resp);
    let r = pressed_rect(rect, resp);
    let p = ui.painter();
    let fill = if open {
        with_alpha(theme.accent, 0.14)
    } else if ht > 0.0 {
        with_alpha(theme.text, 0.07 * ht)
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        p.rect_filled(r, 6.0, fill);
    }
    if open {
        icons::rect_outline(p, r, with_alpha(theme.accent, 0.35), 1.0, 6.0);
    }
}

fn mode_icon(value: &str, name: &str) -> char {
    let key = format!(
        "{} {}",
        value.to_ascii_lowercase(),
        name.to_ascii_lowercase()
    );
    if key.contains("plan") {
        ci::COMMENT
    } else if key.contains("read") || key.contains("ask") || key.contains("manual") {
        ci::SHIELD
    } else if key.contains("bypass") || key.contains("full") || key.contains("yolo") {
        ci::WARNING
    } else if key.contains("auto") {
        ci::SPARKLE
    } else if key.contains("accept") || key.contains("edit") || key.contains("build") {
        ci::EDIT
    } else {
        ci::PLAY
    }
}

// ---------- Upward-Opening Popups ----------

const UPWARD_ALTS: &[RectAlign] = &[RectAlign::TOP_END, RectAlign::BOTTOM_START];

fn popup_shell<'a>(
    ctx: &egui::Context,
    anchor: &Response,
    id: &'static str,
    open: bool,
    width: f32,
    theme: &Theme,
) -> Popup<'a> {
    Popup::from_response(anchor)
        .id(egui::Id::new(id))
        .open(open)
        .align(RectAlign::TOP_START)
        .align_alternatives(UPWARD_ALTS)
        .gap(6.0)
        .width(width)
        .frame(ui_menu::frame(ctx, theme))
        .close_behavior(PopupCloseBehavior::IgnoreClicks)
}

fn close_if_outside(
    app: &mut OxideApp,
    anchor: &Response,
    popup_resp: &Option<egui::InnerResponse<()>>,
    kind: ComposerPopup,
) {
    if app.agent.ui.open_popup != Some(kind) {
        return;
    }
    if let Some(inner) = popup_resp {
        if inner.response.clicked_elsewhere() && !anchor.clicked() {
            app.agent.ui.open_popup = None;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn rich_row(
    ui: &mut egui::Ui,
    theme: &Theme,
    title: &str,
    subtitle: Option<&str>,
    selected: bool,
    disabled: bool,
    leading: impl FnOnce(&egui::Painter, Rect, bool),
    trailing: impl FnOnce(&egui::Painter, Rect),
) -> Response {
    let h = if subtitle.is_some() { 38.0 } else { 28.0 };
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click());
    let resp = if disabled {
        resp
    } else {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    };
    let p = ui.painter();
    if selected {
        p.rect_filled(r, 6.0, ui_menu::open_fill(theme));
    } else if !disabled && resp.hovered() {
        p.rect_filled(r, 6.0, ui_menu::hover_fill(theme));
    }

    let lead_r = Rect::from_min_size(r.min, Vec2::new(30.0, h));
    leading(p, lead_r, selected);

    let trail_r = Rect::from_min_size(egui::pos2(r.right() - 28.0, r.top()), Vec2::new(28.0, h));
    trailing(p, trail_r);

    let text_left = lead_r.right() + 2.0;
    let text_w = (trail_r.left() - text_left - 4.0).max(40.0);
    let title_col = if disabled {
        with_alpha(theme.dim, 0.65)
    } else {
        theme.text
    };
    let mut t_job =
        egui::text::LayoutJob::simple_singleline(title.to_string(), bold(12.0), title_col);
    t_job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
    let tg = p.layout_job(t_job);

    if let Some(sub) = subtitle {
        let mut s_job = egui::text::LayoutJob::simple_singleline(
            sub.to_string(),
            FontId::proportional(10.5),
            theme.dim,
        );
        s_job.wrap = egui::text::TextWrapping::truncate_at_width(text_w);
        let sg = p.layout_job(s_job);
        p.galley(
            egui::pos2(text_left, r.center().y - tg.size().y + 1.0),
            tg,
            title_col,
        );
        p.galley(egui::pos2(text_left, r.center().y + 1.5), sg, theme.dim);
    } else {
        p.galley(
            egui::pos2(text_left, r.center().y - tg.size().y / 2.0),
            tg,
            title_col,
        );
    }

    resp
}

fn agent_popup(app: &mut OxideApp, ctx: &egui::Context, anchor: &Response, theme: &Theme) {
    let is_open = app.agent.ui.open_popup == Some(ComposerPopup::Agent);
    let selected = app.agent.selected_agent();
    let detected = app.agent.detected.clone();
    let mut pick: Option<AgentKind> = None;
    let mut open_settings = false;
    let mut redetect = false;

    let inner =
        popup_shell(ctx, anchor, "agent-switcher-popup", is_open, 264.0, theme).show(|ui| {
            ui_menu::apply_style(ui, theme);
            ui.set_width(252.0);
            ui.spacing_mut().item_spacing.y = 2.0;

            for det in &detected {
                let is_sel = det.kind == selected;
                let sub = if det.available() {
                    format!("{} · {}", det.kind.vendor(), det.transport.badge())
                } else {
                    format!("{} · Not installed", det.kind.vendor())
                };
                let dot_col = if det.available() {
                    theme.git_added
                } else {
                    status_dot_color(&crate::acp::ConnectionState::NotInstalled, false, theme)
                };
                let resp = rich_row(
                    ui,
                    theme,
                    det.kind.name(),
                    Some(&sub),
                    is_sel,
                    false,
                    |p, lr, sel| monogram_badge(p, lr.center(), 20.0, det.kind, sel, theme),
                    |p, tr| {
                        p.circle_filled(
                            egui::pos2(tr.left() + 6.0, tr.center().y),
                            3.0,
                            if det.available() {
                                dot_col
                            } else {
                                with_alpha(theme.dim, 0.45)
                            },
                        );
                        if is_sel {
                            icons::codicon(
                                p,
                                egui::pos2(tr.right() - 10.0, tr.center().y),
                                ci::CHECK,
                                12.5,
                                theme.accent,
                            );
                        }
                    },
                );
                if resp.clicked() {
                    pick = Some(det.kind);
                }
            }

            ui_menu::separator(ui, theme);
            if ui_menu::item(
                ui,
                theme,
                Some(ci::SETTINGS_GEAR),
                "Configure agent...",
                "",
                true,
            )
            .clicked()
            {
                open_settings = true;
            }
            if ui_menu::item(ui, theme, Some(ci::REFRESH), "Redetect CLIs", "", true).clicked() {
                redetect = true;
            }
        });

    close_if_outside(app, anchor, &inner, ComposerPopup::Agent);

    if let Some(kind) = pick {
        app.agent.select_agent(kind);
        app.agent.ui.open_popup = None;
        app.save_config();
    }
    if open_settings {
        app.agent.ui.settings_open = true;
        app.agent.ui.open_popup = None;
    }
    if redetect {
        app.agent.refresh_detection();
        app.agent.ui.open_popup = None;
    }
}

fn mode_popup(app: &mut OxideApp, ctx: &egui::Context, anchor: &Response, theme: &Theme) {
    let is_open = app.agent.ui.open_popup == Some(ComposerPopup::Mode);
    let selected = app.agent.selected_agent();
    let current = app.agent.effective(selected, OptionCategory::Mode);
    let items: Vec<OptionItem> = app
        .agent
        .options_for(selected)
        .and_then(|o| o.mode.as_ref())
        .map(|m| m.items.clone())
        .unwrap_or_default();
    let mut pick: Option<String> = None;

    let inner = popup_shell(ctx, anchor, "agent-mode-popup", is_open, 288.0, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_width(276.0);
        ui.spacing_mut().item_spacing.y = 2.0;

        for item in &items {
            let is_sel = current.as_deref() == Some(item.value.as_str());
            let glyph = mode_icon(&item.value, &item.name);
            let resp = rich_row(
                ui,
                theme,
                &item.name,
                item.description.as_deref(),
                is_sel,
                false,
                |p, lr, sel| {
                    icons::codicon(
                        p,
                        lr.center(),
                        glyph,
                        13.5,
                        if sel { theme.accent } else { theme.dim },
                    );
                },
                |p, tr| {
                    if is_sel {
                        icons::codicon(
                            p,
                            egui::pos2(tr.right() - 10.0, tr.center().y),
                            ci::CHECK,
                            12.5,
                            theme.accent,
                        );
                    }
                },
            );
            if resp.clicked() {
                pick = Some(item.value.clone());
            }
        }
    });

    close_if_outside(app, anchor, &inner, ComposerPopup::Mode);

    if let Some(val) = pick {
        app.agent.set_pref(selected, OptionCategory::Mode, val);
        app.agent.ui.open_popup = None;
        app.save_config();
    }
}

fn model_popup(app: &mut OxideApp, ctx: &egui::Context, anchor: &Response, theme: &Theme) {
    let is_open = app.agent.ui.open_popup == Some(ComposerPopup::Model);
    let selected = app.agent.selected_agent();
    let current_model = app.agent.effective(selected, OptionCategory::Model);
    let current_effort = app.agent.effective(selected, OptionCategory::Effort);
    let (model_items, effort_items): (Vec<OptionItem>, Vec<OptionItem>) = app
        .agent
        .options_for(selected)
        .map(|o| {
            (
                o.model
                    .as_ref()
                    .map(|m| m.items.clone())
                    .unwrap_or_default(),
                o.effort
                    .as_ref()
                    .map(|e| e.items.clone())
                    .unwrap_or_default(),
            )
        })
        .unwrap_or_default();

    let mut pick_model: Option<String> = None;
    let mut pick_effort: Option<String> = None;
    let search_id = egui::Id::new("agent-model-search");

    let inner = popup_shell(ctx, anchor, "agent-model-popup", is_open, 300.0, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_width(288.0);
        ui.spacing_mut().item_spacing.y = 3.0;

        if model_items.len() > 8 {
            ui_menu::dialog_input_style(ui, theme);
            let sr = ui.add(
                egui::TextEdit::singleline(&mut app.agent.ui.popup_query)
                    .id(search_id)
                    .text_color(theme.text)
                    .hint_text("Filter models...")
                    .font(FontId::proportional(11.5))
                    .desired_width(f32::INFINITY),
            );
            if anchor.clicked() {
                sr.request_focus();
            }
            ui.add_space(2.0);
        }

        let q = app.agent.ui.popup_query.trim().to_ascii_lowercase();
        let filtered: Vec<&OptionItem> = model_items
            .iter()
            .filter(|it| {
                q.is_empty()
                    || it.name.to_ascii_lowercase().contains(&q)
                    || it.value.to_ascii_lowercase().contains(&q)
            })
            .collect();

        egui::ScrollArea::vertical()
            .id_salt("agent-model-scroll")
            .max_height(344.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 1.0;
                let mut last_group: Option<&str> = None;
                for item in filtered {
                    if let Some(grp) = item.group.as_deref() {
                        if last_group != Some(grp) {
                            last_group = Some(grp);
                            let (hr, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 20.0),
                                Sense::hover(),
                            );
                            ui.painter().text(
                                egui::pos2(hr.left() + 8.0, hr.center().y + 2.0),
                                Align2::LEFT_CENTER,
                                grp.to_ascii_uppercase(),
                                bold(9.5),
                                theme.dim,
                            );
                        }
                    }
                    let is_sel = current_model.as_deref() == Some(item.value.as_str());
                    let resp = rich_row(
                        ui,
                        theme,
                        &item.name,
                        item.description.as_deref(),
                        is_sel,
                        false,
                        |p, lr, sel| {
                            icons::codicon(
                                p,
                                lr.center(),
                                ci::SPARKLE,
                                12.0,
                                if sel { theme.accent } else { theme.dim },
                            );
                        },
                        |p, tr| {
                            if is_sel {
                                icons::codicon(
                                    p,
                                    egui::pos2(tr.right() - 10.0, tr.center().y),
                                    ci::CHECK,
                                    12.5,
                                    theme.accent,
                                );
                            }
                        },
                    );
                    if resp.clicked() {
                        pick_model = Some(item.value.clone());
                    }
                }
            });

        // Effort segmented control keeps the popup open so users can preview & adjust together.
        if !effort_items.is_empty() {
            ui_menu::separator(ui, theme);
            let (lr, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
            ui.painter().text(
                egui::pos2(lr.left() + 8.0, lr.center().y),
                Align2::LEFT_CENTER,
                "Thinking",
                bold(10.5),
                theme.dim,
            );
            let pad = 4.0;
            let total_w = ui.available_width() - pad * 2.0;
            let n = effort_items.len() as f32;
            let seg_w = (total_w / n).max(32.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.spacing_mut().item_spacing.x = 0.0;
                let (bg_r, _) = ui.allocate_exact_size(Vec2::new(total_w, 26.0), Sense::hover());
                ui.painter()
                    .rect_filled(bg_r, 6.0, with_alpha(theme.text, 0.06));
                for (idx, item) in effort_items.iter().enumerate() {
                    let sr = Rect::from_min_size(
                        egui::pos2(bg_r.left() + idx as f32 * seg_w, bg_r.top() + 2.0),
                        Vec2::new(seg_w, 22.0),
                    );
                    let resp = ui
                        .interact(sr, ui.id().with(("ag-eff", &item.value)), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if let Some(desc) = item.description.as_deref() {
                        let _ = resp.clone().on_hover_text(desc);
                    }
                    let is_sel = current_effort.as_deref() == Some(item.value.as_str());
                    if is_sel {
                        ui.painter().rect_filled(
                            sr.shrink2(Vec2::new(2.0, 0.0)),
                            5.0,
                            theme.accent,
                        );
                    } else if resp.hovered() {
                        ui.painter().rect_filled(
                            sr.shrink2(Vec2::new(2.0, 0.0)),
                            5.0,
                            with_alpha(theme.text, 0.07),
                        );
                    }
                    let short = match item.value.as_str() {
                        "" => "Def",
                        "xhigh" => "Extra",
                        _ => &item.name,
                    };
                    ui.painter().text(
                        sr.center(),
                        Align2::CENTER_CENTER,
                        short,
                        if is_sel {
                            bold(10.5)
                        } else {
                            FontId::proportional(10.5)
                        },
                        if is_sel { on_accent(theme) } else { theme.text },
                    );
                    if resp.clicked() {
                        pick_effort = Some(item.value.clone());
                    }
                }
            });
            ui.add_space(2.0);
        }
    });

    close_if_outside(app, anchor, &inner, ComposerPopup::Model);

    if let Some(val) = pick_model {
        app.agent.set_pref(selected, OptionCategory::Model, val);
        app.agent.ui.open_popup = None;
        app.save_config();
    }
    if let Some(val) = pick_effort {
        app.agent.set_pref(selected, OptionCategory::Effort, val);
        app.save_config();
    }
}

fn context_popup(app: &mut OxideApp, ctx: &egui::Context, anchor: &Response, theme: &Theme) {
    let is_open = app.agent.ui.open_popup == Some(ComposerPopup::Context);
    let has_active = app.active.is_some();
    let sel = editor_selection(app, ctx);
    let has_sel = sel.is_some();
    let cwd = app.cwd();

    let mut add_active = false;
    let mut add_selection = false;
    let mut paste_clip = false;
    let mut open_custom = false;
    let mut pick_file: Option<(PathBuf, String)> = None;

    let inner = popup_shell(ctx, anchor, "agent-context-popup", is_open, 280.0, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_width(268.0);
        ui.spacing_mut().item_spacing.y = 2.0;

        ui_menu::dialog_input_style(ui, theme);
        let sr = ui.add(
            egui::TextEdit::singleline(&mut app.agent.ui.popup_query)
                .id(egui::Id::new("agent-ctx-search"))
                .text_color(theme.text)
                .hint_text("Search files")
                .font(FontId::proportional(11.5))
                .desired_width(f32::INFINITY),
        );
        if anchor.clicked() {
            sr.request_focus();
        }
        ui.add_space(3.0);

        let r_act = rich_row(
            ui,
            theme,
            "Active file",
            None,
            false,
            !has_active,
            |p, lr, _| icons::codicon(p, lr.center(), ci::FILE_CODE, 13.0, theme.dim),
            |_, _| {},
        );
        if r_act.clicked() && has_active {
            add_active = true;
        }

        let r_sel = rich_row(
            ui,
            theme,
            "Editor selection",
            None,
            false,
            !has_sel,
            |p, lr, _| icons::codicon(p, lr.center(), ci::CODE, 13.0, theme.dim),
            |_, _| {},
        );
        if r_sel.clicked() && has_sel {
            add_selection = true;
        }

        let r_paste = rich_row(
            ui,
            theme,
            "Paste from clipboard",
            None,
            false,
            false,
            |p, lr, _| icons::codicon(p, lr.center(), ci::COPY, 13.0, theme.dim),
            |_, _| {},
        );
        if r_paste.clicked() {
            paste_clip = true;
        }

        let r_custom = rich_row(
            ui,
            theme,
            "Custom text...",
            None,
            false,
            false,
            |p, lr, _| icons::codicon(p, lr.center(), ci::COMMENT, 13.0, theme.dim),
            |_, _| {},
        );
        if r_custom.clicked() {
            open_custom = true;
        }

        let q = app.agent.ui.popup_query.trim().to_ascii_lowercase();
        let existing_rels: Vec<String> = app
            .agent
            .context
            .iter()
            .filter_map(|it| match it {
                ContextItem::File { rel, .. } => Some(rel.clone()),
                _ => None,
            })
            .collect();
        let mut matches: Vec<PathBuf> = app
            .file_list
            .iter()
            .filter(|p| {
                let s = p.to_string_lossy();
                !existing_rels.iter().any(|e| e == s.as_ref())
                    && (q.is_empty() || s.to_ascii_lowercase().contains(&q))
            })
            .cloned()
            .collect();
        if q.is_empty() {
            matches.sort_by_key(|p| {
                let s = p.to_string_lossy();
                let is_src = s.starts_with("src/");
                let is_asset = s.ends_with(".png") || s.ends_with(".ico") || s.ends_with(".svg");
                (is_asset, !is_src, s.len())
            });
        }
        matches.truncate(8);

        if !matches.is_empty() {
            ui_menu::separator(ui, theme);
            for rel_buf in matches {
                let rel_str = rel_buf.to_string_lossy().into_owned();
                let resp = rich_row(
                    ui,
                    theme,
                    &rel_str,
                    None,
                    false,
                    false,
                    |p, lr, _| {
                        let ir = Rect::from_center_size(lr.center(), Vec2::splat(13.0));
                        icons::draw_file_icon(p, ir, &rel_str);
                    },
                    |_, _| {},
                );
                if resp.clicked() {
                    pick_file = Some((cwd.join(&rel_buf), rel_str));
                }
            }
        }
    });

    close_if_outside(app, anchor, &inner, ComposerPopup::Context);

    if add_active {
        if let Some(path) = app.active.clone() {
            let rel = app
                .workspace
                .as_ref()
                .map(|w| w.rel_path(&path))
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            if !app
                .agent
                .context
                .iter()
                .any(|it| matches!(it, ContextItem::File { rel: r, .. } if r == &rel))
            {
                app.agent.context.push(ContextItem::File { path, rel });
            }
        }
        app.agent.ui.open_popup = None;
    }
    if add_selection {
        if let Some(item) = sel {
            app.agent.context.push(item);
        }
        app.agent.ui.open_popup = None;
    }
    if paste_clip {
        match arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            Ok(text) if !text.trim().is_empty() => {
                app.agent.context.push(ContextItem::Pasted { text });
            }
            Ok(_) => {
                app.agent.notice = Some("Clipboard is empty.".into());
            }
            Err(err) => {
                app.agent.notice = Some(format!("Could not read clipboard: {err}"));
            }
        }
        app.agent.ui.open_popup = None;
    }
    if open_custom {
        app.agent.ui.custom_dialog = Some(CustomDialog::default());
        app.agent.ui.open_popup = None;
    }
    if let Some((path, rel)) = pick_file {
        app.agent.context.push(ContextItem::File { path, rel });
        app.agent.ui.open_popup = None;
    }
}

/// Read the active source editor's selected text and 1-based line range.
pub(super) fn editor_selection(app: &OxideApp, ctx: &egui::Context) -> Option<ContextItem> {
    let active = app.active.as_ref()?;
    if app.editor_for.as_ref() != Some(active) {
        return None;
    }
    let editor_id = egui::Id::new(("source-editor", active));
    let range = egui::TextEdit::load_state(ctx, editor_id)?
        .cursor
        .char_range()?;
    let chars = range.as_sorted_char_range();
    if chars.is_empty() {
        return None;
    }
    let byte_at = |idx: usize| {
        app.editor_text
            .char_indices()
            .nth(idx)
            .map(|(off, _)| off)
            .unwrap_or(app.editor_text.len())
    };
    let start_b = byte_at(chars.start);
    let end_b = byte_at(chars.end);
    let text = app.editor_text[start_b..end_b].to_string();
    if text.is_empty() {
        return None;
    }
    let start_line = app.editor_text[..start_b]
        .bytes()
        .filter(|&b| b == b'\n')
        .count()
        + 1;
    let end_line = app.editor_text[..end_b]
        .bytes()
        .filter(|&b| b == b'\n')
        .count()
        + 1;
    let rel = app
        .workspace
        .as_ref()
        .map(|w| w.rel_path(active))
        .unwrap_or_else(|| active.to_string_lossy().into_owned());
    Some(ContextItem::Selection {
        rel,
        start_line,
        end_line: end_line.max(start_line),
        text,
    })
}
