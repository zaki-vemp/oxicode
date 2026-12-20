//! Shared styling and widgets for popup menus, submenus, context menus,
//! and dialogs across all layouts (Horizon, Studio, Classic).

use eframe::egui::containers::menu::{MenuConfig, MenuState};
use eframe::egui::{
    self, vec2, Align, Color32, CornerRadius, FontId, Frame, Id, InnerResponse, Layout, Margin,
    Popup, PopupCloseBehavior, RectAlign, Response, Sense, Stroke, Ui, UiKind, UiStackInfo, Vec2,
};

use crate::icons::{self, ci};
use crate::theme::{mix, Theme};

/// Height of a standard menu row.
pub const ROW_H: f32 = 27.0;
/// Visual breathing room between parent menu edge and submenu edge.
const SUBMENU_GAP: f32 = 6.0;
/// Gap between an anchored trigger button and its dropdown popup.
const DROPDOWN_GAP: f32 = 5.0;
/// Outer padding inside a popup frame.
const MENU_PAD: i8 = 5;

fn rel_lum(c: Color32) -> f32 {
    let ch = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
}

fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (x, y) = (rel_lum(a), rel_lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// High-contrast foreground ink for text/icons rendered on top of `bg`.
pub fn ink_on(bg: Color32) -> Color32 {
    let dark = Color32::from_rgb(18, 18, 20);
    if contrast_ratio(dark, bg) >= contrast_ratio(Color32::WHITE, bg) {
        dark
    } else {
        Color32::WHITE
    }
}

/// Elevated popup/dialog fill harmonized with the active theme.
pub fn surface(theme: &Theme) -> Color32 {
    if theme.dark {
        mix(theme.widget_bg, theme.text, 0.032)
    } else {
        theme.bg
    }
}

/// Delicate outer border for floating menus and dialogs.
pub fn border(theme: &Theme) -> Color32 {
    mix(
        surface(theme),
        theme.text,
        if theme.dark { 0.13 } else { 0.11 },
    )
}

/// Subtle inset hairline divider inside menus and dialogs.
pub fn divider(theme: &Theme) -> Color32 {
    mix(surface(theme), theme.text, 0.08)
}

/// Soft accent-tinted hover fill for menu rows.
pub fn hover_fill(theme: &Theme) -> Color32 {
    mix(
        surface(theme),
        theme.accent,
        if theme.dark { 0.18 } else { 0.11 },
    )
}

/// Gentle fill keeping an open submenu's parent row highlighted.
pub fn open_fill(theme: &Theme) -> Color32 {
    mix(
        surface(theme),
        theme.accent,
        if theme.dark { 0.13 } else { 0.08 },
    )
}

/// Slightly stronger accent-tinted fill while a row is pressed.
pub fn active_fill(theme: &Theme) -> Color32 {
    mix(
        surface(theme),
        theme.accent,
        if theme.dark { 0.26 } else { 0.17 },
    )
}

/// Soft ambient drop shadow for floating menus.
pub fn shadow(theme: &Theme) -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if theme.dark { 130 } else { 32 }),
    }
}

/// Deeper shadow for modal dialogs.
pub fn dialog_shadow(theme: &Theme) -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: [0, 16],
        blur: 44,
        spread: 0,
        color: Color32::from_black_alpha(if theme.dark { 160 } else { 44 }),
    }
}

fn outer_radius(style: &egui::Style) -> u8 {
    style.visuals.menu_corner_radius.nw.max(8)
}

fn item_radius(style: &egui::Style) -> f32 {
    outer_radius(style).saturating_sub(4).max(5) as f32
}

/// Elevated floating frame for menus and submenus.
pub fn frame(ctx: &egui::Context, theme: &Theme) -> Frame {
    let r = outer_radius(&ctx.style());
    Frame::NONE
        .fill(surface(theme))
        .stroke(Stroke::new(1.0_f32, border(theme)))
        .corner_radius(CornerRadius::same(r))
        .inner_margin(Margin::same(MENU_PAD))
        .shadow(shadow(theme))
}

