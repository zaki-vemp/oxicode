//! Horizon layout: a rethought spatial architecture for OxideCode.
//!
//! Instead of VS Code's left icon rail and four edge-to-edge panes, Horizon
//! arranges the workspace into three balanced floating planes on a calm ground:
//! - Left Wing: Working Set + Project Navigator (Files, Search, Run, Extensions, Settings)
//! - Center Stage: Focused Code Canvas with pill file switcher and live file Git ribbon
//! - Right Live Inspector: simultaneous Git (staging, commit, curved-lane history graph),
//!   live Symbols code map, and LSP/Diagnostics Checks
//! - Top Bridge: Workspace switcher, context-aware breadcrumb omnibar, quick Run, wing toggles
//! - Bottom Floating Dock: Centered spatial command capsule flanked by quiet telemetry
//!
//! Every OxideCode capability (LSP, Git, search, terminal, diff, previews, themes) runs
//! directly inside this architecture with zero loss of functionality.

pub mod inspector;

use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Rect, Response, Sense, Stroke, Vec2,
};

use crate::app::{Activity, BottomTab, OxideApp, Picker};
use crate::diagnostics::Severity;
use crate::icons::{self, ci};
use crate::studio::UiLayout;
use crate::theme::{mix, Theme, ThemeKind};

/// Which tab is active in the Right Live Inspector.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum InspectorTab {
    #[default]
    Git,
    Symbols,
    Checks,
    Agent,
}

impl InspectorTab {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "git" | "scm" => Some(Self::Git),
            "symbols" | "outline" => Some(Self::Symbols),
            "checks" | "problems" | "lsp" => Some(Self::Checks),
            "agent" | "chat" | "acp" | "copilot" => Some(Self::Agent),
            _ => None,
        }
    }
}

/// Spatial geometry tokens (tight architectural spacing rhythm and nested radii).
pub const GAP: i8 = 6;
pub const OUTER: i8 = 8;
pub const RADIUS: u8 = 10;
pub const BRIDGE_H: f32 = 46.0;
pub const DOCK_BAR_H: f32 = 46.0;

mod glyph {
    pub const REPO: char = '\u{ea62}';
    pub const HISTORY: char = '\u{ea82}';
}

// ---------- motion & surface primitives ----------

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// One-shot subtle entrance on app launch (settles within ~0.65 s, then rests at 1.0).
pub fn entrance(app: &OxideApp, ctx: &egui::Context, delay: f32) -> f32 {
    let t = ((app.started.elapsed().as_secs_f32() - delay) / 0.42).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint_after(Duration::from_millis(16));
    }
    ease_out_cubic(t)
}

pub(crate) fn hover_t(ui: &egui::Ui, resp: &Response) -> f32 {
    let dur = if resp.hovered() { 0.14 } else { 0.11 };
    ui.ctx()
        .animate_bool_with_time(resp.id.with("hz-hover"), resp.hovered(), dur)
}

pub(crate) fn active_t(ui: &egui::Ui, id: egui::Id, active: bool) -> f32 {
    ui.ctx()
        .animate_bool_with_time(id.with("hz-active"), active, 0.16)
}

pub(crate) fn pressed_rect(rect: Rect, resp: &Response) -> Rect {
    if resp.is_pointer_button_down_on() {
        rect.shrink(1.0)
    } else {
        rect
    }
}

pub(crate) fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

pub(crate) fn plane_edge(theme: &Theme) -> Color32 {
    if theme.dark {
        mix(theme.ground(), theme.text, 0.135)
    } else {
        mix(theme.ground(), Color32::BLACK, 0.11)
    }
}

/// Crisp 1px top specular highlight inside dark architectural surfaces.
pub(crate) fn paint_top_highlight(p: &egui::Painter, rect: Rect, theme: &Theme, inset: f32) {
    if !theme.dark || rect.width() <= inset * 2.0 + 4.0 {
        return;
    }
    p.line_segment(
        [
            egui::pos2(rect.left() + inset, rect.top() + 0.5),
            egui::pos2(rect.right() - inset, rect.top() + 0.5),
        ],
        Stroke::new(1.0_f32, Color32::from_white_alpha(22)),
    );
}

/// Frame for one Horizon architectural plane.
pub fn plane_frame(theme: &Theme, fill: Color32, margin: Margin) -> egui::Frame {
    egui::Frame::NONE
        .fill(fill)
        .corner_radius(CornerRadius::same(RADIUS))
        .stroke(Stroke::new(1.0_f32, plane_edge(theme)))
        .outer_margin(margin)
}

/// High-contrast foreground ink for text/icons rendered on top of `theme.accent`.
pub(crate) fn on_accent(theme: &Theme) -> Color32 {
    let lum = theme.accent.r() as u16 * 3 + theme.accent.g() as u16 * 6 + theme.accent.b() as u16;
    if lum > 1580 {
        Color32::from_rgb(16, 16, 18)
    } else {
        Color32::WHITE
    }
}

pub(crate) fn keycaps(p: &egui::Painter, right: f32, cy: f32, keys: &[&str], theme: &Theme) -> f32 {
    let mut x = right;
    for key in keys.iter().rev() {
        let g = p.layout_no_wrap((*key).to_string(), FontId::proportional(10.5), theme.dim);
        let w = (g.size().x + 10.0).max(18.0);
        let r = Rect::from_min_max(egui::pos2(x - w, cy - 9.0), egui::pos2(x, cy + 9.0));
        p.rect_filled(
            r,
            4.5,
            with_alpha(theme.text, if theme.dark { 0.08 } else { 0.07 }),
        );
        icons::rect_outline(
            p,
            r,
            with_alpha(theme.text, if theme.dark { 0.09 } else { 0.10 }),
            1.0,
            4.5,
        );
        p.galley(
            egui::pos2(r.center().x - g.size().x / 2.0, cy - g.size().y / 2.0),
            g,
            theme.dim,
        );
        x = r.left() - 3.0;
    }
    right - x
}

pub(crate) fn chip(
    ui: &mut egui::Ui,
    theme: &Theme,
    glyph: Option<char>,
    label: &str,
    color: Color32,
    height: f32,
    size: f32,
) -> Response {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(size), color);
    let icon_w = if glyph.is_some() { size + 6.0 } else { 0.0 };
    let pad = if label.is_empty() { 7.0 } else { 9.0 };
    let w = pad * 2.0 + icon_w + g.size().x - if label.is_empty() { 6.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::click());
    let t = hover_t(ui, &resp);
    let r = pressed_rect(rect, &resp);
    let p = ui.painter();
    if t > 0.0 {
        p.rect_filled(r, 8.0, with_alpha(theme.raised(), t));
    }
    let mut x = r.left() + pad;
    if let Some(glyph) = glyph {
        icons::codicon(
            p,
            egui::pos2(x + size / 2.0, r.center().y),
            glyph,
            size + 1.0,
            color,
        );
        x += icon_w;
    }
    if !label.is_empty() {
        p.galley(egui::pos2(x, r.center().y - g.size().y / 2.0), g, color);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Interactive square pill toggle for the top bridge.
fn plane_toggle(
    ui: &mut egui::Ui,
    theme: &Theme,
    glyph: char,
    tip: &str,
    active: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), Sense::click());
    let t = hover_t(ui, &resp);
    let on = active_t(ui, resp.id, active);
    let r = pressed_rect(rect.shrink(1.0), &resp);
    let p = ui.painter();
    if on > 0.0 {
        p.rect_filled(
            r,
            8.0,
            with_alpha(mix(theme.raised(), theme.accent, 0.10), on),
        );
    }
    if t > 0.0 && on < 1.0 {
        p.rect_filled(r, 8.0, with_alpha(theme.raised(), t * (1.0 - on)));
    }
    let color = mix(mix(theme.dim, theme.text, t), theme.accent, on);
    icons::codicon(p, r.center(), glyph, 15.0, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
}

/// Mini 3-dot swatch pill for switching themes right from the Top Bridge.
fn theme_swatch_pill(ui: &mut egui::Ui, theme: &Theme) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(40.0, 30.0), Sense::click());
    let t = hover_t(ui, &resp);
    let r = pressed_rect(rect.shrink(1.0), &resp);
    let p = ui.painter();
    p.rect_filled(r, 8.0, mix(theme.ground(), theme.raised(), 0.55 + 0.45 * t));
    icons::rect_outline(
        p,
        r,
        mix(plane_edge(theme), theme.accent, 0.35 * t),
        1.0,
        8.0,
    );
    let cy = r.center().y;
    p.circle_filled(egui::pos2(r.center().x - 8.0, cy), 3.3, theme.accent);
    p.circle_filled(egui::pos2(r.center().x, cy), 3.3, theme.typ);
    p.circle_filled(egui::pos2(r.center().x + 8.0, cy), 3.3, theme.string);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("Color Theme: {}", theme.name))
}

// ---------- Top Bridge ----------

