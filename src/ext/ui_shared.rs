//! Shared visual primitives for OxideCode's built-in extensions.
//! Harmonizes automatically with all 20 built-in themes (dark & light)
//! and all three window layouts (Horizon, Studio, Classic).

use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Color32, CornerRadius, FontId, Margin, Rect, Response, Sense, Stroke, Ui, Vec2,
};

use crate::icons::{self, ci};
use crate::theme::{mix, Theme};
use crate::ui_menu;

/// Semi-transparent tinted color helper.
pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Elevated subtle card surface fill on top of `theme.sidebar` or `theme.bg`.
pub fn card_fill(theme: &Theme) -> Color32 {
    mix(
        theme.sidebar,
        theme.text,
        if theme.dark { 0.045 } else { 0.03 },
    )
}

/// Subtle hairline border harmonized with the active theme.
pub fn card_border(theme: &Theme) -> Color32 {
    mix(
        theme.sidebar,
        theme.text,
        if theme.dark { 0.11 } else { 0.12 },
    )
}

/// Hover background for interactive list rows.
pub fn row_hover_fill(theme: &Theme) -> Color32 {
    mix(
        theme.sidebar,
        theme.accent,
        if theme.dark { 0.14 } else { 0.09 },
    )
}

/// Standard rounded card frame.
pub fn card_frame(theme: &Theme) -> egui::Frame {
    egui::Frame::NONE
        .fill(card_fill(theme))
        .stroke(Stroke::new(1.0_f32, card_border(theme)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
}

/// Thin horizontal separator line.
pub fn hairline(ui: &mut Ui, theme: &Theme) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(rect.left(), rect.center().y),
            egui::pos2(rect.right(), rect.center().y),
        ],
        Stroke::new(1.0_f32, with_alpha(theme.text, 0.08)),
    );
}

/// Smooth animated toggle switch (on/off pill).
pub fn toggle_switch(ui: &mut Ui, theme: &Theme, on: &mut bool) -> Response {
    let desired = Vec2::new(34.0, 19.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("ext-switch"), *on, 0.14);
    let p = ui.painter();
    let off_fill = mix(
        theme.sidebar,
        theme.text,
        if theme.dark { 0.18 } else { 0.20 },
    );
    let track_fill = mix(off_fill, theme.accent, t);
    let radius = rect.height() * 0.5;
    p.rect_filled(rect, radius, track_fill);
    let knob_r = radius - 2.5;
    let cx = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
    let knob_col = if t > 0.5 {
        ui_menu::ink_on(theme.accent)
    } else if theme.dark {
        Color32::from_rgb(235, 235, 240)
    } else {
        Color32::WHITE
    };
    p.circle_filled(egui::pos2(cx, rect.center().y), knob_r, knob_col);
    resp
}

/// Compact rounded badge pill (e.g. `GET`, `RUNNING`, `12`, `PK`).
pub fn badge_pill(ui: &mut Ui, text: &str, tint: Color32, dark: bool) -> Response {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::monospace(10.0), tint);
    let w = (g.size().x + 10.0).max(20.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 17.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 5.0, with_alpha(tint, if dark { 0.18 } else { 0.13 }));
    icons::rect_outline(p, rect, with_alpha(tint, 0.35), 1.0, 5.0);
    p.galley(
        egui::pos2(
            rect.center().x - g.size().x / 2.0,
            rect.center().y - g.size().y / 2.0,
        ),
        g,
        tint,
    );
    resp
}

/// Interactive filter chip (e.g. `TODO 12`, `Running`, `All`).
pub fn filter_chip(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    tint: Option<Color32>,
    active: bool,
) -> Response {
    let color = tint.unwrap_or(theme.accent);
    let fg = if active { color } else { theme.dim };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(11.0), fg);
    let w = (g.size().x + 14.0).max(28.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if active {
        p.rect_filled(
            rect,
            6.0,
            with_alpha(color, if theme.dark { 0.20 } else { 0.14 }),
        );
        icons::rect_outline(p, rect, with_alpha(color, 0.50), 1.0, 6.0);
    } else if resp.hovered() {
        p.rect_filled(rect, 6.0, with_alpha(theme.text, 0.08));
        icons::rect_outline(p, rect, card_border(theme), 1.0, 6.0);
    } else {
        icons::rect_outline(p, rect, with_alpha(theme.text, 0.09), 1.0, 6.0);
    }
    p.galley(
        egui::pos2(
            rect.center().x - g.size().x / 2.0,
            rect.center().y - g.size().y / 2.0,
        ),
        g,
        if active {
            color
        } else if resp.hovered() {
            theme.text
        } else {
            theme.dim
        },
    );
    resp
}