/// Apply refined menu visuals & spacing inside any popup or submenu `Ui`.
pub fn apply_style(ui: &mut Ui, theme: &Theme) {
    let style = ui.style_mut();
    let surf = surface(theme);
    let hover = hover_fill(theme);
    let open = open_fill(theme);
    let active = active_fill(theme);
    let ir = CornerRadius::same(item_radius(style) as u8);
    let mr = CornerRadius::same(outer_radius(style));

    let v = &mut style.visuals;
    v.window_fill = surf;
    v.window_stroke = Stroke::new(1.0_f32, border(theme));
    v.window_corner_radius = mr;
    v.menu_corner_radius = mr;
    v.popup_shadow = shadow(theme);

    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, divider(theme));
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, theme.text);

    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, theme.text);
    v.widgets.inactive.corner_radius = ir;

    v.widgets.hovered.weak_bg_fill = hover;
    v.widgets.hovered.bg_fill = hover;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, theme.text);
    v.widgets.hovered.corner_radius = ir;
    v.widgets.hovered.expansion = 0.0;

    v.widgets.open.weak_bg_fill = open;
    v.widgets.open.bg_fill = open;
    v.widgets.open.bg_stroke = Stroke::NONE;
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, theme.text);
    v.widgets.open.corner_radius = ir;
    v.widgets.open.expansion = 0.0;

    v.widgets.active.weak_bg_fill = active;
    v.widgets.active.bg_fill = active;
    v.widgets.active.bg_stroke = Stroke::NONE;
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, theme.text);
    v.widgets.active.corner_radius = ir;
    v.widgets.active.expansion = 0.0;

    v.selection.bg_fill = hover;
    v.selection.stroke = Stroke::new(1.0_f32, theme.text);

    let s = &mut style.spacing;
    s.button_padding = vec2(10.0, 5.0);
    s.interact_size.y = ROW_H;
    s.item_spacing = vec2(4.0, 1.0);
    s.menu_margin = Margin::same(MENU_PAD);
}

/// Anchored dropdown menu below its trigger button (left-aligned).
pub fn popup_menu<'a>(resp: &Response, theme: &Theme) -> Popup<'a> {
    let f = frame(&resp.ctx, theme);
    Popup::menu(resp)
        .layout(Layout::top_down(Align::Min))
        .width(0.0)
        .gap(DROPDOWN_GAP)
        .frame(f)
}

/// Anchored dropdown menu aligned to the trigger button's right edge.
/// Prevents clipping on right-side toolbars and inspector cards.
pub fn popup_menu_end<'a>(resp: &Response, theme: &Theme) -> Popup<'a> {
    const ALTS: &[RectAlign] = &[
        RectAlign::BOTTOM_START,
        RectAlign::TOP_END,
        RectAlign::TOP_START,
    ];
    let f = frame(&resp.ctx, theme);
    Popup::menu(resp)
        .align(RectAlign::BOTTOM_END)
        .align_alternatives(ALTS)
        .layout(Layout::top_down(Align::Min))
        .width(0.0)
        .gap(DROPDOWN_GAP)
        .frame(f)
}

/// Pointer-anchored right-click context menu.
pub fn context_menu<'a>(resp: &Response, theme: &Theme) -> Popup<'a> {
    let f = frame(&resp.ctx, theme);
    Popup::context_menu(resp)
        .layout(Layout::top_down(Align::Min))
        .width(0.0)
        .gap(2.0)
        .frame(f)
}

const MIN_MENU_W: f32 = 176.0;
const MAX_MENU_W: f32 = 420.0;

#[derive(Clone, Copy, Default)]
struct MenuWidth {
    pass: u64,
    prev: f32,
    cur: f32,
}

fn menu_width_key(ui: &Ui) -> Id {
    ui.id().with("oxide-menu-w")
}