pub fn bridge(app: &mut OxideApp, ctx: &egui::Context) {
    let theme = app.theme.clone();
    let fade = entrance(app, ctx, 0.0);
    egui::TopBottomPanel::top("horizon_bridge")
        .exact_height(BRIDGE_H)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme.ground())
                .inner_margin(Margin::symmetric(OUTER, 0)),
        )
        .show(ctx, |ui| {
            ui.multiply_opacity(fade);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;

                // 1. OxideCode Mark -> full app menu.
                let (mrect, mresp) = ui.allocate_exact_size(Vec2::new(34.0, 34.0), Sense::click());
                let mt = hover_t(ui, &mresp);
                let mr = pressed_rect(mrect, &mresp);
                if mt > 0.0 {
                    ui.painter()
                        .rect_filled(mr, 9.0, with_alpha(theme.raised(), mt));
                }
                crate::studio::mark(
                    ui.painter(),
                    mr.center(),
                    10.5,
                    theme.accent,
                    theme.ground(),
                );
                crate::ui_menu::popup_menu(&mresp, &theme)
                    .id(egui::Id::new("horizon-main-menu"))
                    .show(|ui| app.studio_menu(ui));
                mresp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Menu");

                // 2. Workspace folder switcher pill.
                let folder = app.workspace_name();
                let project = chip(
                    ui,
                    &theme,
                    Some(glyph::REPO),
                    &folder,
                    theme.text,
                    30.0,
                    12.5,
                );
                crate::ui_menu::popup_menu(&project, &theme)
                    .id(egui::Id::new("horizon-project-menu"))
                    .show(|ui| {
                        crate::ui_menu::apply_style(ui, &theme);
                        ui.set_min_width(256.0);
                        if crate::ui_menu::item(
                            ui,
                            &theme,
                            Some(ci::FOLDER_OPENED),
                            "Open Folder…",
                            "",
                            true,
                        )
                        .clicked()
                        {
                            app.pick(Picker::Folder);
                            ui.close();
                        }
                        if crate::ui_menu::item(ui, &theme, Some(ci::FILE), "Open File…", "", true)
                            .clicked()
                        {
                            app.pick(Picker::Files);
                            ui.close();
                        }
                        crate::ui_menu::separator(ui, &theme);
                        app.recent_menu(ui);
                    });
                project.on_hover_text("Switch project folder");

                // 3. Centered Context-Aware Omnibar (shows live file + symbol context).
                let left = ui.min_rect().right();
                let full = ui.max_rect();
                let has_cargo = app.cwd().join("Cargo.toml").is_file();
                let right_reserve = if has_cargo { 266.0 } else { 184.0 };
                let desired_w = (full.width() * 0.40).clamp(280.0, 560.0);
                let ideal_left = (full.center().x - desired_w / 2.0).max(left + 12.0);
                let bar_w = desired_w
                    .min(full.right() - right_reserve - ideal_left)
                    .max(170.0);
                crate::app::title_drag_space(ui, ideal_left - ui.cursor().left());

                let (rect, resp) = ui.allocate_exact_size(Vec2::new(bar_w, 32.0), Sense::click());
                let t = hover_t(ui, &resp);
                let r = pressed_rect(rect, &resp);
                let p = ui.painter_at(rect.expand(2.0));
                let fill = mix(mix(theme.sidebar, theme.raised(), 0.5), theme.raised(), t);
                p.rect_filled(r, 10.0, fill);
                paint_top_highlight(&p, r, &theme, 10.0);
                icons::rect_outline(
                    &p,
                    r,
                    mix(plane_edge(&theme), theme.accent, 0.55 * t),
                    1.0,
                    10.0,
                );

                // Context text inside omnibar: active file + symbol, or search hint.
                let caps_w = keycaps(&p, r.right() - 8.0, r.center().y, &["Ctrl", "P"], &theme);
                let inner_right = r.right() - caps_w - 14.0;
                if let Some(active) = app.active.clone() {
                    let fname = active
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let rel_dir = app
                        .workspace
                        .as_ref()
                        .map(|w| w.rel_path(&active))
                        .unwrap_or_default();
                    let parent = Path::new(&rel_dir)
                        .parent()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let sym = app
                        .active_symbols()
                        .iter()
                        .rfind(|(_, line)| *line <= app.cursor.0)
                        .map(|(s, _)| s.clone());

                    let icon_rect = Rect::from_center_size(
                        egui::pos2(r.left() + 17.0, r.center().y),
                        Vec2::new(14.0, 14.0),
                    );
                    icons::draw_file_icon(&p, icon_rect, &fname);
                    let mut x = icon_rect.right() + 8.0;
                    if !parent.is_empty() && inner_right - x > 150.0 {
                        let pg = p.layout_no_wrap(
                            format!("{parent} / "),
                            FontId::proportional(12.0),
                            theme.dim,
                        );
                        if x + pg.size().x + 60.0 < inner_right {
                            let w = pg.size().x;
                            p.galley(
                                egui::pos2(x, r.center().y - pg.size().y / 2.0),
                                pg,
                                theme.dim,
                            );
                            x += w;
                        }
                    }
                    let fg = p.layout_no_wrap(
                        fname,
                        FontId::new(12.5, egui::FontFamily::Name("bold".into())),
                        theme.text,
                    );
                    let fw = fg.size().x;
                    if x + fw <= inner_right {
                        p.galley(
                            egui::pos2(x, r.center().y - fg.size().y / 2.0),
                            fg,
                            theme.text,
                        );
                        x += fw;
                    }
                    if let Some(sym) = sym {
                        let avail = inner_right - x - 14.0;
                        if avail > 54.0 {
                            icons::codicon(
                                &p,
                                egui::pos2(x + 8.0, r.center().y),
                                ci::CHEVRON_RIGHT,
                                11.0,
                                theme.dim,
                            );
                            x += 15.0;
                            let mut job = egui::text::LayoutJob::simple_singleline(
                                sym,
                                FontId::proportional(12.0),
                                theme.accent,
                            );
                            job.wrap = egui::text::TextWrapping::truncate_at_width(avail);
                            let sg = p.layout_job(job);
                            p.galley(
                                egui::pos2(x, r.center().y - sg.size().y / 2.0),
                                sg,
                                theme.accent,
                            );
                        }
                    }
                } else {
                    icons::codicon(
                        &p,
                        egui::pos2(r.left() + 17.0, r.center().y),
                        ci::SEARCH,
                        13.0,
                        theme.dim,
                    );
                    let hint = p.layout_no_wrap(
                        "Search files, symbols, >commands".into(),
                        FontId::proportional(12.5),
                        theme.dim,
                    );
                    if r.left() + 31.0 + hint.size().x <= inner_right {
                        p.galley(
                            egui::pos2(r.left() + 31.0, r.center().y - hint.size().y / 2.0),
                            hint,
                            theme.dim,
                        );
                    }
                }
                if resp.clicked() {
                    app.quick_open();
                }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Command & File Omnibar (Ctrl+P / Ctrl+Shift+P)");

                // 4. Right cluster: Theme Swatch, Spatial Plane Toggles, Cargo Run Split.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    // Theme Swatch quick menu.
                    let swatch = theme_swatch_pill(ui, &theme);
                    crate::ui_menu::popup_menu_end(&swatch, &theme)
                        .id(egui::Id::new("horizon-theme-menu"))
                        .show(|ui| {
                            crate::ui_menu::apply_style(ui, &theme);
                            ui.set_width(232.0);
                            egui::ScrollArea::vertical()
                                .max_height(360.0)
                                .show(ui, |ui| {
                                    for (name, kind) in ThemeKind::all() {
                                        let on = app.extension_theme.is_none()
                                            && app.theme_kind == *kind;
                                        if crate::ui_menu::check_item(ui, &theme, on, name, "")
                                            .clicked()
                                        {
                                            app.select_theme(*kind);
                                            ui.close();
                                        }
                                    }
                                });
                        });

                    // Spatial wing toggles: Right Inspector, Bottom Drawer, Left Navigator.
                    let right_g = if app.inspector_open {
                        ci::LAYOUT_SIDEBAR_LEFT
                    } else {
                        ci::LAYOUT_SIDEBAR_LEFT_OFF
                    };
                    if inspector_toggle(ui, &theme, app.inspector_open).clicked() {
                        app.inspector_open = !app.inspector_open;
                        app.save_config();
                    }
                    let _ = right_g;

                    let bot_g = if app.bottom_open {
                        ci::LAYOUT_PANEL
                    } else {
                        ci::LAYOUT_PANEL_OFF
                    };
                    if plane_toggle(
                        ui,
                        &theme,
                        bot_g,
                        "Toggle Terminal Drawer (Ctrl+J)",
                        app.bottom_open,
                    )
                    .clicked()
                    {
                        app.toggle_panel();
                    }

                    let left_g = if app.sidebar_open {
                        ci::LAYOUT_SIDEBAR_LEFT
                    } else {
                        ci::LAYOUT_SIDEBAR_LEFT_OFF
                    };
                    if plane_toggle(
                        ui,
                        &theme,
                        left_g,
                        "Toggle Left Navigator (Ctrl+B)",
                        app.sidebar_open,
                    )
                    .clicked()
                    {
                        app.sidebar_open = !app.sidebar_open;
                    }

                    if has_cargo {
                        ui.add_space(4.0);
                        cargo_run_split(app, ui, &theme);
                    }

                    crate::app::title_drag_space(ui, ui.available_width());
                });
            });
        });
}