/// Rounded search/text input with optional leading codicon and clear 'x'.
pub fn search_input(
    ui: &mut Ui,
    theme: &Theme,
    id: &str,
    value: &mut String,
    hint: &str,
    icon: Option<char>,
    width: f32,
) -> Response {
    let height = 28.0;
    let fill = if theme.dark {
        mix(theme.sidebar, theme.bg, 0.45)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 225)
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width.max(48.0), height), Sense::hover());
    let text_id = ui.id().with(id);
    let focused = ui.memory(|m| m.has_focus(text_id));
    let p = ui.painter();
    p.rect_filled(rect, 7.0, fill);
    icons::rect_outline(
        p,
        rect,
        if focused {
            theme.focus_border
        } else {
            card_border(theme)
        },
        1.0,
        7.0,
    );
    let mut left_pad = 8.0;
    if let Some(glyph) = icon {
        icons::codicon(
            p,
            egui::pos2(rect.left() + 13.0, rect.center().y),
            glyph,
            13.0,
            if focused { theme.accent } else { theme.dim },
        );
        left_pad = 26.0;
    }
    let has_clear = !value.is_empty();
    let right_pad = if has_clear { 24.0 } else { 8.0 };
    let edit_rect = Rect::from_min_max(
        egui::pos2(rect.left() + left_pad, rect.top() + 3.0),
        egui::pos2(
            (rect.right() - right_pad).max(rect.left() + left_pad + 16.0),
            rect.bottom() - 3.0,
        ),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect));
    let resp = child.add(
        egui::TextEdit::singleline(value)
            .id(text_id)
            .frame(false)
            .hint_text(egui::RichText::new(hint).color(theme.dim).size(12.0))
            .font(FontId::proportional(12.0))
            .desired_width(edit_rect.width()),
    );
    if has_clear {
        let cr = Rect::from_center_size(
            egui::pos2(rect.right() - 12.0, rect.center().y),
            Vec2::new(18.0, 18.0),
        );
        let cresp = ui
            .interact(cr, ui.id().with((id, "clear")), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Clear");
        icons::codicon(
            ui.painter(),
            cr.center(),
            ci::CLOSE,
            12.0,
            if cresp.hovered() {
                theme.text
            } else {
                theme.dim
            },
        );
        if cresp.clicked() {
            value.clear();
        }
    }
    resp
}

/// Compact hover-rounded icon button (22x22).
pub fn icon_btn(
    ui: &mut Ui,
    theme: &Theme,
    glyph: char,
    tip: &str,
    tint: Option<Color32>,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip);
    let p = ui.painter();
    if resp.hovered() || resp.has_focus() {
        p.rect_filled(rect, 5.0, with_alpha(theme.text, 0.10));
    }
    let fg = tint.unwrap_or(if resp.hovered() {
        theme.text
    } else {
        theme.dim
    });
    icons::codicon(p, rect.center(), glyph, 14.0, fg);
    resp
}

/// Styled button with optional codicon, primary (accent) or secondary surface.
pub fn pill_button(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    icon: Option<char>,
    primary: bool,
    enabled: bool,
) -> Response {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(11.5), theme.text);
    let icon_w = if icon.is_some() { 17.0 } else { 0.0 };
    let w = (g.size().x + icon_w + 18.0).max(28.0);
    pill_button_sized(ui, theme, label, icon, Vec2::new(w, 26.0), primary, enabled)
}