/// Shared tight-fit width across all rows and separators in one popup menu.
fn track_menu_width(ui: &Ui, natural: f32) -> f32 {
    let key = menu_width_key(ui);
    let pass = ui.ctx().cumulative_pass_nr();
    let base_min = ui.min_rect().width().max(MIN_MENU_W);
    let prev = ui.ctx().data_mut(|d| {
        let state = d.get_temp_mut_or_default::<MenuWidth>(key);
        if state.pass != pass {
            state.prev = if state.pass + 1 == pass {
                state.cur
            } else {
                0.0
            };
            state.cur = 0.0;
            state.pass = pass;
        }
        let target = natural.max(base_min).max(state.prev).min(MAX_MENU_W);
        state.cur = state.cur.max(natural.max(base_min).min(MAX_MENU_W));
        (target, state.prev, state.cur)
    });
    if (prev.2 - prev.1).abs() > 0.5 {
        ui.ctx().request_repaint();
    }
    prev.0
}

fn current_menu_width(ui: &Ui) -> f32 {
    let key = menu_width_key(ui);
    let pass = ui.ctx().cumulative_pass_nr();
    let tracked = ui.ctx().data(|d| {
        d.get_temp::<MenuWidth>(key)
            .filter(|s| s.pass == pass || s.pass + 1 == pass)
            .map(|s| s.prev.max(s.cur))
            .unwrap_or(0.0)
    });
    tracked
        .max(ui.min_rect().width())
        .clamp(MIN_MENU_W, MAX_MENU_W)
}

/// Subtle inset horizontal divider between menu groups.
pub fn separator(ui: &mut Ui, theme: &Theme) {
    let w = if egui::containers::menu::is_in_menu(ui) {
        current_menu_width(ui)
    } else {
        ui.available_width().max(24.0)
    };
    let (rect, _) = ui.allocate_exact_size(vec2(w, 9.0), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + 8.0, rect.center().y),
            egui::pos2(rect.right() - 8.0, rect.center().y),
        ],
        Stroke::new(1.0_f32, divider(theme)),
    );
}

/// Compact non-interactive header row inside context menus (e.g., commit details).
pub fn info_header(
    ui: &mut Ui,
    theme: &Theme,
    title: &str,
    subtitle: Option<&str>,
    badge: Option<&str>,
) {
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.add(
                egui::Label::new(
                    egui::RichText::new(title)
                        .font(FontId::new(12.5, egui::FontFamily::Name("bold".into())))
                        .color(theme.text),
                )
                .truncate(),
            );
            if let Some(sub) = subtitle {
                ui.add(
                    egui::Label::new(egui::RichText::new(sub).size(11.0).color(theme.dim))
                        .truncate(),
                );
            }
            if let Some(code) = badge {
                let g = ui.painter().layout_no_wrap(
                    code.to_string(),
                    FontId::monospace(10.5),
                    theme.dim,
                );
                let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 10.0, 17.0), Sense::hover());
                ui.painter().rect_filled(
                    r,
                    4.0,
                    mix(
                        surface(theme),
                        theme.text,
                        if theme.dark { 0.07 } else { 0.06 },
                    ),
                );
                ui.painter().galley(
                    egui::pos2(r.left() + 5.0, r.center().y - g.size().y / 2.0),
                    g,
                    theme.dim,
                );
            }
        });
}

struct RowSpec<'a> {
    icon: Option<char>,
    icon_color: Option<Color32>,
    label: &'a str,
    shortcut: &'a str,
    chevron: bool,
    enabled: bool,
    force_open: bool,
}