/// Custom-drawn Right Inspector plane toggle icon (mirrored sidebar schematic).
fn inspector_toggle(ui: &mut egui::Ui, theme: &Theme, active: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), Sense::click());
    let t = hover_t(ui, &resp);
    let on = active_t(ui, resp.id, active);
    let r = pressed_rect(rect.shrink(1.0), &resp);
    let p = ui.painter();
    if on > 0.0 {
        p.rect_filled(
            r,
            8.0,
            with_alpha(mix(theme.raised(), theme.accent, 0.10), on),
        );
    }
    if t > 0.0 && on < 1.0 {
        p.rect_filled(r, 8.0, with_alpha(theme.raised(), t * (1.0 - on)));
    }
    let color = mix(mix(theme.dim, theme.text, t), theme.accent, on);
    let box_r = Rect::from_center_size(r.center(), Vec2::new(14.0, 12.0));
    icons::rect_outline(p, box_r, color, 1.3, 2.0);
    let split_x = box_r.right() - 4.5;
    if active {
        p.rect_filled(
            Rect::from_min_max(
                egui::pos2(split_x, box_r.top() + 1.0),
                box_r.max - Vec2::splat(1.0),
            ),
            1.0,
            color,
        );
    } else {
        p.line_segment(
            [
                egui::pos2(split_x, box_r.top()),
                egui::pos2(split_x, box_r.bottom()),
            ],
            Stroke::new(1.2_f32, color),
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Toggle Live Inspector (Git, Symbols, Checks, Agent)")
}

/// Accent split button (`▶ Run` + `▾` tasks menu) for Cargo projects.
fn cargo_run_split(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme) {
    let ink = on_accent(theme);
    let total_w = 84.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, 29.0), Sense::hover());
    let main_r = Rect::from_min_max(rect.min, egui::pos2(rect.right() - 22.0, rect.bottom()));
    let drop_r = Rect::from_min_max(egui::pos2(main_r.right(), rect.top()), rect.max);

    let main_resp = ui
        .interact(main_r, ui.id().with("hz-run-main"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("cargo run (F5)");
    let drop_resp = ui
        .interact(drop_r, ui.id().with("hz-run-drop"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Cargo tasks");

    let mt = hover_t(ui, &main_resp);
    let dt = hover_t(ui, &drop_resp);
    let base = mix(theme.accent, theme.text, 0.10 * mt.max(dt));
    let r = if main_resp.is_pointer_button_down_on() || drop_resp.is_pointer_button_down_on() {
        rect.shrink(0.8)
    } else {
        rect
    };
    let p = ui.painter();
    p.rect_filled(r, 8.5, base);
    p.line_segment(
        [
            egui::pos2(main_r.right(), r.top() + 6.0),
            egui::pos2(main_r.right(), r.bottom() - 6.0),
        ],
        Stroke::new(1.0_f32, with_alpha(ink, 0.28)),
    );
    icons::codicon(
        p,
        egui::pos2(main_r.left() + 17.0, r.center().y),
        ci::PLAY,
        13.5,
        ink,
    );
    p.text(
        egui::pos2(main_r.left() + 28.0, r.center().y),
        Align2::LEFT_CENTER,
        "Run",
        FontId::new(12.5, egui::FontFamily::Name("bold".into())),
        ink,
    );
    icons::codicon(p, drop_r.center(), ci::CHEVRON_DOWN, 12.0, ink);

    if main_resp.clicked() {
        app.run_cargo("run");
    }
    crate::ui_menu::popup_menu_end(&drop_resp, theme)
        .id(egui::Id::new("horizon-cargo-menu"))
        .show(|ui| {
            crate::ui_menu::apply_style(ui, theme);
            ui.set_min_width(184.0);
            for (label, task) in [
                ("cargo run", "run"),
                ("cargo check", "check"),
                ("cargo test", "test"),
                ("cargo clippy", "clippy"),
                ("cargo build", "build"),
                ("cargo fmt --all", "fmt"),
            ] {
                if crate::ui_menu::item(ui, theme, Some(ci::PLAY), label, "", true).clicked() {
                    app.run_cargo(task);
                    ui.close();
                }
            }
        });
}

// ---------- Floating Bottom Command Dock ----------

pub fn dock(app: &mut OxideApp, ctx: &egui::Context) {
    let theme = app.theme.clone();
    let fade = entrance(app, ctx, 0.16);
    let changes = app
        .git
        .snapshot
        .as_ref()
        .map(|s| s.entries.len())
        .unwrap_or(0);
    let branch = app.git_branch_cached();
    let errors = app
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .count();
    let warnings = app
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .count();
    let infos = app.diagnostics.len() - errors - warnings;
    let status_msg = if app
        .status_until
        .is_some_and(|u| std::time::Instant::now() < u)
    {
        app.status_msg.clone()
    } else {
        String::new()
    };

    egui::TopBottomPanel::bottom("horizon_dock")
        .exact_height(DOCK_BAR_H)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme.ground())
                .inner_margin(Margin::symmetric(OUTER, 0)),
        )
        .show(ctx, |ui| {
            ui.multiply_opacity(fade);
            let full = ui.max_rect();

            // Compute dock layout: centered floating capsule, flanked by left & right telemetry.
            let compact = full.width() < 1220.0;
            let pending_agent = app.agent.pending_changes_count();
            let items: [(&str, char, bool, usize, &str); 8] = [
                (
                    "Files",
                    ci::FILES,
                    app.sidebar_open && matches!(app.activity, Activity::Explorer | Activity::Git),
                    0,
                    "Project Files (Ctrl+Shift+E)",
                ),
                (
                    "Search",
                    ci::SEARCH,
                    app.sidebar_open && app.activity == Activity::Search,
                    0,
                    "Search Workspace (Ctrl+Shift+F)",
                ),
                (
                    "Git",
                    ci::SOURCE_CONTROL,
                    app.inspector_open && app.inspector_tab == InspectorTab::Git,
                    changes,
                    "Live Git Inspector (Ctrl+Shift+G)",
                ),
                (
                    "Symbols",
                    ci::SYMBOL_STRUCT,
                    app.inspector_open && app.inspector_tab == InspectorTab::Symbols,
                    0,
                    "Live Symbols Map",
                ),
                (
                    "Agent",
                    ci::CHAT_SPARKLE,
                    app.inspector_open && app.inspector_tab == InspectorTab::Agent,
                    pending_agent,
                    "ACP Agent Harness (Ctrl+Shift+A)",
                ),
                (
                    "Terminal",
                    ci::TERMINAL,
                    app.bottom_open && app.bottom_tab == BottomTab::Terminal,
                    0,
                    "Terminal Drawer (Ctrl+`)",
                ),
                (
                    "Run",
                    ci::DEBUG_ALT,
                    app.sidebar_open && app.activity == Activity::Debug,
                    0,
                    "Run and Debug (Ctrl+Shift+D)",
                ),
                (
                    "Settings",
                    ci::SETTINGS_GEAR,
                    app.sidebar_open && app.activity == Activity::Settings,
                    0,
                    "Appearance & Settings (Ctrl+,)",
                ),
            ];

            // Measure each dock button width cleanly.
            let font = FontId::proportional(11.5);
            let widths: Vec<f32> = items
                .iter()
                .map(|(label, _, _, badge, _)| {
                    if compact {
                        if *badge > 0 {
                            42.0
                        } else {
                            34.0
                        }
                    } else {
                        let tw = ui
                            .painter()
                            .layout_no_wrap((*label).to_string(), font.clone(), theme.text)
                            .size()
                            .x;
                        let bw = if *badge > 0 { 22.0 } else { 0.0 };
                        10.0 + 15.0 + 6.0 + tw + bw + 10.0
                    }
                })
                .collect();
            let capsule_w: f32 =
                widths.iter().sum::<f32>() + (items.len() as f32 - 1.0) * 3.0 + 10.0;
            let capsule_rect = Rect::from_center_size(
                egui::pos2(full.center().x, full.center().y),
                Vec2::new(capsule_w.min(full.width() - 20.0), 34.0),
            );

            // Left telemetry strip.
            let left_rect = Rect::from_min_max(
                egui::pos2(full.left(), full.top()),
                egui::pos2((capsule_rect.left() - 10.0).max(full.left()), full.bottom()),
            );
            if left_rect.width() > 60.0 {
                let mut lui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(left_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                lui.shrink_clip_rect(left_rect);
                lui.spacing_mut().item_spacing.x = 4.0;
                if let Some(ref b) = branch {
                    let b_label = if changes > 0 {
                        format!("{b} · {changes}")
                    } else {
                        b.clone()
                    };
                    if chip(
                        &mut lui,
                        &theme,
                        Some(ci::GIT_BRANCH),
                        &b_label,
                        theme.dim,
                        26.0,
                        11.5,
                    )
                    .on_hover_text("Toggle Live Git Inspector")
                    .clicked()
                    {
                        if app.inspector_open && app.inspector_tab == InspectorTab::Git {
                            app.inspector_open = false;
                        } else {
                            app.inspector_tab = InspectorTab::Git;
                            app.inspector_open = true;
                        }
                    }
                }
                let (p_dot, p_label) = if errors > 0 {
                    (theme.error, format!("{errors} err · {warnings} warn"))
                } else if warnings > 0 {
                    (theme.warning, format!("{warnings} warn"))
                } else if infos > 0 {
                    (
                        theme.accent,
                        format!("{infos} hint{}", if infos == 1 { "" } else { "s" }),
                    )
                } else {
                    (theme.git_added, "No problems".to_string())
                };
                if dot_pill(&mut lui, &theme, p_dot, &p_label, false, 11.5)
                    .on_hover_text("Workspace Problems (Ctrl+Shift+M)")
                    .clicked()
                {
                    app.show_panel(BottomTab::Problems);
                }
                if !status_msg.is_empty() && lui.available_width() > 80.0 {
                    lui.add_space(4.0);
                    lui.add(
                        egui::Label::new(
                            egui::RichText::new(status_msg).color(theme.dim).size(11.5),
                        )
                        .truncate(),
                    );
                }
            }

            // Center Floating Spatial Dock capsule.
            let p = ui.painter();
            let cap_fill = if theme.dark {
                mix(theme.sidebar, theme.raised(), 0.35)
            } else {
                theme.bg
            };
            p.rect_filled(capsule_rect, 11.0, cap_fill);
            paint_top_highlight(p, capsule_rect, &theme, 11.0);
            icons::rect_outline(p, capsule_rect, plane_edge(&theme), 1.0, 11.0);

            let mut x = capsule_rect.left() + 5.0;
            for (idx, ((label, glyph, active, badge, tip), w)) in
                items.iter().zip(widths.iter()).enumerate()
            {
                let btn_r = Rect::from_min_size(
                    egui::pos2(x, capsule_rect.top() + 3.0),
                    Vec2::new(*w, 28.0),
                );
                let resp = ui
                    .interact(btn_r, ui.id().with(("hz-dock", idx)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(*tip);
                let ht = hover_t(ui, &resp);
                let on = active_t(ui, resp.id, *active);
                let rr = pressed_rect(btn_r, &resp);
                let dp = ui.painter();
                if on > 0.0 {
                    dp.rect_filled(
                        rr,
                        8.0,
                        with_alpha(mix(theme.sidebar, theme.accent, 0.14), on),
                    );
                    // Crisp 2px accent indicator along the bottom edge of the active pill.
                    let bar_w = (rr.width() * 0.38).clamp(12.0, 26.0) * on;
                    dp.rect_filled(
                        Rect::from_center_size(
                            egui::pos2(rr.center().x, rr.bottom() - 2.0),
                            Vec2::new(bar_w, 2.0),
                        ),
                        1.0,
                        theme.accent,
                    );
                }
                if ht > 0.0 && on < 1.0 {
                    dp.rect_filled(rr, 8.0, with_alpha(theme.raised(), ht * (1.0 - on)));
                }
                let fg = mix(mix(theme.dim, theme.text, ht), theme.text, on);
                let icon_col = mix(mix(theme.dim, theme.text, ht), theme.accent, on);
                if compact {
                    let cx = if *badge > 0 {
                        rr.left() + 14.0
                    } else {
                        rr.center().x
                    };
                    icons::codicon(dp, egui::pos2(cx, rr.center().y), *glyph, 15.0, icon_col);
                } else {
                    icons::codicon(
                        dp,
                        egui::pos2(rr.left() + 16.0, rr.center().y),
                        *glyph,
                        14.5,
                        icon_col,
                    );
                    dp.text(
                        egui::pos2(rr.left() + 28.0, rr.center().y),
                        Align2::LEFT_CENTER,
                        *label,
                        font.clone(),
                        fg,
                    );
                }
                if *badge > 0 {
                    let btxt = if *badge > 99 {
                        "99+".to_string()
                    } else {
                        badge.to_string()
                    };
                    let bw = if *badge > 9 { 20.0 } else { 16.0 };
                    let br = Rect::from_center_size(
                        egui::pos2(rr.right() - bw / 2.0 - 6.0, rr.center().y),
                        Vec2::new(bw, 15.0),
                    );
                    dp.rect_filled(br, 7.5, theme.accent);
                    dp.text(
                        br.center(),
                        Align2::CENTER_CENTER,
                        btxt,
                        FontId::proportional(9.5),
                        on_accent(&theme),
                    );
                }
                if resp.clicked() {
                    match idx {
                        0 => toggle_left_activity(app, Activity::Explorer),
                        1 => toggle_left_activity(app, Activity::Search),
                        2 => toggle_inspector(app, InspectorTab::Git),
                        3 => toggle_inspector(app, InspectorTab::Symbols),
                        4 => toggle_inspector(app, InspectorTab::Agent),
                        5 => {
                            app.agent_maximized = false;
                            app.toggle_terminal();
                        }
                        6 => toggle_left_activity(app, Activity::Debug),
                        7 => toggle_left_activity(app, Activity::Settings),
                        _ => {}
                    }
                }
                x += *w + 3.0;
            }

            // Right telemetry strip: Layout switcher pill + LSP beacon + encoding.
            let right_rect = Rect::from_min_max(
                egui::pos2((capsule_rect.right() + 10.0).min(full.right()), full.top()),
                egui::pos2(full.right(), full.bottom()),
            );
            if right_rect.width() > 70.0 {
                let mut rui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(right_rect)
                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                );
                rui.shrink_clip_rect(right_rect);
                rui.spacing_mut().item_spacing.x = 4.0;

                // Quick Layout Switcher Pill (`Horizon ▾`).
                let layout_resp = layout_switcher_pill(&mut rui, &theme, app.layout);
                crate::ui_menu::popup_menu_end(&layout_resp, &theme)
                    .id(egui::Id::new("horizon-layout-menu"))
                    .show(|ui| {
                        crate::ui_menu::apply_style(ui, &theme);
                        ui.set_min_width(244.0);
                        for (layout, label, desc) in [
                            (UiLayout::Horizon, "Horizon", "3-plane + Dock"),
                            (UiLayout::Studio, "Studio", "Floating islands"),
                            (UiLayout::Classic, "Classic", "VS Code"),
                        ] {
                            if crate::ui_menu::check_item(
                                ui,
                                &theme,
                                app.layout == layout,
                                label,
                                desc,
                            )
                            .clicked()
                            {
                                app.set_layout(layout);
                                ui.close();
                            }
                        }
                    });

                // Live LSP server beacon.
                if let Some(active) = app.active.clone() {
                    if let Some(lsp) = app.lsp.status(&active) {
                        let busy = app.lsp.busy(&active)
                            || matches!(lsp.state, crate::lsp::State::Starting);
                        let dot = match lsp.state {
                            crate::lsp::State::Ready if !busy => theme.git_added,
                            crate::lsp::State::Dead => theme.error,
                            _ => theme.warning,
                        };
                        let label = match lsp.state {
                            crate::lsp::State::Dead => format!("{}: offline", lsp.name),
                            _ => lsp.name.to_string(),
                        };
                        if dot_pill(&mut rui, &theme, dot, &label, busy, 11.5)
                            .on_hover_text(&lsp.detail)
                            .clicked()
                        {
                            if lsp.state == crate::lsp::State::Dead {
                                app.restart_language_server();
                                ctx.copy_text(lsp.detail.clone());
                                app.status(format!("{} (copied to clipboard)", lsp.detail));
                            } else {
                                app.inspector_tab = InspectorTab::Checks;
                                app.inspector_open = true;
                            }
                        }
                    }
                }
            }
        });
}

fn toggle_left_activity(app: &mut OxideApp, target: Activity) {
    app.agent_maximized = false;
    if app.sidebar_open && app.activity == target {
        app.sidebar_open = false;
    } else {
        app.activity = target;
        app.sidebar_open = true;
    }
}

fn toggle_inspector(app: &mut OxideApp, tab: InspectorTab) {
    if app.agent_maximized && tab == InspectorTab::Agent {
        app.agent_maximized = false;
        return;
    }
    if tab != InspectorTab::Agent {
        app.agent_maximized = false;
    }
    if app.inspector_open && app.inspector_tab == tab {
        app.inspector_open = false;
    } else {
        app.inspector_tab = tab;
        app.inspector_open = true;
    }
}

fn layout_switcher_pill(ui: &mut egui::Ui, theme: &Theme, current: UiLayout) -> Response {
    let label = format!("{} ▾", current.label());
    let g = ui
        .painter()
        .layout_no_wrap(label, FontId::proportional(11.5), theme.text);
    let w = g.size().x + 18.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    let t = hover_t(ui, &resp);
    let r = pressed_rect(rect, &resp);
    let p = ui.painter();
    p.rect_filled(r, 8.0, mix(theme.sidebar, theme.raised(), 0.4 + 0.6 * t));
    icons::rect_outline(
        p,
        r,
        mix(plane_edge(theme), theme.accent, 0.4 * t),
        1.0,
        8.0,
    );
    p.galley(
        egui::pos2(
            r.center().x - g.size().x / 2.0,
            r.center().y - g.size().y / 2.0,
        ),
        g,
        mix(theme.dim, theme.text, 0.65 + 0.35 * t),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Switch editor layout (Horizon / Studio / Classic)")
}

pub(crate) fn dot_pill(
    ui: &mut egui::Ui,
    theme: &Theme,
    dot: Color32,
    label: &str,
    pulse: bool,
    size: f32,
) -> Response {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(size), theme.dim);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 28.0, 26.0), Sense::click());
    let t = hover_t(ui, &resp);
    let r = pressed_rect(rect, &resp);
    let p = ui.painter();
    if t > 0.0 {
        p.rect_filled(r, 8.0, with_alpha(theme.raised(), t));
    }
    let c = egui::pos2(r.left() + 11.0, r.center().y);
    if pulse {
        let active_window = ui.ctx().input(|i| {
            i.viewport().focused.unwrap_or(true) && !i.viewport().minimized.unwrap_or(false)
        });
        let phase = (ui.ctx().input(|i| i.time) % 1.8) as f32 / 1.8;
        let radius = 3.2 + phase * 5.2;
        p.circle_stroke(
            c,
            radius,
            Stroke::new(1.2_f32, with_alpha(dot, (1.0 - phase) * 0.55)),
        );
        if active_window {
            ui.ctx().request_repaint_after(Duration::from_millis(66));
        }
    } else {
        p.circle_filled(c, 5.5, with_alpha(dot, 0.18));
    }
    p.circle_filled(c, 3.1, dot);
    p.galley(
        egui::pos2(r.left() + 20.0, r.center().y - g.size().y / 2.0),
        g,
        mix(theme.dim, theme.text, t),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---------- Left Wing Mode Strip & Open Working Set ----------

/// Compact top mode switcher inside the Horizon Left Navigator plane.
pub fn left_mode_bar(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    // In Horizon, Git lives in the Right Live Inspector; keep Left Navigator on Files.
    let in_extensions = app.activity.is_extension_view();
    let current = if app.activity == Activity::Git {
        Activity::Explorer
    } else if in_extensions {
        Activity::Extensions
    } else {
        app.activity
    };
    let modes: [(Activity, &str, char); 5] = [
        (Activity::Explorer, "Files", ci::FILES),
        (Activity::Search, "Search", ci::SEARCH),
        (Activity::Debug, "Run", ci::DEBUG_ALT),
        (Activity::Extensions, "Ext", ci::EXTENSIONS),
        (Activity::Settings, "Prefs", ci::SETTINGS_GEAR),
    ];

    let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover());
    paint_top_highlight(ui.painter(), bar, &theme, RADIUS as f32);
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
    let n = modes.len() as f32;
    let slot_w = (inner.width() - 4.0) / n;
    let core_idx = modes.iter().position(|(act, _, _)| *act == current);
    if let Some(idx) = core_idx {
        let target_x = inner.left() + 2.0 + idx as f32 * slot_w;
        let slide_x =
            ui.ctx()
                .animate_value_with_time(ui.id().with("hz-left-slide"), target_x, 0.16);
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
            icons::rect_outline(p, pill, plane_edge(&theme), 1.0, 6.5);
        }
    }

    let show_labels = slot_w >= 54.0;
    for (i, (act, label, glyph)) in modes.iter().enumerate() {
        let r = Rect::from_min_size(
            egui::pos2(inner.left() + 2.0 + i as f32 * slot_w, inner.top() + 2.0),
            Vec2::new(slot_w, inner.height() - 4.0),
        );
        let resp = ui
            .interact(r, ui.id().with(("hz-left-mode", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(*label);
        let ht = hover_t(ui, &resp);
        let selected = *act == current;
        let fg = if selected {
            theme.text
        } else {
            mix(theme.dim, theme.text, ht)
        };
        if show_labels {
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                *label,
                FontId::proportional(11.5),
                fg,
            );
        } else {
            icons::codicon(
                p,
                r.center(),
                *glyph,
                14.0,
                if selected { theme.accent } else { fg },
            );
        }
        if resp.clicked() {
            app.activity = *act;
        }
    }
    // Hairline separator below the mode bar.
    p.line_segment(
        [
            egui::pos2(bar.left() + 10.0, bar.bottom() - 0.5),
            egui::pos2(bar.right() - 10.0, bar.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, with_alpha(theme.text, 0.06)),
    );

    // Compact Extensions Strip only appears while inside Extensions (Hub or a built-in extension view).
    let enabled_ext = app.ext.enabled_sidebar();
    if in_extensions && !enabled_ext.is_empty() {
        let (strip, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
        let inner = strip.shrink2(Vec2::new(8.0, 4.0));
        let slot_w = (inner.width() / enabled_ext.len() as f32).max(24.0);
        for (i, ext_id) in enabled_ext.into_iter().enumerate() {
            let Some(act) = ext_id.activity() else {
                continue;
            };
            let r = Rect::from_min_size(
                egui::pos2(inner.left() + i as f32 * slot_w + 1.0, inner.top()),
                Vec2::new((slot_w - 2.0).max(20.0), inner.height()),
            );
            let resp = ui
                .interact(r, ui.id().with(("hz-ext-pill", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(ext_id.tooltip());
            let selected = app.activity == act;
            let ht = hover_t(ui, &resp);
            let tint = ext_id.tint(&theme);
            let p = ui.painter();
            if selected {
                p.rect_filled(
                    r,
                    6.5,
                    with_alpha(tint, if theme.dark { 0.22 } else { 0.14 }),
                );
                icons::rect_outline(p, r, with_alpha(tint, 0.50), 1.0, 6.5);
            } else if ht > 0.0 {
                p.rect_filled(r, 6.5, with_alpha(theme.raised(), ht));
            }
            let fg = if selected {
                tint
            } else {
                mix(theme.dim, theme.text, ht)
            };
            icons::codicon(p, r.center(), ext_id.icon(), 14.5, fg);
            let badge = app.ext.badge_for(ext_id);
            if badge > 0 {
                let dot_pos = egui::pos2(r.right() - 6.0, r.top() + 6.0);
                p.circle_filled(dot_pos, 3.0, tint);
            }
            if resp.clicked() {
                app.activity = act;
                app.sidebar_open = true;
            }
        }
        ui.painter().line_segment(
            [
                egui::pos2(strip.left() + 10.0, strip.bottom() - 0.5),
                egui::pos2(strip.right() - 10.0, strip.bottom() - 0.5),
            ],
            Stroke::new(1.0_f32, with_alpha(theme.text, 0.06)),
        );
    }
}

/// Compact "Working Set" of open tabs at the top of the Horizon Files Navigator.
pub fn working_set(app: &mut OxideApp, ui: &mut egui::Ui) {
    if app.tabs.is_empty() {
        return;
    }
    let theme = app.theme.clone();
    let tabs = app.tabs.clone();
    let (hrect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
    ui.painter().text(
        egui::pos2(hrect.left() + 12.0, hrect.center().y),
        Align2::LEFT_CENTER,
        format!("OPEN FILES  {}", tabs.len()),
        FontId::new(10.0, egui::FontFamily::Name("bold".into())),
        theme.dim,
    );
    let mut close_path: Option<PathBuf> = None;
    let mut select_path: Option<PathBuf> = None;
    for tab in tabs.iter().take(8) {
        let name = tab
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dirty = app
            .workspace
            .as_ref()
            .and_then(|w| w.get(tab))
            .is_some_and(|b| b.is_dirty());
        let selected = app.active.as_deref() == Some(tab.as_path());
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
        let ht = hover_t(ui, &resp);
        let pill = rect.shrink2(Vec2::new(6.0, 1.0));
        let p = ui.painter_at(rect);
        if selected {
            p.rect_filled(pill, 6.0, theme.list_active);
            p.rect_filled(
                Rect::from_min_size(
                    egui::pos2(pill.left() + 2.0, pill.top() + 5.0),
                    Vec2::new(2.5, pill.height() - 10.0),
                ),
                1.5,
                theme.accent,
            );
        } else if ht > 0.0 {
            p.rect_filled(pill, 6.0, with_alpha(theme.list_hover, ht));
        }
        let icon_r = Rect::from_center_size(
            egui::pos2(pill.left() + 15.0, pill.center().y),
            Vec2::new(13.0, 13.0),
        );
        icons::draw_file_icon(&p, icon_r, &name);
        let mut job = egui::text::LayoutJob::simple_singleline(
            name,
            FontId::proportional(12.5),
            if selected {
                theme.text
            } else {
                mix(theme.dim, theme.text, 0.65 + 0.35 * ht)
            },
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width((pill.width() - 52.0).max(20.0));
        let g = p.layout_job(job);
        p.galley(
            egui::pos2(icon_r.right() + 7.0, pill.center().y - g.size().y / 2.0),
            g,
            theme.text,
        );
        let close_c = egui::pos2(pill.right() - 11.0, pill.center().y);
        if dirty && ht < 0.5 {
            p.circle_filled(close_c, 3.0, theme.accent);
        } else if ht > 0.05 || selected {
            icons::codicon(
                &p,
                close_c,
                ci::CLOSE,
                11.5,
                with_alpha(theme.dim, ht.max(0.5)),
            );
        }
        if resp.middle_clicked() {
            close_path = Some(tab.clone());
        } else if resp.clicked() {
            if resp
                .interact_pointer_pos()
                .is_some_and(|pos| pos.x > pill.right() - 22.0)
            {
                close_path = Some(tab.clone());
            } else {
                select_path = Some(tab.clone());
            }
        }
    }
    if let Some(p) = close_path {
        app.close_tab(&p);
    } else if let Some(p) = select_path {
        app.git_diff = None;
        app.active = Some(p);
        app.editor_for = None;
        app.diff_mode = false;
    }
    let (sep, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 9.0), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(sep.left() + 10.0, sep.center().y),
            egui::pos2(sep.right() - 10.0, sep.center().y),
        ],
        Stroke::new(1.0_f32, with_alpha(theme.text, 0.06)),
    );
}

// ---------- Center Stage Header & Contextual Git Strip ----------

/// Horizon's sleek Stage Header inside the Code Canvas: file switcher pills
/// on the left, live cursor/language/split/diff/minimap actions on the right.
pub fn stage_header(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    let tabs = app.tabs.clone();
    let (bar_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 42.0), Sense::hover());
    let bp = ui.painter_at(bar_rect);
    paint_top_highlight(&bp, bar_rect, &theme, RADIUS as f32);
    bp.line_segment(
        [
            egui::pos2(bar_rect.left() + 12.0, bar_rect.bottom() - 0.5),
            egui::pos2(bar_rect.right() - 12.0, bar_rect.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, with_alpha(theme.text, 0.06)),
    );

    let (line, col) = app.cursor;
    let lock_w: f32 = if app.group_locked { 26.0 } else { 0.0 };
    let right_w = (336.0 + lock_w).min(bar_rect.width() * 0.68);
    let right_rect = Rect::from_min_max(
        egui::pos2(bar_rect.right() - right_w, bar_rect.top()),
        bar_rect.max,
    );
    let tabs_rect = Rect::from_min_max(
        egui::pos2(bar_rect.left() + 8.0, bar_rect.top()),
        egui::pos2(right_rect.left() - 6.0, bar_rect.bottom()),
    );

    // Left: scrollable sleek file pills. Use `top_down` outside ScrollArea so
    // the scroll region fills `tabs_rect` instead of shifting downward.
    let mut tabs_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(tabs_rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    tabs_ui.shrink_clip_rect(tabs_rect);
    egui::ScrollArea::horizontal()
        .id_salt("horizon-tabs-scroll")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, false])
        .show(&mut tabs_ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for tab in &tabs {
                    horizon_tab_pill(app, ui, tab, &theme);
                }
            });
        });

    // Right: unified VS Code / GitLens editor action strip + optional utilities.
    let right_inner = right_rect.shrink2(Vec2::new(8.0, 0.0));
    let mut right_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(right_inner)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    right_ui.shrink_clip_rect(right_inner);
    right_ui.spacing_mut().item_spacing.x = 2.0;

    crate::ui_editor::editor_actions_strip(app, &mut right_ui, &theme, 25.0);

    if right_ui.available_width() > 30.0
        && stage_icon_btn(
            &mut right_ui,
            &theme,
            ci::LIST_FLAT,
            "Toggle Minimap",
            app.minimap_enabled,
        )
        .clicked()
    {
        app.minimap_enabled = !app.minimap_enabled;
        app.save_config();
    }

    // Cursor position jump chip (`Ln 42, Col 18`).
    if right_ui.available_width() > 74.0
        && chip(
            &mut right_ui,
            &theme,
            None,
            &format!("Ln {line}:{col}"),
            theme.dim,
            24.0,
            11.0,
        )
        .on_hover_text("Go to Line/Column (Ctrl+G)")
        .clicked()
    {
        app.open_palette(":");
    }
}

fn stage_icon_btn(
    ui: &mut egui::Ui,
    theme: &Theme,
    glyph: char,
    tip: &str,
    active: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(26.0, 26.0), Sense::click());
    let t = hover_t(ui, &resp);
    let on = active_t(ui, resp.id, active);
    let r = pressed_rect(rect, &resp);
    let p = ui.painter();
    if on > 0.0 {
        p.rect_filled(r, 7.0, with_alpha(mix(theme.bg, theme.accent, 0.20), on));
    } else if t > 0.0 {
        p.rect_filled(r, 7.0, with_alpha(mix(theme.bg, theme.text, 0.07), t));
    }
    let color = mix(mix(theme.dim, theme.text, t), theme.accent, on);
    icons::codicon(p, r.center(), glyph, 14.0, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
}

fn horizon_tab_pill(app: &mut OxideApp, ui: &mut egui::Ui, tab: &Path, theme: &Theme) {
    let name = tab
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dirty = app
        .workspace
        .as_ref()
        .and_then(|w| w.get(tab))
        .is_some_and(|b| b.is_dirty());
    let selected = app.active.as_deref() == Some(tab);

    let is_preview = app.preview_tab.as_deref() == Some(tab);
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &name,
        0.0,
        egui::TextFormat {
            font_id: FontId::proportional(12.5),
            color: theme.text,
            italics: is_preview,
            ..Default::default()
        },
    );
    let g = ui.painter().layout_job(job);
    let w = 10.0 + 14.0 + 7.0 + g.size().x + 24.0;
    let (slot, resp) = ui.allocate_exact_size(Vec2::new(w, 42.0), Sense::click());
    let rect = Rect::from_center_size(slot.center(), Vec2::new(w, 28.0));
    let t = hover_t(ui, &resp);
    let on = active_t(ui, resp.id, selected);
    let r = pressed_rect(rect, &resp);
    let p = ui.painter();

    let lift = mix(theme.bg, theme.text, if theme.dark { 0.08 } else { 0.055 });
    if on > 0.0 {
        p.rect_filled(r, 8.0, with_alpha(lift, on));
        icons::rect_outline(p, r, with_alpha(plane_edge(theme), on), 1.0, 8.0);
        // Subtle crisp bottom accent tick on the active tab pill.
        let tick_w = (r.width() * 0.34).clamp(14.0, 32.0) * on;
        p.rect_filled(
            Rect::from_center_size(
                egui::pos2(r.center().x, r.bottom() - 1.5),
                Vec2::new(tick_w, 2.0),
            ),
            1.0,
            theme.accent,
        );
    }
    if t > 0.0 && on < 1.0 {
        p.rect_filled(
            r,
            8.0,
            with_alpha(mix(theme.bg, theme.text, 0.045), t * (1.0 - on)),
        );
    }

    let icon = Rect::from_center_size(
        egui::pos2(r.left() + 16.0, r.center().y),
        Vec2::new(14.0, 14.0),
    );
    icons::draw_file_icon(p, icon, &name);
    let fg = mix(mix(theme.dim, theme.text, t * 0.7), theme.text, on);
    p.galley(
        egui::pos2(icon.right() + 7.0, r.center().y - g.size().y / 2.0),
        g,
        fg,
    );
    let close = egui::pos2(r.right() - 12.0, r.center().y);
    if dirty && t < 0.5 {
        p.circle_filled(close, 3.3, theme.accent);
    } else if t > 0.0 || selected {
        icons::codicon(
            p,
            close,
            ci::CLOSE,
            12.0,
            with_alpha(theme.dim, t.max(on * 0.65)),
        );
    }

    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.middle_clicked() {
        app.close_tab(tab);
        return;
    }
    if resp.double_clicked() {
        app.pin_tab(tab);
    }
    if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if pos.x > r.right() - 24.0 {
                app.close_tab(tab);
                return;
            }
        }
        app.active = Some(tab.to_path_buf());
        app.editor_for = None;
        app.diff_mode = false;
    }
    let tab_path = tab.to_path_buf();
    crate::ui_menu::context_menu(&resp, theme).show(|ui| {
        crate::ui_menu::apply_style(ui, theme);
        ui.set_min_width(204.0);
        if crate::ui_menu::item(ui, theme, Some(ci::CLOSE), "Close", "", true).clicked() {
            app.close_tab(&tab_path);
            ui.close();
        }
        if crate::ui_menu::item(ui, theme, None, "Close Others", "", true).clicked() {
            app.close_others(&tab_path);
            ui.close();
        }
        if crate::ui_menu::item(ui, theme, None, "Close to the Right", "", true).clicked() {
            app.close_to_right(&tab_path);
            ui.close();
        }
        if crate::ui_menu::item(ui, theme, None, "Close Saved", "", true).clicked() {
            app.close_saved();
            ui.close();
        }
        crate::ui_menu::separator(ui, theme);
        if crate::ui_menu::item(ui, theme, Some(ci::CLEAR_ALL), "Close All", "", true).clicked() {
            app.close_all();
            ui.close();
        }
    });
}

/// Contextual ribbon inside the Center Code Canvas showing live Git state and
/// enclosing symbol for the active file, with 1-click Git Diff & Stage actions.
pub fn file_context_ribbon(app: &mut OxideApp, ui: &mut egui::Ui) {
    let Some(active) = app.active.clone() else {
        return;
    };
    let theme = app.theme.clone();
    let git_info = app.git.snapshot.as_ref().and_then(|snap| {
        snap.entry(&active)
            .cloned()
            .map(|entry| (snap.root.clone(), snap.head.is_some(), entry))
    });
    let lang = app.active_language();
    let (added_lines, mod_lines, del_lines) = app
        .gutter_marks
        .as_ref()
        .map(|marks| {
            let mut a = 0usize;
            let mut m = 0usize;
            let mut d = 0usize;
            for (_, c) in marks {
                match c {
                    'A' => a += 1,
                    'D' => d += 1,
                    _ => m += 1,
                }
            }
            (a, m, d)
        })
        .unwrap_or((0, 0, 0));

    let sym = app
        .active_symbols()
        .iter()
        .rfind(|(_, line)| *line <= app.cursor.0)
        .cloned();
    let rel = app
        .workspace
        .as_ref()
        .map(|w| w.rel_path(&active))
        .unwrap_or_default();

    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(
        rect,
        0.0,
        mix(
            theme.bg,
            theme.sidebar,
            if theme.dark { 0.45 } else { 0.35 },
        ),
    );
    p.line_segment(
        [
            egui::pos2(rect.left(), rect.bottom() - 0.5),
            egui::pos2(rect.right(), rect.bottom() - 0.5),
        ],
        Stroke::new(1.0_f32, with_alpha(theme.text, 0.05)),
    );

    let row_inner = rect.shrink2(Vec2::new(12.0, 0.0));
    let mut row_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(row_inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row_ui.shrink_clip_rect(row_inner);
    row_ui.spacing_mut().item_spacing.x = 6.0;

    // Path + active enclosing symbol.
    row_ui.label(egui::RichText::new(&rel).color(theme.dim).size(11.5));
    if let Some((label, line)) = sym {
        row_ui.label(egui::RichText::new("›").color(theme.dim).size(11.5));
        let sym_resp = row_ui
            .add(
                egui::Label::new(egui::RichText::new(&label).color(theme.text).size(11.5))
                    .sense(Sense::click()),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Jump to symbol definition");
        if sym_resp.clicked() {
            app.goto_location(&active, line);
        }
    }

    // Right side: Live Git file status pill + 1-click Diff & Stage, plus language tag.
    row_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            egui::RichText::new(format!("{} · {} sp", lang.display(), app.tab_size))
                .color(theme.dim)
                .size(11.0),
        );

        if let Some((root, has_head, entry)) = git_info {
            let staged_only = entry.is_staged() && !entry.is_unstaged() && !entry.is_untracked();
            let (badge_txt, badge_col) = if entry.is_conflicted() {
                ("Conflict", theme.error)
            } else if entry.is_untracked() {
                ("Untracked", theme.git_untracked_fg)
            } else if staged_only {
                ("Staged", theme.git_added)
            } else {
                ("Modified", theme.git_modified_fg)
            };

            let stage_label = if staged_only { "Unstage" } else { "Stage" };
            if mini_action_pill(ui, &theme, stage_label, theme.accent).clicked() {
                let mut paths = vec![entry.path.clone()];
                if let Some(orig) = &entry.original_path {
                    paths.push(orig.clone());
                }
                if staged_only {
                    app.git.unstage(&root, paths, has_head);
                } else {
                    app.git.stage(&root, paths);
                }
            }
            if mini_action_pill(ui, &theme, "Git Diff", theme.text).clicked() {
                app.git.request_diff(&root, &entry, staged_only, has_head);
            }

            if added_lines + mod_lines + del_lines > 0 {
                let mut parts = Vec::new();
                if added_lines > 0 {
                    parts.push(format!("+{added_lines}"));
                }
                if mod_lines > 0 {
                    parts.push(format!("~{mod_lines}"));
                }
                if del_lines > 0 {
                    parts.push(format!("-{del_lines}"));
                }
                ui.label(
                    egui::RichText::new(parts.join(" "))
                        .color(theme.dim)
                        .monospace()
                        .size(10.5),
                );
            }

            // Status pill badge.
            let g = ui.painter().layout_no_wrap(
                badge_txt.to_string(),
                FontId::proportional(10.5),
                badge_col,
            );
            let (br, _) =
                ui.allocate_exact_size(Vec2::new(g.size().x + 12.0, 18.0), Sense::hover());
            ui.painter()
                .rect_filled(br, 9.0, with_alpha(badge_col, 0.16));
            ui.painter().galley(
                egui::pos2(
                    br.center().x - g.size().x / 2.0,
                    br.center().y - g.size().y / 2.0,
                ),
                g,
                badge_col,
            );
        }
    });
}