/// Fixed-size pill button.
pub fn pill_button_sized(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    icon: Option<char>,
    size: Vec2,
    primary: bool,
    enabled: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(size.x.max(24.0), size.y),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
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
            with_alpha(theme.text, 0.04),
            with_alpha(theme.text, 0.07),
            with_alpha(theme.dim, 0.65),
        )
    } else if primary {
        let base = if resp.is_pointer_button_down_on() {
            mix(theme.accent, Color32::BLACK, 0.14)
        } else if resp.hovered() {
            mix(theme.accent, theme.text, 0.10)
        } else {
            theme.accent
        };
        (base, base, ui_menu::ink_on(base))
    } else {
        let base = if resp.is_pointer_button_down_on() {
            with_alpha(theme.text, 0.14)
        } else if resp.hovered() {
            with_alpha(theme.text, 0.10)
        } else {
            card_fill(theme)
        };
        (base, card_border(theme), theme.text)
    };
    p.rect_filled(rect, 6.5, fill);
    icons::rect_outline(p, rect, border, 1.0, 6.5);
    let icon_space = if icon.is_some() { 17.0 } else { 0.0 };
    let mut job =
        egui::text::LayoutJob::simple_singleline(label.to_owned(), FontId::proportional(11.5), fg);
    job.wrap =
        egui::text::TextWrapping::truncate_at_width((rect.width() - 12.0 - icon_space).max(8.0));
    let g = p.layout_job(job);
    let content_w = icon_space + g.size().x;
    let x0 = rect.center().x - content_w / 2.0;
    if let Some(glyph) = icon {
        icons::codicon(p, egui::pos2(x0 + 6.5, rect.center().y), glyph, 13.0, fg);
    }
    p.galley(
        egui::pos2(x0 + icon_space, rect.center().y - g.size().y / 2.0),
        g,
        fg,
    );
    resp
}

/// Clean segmented tab bar inside a sidebar or workbench panel.
pub fn segmented_tabs<T: Copy + PartialEq>(
    ui: &mut Ui,
    theme: &Theme,
    id: &str,
    items: &[(T, &str, Option<usize>)],
    current: &mut T,
) {
    let (outer, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(
        outer,
        7.5,
        mix(
            theme.sidebar,
            theme.ground(),
            if theme.dark { 0.50 } else { 0.35 },
        ),
    );
    let n = items.len().max(1) as f32;
    let slot_w = (outer.width() - 4.0) / n;
    let active_idx = items
        .iter()
        .position(|(v, _, _)| *v == *current)
        .unwrap_or(0);
    let target_x = outer.left() + 2.0 + active_idx as f32 * slot_w;
    let slide_x = ui
        .ctx()
        .animate_value_with_time(ui.id().with(id), target_x, 0.14);
    let pill = Rect::from_min_size(
        egui::pos2(slide_x, outer.top() + 2.0),
        Vec2::new(slot_w, outer.height() - 4.0),
    );
    p.rect_filled(
        pill,
        6.0,
        if theme.dark { theme.raised() } else { theme.bg },
    );
    if !theme.dark {
        icons::rect_outline(p, pill, card_border(theme), 1.0, 6.0);
    }
    for (i, (val, label, count)) in items.iter().enumerate() {
        let r = Rect::from_min_size(
            egui::pos2(outer.left() + 2.0 + i as f32 * slot_w, outer.top() + 2.0),
            Vec2::new(slot_w, outer.height() - 4.0),
        );
        let resp = ui
            .interact(r, ui.id().with((id, i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = *val == *current;
        let fg = if selected {
            theme.text
        } else if resp.hovered() {
            mix(theme.dim, theme.text, 0.7)
        } else {
            theme.dim
        };
        let text = match count {
            Some(c) if *c > 0 => format!("{label} ({c})"),
            _ => (*label).to_owned(),
        };
        let mut job =
            egui::text::LayoutJob::simple_singleline(text, FontId::proportional(11.0), fg);
        job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - 8.0).max(10.0));
        let g = p.layout_job(job);
        p.galley(
            egui::pos2(
                r.center().x - g.size().x / 2.0,
                r.center().y - g.size().y / 2.0,
            ),
            g,
            fg,
        );
        if resp.clicked() {
            *current = *val;
        }
    }
}

/// Collapsible accordion section header with icon, bold title, count pill, and right actions.
#[allow(clippy::too_many_arguments)]
pub fn section_header(
    ui: &mut Ui,
    theme: &Theme,
    id: &str,
    icon: Option<char>,
    title: &str,
    count: Option<usize>,
    open: &mut bool,
    right_actions: impl FnOnce(&mut Ui),
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
    let click_rect = Rect::from_min_max(rect.min, egui::pos2(rect.right() - 56.0, rect.bottom()));
    let resp = ui
        .interact(click_rect, ui.id().with(id), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 5.0, with_alpha(theme.text, 0.05));
    }
    icons::codicon(
        p,
        egui::pos2(rect.left() + 9.0, rect.center().y),
        if *open {
            ci::CHEVRON_DOWN
        } else {
            ci::CHEVRON_RIGHT
        },
        13.0,
        theme.dim,
    );
    let mut x = rect.left() + 20.0;
    if let Some(glyph) = icon {
        icons::codicon(
            p,
            egui::pos2(x + 6.0, rect.center().y),
            glyph,
            13.5,
            theme.accent,
        );
        x += 18.0;
    }
    let g = p.layout_no_wrap(
        title.to_owned(),
        FontId::new(11.0, egui::FontFamily::Name("bold".into())),
        theme.text,
    );
    p.galley(
        egui::pos2(x, rect.center().y - g.size().y / 2.0),
        g.clone(),
        theme.text,
    );
    x += g.size().x + 6.0;
    if let Some(c) = count {
        let ct = c.to_string();
        let cg = p.layout_no_wrap(ct, FontId::proportional(9.5), theme.dim);
        let bw = (cg.size().x + 10.0).max(18.0);
        let br = Rect::from_center_size(
            egui::pos2(x + bw / 2.0, rect.center().y),
            Vec2::new(bw, 15.0),
        );
        p.rect_filled(br, 7.5, with_alpha(theme.text, 0.08));
        p.galley(
            egui::pos2(
                br.center().x - cg.size().x / 2.0,
                br.center().y - cg.size().y / 2.0,
            ),
            cg,
            theme.dim,
        );
    }
    let mut right = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_max(
                egui::pos2(rect.right() - 84.0, rect.top()),
                rect.max,
            ))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    right.spacing_mut().item_spacing.x = 2.0;
    right_actions(&mut right);
    if resp.clicked() {
        *open = !*open;
    }
}