fn paint_row(ui: &mut Ui, theme: &Theme, spec: RowSpec<'_>) -> Response {
    let RowSpec {
        icon,
        icon_color,
        label,
        shortcut,
        chevron,
        enabled,
        force_open,
    } = spec;
    let font = FontId::proportional(12.5);
    let label_w = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), theme.text)
        .size()
        .x;
    let sc_font = FontId::proportional(11.0);
    let sc_w = if shortcut.is_empty() {
        0.0
    } else {
        ui.painter()
            .layout_no_wrap(shortcut.to_string(), sc_font.clone(), theme.dim)
            .size()
            .x
            + 20.0
    };
    let left_pad = 30.0;
    let right_pad = if chevron { 24.0 } else { 12.0 };
    let natural = left_pad + label_w + sc_w + right_pad;
    let row_w = if egui::containers::menu::is_in_menu(ui) {
        track_menu_width(ui, natural)
    } else {
        ui.available_width().max(left_pad + right_pad + 20.0)
    };
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(row_w, ROW_H), sense);
    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };

    let p = ui.painter();
    let rad = item_radius(ui.style());
    if enabled {
        if resp.is_pointer_button_down_on() {
            p.rect_filled(rect, rad, active_fill(theme));
        } else if resp.hovered() {
            p.rect_filled(rect, rad, hover_fill(theme));
        } else if force_open {
            p.rect_filled(rect, rad, open_fill(theme));
        }
    }

    let text_col = if !enabled {
        theme.dim.gamma_multiply(0.55)
    } else {
        theme.text
    };
    let default_icon_col = if !enabled {
        theme.dim.gamma_multiply(0.45)
    } else if resp.hovered() || force_open {
        theme.accent
    } else {
        theme.dim
    };
    let ic = if !enabled {
        default_icon_col
    } else {
        icon_color.unwrap_or(default_icon_col)
    };

    if let Some(glyph) = icon {
        icons::codicon(
            p,
            egui::pos2(rect.left() + 16.0, rect.center().y),
            glyph,
            13.5,
            ic,
        );
    }

    let avail_label = (rect.width() - left_pad - sc_w - right_pad).max(16.0);
    let mut job = egui::text::LayoutJob::simple_singleline(label.to_string(), font, text_col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(avail_label);
    let lg = p.layout_job(job);
    p.galley(
        egui::pos2(rect.left() + left_pad, rect.center().y - lg.size().y / 2.0),
        lg,
        text_col,
    );

    if chevron {
        let col = if !enabled {
            theme.dim.gamma_multiply(0.45)
        } else if resp.hovered() || force_open {
            theme.text
        } else {
            theme.dim
        };
        icons::codicon(
            p,
            egui::pos2(rect.right() - 12.0, rect.center().y),
            ci::CHEVRON_RIGHT,
            12.5,
            col,
        );
    } else if !shortcut.is_empty() {
        let col = if enabled {
            theme.dim
        } else {
            theme.dim.gamma_multiply(0.45)
        };
        let sg = p.layout_no_wrap(shortcut.to_string(), sc_font, col);
        p.galley(
            egui::pos2(
                rect.right() - 10.0 - sg.size().x,
                rect.center().y - sg.size().y / 2.0,
            ),
            sg,
            col,
        );
    }

    resp
}

/// Standard menu item with an aligned leading icon gutter.
pub fn item(
    ui: &mut Ui,
    theme: &Theme,
    icon: Option<char>,
    label: &str,
    shortcut: &str,
    enabled: bool,
) -> Response {
    paint_row(
        ui,
        theme,
        RowSpec {
            icon,
            icon_color: None,
            label,
            shortcut,
            chevron: false,
            enabled,
            force_open: false,
        },
    )
}

/// Destructive menu item (tinted error icon + subtle label accent on hover).
pub fn danger_item(ui: &mut Ui, theme: &Theme, icon: char, label: &str, enabled: bool) -> Response {
    paint_row(
        ui,
        theme,
        RowSpec {
            icon: Some(icon),
            icon_color: Some(theme.error),
            label,
            shortcut: "",
            chevron: false,
            enabled,
            force_open: false,
        },
    )
}

/// Toggle/radio menu item with an accent check icon when selected.
pub fn check_item(
    ui: &mut Ui,
    theme: &Theme,
    checked: bool,
    label: &str,
    detail: &str,
) -> Response {
    paint_row(
        ui,
        theme,
        RowSpec {
            icon: checked.then_some(ci::CHECK),
            icon_color: checked.then_some(theme.accent),
            label,
            shortcut: detail,
            chevron: false,
            enabled: true,
            force_open: false,
        },
    )
}