fn mini_action_pill(ui: &mut egui::Ui, theme: &Theme, label: &str, color: Color32) -> Response {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(11.0), color);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 14.0, 20.0), Sense::click());
    let t = hover_t(ui, &resp);
    let r = pressed_rect(rect, &resp);
    let p = ui.painter();
    p.rect_filled(
        r,
        6.0,
        with_alpha(
            if color == theme.accent {
                theme.accent
            } else {
                theme.text
            },
            0.08 + 0.08 * t,
        ),
    );
    icons::rect_outline(p, r, with_alpha(color, 0.25 + 0.25 * t), 1.0, 6.0);
    p.galley(
        egui::pos2(
            r.center().x - g.size().x / 2.0,
            r.center().y - g.size().y / 2.0,
        ),
        g,
        color,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---------- Horizon Launchpad (Empty Stage) ----------

/// Architectural two-column Launchpad when no file is open.
pub fn launchpad(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    let ctx = ui.ctx().clone();
    let t = entrance(app, &ctx, 0.14);
    ui.multiply_opacity(t);

    let area = ui.available_rect_before_wrap();
    paint_top_highlight(ui.painter(), area, &theme, RADIUS as f32);

    let pad = 32.0;
    let max_w = (area.width() - pad * 2.0).clamp(320.0, 820.0);
    let two_col = max_w >= 620.0;
    let col_gap = 28.0;
    let col_w = if two_col {
        (max_w - col_gap) / 2.0
    } else {
        max_w
    };
    let left = area.center().x - max_w / 2.0;
    let top = area.top() + (area.height() * 0.10).clamp(24.0, 68.0) + 10.0 * (1.0 - t);

    let p = ui.painter().clone();

    // Hero Header block.
    crate::studio::mark(
        &p,
        egui::pos2(left + 22.0, top + 24.0),
        22.0,
        theme.accent,
        theme.bg,
    );
    p.text(
        egui::pos2(left + 58.0, top + 4.0),
        Align2::LEFT_TOP,
        "OxideCode",
        FontId::new(28.0, egui::FontFamily::Name("bold".into())),
        theme.text,
    );
    let workspace_line = if let Some(snap) = &app.git.snapshot {
        format!(
            "{}  ·  branch {}  ·  {} working changes",
            app.workspace_name(),
            snap.branch,
            snap.entries.len()
        )
    } else {
        format!(
            "{}  ·  Native Rust editor with 25 language servers and built-in Git",
            app.workspace_name()
        )
    };
    p.text(
        egui::pos2(left + 59.0, top + 38.0),
        Align2::LEFT_TOP,
        workspace_line,
        FontId::proportional(13.0),
        theme.dim,
    );

    // Subtle divider line across the launchpad width.
    let y_div = top + 72.0;
    p.line_segment(
        [egui::pos2(left, y_div), egui::pos2(left + max_w, y_div)],
        Stroke::new(1.0_f32, with_alpha(theme.text, 0.07)),
    );

    let y0 = y_div + 22.0;

    // Left Column: Action Cards.
    p.text(
        egui::pos2(left, y0),
        Align2::LEFT_TOP,
        "START",
        FontId::new(10.5, egui::FontFamily::Name("bold".into())),
        theme.dim,
    );
    let actions: [(&str, &str, char, &[&str]); 5] = [
        (
            "Open Folder",
            "Switch active workspace directory",
            ci::FOLDER_OPENED,
            &["Ctrl", "K", "O"],
        ),
        (
            "Go to File",
            "Fuzzy-open any file or symbol",
            ci::GO_TO_FILE,
            &["Ctrl", "P"],
        ),
        (
            "Search Workspace",
            "Regex search and replace across files",
            ci::SEARCH,
            &["Ctrl", "Shift", "F"],
        ),
        (
            "Open Terminal",
            "Split PTY shell right below your code",
            ci::TERMINAL,
            &["Ctrl", "`"],
        ),
        (
            "Command Palette",
            "Commands, cargo tasks, and layouts",
            ci::SYMBOL_EVENT,
            &["Ctrl", "Shift", "P"],
        ),
    ];
    let mut y = y0 + 22.0;
    for (title, sub, glyph, keys) in actions {
        let card_r = Rect::from_min_size(egui::pos2(left, y), Vec2::new(col_w, 50.0));
        let resp = ui
            .interact(card_r, ui.id().with(("hz-launch", title)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let ht = hover_t(ui, &resp);
        let lift = -1.5 * ht;
        let rr = pressed_rect(card_r.translate(Vec2::new(0.0, lift)), &resp);
        let bg = mix(
            mix(theme.bg, theme.sidebar, 0.55),
            theme.raised(),
            ht * 0.85,
        );
        p.rect_filled(rr, 10.0, bg);
        icons::rect_outline(
            &p,
            rr,
            mix(with_alpha(theme.text, 0.08), theme.accent, 0.45 * ht),
            1.0,
            10.0,
        );
        // Icon tile.
        let tile = Rect::from_center_size(
            egui::pos2(rr.left() + 24.0, rr.center().y),
            Vec2::new(28.0, 28.0),
        );
        p.rect_filled(tile, 7.0, mix(theme.bg, theme.accent, 0.14 + 0.14 * ht));
        icons::codicon(
            &p,
            tile.center(),
            glyph,
            15.0,
            mix(theme.dim, theme.accent, 0.45 + 0.55 * ht),
        );
        let caps_w = keycaps(&p, rr.right() - 10.0, rr.center().y, keys, &theme);
        let text_max_w = (rr.right() - 18.0 - caps_w - (tile.right() + 12.0)).max(60.0);
        p.text(
            egui::pos2(tile.right() + 12.0, rr.top() + 10.0),
            Align2::LEFT_TOP,
            title,
            FontId::new(13.0, egui::FontFamily::Name("bold".into())),
            theme.text,
        );
        let mut sjob = egui::text::LayoutJob::simple_singleline(
            sub.to_string(),
            FontId::proportional(11.0),
            theme.dim,
        );
        sjob.wrap = egui::text::TextWrapping::truncate_at_width(text_max_w);
        let sg = p.layout_job(sjob);
        p.galley(
            egui::pos2(tile.right() + 12.0, rr.top() + 28.0),
            sg,
            theme.dim,
        );

        if resp.clicked() {
            match title {
                "Open Folder" => app.pick(Picker::Folder),
                "Go to File" => app.quick_open(),
                "Search Workspace" => {
                    app.activity = Activity::Search;
                    app.sidebar_open = true;
                }
                "Open Terminal" => app.toggle_terminal(),
                _ => app.open_palette(">"),
            }
        }
        y += 58.0;
    }

    // Right Column: Live Working Tree Changes (when in Git repo) + Recent Folders.
    let (rx, mut ry) = if two_col {
        (left + col_w + col_gap, y0)
    } else {
        (left, y + 16.0)
    };

    if let Some(snap) = app.git.snapshot.clone() {
        if !snap.entries.is_empty() {
            p.text(
                egui::pos2(rx, ry),
                Align2::LEFT_TOP,
                format!("WORKING TREE  ·  {}", snap.entries.len()),
                FontId::new(10.5, egui::FontFamily::Name("bold".into())),
                theme.dim,
            );
            ry += 22.0;
            for entry in snap.entries.iter().take(4) {
                let row_r = Rect::from_min_size(egui::pos2(rx, ry), Vec2::new(col_w, 34.0));
                let resp = ui
                    .interact(
                        row_r,
                        ui.id().with(("hz-launch-git", &entry.path)),
                        Sense::click(),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let ht = hover_t(ui, &resp);
                let rr = pressed_rect(row_r, &resp);
                p.rect_filled(
                    rr,
                    8.0,
                    mix(
                        mix(theme.bg, theme.sidebar, 0.45),
                        theme.raised(),
                        ht * 0.85,
                    ),
                );
                icons::rect_outline(&p, rr, with_alpha(theme.text, 0.07 + 0.07 * ht), 1.0, 8.0);
                let fname = entry
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let rel_s = entry.path.to_string_lossy().into_owned();
                let ir = Rect::from_center_size(
                    egui::pos2(rr.left() + 18.0, rr.center().y),
                    Vec2::new(14.0, 14.0),
                );
                icons::draw_file_icon(&p, ir, &fname);
                let mut job = egui::text::LayoutJob::simple_singleline(
                    rel_s,
                    FontId::proportional(12.5),
                    theme.text,
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width((col_w - 66.0).max(40.0));
                let g = p.layout_job(job);
                p.galley(
                    egui::pos2(ir.right() + 8.0, rr.center().y - g.size().y / 2.0),
                    g,
                    theme.text,
                );
                let (st_ch, st_col) = if entry.is_untracked() {
                    ("U", theme.git_untracked_fg)
                } else if entry.worktree == 'D' || entry.index == 'D' {
                    ("D", theme.git_deleted_fg)
                } else {
                    ("M", theme.git_modified_fg)
                };
                p.text(
                    egui::pos2(rr.right() - 14.0, rr.center().y),
                    Align2::CENTER_CENTER,
                    st_ch,
                    FontId::new(11.0, egui::FontFamily::Name("bold".into())),
                    st_col,
                );
                if resp.clicked() {
                    let abs = snap.root.join(&entry.path);
                    if abs.is_file() {
                        app.open_file(&abs);
                    } else {
                        app.git.request_diff(
                            &snap.root,
                            entry,
                            entry.is_staged(),
                            snap.head.is_some(),
                        );
                    }
                }
                ry += 40.0;
            }
            ry += 10.0;
        }
    }

    p.text(
        egui::pos2(rx, ry),
        Align2::LEFT_TOP,
        "RECENT WORKSPACES",
        FontId::new(10.5, egui::FontFamily::Name("bold".into())),
        theme.dim,
    );
    ry += 22.0;
    let recent: Vec<PathBuf> = app
        .recent
        .iter()
        .filter(|path| path.is_dir())
        .take(4)
        .cloned()
        .collect();
    if recent.is_empty() {
        p.text(
            egui::pos2(rx, ry + 4.0),
            Align2::LEFT_TOP,
            "Opened project folders appear here.",
            FontId::proportional(12.0),
            theme.dim,
        );
    } else {
        for path in recent {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let parent = path
                .parent()
                .map(|pp| pp.display().to_string())
                .unwrap_or_default();
            let home = std::env::var("HOME").unwrap_or_default();
            let parent = if !home.is_empty() && parent.starts_with(&home) {
                format!("~{}", &parent[home.len()..])
            } else {
                parent
            };
            let row_r = Rect::from_min_size(egui::pos2(rx, ry), Vec2::new(col_w, 42.0));
            let resp = ui
                .interact(row_r, ui.id().with(("hz-recent", &path)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            let ht = hover_t(ui, &resp);
            let rr = pressed_rect(row_r, &resp);
            if ht > 0.0 {
                p.rect_filled(rr, 8.0, with_alpha(theme.raised(), ht * 0.8));
            }
            icons::codicon(
                &p,
                egui::pos2(rr.left() + 16.0, rr.center().y),
                glyph::HISTORY,
                14.5,
                mix(theme.dim, theme.accent, ht),
            );
            p.text(
                egui::pos2(rr.left() + 34.0, rr.top() + 6.0),
                Align2::LEFT_TOP,
                &name,
                FontId::proportional(13.0),
                theme.text,
            );
            p.text(
                egui::pos2(rr.left() + 34.0, rr.top() + 23.0),
                Align2::LEFT_TOP,
                parent,
                FontId::proportional(10.5),
                theme.dim,
            );
            if resp.clicked() && path.is_dir() {
                app.open_folder(&path);
            }
            ry += 44.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspector_tab_parses_aliases() {
        assert_eq!(InspectorTab::parse("git"), Some(InspectorTab::Git));
        assert_eq!(InspectorTab::parse("SCM"), Some(InspectorTab::Git));
        assert_eq!(InspectorTab::parse("symbols"), Some(InspectorTab::Symbols));
        assert_eq!(InspectorTab::parse("outline"), Some(InspectorTab::Symbols));
        assert_eq!(InspectorTab::parse("checks"), Some(InspectorTab::Checks));
        assert_eq!(InspectorTab::parse("lsp"), Some(InspectorTab::Checks));
        assert_eq!(InspectorTab::parse("unknown"), None);
    }

    #[test]
    fn horizon_renders_clean_frame_at_desktop_and_min_widths() {
        let ctx = egui::Context::default();
        let mut app = OxideApp::empty(&ctx);
        app.layout = UiLayout::Horizon;
        app.theme_kind = ThemeKind::OxideCarbon;
        app.theme = app.theme_kind.colors();
        app.bottom_open = false;
        crate::theme::apply(&ctx, &app.theme, app.font_size, true);

        for (w, h) in [(1360.0_f32, 840.0_f32), (960.0, 620.0)] {
            for tab in [
                InspectorTab::Git,
                InspectorTab::Symbols,
                InspectorTab::Checks,
            ] {
                app.inspector_tab = tab;
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(w, h))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    bridge(&mut app, ctx);
                    dock(&mut app, ctx);
                    crate::ui_sidebar::show(&mut app, ctx);
                    inspector::show(&mut app, ctx);
                    crate::ui_bottom::show(&mut app, ctx);
                    crate::ui_editor::show(&mut app, ctx);
                });
            }
        }
    }

    #[test]
    fn new_horizon_themes_stay_free_of_violet_accents() {
        for kind in [
            ThemeKind::OxideCarbon,
            ThemeKind::OxideAlabaster,
            ThemeKind::OxideBlueprint,
        ] {
            let t = kind.colors();
            // Reject violet/purple accent hues (R and B both dominating G).
            let is_violet = t.accent.r() > 120
                && t.accent.b() > 140
                && t.accent.g() < t.accent.r().min(t.accent.b());
            assert!(!is_violet, "{} accent should not be violet", t.name);
        }
    }
}