/// Friendly empty-state card explaining what's happening and what the user can do.
pub fn empty_state(ui: &mut Ui, theme: &Theme, icon: char, title: &str, subtitle: &str) {
    card_frame(theme)
        .inner_margin(Margin::symmetric(14, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                let (ir, _) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), Sense::hover());
                ui.painter()
                    .rect_filled(ir, 8.0, with_alpha(theme.accent, 0.14));
                icons::codicon(ui.painter(), ir.center(), icon, 16.0, theme.accent);
                ui.label(
                    egui::RichText::new(title)
                        .strong()
                        .size(12.5)
                        .color(theme.text),
                );
                if !subtitle.is_empty() {
                    ui.label(egui::RichText::new(subtitle).size(11.5).color(theme.dim));
                }
            });
        });
}

/// Header bar for full-canvas extension workbenches (REST Client, SQLite, Docker Logs/Inspect, GitLens Compare).
/// Returns `true` if the user clicked "Back to Editor".
pub fn workbench_header(
    ui: &mut Ui,
    theme: &Theme,
    icon: char,
    title: &str,
    subtitle: &str,
    right_actions: impl FnOnce(&mut Ui),
) -> bool {
    let mut back = false;
    egui::Frame::NONE
        .fill(mix(
            theme.bg,
            theme.sidebar,
            if theme.dark { 0.55 } else { 0.45 },
        ))
        .inner_margin(Margin::symmetric(14, 9))
        .stroke(Stroke::new(1.0_f32, with_alpha(theme.text, 0.08)))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if pill_button(ui, theme, "Editor", Some(ci::ARROW_LEFT), false, true)
                    .on_hover_text("Return to code editor (Esc)")
                    .clicked()
                {
                    back = true;
                }
                let (ir, _) = ui.allocate_exact_size(Vec2::new(26.0, 26.0), Sense::hover());
                ui.painter()
                    .rect_filled(ir, 7.0, with_alpha(theme.accent, 0.16));
                icons::codicon(ui.painter(), ir.center(), icon, 15.0, theme.accent);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        egui::RichText::new(title)
                            .strong()
                            .size(13.5)
                            .color(theme.text),
                    );
                    if !subtitle.is_empty() {
                        ui.label(egui::RichText::new(subtitle).size(11.0).color(theme.dim));
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    right_actions(ui);
                });
            });
        });
    back
}

/// Human-readable relative time from a Unix timestamp (seconds).
pub fn rel_time(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return String::new();
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let diff = (now - unix_secs).max(0);
    if diff < 60 {
        "just now".into()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3600)
    } else if diff < 86_400 * 30 {
        format!("{}d ago", diff / 86_400)
    } else if diff < 86_400 * 365 {
        format!("{}mo ago", diff / (86_400 * 30))
    } else {
        format!("{}y ago", diff / (86_400 * 365))
    }
}

/// Human-readable byte size formatting.
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// UTF-8 safe single-line string truncation with ellipsis.
pub fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}