/// Submenu row with crisp codicon chevron and clean gap from the parent menu.
/// Aligns the submenu top with the parent row on both right and left flips.
pub fn submenu<R>(
    ui: &mut Ui,
    theme: &Theme,
    icon: Option<char>,
    label: &str,
    content: impl FnOnce(&mut Ui) -> R,
) -> (Response, Option<InnerResponse<R>>) {
    let sub_id = ui.id().with(("oxide-submenu", label));
    let (open_item, menu_id, parent_config) = MenuState::from_ui(ui, |state, stack| {
        let cfg = stack
            .info
            .tags
            .get_downcast::<MenuConfig>(MenuConfig::MENU_CONFIG_TAG)
            .cloned()
            .unwrap_or_default();
        (state.open_item, stack.id, cfg)
    });
    let was_open = open_item == Some(sub_id);

    let resp = paint_row(
        ui,
        theme,
        RowSpec {
            icon,
            icon_color: None,
            label,
            shortcut: "",
            chevron: true,
            enabled: true,
            force_open: was_open,
        },
    );
    let mut is_open = open_item == Some(sub_id);
    let mut set_open = None;

    let menu_frame = frame(ui.ctx(), theme);
    let menu_root_response = ui.ctx().read_response(menu_id);
    let hover_pos = ui.ctx().pointer_hover_pos();
    let is_hovering_menu = menu_root_response.as_ref().is_some_and(|root| {
        hover_pos.is_some_and(|pos| {
            ui.ctx().layer_id_at(pos) == Some(root.layer_id)
                && (root.rect - menu_frame.total_margin()).contains(pos)
        })
    });
    let is_any_open = open_item.is_some();
    let row_hit_rect = resp.rect.expand2(ui.style().spacing.item_spacing / 2.0);
    let is_hovered = hover_pos.is_some_and(|pos| row_hit_rect.contains(pos));

    let should_open = ui.is_enabled() && (resp.clicked() || (is_hovered && !is_any_open));
    if should_open {
        set_open = Some(true);
        is_open = true;
        MenuState::from_id(ui.ctx(), sub_id, |state| {
            state.open_item = None;
        });
    }

    // `resp.rect` is inset from the parent menu border by one side's padding + stroke.
    let inset = menu_frame.total_margin().sum().x / 2.0;
    let gap = inset + SUBMENU_GAP;

    let mut anchor_resp = resp.clone();
    let expand_y = menu_frame.total_margin().sum().y / 2.0;
    anchor_resp.interact_rect = anchor_resp.interact_rect.expand2(Vec2::new(0.0, expand_y));

    let menu_config = parent_config;
    const ALTS: &[RectAlign] = &[
        RectAlign::LEFT_START,
        RectAlign::RIGHT_END,
        RectAlign::LEFT_END,
    ];
    let popup_response = Popup::from_response(&anchor_resp)
        .id(sub_id)
        .open(is_open)
        .align(RectAlign::RIGHT_START)
        .align_alternatives(ALTS)
        .layout(Layout::top_down(Align::Min))
        .width(0.0)
        .gap(gap)
        .frame(menu_frame)
        .close_behavior(PopupCloseBehavior::IgnoreClicks)
        .info(
            UiStackInfo::new(UiKind::Menu)
                .with_tag_value(MenuConfig::MENU_CONFIG_TAG, menu_config.clone()),
        )
        .show(|ui| {
            apply_style(ui, theme);
            if resp.clicked() || resp.is_pointer_button_down_on() {
                ui.ctx().move_to_top(ui.layer_id());
            }
            content(ui)
        });

    if let Some(popup_response) = &popup_response {
        let is_deepest = MenuState::is_deepest_sub_menu(ui.ctx(), sub_id);
        let clicked_outside = is_deepest
            && popup_response.response.clicked_elsewhere()
            && menu_root_response
                .as_ref()
                .is_none_or(|root| root.clicked_elsewhere());
        let clicked_inside = is_deepest
            && !resp.clicked()
            && ui.input(|i| i.pointer.any_click())
            && hover_pos.is_some_and(|pos| popup_response.response.interact_rect.contains(pos));

        let click_close = match menu_config.close_behavior {
            PopupCloseBehavior::CloseOnClick => clicked_outside || clicked_inside,
            PopupCloseBehavior::CloseOnClickOutside => clicked_outside,
            PopupCloseBehavior::IgnoreClicks => false,
        };
        if click_close {
            set_open = Some(false);
            ui.close();
        }
        let moving_towards = ui.input(|i| {
            i.pointer
                .is_moving_towards_rect(&popup_response.response.rect)
        });
        if moving_towards {
            ui.ctx().request_repaint();
        }
        let hovering_other = is_open
            && !is_hovered
            && !popup_response.response.contains_pointer()
            && !moving_towards
            && is_hovering_menu;
        if popup_response.response.should_close() {
            ui.close();
        }
        if hovering_other {
            set_open = Some(false);
        }
        if ui.will_parent_close() {
            ui.data_mut(|data| data.remove_by_type::<MenuState>());
        }
    }

    if let Some(open) = set_open {
        MenuState::from_id(ui.ctx(), menu_id, |state| {
            state.open_item = open.then_some(sub_id);
        });
    }

    (resp, popup_response)
}

// ---------- Dialogs ----------

/// Unified floating modal dialog frame across all layouts.
pub fn dialog_frame(ctx: &egui::Context, theme: &Theme) -> Frame {
    let r = ctx.style().visuals.window_corner_radius.nw.max(10);
    Frame::NONE
        .fill(surface(theme))
        .stroke(Stroke::new(1.0_f32, border(theme)))
        .corner_radius(CornerRadius::same(r))
        .inner_margin(Margin::same(18))
        .shadow(dialog_shadow(theme))
}

/// Draw a subtle full-screen scrim behind a modal dialog.
/// Returns `true` if the user clicked the scrim outside the dialog.
pub fn dialog_backdrop(ctx: &egui::Context, id: impl Into<Id>, theme: &Theme) -> bool {
    let screen = ctx.screen_rect();
    let resp = egui::Area::new(id.into())
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                rect,
                0.0,
                Color32::from_black_alpha(if theme.dark { 128 } else { 58 }),
            );
            resp
        })
        .inner;
    resp.clicked()
}

/// Apply clean rounded input field styling inside dialogs.
pub fn dialog_input_style(ui: &mut Ui, theme: &Theme) {
    let v = &mut ui.style_mut().visuals;
    v.extreme_bg_color = theme.input_bg;
    v.widgets.inactive.bg_fill = theme.input_bg;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border(theme));
    v.widgets.inactive.corner_radius = CornerRadius::same(7);
    v.widgets.hovered.bg_fill = theme.input_bg;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, mix(border(theme), theme.accent, 0.5));
    v.widgets.hovered.corner_radius = CornerRadius::same(7);
    v.widgets.active.bg_stroke = Stroke::new(1.5_f32, theme.accent);
    v.widgets.active.corner_radius = CornerRadius::same(7);
    v.selection.stroke = Stroke::new(1.5_f32, theme.accent);
}

/// Styled dialog header with optional icon badge, bold title, and close `×`.
/// Returns `true` when the close button is clicked.
pub fn dialog_header(
    ui: &mut Ui,
    theme: &Theme,
    icon: Option<char>,
    title: &str,
    danger: bool,
) -> bool {
    let mut closed = false;
    let accent = if danger { theme.error } else { theme.accent };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if let Some(glyph) = icon {
            let (ir, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
            ui.painter()
                .rect_filled(ir, 7.0, mix(surface(theme), accent, 0.14));
            icons::codicon(ui.painter(), ir.center(), glyph, 14.5, accent);
        }
        ui.label(
            egui::RichText::new(title)
                .font(FontId::new(14.5, egui::FontFamily::Name("bold".into())))
                .color(theme.text),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (cr, cresp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
            let cresp = cresp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Close (Esc)");
            if cresp.hovered() {
                ui.painter().rect_filled(cr, 6.0, hover_fill(theme));
            }
            icons::codicon(
                ui.painter(),
                cr.center(),
                ci::CLOSE,
                13.5,
                if cresp.hovered() {
                    theme.text
                } else {
                    theme.dim
                },
            );
            closed = cresp.clicked();
        });
    });
    let (sr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 13.0), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(sr.left(), sr.center().y),
            egui::pos2(sr.right(), sr.center().y),
        ],
        Stroke::new(1.0_f32, divider(theme)),
    );
    closed
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtnKind {
    Primary,
    Secondary,
    Danger,
    DangerOutline,
}

/// Aesthetic pill button for dialogs with contrast-safe foreground ink.
pub fn dialog_button(ui: &mut Ui, theme: &Theme, label: &str, kind: BtnKind) -> Response {
    let font = FontId::new(
        12.5,
        if matches!(kind, BtnKind::Primary | BtnKind::Danger) {
            egui::FontFamily::Name("bold".into())
        } else {
            egui::FontFamily::Proportional
        },
    );
    let est = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), theme.text);
    let w = (est.size().x + 28.0).max(76.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let r = if resp.is_pointer_button_down_on() {
        rect.shrink(0.8)
    } else {
        rect
    };
    let hov = resp.hovered();
    let (fill, stroke, fg) = match kind {
        BtnKind::Primary => {
            let base = if hov {
                mix(
                    theme.accent,
                    theme.text,
                    if theme.dark { 0.10 } else { 0.08 },
                )
            } else {
                theme.accent
            };
            (base, Stroke::NONE, ink_on(base))
        }
        BtnKind::Danger => {
            let base = if hov {
                mix(
                    theme.error,
                    Color32::WHITE,
                    if theme.dark { 0.10 } else { 0.08 },
                )
            } else {
                theme.error
            };
            (base, Stroke::NONE, ink_on(base))
        }
        BtnKind::DangerOutline => {
            let fill = if hov {
                mix(surface(theme), theme.error, 0.14)
            } else {
                mix(surface(theme), theme.error, 0.06)
            };
            (
                fill,
                Stroke::new(1.0_f32, mix(surface(theme), theme.error, 0.42)),
                theme.error,
            )
        }
        BtnKind::Secondary => {
            let fill = if hov {
                mix(
                    surface(theme),
                    theme.text,
                    if theme.dark { 0.10 } else { 0.07 },
                )
            } else {
                mix(
                    surface(theme),
                    theme.text,
                    if theme.dark { 0.05 } else { 0.035 },
                )
            };
            (fill, Stroke::new(1.0_f32, border(theme)), theme.text)
        }
    };
    let g = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let p = ui.painter();
    p.rect_filled(r, 7.0, fill);
    if stroke.width > 0.0 {
        icons::rect_outline(p, r, stroke.color, stroke.width, 7.0);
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

/// Thin wrapper for `egui::Window` styled as a centered/anchored modal dialog.
pub fn dialog_window(
    id: impl Into<Id>,
    theme: &Theme,
    ctx: &egui::Context,
) -> egui::Window<'static> {
    egui::Window::new("")
        .id(id.into())
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .frame(dialog_frame(ctx, theme))
}

/// Render a subtle line separating dialog content from its footer button row.
pub fn dialog_footer_space(ui: &mut Ui, theme: &Theme) {
    let (sr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(sr.left(), sr.center().y),
            egui::pos2(sr.right(), sr.center().y),
        ],
        Stroke::new(1.0_f32, divider(theme)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeKind;

    #[test]
    fn menu_text_and_accent_ink_stay_readable_across_themes() {
        for (name, kind) in ThemeKind::all() {
            let theme = kind.colors();
            let fg = ink_on(theme.accent);
            assert!(
                contrast_ratio(fg, theme.accent) >= 4.5,
                "{name} accent button ink contrast too low"
            );
            for bg in [surface(&theme), hover_fill(&theme), open_fill(&theme)] {
                assert!(
                    contrast_ratio(theme.text, bg) >= 4.5,
                    "{name} menu text contrast too low"
                );
            }
        }
    }
}
