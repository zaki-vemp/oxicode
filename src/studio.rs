//! Studio layout: OxideCode's own window structure.
//!
//! Studio drops the parts of a classic editor that only exist out of habit.
//! There is no icon rail and no global status bar:
//! - open files (and optional terminal tabs) live in the title bar, next to the project and branch;
//! - the left island is a navigator whose one switch picks Files, Search,
//!   Git, Run, Extensions or Settings;
//! - the code sits in the middle island with a slim footer for the cursor,
//!   language, language server and problems;
//! - the console (terminal, problems, output, debug) docks cleanly beneath
//!   the editor island, or the terminal can be popped directly into the
//!   editor tab strip like a file window.
//!
//! Every control answers the pointer (an eased hover fill, a 1px press)
//! and the islands enter once when the window first paints. Git, search,
//! terminal and language servers are the same code as in the other layouts.

use std::f32::consts::PI;
use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{
    self, Color32, CornerRadius, Margin, Pos2, Rect, Response, Sense, Stroke, Vec2,
};

use crate::app::{Activity, BottomTab, OxideApp, Picker};
use crate::diagnostics::Severity;
use crate::icons::{self, ci};
use crate::theme::{mix, Theme};

/// Glyphs used only by Studio chrome (codicon code points).
mod glyph {
    pub const REPO: char = '\u{ea62}';
    pub const HISTORY: char = '\u{ea82}';
}

/// Window structure. Persisted in the config as "horizon", "studio", or "classic".
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum UiLayout {
    #[default]
    Classic,
    Studio,
    Horizon,
}

impl UiLayout {
    pub fn is_studio(self) -> bool {
        self == Self::Studio
    }

    pub fn is_horizon(self) -> bool {
        self == Self::Horizon
    }

    /// True for elevated floating-plane layouts (`Studio` and `Horizon`).
    pub fn is_elevated(self) -> bool {
        matches!(self, Self::Studio | Self::Horizon)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Studio => "Studio",
            Self::Horizon => "Horizon",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Studio => "studio",
            Self::Horizon => "horizon",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "classic" => Some(Self::Classic),
            "studio" => Some(Self::Studio),
            "horizon" => Some(Self::Horizon),
            _ => None,
        }
    }
}

/// Where the terminal opens in Studio layout. Persisted in config as "bottom" or "editor".
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum StudioTerminalMode {
    /// Docked as a floating bottom island below the editor (default).
    #[default]
    Bottom,
    /// Opened inside the editor area as a file-like tab in the Studio title bar.
    EditorTab,
}

impl StudioTerminalMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Bottom => "Bottom Panel",
            Self::EditorTab => "Editor Tab",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::EditorTab => "editor",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "bottom" | "panel" | "dock" => Some(Self::Bottom),
            "editor" | "tab" | "file" | "window" | "editor_tab" | "editortab" => {
                Some(Self::EditorTab)
            }
            _ => None,
        }
    }
}

/// Gap between neighbouring islands.
pub const GAP: i8 = 6;
/// Gap between an island and the window edge.
pub const EDGE: i8 = 8;
pub const RADIUS: u8 = 10;
const HEADER_H: f32 = 48.0;
/// Height of the footer inside the editor island.
pub const FOOTER_H: f32 = 30.0;

// ---------- motion ----------

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// Opacity for a region entering after `delay` seconds. Runs once per app
/// start; afterwards it is always 1.
pub fn entrance(app: &OxideApp, ctx: &egui::Context, delay: f32) -> f32 {
    let t = ((app.started.elapsed().as_secs_f32() - delay * 1.6) / 0.6).clamp(0.0, 1.0);
    if t < 1.0 {
        ctx.request_repaint_after(Duration::from_millis(16));
    }
    ease_out(t)
}

/// Eased 0..1 hover amount for a response.
fn hover(ui: &egui::Ui, resp: &Response) -> f32 {
    ui.ctx()
        .animate_bool_with_time(resp.id.with("studio-hover"), resp.hovered(), 0.12)
}

/// A rect pressed in by 1px while the pointer holds it down.
fn pressed(rect: Rect, resp: &Response) -> Rect {
    if resp.is_pointer_button_down_on() {
        rect.shrink(1.0)
    } else {
        rect
    }
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

// ---------- surfaces ----------

/// Thin edge that separates an island from the ground.
pub fn island_edge(theme: &Theme) -> Color32 {
    if theme.dark {
        mix(theme.ground(), theme.text, 0.115)
    } else {
        mix(theme.ground(), Color32::BLACK, 0.08)
    }
}

/// Frame for one island. `margin` is the gap it keeps from neighbours.
pub fn island(theme: &Theme, fill: Color32, margin: Margin) -> egui::Frame {
    egui::Frame::NONE
        .fill(fill)
        .corner_radius(CornerRadius::same(RADIUS))
        .stroke(Stroke::new(1.0_f32, island_edge(theme)))
        .outer_margin(margin)
}

/// The OxideCode mark: a hexagonal ring with a core, in the accent color.
pub fn mark(p: &egui::Painter, center: Pos2, r: f32, accent: Color32, hole: Color32) {
    let hex = |r: f32| -> Vec<Pos2> {
        (0..6)
            .map(|i| {
                let a = PI / 3.0 * i as f32 + PI / 6.0;
                center + Vec2::new(r * a.cos(), r * a.sin())
            })
            .collect()
    };
    p.add(egui::Shape::convex_polygon(hex(r), accent, Stroke::NONE));
    p.add(egui::Shape::convex_polygon(
        hex(r * 0.56),
        hole,
        Stroke::NONE,
    ));
    p.circle_filled(center, r * 0.2, accent);
}

/// Small keycap pills ("Ctrl" "P"), right-aligned ending at `right`.
fn keycaps(p: &egui::Painter, right: f32, cy: f32, keys: &[&str], theme: &Theme) -> f32 {
    let mut x = right;
    for key in keys.iter().rev() {
        let g = p.layout_no_wrap(key.to_string(), egui::FontId::proportional(10.5), theme.dim);
        let w = g.size().x + 10.0;
        let r = Rect::from_min_max(egui::pos2(x - w, cy - 9.0), egui::pos2(x, cy + 9.0));
        p.rect_filled(
            r,
            4.0,
            with_alpha(theme.text, if theme.dark { 0.07 } else { 0.06 }),
        );
        p.galley(
            egui::pos2(r.left() + 5.0, cy - g.size().y / 2.0),
            g,
            theme.dim,
        );
        x = r.left() - 3.0;
    }
    right - x
}

/// A rounded chip with an optional glyph and label; hover eases in a fill.
fn chip(
    ui: &mut egui::Ui,
    theme: &Theme,
    glyph: Option<char>,
    label: &str,
    color: Color32,
    height: f32,
    size: f32,
) -> Response {
    chip_clamped(ui, theme, glyph, label, color, (height, size), None)
}

/// Like `chip`, optionally clamping total width with ellipsis truncation.
fn chip_clamped(
    ui: &mut egui::Ui,
    theme: &Theme,
    glyph: Option<char>,
    label: &str,
    color: Color32,
    (height, size): (f32, f32),
    max_w: Option<f32>,
) -> Response {
    let icon_w = if glyph.is_some() { size + 6.0 } else { 0.0 };
    let pad = if label.is_empty() { 7.0 } else { 9.0 };
    let g = if let Some(mw) = max_w {
        let text_max = (mw - pad * 2.0 - icon_w).max(24.0);
        let mut job = egui::text::LayoutJob::simple_singleline(
            label.to_string(),
            egui::FontId::proportional(size),
            color,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(text_max);
        ui.painter().layout_job(job)
    } else {
        ui.painter()
            .layout_no_wrap(label.to_string(), egui::FontId::proportional(size), color)
    };
    let w = pad * 2.0 + icon_w + g.size().x - if label.is_empty() { 6.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, height), Sense::click());
    let t = hover(ui, &resp);
    let r = pressed(rect, &resp);
    let p = ui.painter();
    if t > 0.0 {
        p.rect_filled(r, 7.0, with_alpha(theme.raised(), t));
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
    p.galley(egui::pos2(x, r.center().y - g.size().y / 2.0), g, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A square icon button with an eased round fill.
pub fn icon_pill(
    ui: &mut egui::Ui,
    theme: &Theme,
    glyph: char,
    tip: &str,
    active: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 30.0), Sense::click());
    let t = hover(ui, &resp);
    let r = pressed(rect.shrink(1.0), &resp);
    let p = ui.painter();
    if active {
        p.rect_filled(r, 8.0, mix(theme.ground(), theme.accent, 0.2));
    } else if t > 0.0 {
        p.rect_filled(r, 8.0, with_alpha(theme.raised(), t));
    }
    let color = if active {
        theme.accent
    } else {
        mix(theme.dim, theme.text, t)
    };
    icons::codicon(p, r.center(), glyph, 16.0, color);
    resp.on_hover_text(tip)
}

// ---------- header ----------

fn header_tabs_flag_id() -> egui::Id {
    egui::Id::new("studio-header-showed-tabs")
}

/// Whether the Studio top header had enough horizontal space to render the
/// tab strip this frame. When false, `ui_editor::show` renders tabs inside
/// the editor island so open files remain reachable on narrow windows.
pub fn header_showed_tabs(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(header_tabs_flag_id()).unwrap_or(true))
}

pub fn header(app: &mut OxideApp, ctx: &egui::Context) {
    let theme = app.theme.clone();
    let fade = entrance(app, ctx, 0.0);
    let mut showed_tabs = false;
    egui::TopBottomPanel::top("studio_header")
        .exact_height(HEADER_H)
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(theme.ground())
                .inner_margin(Margin::symmetric(10, 0)),
        )
        .show(ctx, |ui| {
            ui.multiply_opacity(fade);
            let total_w = ui.max_rect().width();
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;

                // Mark + wordmark: a click opens the main menu.
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(34.0, 34.0), Sense::click());
                let t = hover(ui, &resp);
                if t > 0.0 {
                    ui.painter()
                        .rect_filled(rect, 9.0, with_alpha(theme.raised(), t));
                }
                mark(
                    ui.painter(),
                    rect.center(),
                    10.5,
                    theme.accent,
                    theme.ground(),
                );
                crate::ui_menu::popup_menu(&resp, &theme)
                    .id(egui::Id::new("studio-main-menu"))
                    .show(|ui| app.studio_menu(ui));
                resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Menu");

                // Project and branch chips (clamped so long names never push tabs out).
                let folder = app.workspace_name();
                let proj_max = if total_w < 1120.0 { 132.0 } else { 172.0 };
                let project = chip_clamped(
                    ui,
                    &theme,
                    Some(glyph::REPO),
                    &folder,
                    theme.text,
                    (30.0, 12.5),
                    Some(proj_max),
                );
                crate::ui_menu::popup_menu(&project, &theme)
                    .id(egui::Id::new("studio-project-menu"))
                    .show(|ui| {
                        crate::ui_menu::apply_style(ui, &theme);
                        ui.set_min_width(248.0);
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
                project.on_hover_text(format!("Switch project ({folder})"));

                if let Some(branch) = app.git_branch_cached() {
                    let changes = app
                        .git
                        .snapshot
                        .as_ref()
                        .map(|s| s.entries.len())
                        .unwrap_or(0);
                    let label = if changes > 0 {
                        format!("{branch}  ·  {changes}")
                    } else {
                        branch.clone()
                    };
                    let branch_max = if total_w < 1120.0 { 112.0 } else { 156.0 };
                    if chip_clamped(
                        ui,
                        &theme,
                        Some(ci::GIT_BRANCH),
                        &label,
                        theme.dim,
                        (30.0, 12.5),
                        Some(branch_max),
                    )
                    .on_hover_text(format!("Source Control ({branch})"))
                    .clicked()
                    {
                        app.activity = Activity::Git;
                        app.sidebar_open = true;
                    }
                }

                // Open files (and optional terminal tab) live in the title bar.
                let has_run = app.cwd().join("Cargo.toml").is_file();
                let search_w = if total_w < 1100.0 {
                    30.0
                } else if total_w < 1260.0 {
                    148.0
                } else {
                    196.0
                };
                let right_w =
                    search_w + 10.0 + 3.0 * 32.0 + if has_run { 78.0 } else { 0.0 } + 16.0;
                let room = ui.available_width() - right_w;
                let has_tabs =
                    !app.tabs.is_empty() || app.terminal_tab_open || app.git_diff.is_some();
                if has_tabs && room > 150.0 {
                    showed_tabs = true;
                    ui.add_space(6.0);
                    let (strip, _) =
                        ui.allocate_exact_size(egui::vec2(room - 6.0, 40.0), Sense::hover());
                    let mut tabs_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(strip)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    tabs_ui.shrink_clip_rect(strip);
                    crate::ui_editor::show_tabs(app, &mut tabs_ui);
                }

                // Right cluster.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if has_run {
                        let run = run_button(ui, &theme);
                        if run.on_hover_text("cargo run").clicked() {
                            app.run_cargo("run");
                        }
                        ui.add_space(6.0);
                    }
                    let agent_resp = icon_pill(
                        ui,
                        &theme,
                        ci::CHAT_SPARKLE,
                        "Toggle ACP Agent Panel (Ctrl+Shift+A)\nRight-click or Ctrl+Shift+L for full Agent Window",
                        app.agent_open,
                    );
                    if agent_resp.clicked() {
                        app.toggle_agent();
                    }
                    crate::ui_menu::context_menu(&agent_resp, &theme).show(|ui| {
                        crate::ui_menu::apply_style(ui, &theme);
                        ui.set_min_width(210.0);
                        if crate::ui_menu::item(
                            ui,
                            &theme,
                            Some(ci::SCREEN_FULL),
                            "Open Agent Window (Overlay)",
                            "Ctrl+Shift+L",
                            true,
                        )
                        .clicked()
                        {
                            app.toggle_agent_maximized();
                            ui.close();
                        }
                        if crate::ui_menu::item(
                            ui,
                            &theme,
                            Some(ci::ADD),
                            "New Thread",
                            "",
                            true,
                        )
                        .clicked()
                        {
                            app.agent_open = true;
                            app.agent.new_thread();
                            ui.close();
                        }
                    });
                    let term_active = app.bottom_open || app.terminal_in_editor_tab();
                    let term_tip = format!(
                        "Toggle Terminal — {} (Ctrl+`)\nRight-click to switch Bottom / Editor Tab",
                        app.studio_terminal_mode.label()
                    );
                    let term_resp = icon_pill(ui, &theme, ci::TERMINAL, &term_tip, term_active);
                    if term_resp.clicked() {
                        app.toggle_terminal();
                    }
                    crate::ui_menu::context_menu(&term_resp, &theme).show(|ui| {
                        crate::ui_menu::apply_style(ui, &theme);
                        ui.set_min_width(224.0);
                        if crate::ui_menu::check_item(
                            ui,
                            &theme,
                            app.studio_terminal_mode == StudioTerminalMode::Bottom,
                            "Open Terminal in Bottom Panel",
                            "",
                        )
                        .clicked()
                        {
                            app.dock_terminal_to_bottom();
                            ui.close();
                        }
                        if crate::ui_menu::check_item(
                            ui,
                            &theme,
                            app.studio_terminal_mode == StudioTerminalMode::EditorTab,
                            "Open Terminal as Editor Tab",
                            "",
                        )
                        .clicked()
                        {
                            app.open_terminal_in_editor();
                            ui.close();
                        }
                        crate::ui_menu::separator(ui, &theme);
                        if crate::ui_menu::item(
                            ui,
                            &theme,
                            Some(ci::WARNING),
                            "Problems",
                            "Ctrl+Shift+M",
                            true,
                        )
                        .clicked()
                        {
                            app.show_panel(BottomTab::Problems);
                            ui.close();
                        }
                        if crate::ui_menu::item(
                            ui,
                            &theme,
                            Some(ci::OUTPUT),
                            "Output",
                            "Ctrl+Shift+U",
                            true,
                        )
                        .clicked()
                        {
                            app.show_panel(BottomTab::Output);
                            ui.close();
                        }
                    });
                    if icon_pill(
                        ui,
                        &theme,
                        ci::LAYOUT_SIDEBAR_LEFT,
                        "Toggle Navigator (Ctrl+B)",
                        app.sidebar_open,
                    )
                    .clicked()
                    {
                        app.sidebar_open = !app.sidebar_open;
                    }
                    ui.add_space(6.0);
                    let search_clicked = if search_w <= 34.0 {
                        icon_pill(
                            ui,
                            &theme,
                            ci::SEARCH,
                            "Go to file (Ctrl+P), commands (Ctrl+Shift+P)",
                            false,
                        )
                        .clicked()
                    } else {
                        search_field(ui, &theme, search_w)
                            .on_hover_text("Go to file (Ctrl+P), commands (Ctrl+Shift+P)")
                            .clicked()
                    };
                    if search_clicked {
                        app.quick_open();
                    }
                    crate::app::title_drag_space(ui, ui.available_width());
                });
            });
        });
    ctx.data_mut(|d| d.insert_temp(header_tabs_flag_id(), showed_tabs));
}

/// The compact "go to anything" field in the title bar.
fn search_field(ui: &mut egui::Ui, theme: &Theme, w: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 30.0), Sense::click());
    let t = hover(ui, &resp);
    let r = pressed(rect, &resp);
    let p = ui.painter_at(rect.expand(2.0));
    p.rect_filled(r, 9.0, mix(theme.raised(), theme.ground(), 0.35 - 0.35 * t));
    icons::rect_outline(
        &p,
        r,
        mix(island_edge(theme), theme.accent, 0.45 * t),
        1.0,
        9.0,
    );
    icons::codicon(
        &p,
        egui::pos2(r.left() + 15.0, r.center().y),
        ci::SEARCH,
        13.0,
        theme.dim,
    );
    let caps = keycaps(&p, r.right() - 7.0, r.center().y, &["Ctrl", "P"], theme);
    let hint = p.layout_no_wrap(
        "Go to anything".into(),
        egui::FontId::proportional(12.5),
        theme.dim,
    );
    if hint.size().x <= r.width() - 30.0 - caps - 10.0 {
        p.galley(
            egui::pos2(r.left() + 28.0, r.center().y - hint.size().y / 2.0),
            hint,
            theme.dim,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Accent "Run" button: the one filled control in the header.
fn run_button(ui: &mut egui::Ui, theme: &Theme) -> Response {
    let ink = if theme.dark {
        mix(theme.ground(), Color32::BLACK, 0.4)
    } else {
        Color32::WHITE
    };
    let g = ui
        .painter()
        .layout_no_wrap("Run".into(), egui::FontId::proportional(12.5), ink);
    let w = 14.0 + 14.0 + 4.0 + g.size().x + 14.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 28.0), Sense::click());
    let t = hover(ui, &resp);
    let r = pressed(rect, &resp);
    let p = ui.painter();
    p.rect_filled(r, 8.0, mix(theme.accent, theme.text, 0.12 * t));
    icons::codicon(
        p,
        egui::pos2(r.left() + 20.0, r.center().y),
        ci::PLAY,
        14.0,
        ink,
    );
    p.galley(
        egui::pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0),
        g,
        ink,
    );
    resp
}

// ---------- navigator ----------

/// The navigator's one switch: Files, Search, Git, Run, Extensions and
/// Settings share a single segmented control with a sliding highlight.
pub fn nav_switch(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    let changes = app
        .git
        .snapshot
        .as_ref()
        .map(|s| s.entries.len())
        .unwrap_or(0);
    let items = [
        (Activity::Explorer, ci::FILES, "Files (Ctrl+Shift+E)", 0),
        (Activity::Search, ci::SEARCH, "Search (Ctrl+Shift+F)", 0),
        (
            Activity::Git,
            ci::SOURCE_CONTROL,
            "Source Control (Ctrl+Shift+G)",
            changes,
        ),
        (
            Activity::Debug,
            ci::DEBUG_ALT,
            "Run and Debug (Ctrl+Shift+D)",
            0,
        ),
        (
            Activity::Extensions,
            ci::EXTENSIONS,
            "Extensions (Ctrl+Shift+X)",
            0,
        ),
        (Activity::Settings, ci::SETTINGS_GEAR, "Settings", 0),
    ];
    let (outer, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.0), Sense::hover());
    let track = Rect::from_min_max(
        outer.min + egui::vec2(8.0, 8.0),
        outer.max - egui::vec2(8.0, 6.0),
    );
    let p = ui.painter().clone();
    p.rect_filled(
        track,
        9.0,
        mix(
            theme.sidebar,
            if theme.dark {
                Color32::BLACK
            } else {
                theme.text
            },
            0.12,
        ),
    );
    let in_extensions = app.activity.is_extension_view();
    let top_activity = if in_extensions {
        Activity::Extensions
    } else {
        app.activity
    };
    let seg_w = (track.width() - 4.0) / items.len() as f32;
    if let Some(index) = items.iter().position(|(a, ..)| *a == top_activity) {
        let x = ui
            .ctx()
            .animate_value_with_time(ui.id().with("studio-nav-x"), index as f32, 0.18);
        let pill = Rect::from_min_size(
            egui::pos2(track.left() + 2.0 + x * seg_w, track.top() + 2.0),
            egui::vec2(seg_w, track.height() - 4.0),
        );
        p.rect_filled(pill, 7.0, theme.raised());
        icons::rect_outline(&p, pill, island_edge(&theme), 1.0, 7.0);
    }
    for (i, (activity, glyph, tip, badge)) in items.into_iter().enumerate() {
        let r = Rect::from_min_size(
            egui::pos2(track.left() + 2.0 + i as f32 * seg_w, track.top() + 2.0),
            egui::vec2(seg_w, track.height() - 4.0),
        );
        let resp = ui
            .interact(r, ui.id().with(("studio-nav", i)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let t = hover(ui, &resp);
        let active = top_activity == activity;
        let color = if active {
            theme.accent
        } else {
            mix(theme.dim, theme.text, t)
        };
        let c = if resp.is_pointer_button_down_on() {
            r.center() + egui::vec2(0.0, 1.0)
        } else {
            r.center()
        };
        icons::codicon(&p, c, glyph, 16.0, color);
        if badge > 0 {
            let text = if badge > 99 {
                "99+".to_string()
            } else {
                badge.to_string()
            };
            let g = p.layout_no_wrap(text, egui::FontId::proportional(9.0), theme.ground());
            let w = (g.size().x + 7.0).max(14.0);
            let b = Rect::from_center_size(c + egui::vec2(9.0, -7.0), egui::vec2(w, 13.0));
            p.rect_filled(b, 7.0, theme.accent);
            p.galley(b.center() - g.size() / 2.0, g, theme.ground());
        }
        if resp.on_hover_text(tip).clicked() {
            app.activity = activity;
            app.sidebar_open = true;
        }
    }

    // Secondary compact strip only appears while inside Extensions (Hub or a built-in extension view).
    let enabled_ext = app.ext.enabled_sidebar();
    if in_extensions && !enabled_ext.is_empty() {
        let (strip, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::hover());
        let inner = Rect::from_min_max(
            strip.min + egui::vec2(8.0, 2.0),
            strip.max - egui::vec2(8.0, 4.0),
        );
        let sw = (inner.width() / enabled_ext.len() as f32).max(24.0);
        for (i, ext_id) in enabled_ext.into_iter().enumerate() {
            let Some(act) = ext_id.activity() else {
                continue;
            };
            let r = Rect::from_min_size(
                egui::pos2(inner.left() + i as f32 * sw + 1.0, inner.top()),
                egui::vec2((sw - 2.0).max(20.0), inner.height()),
            );
            let resp = ui
                .interact(r, ui.id().with(("studio-ext", i)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(ext_id.tooltip());
            let active = app.activity == act;
            let t = hover(ui, &resp);
            let tint = ext_id.tint(&theme);
            let p = ui.painter();
            if active {
                p.rect_filled(
                    r,
                    6.5,
                    with_alpha(tint, if theme.dark { 0.22 } else { 0.14 }),
                );
                icons::rect_outline(p, r, with_alpha(tint, 0.5), 1.0, 6.5);
            } else if t > 0.0 {
                p.rect_filled(r, 6.5, with_alpha(theme.raised(), t));
            }
            let fg = if active {
                tint
            } else {
                mix(theme.dim, theme.text, t)
            };
            icons::codicon(p, r.center(), ext_id.icon(), 15.0, fg);
            if app.ext.badge_for(ext_id) > 0 {
                p.circle_filled(egui::pos2(r.right() - 5.5, r.top() + 5.5), 2.8, tint);
            }
            if resp.clicked() {
                app.activity = act;
                app.sidebar_open = true;
            }
        }
    }
}

// ---------- editor footer ----------

/// The slim line at the bottom of the editor island: problems on the left;
/// cursor, indentation, language and language server on the right.
pub fn footer(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    let ctx = ui.ctx().clone();
    let (line, col) = app.cursor;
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
    let hints = app.diagnostics.len() - errors - warnings;
    let message = if app
        .status_until
        .is_some_and(|until| std::time::Instant::now() < until)
    {
        app.status_msg.clone()
    } else {
        String::new()
    };
    let language = app.active_language();
    let rect = ui.max_rect();
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + 10.0, rect.top() + 0.5),
            egui::pos2(rect.right() - 10.0, rect.top() + 0.5),
        ],
        Stroke::new(1.0_f32, mix(theme.bg, theme.text, 0.06)),
    );
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(4.0);
        let size = 11.5;
        let (glyph, color, label) = if errors > 0 {
            (
                ci::ERROR,
                theme.error,
                format!("{errors} errors  {warnings} warnings"),
            )
        } else if warnings > 0 {
            (ci::WARNING, theme.warning, format!("{warnings} warnings"))
        } else if hints > 0 {
            (
                ci::INFO,
                theme.dim,
                format!("{hints} hint{}", if hints == 1 { "" } else { "s" }),
            )
        } else {
            (ci::CHECK, theme.dim, "No problems".to_string())
        };
        if chip(ui, &theme, Some(glyph), &label, color, 22.0, size)
            .on_hover_text("Problems (Ctrl+Shift+M)")
            .clicked()
        {
            app.show_panel(BottomTab::Problems);
        }
        if !message.is_empty() {
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(egui::RichText::new(message).color(theme.dim).size(size))
                    .truncate(),
            );
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(4.0);
            if app.terminal_in_editor_tab() {
                if chip(
                    ui,
                    &theme,
                    Some(ci::LAYOUT_PANEL),
                    "Dock to Bottom",
                    theme.dim,
                    22.0,
                    size,
                )
                .on_hover_text("Move Terminal from Editor Tab to Bottom Panel")
                .clicked()
                {
                    app.dock_terminal_to_bottom();
                }
                chip(
                    ui,
                    &theme,
                    Some(ci::TERMINAL),
                    "Editor Tab",
                    theme.accent,
                    22.0,
                    size,
                );
                return;
            }
            let Some(active) = app.active.clone() else {
                return;
            };
            if let Some(lsp) = app.lsp.status(&active) {
                let busy = app.lsp.busy(&active);
                let dot = match lsp.state {
                    crate::lsp::State::Ready if !busy => theme.git_added,
                    crate::lsp::State::Dead => theme.error,
                    _ => theme.warning,
                };
                let label = match lsp.state {
                    crate::lsp::State::Dead => format!("{}: not installed", lsp.name),
                    _ => lsp.name.to_string(),
                };
                let resp = status_dot(ui, &theme, dot, &label, size);
                if resp.on_hover_text(&lsp.detail).clicked() {
                    if lsp.state == crate::lsp::State::Dead {
                        app.restart_language_server();
                        ctx.copy_text(lsp.detail.clone());
                        app.status(format!("{} (copied to clipboard)", lsp.detail));
                    } else {
                        app.status(lsp.detail.clone());
                    }
                }
            }
            chip(ui, &theme, None, language.display(), theme.dim, 22.0, size);
            chip(
                ui,
                &theme,
                None,
                &format!("Spaces {}", app.tab_size),
                theme.dim,
                22.0,
                size,
            );
            if chip(
                ui,
                &theme,
                None,
                &format!("Ln {line}, Col {col}"),
                theme.dim,
                22.0,
                size,
            )
            .on_hover_text("Go to Line/Column (Ctrl+G)")
            .clicked()
            {
                app.open_palette(":");
            }
        });
    });
}

fn status_dot(ui: &mut egui::Ui, theme: &Theme, dot: Color32, label: &str, size: f32) -> Response {
    let g = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(size),
        theme.dim,
    );
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 30.0, 22.0), Sense::click());
    let t = hover(ui, &resp);
    let p = ui.painter();
    if t > 0.0 {
        p.rect_filled(rect, 7.0, with_alpha(theme.raised(), t));
    }
    let c = egui::pos2(rect.left() + 12.0, rect.center().y);
    p.circle_filled(c, 6.0, with_alpha(dot, 0.18));
    p.circle_filled(c, 3.2, dot);
    p.galley(
        egui::pos2(rect.left() + 22.0, rect.center().y - g.size().y / 2.0),
        g,
        theme.dim,
    );
    resp
}

// ---------- panel tabs ----------

/// Segmented control for the bottom panel; the highlight slides between
/// segments. Returns the tab that was clicked.
pub fn segmented(
    ui: &mut egui::Ui,
    theme: &Theme,
    tabs: &[(BottomTab, &str, usize)],
    selected: BottomTab,
) -> Option<BottomTab> {
    let font = egui::FontId::proportional(12.0);
    let widths: Vec<f32> = tabs
        .iter()
        .map(|(_, label, count)| {
            let w = ui
                .painter()
                .layout_no_wrap(label.to_string(), font.clone(), theme.text)
                .size()
                .x;
            w + 24.0 + if *count > 0 { 22.0 } else { 0.0 }
        })
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + 6.0;
    let (outer, _) = ui.allocate_exact_size(egui::vec2(total, 28.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(
        outer,
        9.0,
        mix(
            theme.panel,
            theme.text,
            if theme.dark { 0.05 } else { 0.06 },
        ),
    );
    let mut x = outer.left() + 3.0;
    let mut clicked = None;
    let mut target = None;
    let mut rects = Vec::new();
    for ((tab, _, _), w) in tabs.iter().zip(&widths) {
        let r = Rect::from_min_size(egui::pos2(x, outer.top() + 3.0), egui::vec2(*w, 22.0));
        if *tab == selected {
            target = Some(r);
        }
        rects.push(r);
        x += w;
    }
    // Sliding highlight.
    if let Some(target) = target {
        let id = ui.id().with("studio-segment");
        let left = ui
            .ctx()
            .animate_value_with_time(id.with("x"), target.left(), 0.18);
        let width = ui
            .ctx()
            .animate_value_with_time(id.with("w"), target.width(), 0.18);
        let r = Rect::from_min_size(egui::pos2(left, target.top()), egui::vec2(width, 22.0));
        p.rect_filled(
            r,
            7.0,
            if theme.dark {
                mix(theme.panel, theme.text, 0.12)
            } else {
                theme.bg
            },
        );
        if !theme.dark {
            icons::rect_outline(&p, r, island_edge(theme), 1.0, 7.0);
        }
    }
    for (((tab, label, count), r), _) in tabs.iter().zip(rects).zip(&widths) {
        let resp = ui.interact(r, ui.id().with(("segment", label)), Sense::click());
        let t = hover(ui, &resp);
        let fg = if *tab == selected {
            theme.text
        } else {
            mix(theme.dim, theme.text, t)
        };
        let g = p.layout_no_wrap(label.to_string(), font.clone(), fg);
        let gx = r.left() + 12.0;
        p.galley(
            egui::pos2(gx, r.center().y - g.size().y / 2.0),
            g.clone(),
            fg,
        );
        if *count > 0 {
            let b = Rect::from_center_size(
                egui::pos2(gx + g.size().x + 13.0, r.center().y),
                egui::vec2(if *count > 9 { 20.0 } else { 16.0 }, 14.0),
            );
            p.rect_filled(b, 7.0, with_alpha(theme.accent, 0.22));
            p.text(
                b.center(),
                egui::Align2::CENTER_CENTER,
                count.to_string(),
                egui::FontId::proportional(9.5),
                theme.accent,
            );
        }
        if resp.clicked() {
            clicked = Some(*tab);
        }
    }
    clicked
}

// ---------- editor tabs ----------

/// Size and paint of one Studio editor tab. The caller handles clicks.
pub fn tab_pill(
    ui: &mut egui::Ui,
    theme: &Theme,
    name: &str,
    selected: bool,
    dirty: bool,
    preview: bool,
) -> (Rect, Response) {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        name,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(12.5),
            color: if selected {
                theme.tab_active_fg
            } else {
                theme.tab_inactive_fg
            },
            italics: preview,
            ..Default::default()
        },
    );
    let g = ui.painter().layout_job(job);
    let w = 10.0 + 14.0 + 7.0 + g.size().x + 26.0;
    let (slot, resp) = ui.allocate_exact_size(egui::vec2(w + 4.0, 40.0), Sense::click());
    let rect = Rect::from_center_size(slot.center(), egui::vec2(w, 28.0));
    let t = hover(ui, &resp);
    let on = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("studio-on"), selected, 0.14);
    let r = pressed(rect, &resp);
    let p = ui.painter();
    let lift = mix(theme.bg, theme.text, if theme.dark { 0.075 } else { 0.05 });
    if on > 0.0 {
        p.rect_filled(r, 8.0, with_alpha(lift, on));
        icons::rect_outline(p, r, with_alpha(island_edge(theme), on), 1.0, 8.0);
    }
    if t > 0.0 && on < 1.0 {
        p.rect_filled(
            r,
            8.0,
            with_alpha(mix(theme.bg, theme.text, 0.04), t * (1.0 - on)),
        );
    }
    let icon = Rect::from_center_size(
        egui::pos2(r.left() + 17.0, r.center().y),
        egui::vec2(14.0, 14.0),
    );
    icons::draw_file_icon(p, icon, name);
    let fg = mix(
        mix(theme.tab_inactive_fg, theme.tab_active_fg, t * 0.6),
        theme.tab_active_fg,
        on,
    );
    p.galley(
        egui::pos2(icon.right() + 7.0, r.center().y - g.size().y / 2.0),
        g,
        fg,
    );
    let close = egui::pos2(r.right() - 13.0, r.center().y);
    if dirty && t < 0.5 {
        p.circle_filled(close, 3.5, theme.accent);
    } else if t > 0.0 || selected {
        icons::codicon(
            p,
            close,
            ci::CLOSE,
            13.0,
            with_alpha(theme.dim, t.max(on * 0.7)),
        );
    }
    (r, resp)
}

/// Size and paint of a Studio terminal tab pill in the title bar.
pub fn terminal_tab_pill(
    ui: &mut egui::Ui,
    theme: &Theme,
    title: &str,
    selected: bool,
) -> (Rect, Response) {
    let mut job = egui::text::LayoutJob::simple_singleline(
        title.to_string(),
        egui::FontId::proportional(12.5),
        if selected {
            theme.tab_active_fg
        } else {
            theme.tab_inactive_fg
        },
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(148.0);
    let g = ui.painter().layout_job(job);
    let w = 10.0 + 14.0 + 7.0 + g.size().x + 26.0;
    let (slot, resp) = ui.allocate_exact_size(egui::vec2(w + 4.0, 40.0), Sense::click());
    let rect = Rect::from_center_size(slot.center(), egui::vec2(w, 28.0));
    let t = hover(ui, &resp);
    let on = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("studio-term-on"), selected, 0.14);
    let r = pressed(rect, &resp);
    let p = ui.painter();
    let lift = mix(theme.bg, theme.text, if theme.dark { 0.075 } else { 0.05 });
    if on > 0.0 {
        p.rect_filled(r, 8.0, with_alpha(lift, on));
        icons::rect_outline(p, r, with_alpha(island_edge(theme), on), 1.0, 8.0);
    }
    if t > 0.0 && on < 1.0 {
        p.rect_filled(
            r,
            8.0,
            with_alpha(mix(theme.bg, theme.text, 0.04), t * (1.0 - on)),
        );
    }
    let icon_c = egui::pos2(r.left() + 17.0, r.center().y);
    let icon_col = mix(mix(theme.dim, theme.text, t), theme.accent, on);
    icons::codicon(p, icon_c, ci::TERMINAL, 14.0, icon_col);
    let fg = mix(
        mix(theme.tab_inactive_fg, theme.tab_active_fg, t * 0.6),
        theme.tab_active_fg,
        on,
    );
    p.galley(
        egui::pos2(icon_c.x + 14.0, r.center().y - g.size().y / 2.0),
        g,
        fg,
    );
    let close = egui::pos2(r.right() - 13.0, r.center().y);
    if t > 0.0 || selected {
        icons::codicon(
            p,
            close,
            ci::CLOSE,
            13.0,
            with_alpha(theme.dim, t.max(on * 0.7)),
        );
    }
    (r, resp.on_hover_cursor(egui::CursorIcon::PointingHand))
}

// ---------- welcome ----------

/// The editor island with nothing open: the mark, what the editor does,
/// actions with their keys, and recent projects.
pub fn welcome(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    let ctx = ui.ctx().clone();
    let t = entrance(app, &ctx, 0.18);
    ui.multiply_opacity(t);
    egui::ScrollArea::vertical()
        .id_salt("studio-welcome-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            welcome_inner(app, ui, &theme, t);
        });
}

fn welcome_inner(app: &mut OxideApp, ui: &mut egui::Ui, theme: &Theme, t: f32) {
    let avail = ui.available_rect_before_wrap();
    let col_w = 300.0;
    let gap = 48.0;
    let two = avail.width() > col_w * 2.0 + gap + 80.0;
    let content_w = if two { col_w * 2.0 + gap } else { col_w };
    let top_pad = (avail.height() * 0.12).clamp(24.0, 92.0) + 10.0 * (1.0 - t);
    let recent: Vec<PathBuf> = app
        .recent
        .iter()
        .filter(|p| p.is_dir())
        .take(6)
        .cloned()
        .collect();
    let actions_h: f32 = 24.0 + 5.0 * 38.0;
    let recent_h: f32 = 24.0 + (recent.len().max(1) as f32 * 46.0);
    let needed_h = top_pad
        + 120.0
        + if two {
            actions_h.max(recent_h)
        } else {
            actions_h + 20.0 + recent_h
        }
        + 24.0;
    let (area, _) = ui.allocate_exact_size(
        egui::vec2(avail.width(), avail.height().max(needed_h)),
        Sense::hover(),
    );
    let top = area.top() + top_pad;
    let left = area.center().x - content_w / 2.0;
    let p = ui.painter().clone();

    // Hero.
    mark(
        &p,
        egui::pos2(left + 22.0, top + 22.0),
        22.0,
        theme.accent,
        theme.bg,
    );
    p.text(
        egui::pos2(left + 60.0, top + 4.0),
        egui::Align2::LEFT_TOP,
        "OxideCode",
        egui::FontId::new(30.0, egui::FontFamily::Name("bold".into())),
        theme.text,
    );
    // The tagline wraps to the content column so a narrow editor island
    // never clips it.
    let tagline = p.layout(
        "A Rust-native editor with language servers for 25 languages and Git built in.".into(),
        egui::FontId::proportional(13.0),
        theme.dim,
        (area.right() - left - 61.0 - 16.0).clamp(160.0, content_w.max(col_w) - 61.0 + 120.0),
    );
    let tagline_h = tagline.size().y;
    p.galley(egui::pos2(left + 61.0, top + 42.0), tagline, theme.dim);

    let y0 = top + 82.0 + tagline_h;
    let actions: [(&str, char, &[&str]); 5] = [
        ("Open folder", ci::FOLDER_OPENED, &["Ctrl", "K", "O"]),
        ("Go to file", ci::GO_TO_FILE, &["Ctrl", "P"]),
        ("Run a command", ci::SYMBOL_EVENT, &["Ctrl", "Shift", "P"]),
        ("Find in files", ci::SEARCH, &["Ctrl", "Shift", "F"]),
        ("Open terminal", ci::TERMINAL, &["Ctrl", "`"]),
    ];
    section_label(&p, theme, egui::pos2(left, y0), "START");
    let mut y = y0 + 24.0;
    for (label, glyph, keys) in actions {
        let r = Rect::from_min_size(egui::pos2(left - 10.0, y), egui::vec2(col_w + 20.0, 36.0));
        let resp = ui
            .interact(r, ui.id().with(("welcome", label)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = hover(ui, &resp);
        let rr = pressed(r, &resp);
        if h > 0.0 {
            p.rect_filled(rr, 9.0, with_alpha(mix(theme.bg, theme.text, 0.05), h));
        }
        icons::codicon(
            &p,
            egui::pos2(rr.left() + 20.0, rr.center().y),
            glyph,
            16.0,
            mix(theme.dim, theme.accent, h),
        );
        p.text(
            egui::pos2(rr.left() + 38.0, rr.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(13.5),
            mix(theme.text, theme.text, h),
        );
        keycaps(&p, rr.right() - 10.0, rr.center().y, keys, theme);
        if resp.clicked() {
            match label {
                "Open folder" => app.pick(Picker::Folder),
                "Go to file" => app.quick_open(),
                "Run a command" => app.open_palette(">"),
                "Find in files" => {
                    app.activity = Activity::Search;
                    app.sidebar_open = true;
                }
                _ => app.toggle_terminal(),
            }
        }
        y += 38.0;
    }

    // Recent projects.
    let (rx, ry) = if two {
        (left + col_w + gap, y0)
    } else {
        (left, y + 20.0)
    };
    section_label(&p, theme, egui::pos2(rx, ry), "RECENT");
    let mut y = ry + 24.0;
    if recent.is_empty() {
        p.text(
            egui::pos2(rx, y + 8.0),
            egui::Align2::LEFT_TOP,
            "Folders you open show up here.",
            egui::FontId::proportional(12.5),
            theme.dim,
        );
    }
    for path in recent {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let parent = path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let home = std::env::var("HOME").unwrap_or_default();
        let parent = if !home.is_empty() && parent.starts_with(&home) {
            format!("~{}", &parent[home.len()..])
        } else {
            parent
        };
        let r = Rect::from_min_size(egui::pos2(rx - 10.0, y), egui::vec2(col_w + 20.0, 44.0));
        let resp = ui
            .interact(r, ui.id().with(("recent", &name, y as i32)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let h = hover(ui, &resp);
        let rr = pressed(r, &resp);
        if h > 0.0 {
            p.rect_filled(rr, 9.0, with_alpha(mix(theme.bg, theme.text, 0.05), h));
        }
        icons::codicon(
            &p,
            egui::pos2(rr.left() + 20.0, rr.center().y),
            glyph::HISTORY,
            15.0,
            mix(theme.dim, theme.accent, h),
        );
        p.text(
            egui::pos2(rr.left() + 38.0, rr.top() + 7.0),
            egui::Align2::LEFT_TOP,
            &name,
            egui::FontId::proportional(13.5),
            theme.text,
        );
        p.text(
            egui::pos2(rr.left() + 38.0, rr.top() + 25.0),
            egui::Align2::LEFT_TOP,
            parent,
            egui::FontId::proportional(11.0),
            theme.dim,
        );
        if resp.clicked() && path.is_dir() {
            app.open_folder(&path);
        }
        y += 46.0;
    }
}

fn section_label(p: &egui::Painter, theme: &Theme, at: Pos2, text: &str) {
    p.text(
        at,
        egui::Align2::LEFT_TOP,
        text,
        egui::FontId::proportional(10.5),
        mix(theme.dim, theme.bg, 0.15),
    );
}

// ---------- appearance settings ----------

/// Layout cards (Horizon / Studio / Classic) with a drawn schematic of each.
pub fn layout_picker(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    let avail = (ui.available_width() - 10.0).max(160.0);
    // Horizon gets a featured full-width card on top (shows its 3-plane +
    // floating dock topology clearly), with Studio and Classic paired below.
    layout_card(app, ui, &theme, UiLayout::Horizon, avail, 102.0);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let w = ((avail - 8.0) / 2.0).max(86.0);
        layout_card(app, ui, &theme, UiLayout::Studio, w, 92.0);
        layout_card(app, ui, &theme, UiLayout::Classic, w, 92.0);
    });
    if app.layout.is_studio() {
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("STUDIO TERMINAL")
                .color(theme.dim)
                .size(10.5),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for mode in [StudioTerminalMode::Bottom, StudioTerminalMode::EditorTab] {
                let on = app.studio_terminal_mode == mode;
                let btn = ui.add(
                    egui::Button::new(egui::RichText::new(mode.label()).size(11.5).color(if on {
                        theme.text
                    } else {
                        theme.dim
                    }))
                    .fill(if on {
                        mix(theme.sidebar, theme.accent, 0.22)
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if on {
                            with_alpha(theme.accent, 0.55)
                        } else {
                            with_alpha(theme.border, 0.8)
                        },
                    ))
                    .corner_radius(CornerRadius::same(6)),
                );
                if btn.clicked() && !on {
                    match mode {
                        StudioTerminalMode::Bottom => app.dock_terminal_to_bottom(),
                        StudioTerminalMode::EditorTab => app.open_terminal_in_editor(),
                    }
                }
            }
        });
    }
}

fn layout_card(
    app: &mut OxideApp,
    ui: &mut egui::Ui,
    theme: &Theme,
    layout: UiLayout,
    w: f32,
    h: f32,
) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::click());
    let t = hover(ui, &resp);
    let on = app.layout == layout;
    let r = pressed(rect, &resp);
    let p = ui.painter();
    let fill = if on {
        mix(theme.sidebar, theme.accent, 0.08)
    } else {
        mix(theme.sidebar, theme.text, 0.03 + 0.03 * t)
    };
    p.rect_filled(r, 10.0, fill);
    icons::rect_outline(
        p,
        r,
        if on { theme.accent } else { island_edge(theme) },
        if on { 1.5 } else { 1.0 },
        10.0,
    );
    let schematic_h = h - 42.0;
    let s = Rect::from_min_size(
        r.min + egui::vec2(10.0, 10.0),
        egui::vec2(r.width() - 20.0, schematic_h),
    );
    let ground = theme.ground();
    p.rect_filled(
        s,
        5.0,
        if layout.is_elevated() {
            ground
        } else {
            theme.bg
        },
    );
    match layout {
        UiLayout::Horizon => {
            // Top bridge bar with centered omnibar pill.
            let bridge_y = s.top() + 5.0;
            let omni = Rect::from_center_size(
                egui::pos2(s.center().x, bridge_y),
                egui::vec2(s.width() * 0.34, 4.0),
            );
            p.rect_filled(omni, 2.0, theme.raised());
            p.circle_filled(egui::pos2(s.left() + 6.0, bridge_y), 2.0, theme.accent);

            // Three balanced architectural planes: Left Nav, Center Stage, Right Inspector.
            let body_top = s.top() + 10.0;
            let body_bot = s.bottom() - 10.0;
            let body_h = (body_bot - body_top).max(12.0);
            let nav_w = s.width() * 0.21;
            let insp_w = s.width() * 0.24;
            let left = Rect::from_min_size(
                egui::pos2(s.left() + 4.0, body_top),
                egui::vec2(nav_w, body_h),
            );
            let right = Rect::from_min_size(
                egui::pos2(s.right() - 4.0 - insp_w, body_top),
                egui::vec2(insp_w, body_h),
            );
            let center = Rect::from_min_max(
                egui::pos2(left.right() + 3.0, body_top),
                egui::pos2(right.left() - 3.0, body_bot),
            );
            p.rect_filled(left, 3.0, theme.sidebar);
            p.rect_filled(center, 3.0, theme.bg);
            p.rect_filled(right, 3.0, theme.sidebar);
            // Tiny Git graph accent inside right inspector + active line in center.
            p.rect_filled(
                Rect::from_min_size(center.min + egui::vec2(4.0, 6.0), egui::vec2(2.0, 7.0)),
                1.0,
                theme.accent,
            );
            p.circle_filled(right.min + egui::vec2(7.0, 8.0), 2.0, theme.git_added);
            p.circle_filled(right.min + egui::vec2(7.0, 16.0), 2.0, theme.accent);
            p.line_segment(
                [
                    right.min + egui::vec2(7.0, 10.0),
                    right.min + egui::vec2(7.0, 14.0),
                ],
                Stroke::new(1.0_f32, theme.dim),
            );

            // Floating centered command dock at bottom.
            let dock = Rect::from_center_size(
                egui::pos2(s.center().x, s.bottom() - 5.0),
                egui::vec2(s.width() * 0.44, 5.0),
            );
            p.rect_filled(dock, 2.5, theme.raised());
            p.rect_filled(
                Rect::from_center_size(
                    egui::pos2(dock.center().x - 6.0, dock.center().y),
                    egui::vec2(9.0, 3.0),
                ),
                1.5,
                theme.accent,
            );
        }
        UiLayout::Studio => {
            // Title bar holding the open files, then navigator | code over bottom console.
            let bar_y = s.top() + 5.0;
            p.circle_filled(egui::pos2(s.left() + 6.0, bar_y), 2.0, theme.accent);
            for i in 0..3 {
                let tab = Rect::from_min_size(
                    egui::pos2(s.left() + 14.0 + i as f32 * 15.0, bar_y - 2.0),
                    egui::vec2(12.0, 4.0),
                );
                p.rect_filled(
                    tab,
                    2.0,
                    if i == 0 {
                        theme.raised()
                    } else {
                        theme.sidebar
                    },
                );
            }
            let top = s.top() + 11.0;
            let bot = s.bottom() - 4.0;
            let nav = Rect::from_min_max(
                egui::pos2(s.left() + 4.0, top),
                egui::pos2(s.left() + 4.0 + s.width() * 0.24, bot),
            );
            let console_h = ((bot - top) * 0.30).max(9.0);
            let code = Rect::from_min_max(
                egui::pos2(nav.right() + 3.0, top),
                egui::pos2(s.right() - 4.0, bot - console_h - 3.0),
            );
            let console = Rect::from_min_max(
                egui::pos2(nav.right() + 3.0, code.bottom() + 3.0),
                egui::pos2(s.right() - 4.0, bot),
            );
            p.rect_filled(nav, 3.0, theme.sidebar);
            p.rect_filled(code, 3.0, theme.bg);
            p.rect_filled(console, 3.0, theme.panel);
            p.rect_filled(
                Rect::from_min_size(
                    nav.min + egui::vec2(3.0, 3.0),
                    egui::vec2(nav.width() - 6.0, 4.0),
                ),
                2.0,
                theme.raised(),
            );
            for i in 0..2 {
                p.rect_filled(
                    Rect::from_min_size(
                        code.min + egui::vec2(5.0, 5.0 + i as f32 * 5.0),
                        egui::vec2(code.width() * (0.52 - i as f32 * 0.14), 2.0),
                    ),
                    1.0,
                    if i == 0 { theme.accent } else { theme.dim },
                );
            }
            p.rect_filled(
                Rect::from_min_size(
                    console.min + egui::vec2(4.0, 4.0),
                    egui::vec2(console.width() * 0.48, 2.0),
                ),
                1.0,
                theme.git_added,
            );
        }
        UiLayout::Classic => {
            let bar = Rect::from_min_size(s.min, egui::vec2(6.0, s.height()));
            let side = Rect::from_min_size(
                egui::pos2(bar.right(), s.top()),
                egui::vec2(s.width() * 0.25, s.height()),
            );
            p.rect_filled(bar, 0.0, theme.activity);
            p.rect_filled(side, 0.0, theme.sidebar);
            let panel = Rect::from_min_max(egui::pos2(side.right(), s.bottom() - 14.0), s.max);
            p.rect_filled(panel, 0.0, theme.panel);
            p.line_segment(
                [panel.left_top(), panel.right_top()],
                Stroke::new(1.0_f32, theme.border),
            );
        }
    }
    p.text(
        egui::pos2(r.left() + 12.0, r.bottom() - 17.0),
        egui::Align2::LEFT_CENTER,
        layout.label(),
        egui::FontId::proportional(12.5),
        if on { theme.text } else { theme.dim },
    );
    let caption = match layout {
        UiLayout::Horizon => "3-plane · Dock · Live Git",
        UiLayout::Studio => "Tabs up top · Bottom / Tab terminal",
        UiLayout::Classic => "",
    };
    let label_w = p
        .layout_no_wrap(
            layout.label().into(),
            egui::FontId::proportional(12.5),
            theme.text,
        )
        .size()
        .x;
    let caption = p.layout_no_wrap(
        caption.into(),
        egui::FontId::proportional(10.5),
        if on { theme.accent } else { theme.dim },
    );
    // Only where it fits beside the name: narrow cards show the name alone.
    if caption.size().x > 0.0 && label_w + caption.size().x + 36.0 <= r.width() {
        let pos = egui::pos2(
            r.right() - 12.0 - caption.size().x,
            r.bottom() - 17.0 - caption.size().y / 2.0,
        );
        p.galley(pos, caption, theme.dim);
    }
    if resp.clicked() && !on {
        app.set_layout(layout);
    }
}

/// Theme rows with a compact All / Dark / Light filter and real color swatches.
pub fn theme_picker(app: &mut OxideApp, ui: &mut egui::Ui) {
    let theme = app.theme.clone();
    let filter_id = ui.make_persistent_id("settings-theme-filter");
    let mut filter: u8 = ui.data_mut(|d| *d.get_persisted_mut_or(filter_id, 0u8));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (val, label) in [(0u8, "All"), (1u8, "Dark"), (2u8, "Light")] {
            let on = filter == val;
            let btn = ui.add(
                egui::Button::new(egui::RichText::new(label).size(11.0).color(if on {
                    theme.text
                } else {
                    theme.dim
                }))
                .fill(if on {
                    mix(theme.sidebar, theme.accent, 0.22)
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(Stroke::new(
                    1.0_f32,
                    if on {
                        with_alpha(theme.accent, 0.55)
                    } else {
                        with_alpha(theme.border, 0.8)
                    },
                ))
                .corner_radius(CornerRadius::same(5)),
            );
            if btn.clicked() {
                filter = val;
                ui.data_mut(|d| d.insert_persisted(filter_id, filter));
            }
        }
    });
    ui.add_space(4.0);
    egui::ScrollArea::vertical()
        .id_salt("settings-theme-list")
        .max_height(224.0)
        .show(ui, |ui| {
            for (name, kind) in crate::theme::ThemeKind::all() {
                if filter == 1 && !kind.is_dark() {
                    continue;
                }
                if filter == 2 && kind.is_dark() {
                    continue;
                }
                let preview = preview_colors(*kind);
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width() - 8.0, 32.0),
                    Sense::click(),
                );
                let t = hover(ui, &resp);
                let on = app.extension_theme.is_none() && app.theme_kind == *kind;
                let r = pressed(rect, &resp);
                let p = ui.painter();
                if on {
                    p.rect_filled(r, 7.0, mix(theme.sidebar, theme.accent, 0.14));
                } else if t > 0.0 {
                    p.rect_filled(r, 7.0, with_alpha(mix(theme.sidebar, theme.text, 0.06), t));
                }
                // Swatch: ground, editor, then keyword, control, function, type, string.
                let sw = Rect::from_min_size(
                    egui::pos2(r.left() + 6.0, r.top() + 6.0),
                    egui::vec2(52.0, 20.0),
                );
                p.rect_filled(sw, 5.0, preview[0]);
                let inner = Rect::from_min_max(
                    sw.min + egui::vec2(3.0, 3.0),
                    sw.max - egui::vec2(3.0, 3.0),
                );
                p.rect_filled(inner, 3.0, preview[1]);
                for (i, c) in preview[2..].iter().enumerate() {
                    p.circle_filled(
                        egui::pos2(inner.left() + 6.0 + i as f32 * 8.2, inner.center().y),
                        2.7,
                        *c,
                    );
                }
                p.text(
                    egui::pos2(sw.right() + 9.0, r.center().y),
                    egui::Align2::LEFT_CENTER,
                    *name,
                    egui::FontId::proportional(12.0),
                    if on {
                        theme.text
                    } else {
                        mix(theme.dim, theme.text, t)
                    },
                );
                if on {
                    icons::codicon(
                        p,
                        egui::pos2(r.right() - 12.0, r.center().y),
                        ci::CHECK,
                        13.0,
                        theme.accent,
                    );
                }
                if resp.clicked() {
                    app.select_theme(*kind);
                }
            }
        });
}

/// [ground, editor, keyword, control, function, type, string] for a theme, cached.
fn preview_colors(kind: crate::theme::ThemeKind) -> [Color32; 7] {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<crate::theme::ThemeKind, [Color32; 7]>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(c) = cache.lock().ok().and_then(|m| m.get(&kind).copied()) {
        return c;
    }
    let t = kind.colors();
    let c = [
        t.ground(),
        t.bg,
        t.keyword,
        t.control,
        t.func,
        t.typ,
        t.string,
    ];
    if let Ok(mut m) = cache.lock() {
        m.insert(kind, c);
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_round_trips_through_its_key() {
        for layout in [UiLayout::Classic, UiLayout::Studio, UiLayout::Horizon] {
            assert_eq!(UiLayout::parse(layout.key()), Some(layout));
        }
        assert_eq!(UiLayout::parse("Studio "), Some(UiLayout::Studio));
        assert_eq!(UiLayout::parse("HORIZON"), Some(UiLayout::Horizon));
        assert_eq!(UiLayout::parse("other"), None);
    }

    #[test]
    fn studio_terminal_mode_round_trips_and_parses_aliases() {
        for mode in [StudioTerminalMode::Bottom, StudioTerminalMode::EditorTab] {
            assert_eq!(StudioTerminalMode::parse(mode.key()), Some(mode));
        }
        assert_eq!(
            StudioTerminalMode::parse("panel"),
            Some(StudioTerminalMode::Bottom)
        );
        assert_eq!(
            StudioTerminalMode::parse("tab"),
            Some(StudioTerminalMode::EditorTab)
        );
        assert_eq!(
            StudioTerminalMode::parse("file"),
            Some(StudioTerminalMode::EditorTab)
        );
        assert_eq!(
            StudioTerminalMode::parse("window"),
            Some(StudioTerminalMode::EditorTab)
        );
        assert_eq!(StudioTerminalMode::parse("other"), None);
    }

    #[test]
    fn studio_renders_bottom_and_editor_tab_terminal_modes() {
        let ctx = egui::Context::default();
        let mut app = OxideApp::empty(&ctx);
        app.layout = UiLayout::Studio;
        app.theme_kind = crate::theme::ThemeKind::DarkModern;
        app.theme = app.theme_kind.colors();
        app.agent_open = true;
        app.sidebar_open = true;
        app.bottom_tab = BottomTab::Problems;
        crate::theme::apply(&ctx, &app.theme, app.font_size, true);

        // Mode 1: bottom console with sidebar + agent open simultaneously.
        app.studio_terminal_mode = StudioTerminalMode::Bottom;
        app.bottom_open = true;
        for (w, h) in [(1360.0_f32, 840.0_f32), (960.0, 620.0)] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(w, h))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                header(&mut app, ctx);
                crate::ui_sidebar::show(&mut app, ctx);
                crate::ui_agent::show_side_panel(&mut app, ctx);
                crate::ui_bottom::show(&mut app, ctx);
                crate::ui_editor::show(&mut app, ctx);
            });
        }

        // Mode 2: terminal switched into an editor tab ("file window").
        app.studio_terminal_mode = StudioTerminalMode::EditorTab;
        app.bottom_open = false;
        app.terminal_tab_open = true;
        app.terminal_tab_active = true;
        assert!(app.terminal_in_editor_tab());
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                Vec2::new(1360.0, 840.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            header(&mut app, ctx);
            crate::ui_sidebar::show(&mut app, ctx);
            crate::ui_agent::show_side_panel(&mut app, ctx);
            crate::ui_bottom::show(&mut app, ctx);
            crate::ui_editor::show(&mut app, ctx);
        });

        // Switching layout away from Studio hands an active terminal tab back to bottom panel.
        app.set_layout(UiLayout::Horizon);
        assert!(!app.terminal_tab_active);
        assert!(!app.terminal_tab_open);
        assert!(app.bottom_open);
        assert_eq!(app.bottom_tab, BottomTab::Terminal);
    }

    #[test]
    fn studio_extension_strip_only_shows_inside_extensions() {
        let ctx = egui::Context::default();
        let mut app = OxideApp::empty(&ctx);
        app.layout = UiLayout::Studio;
        let run = |app: &mut OxideApp| -> f32 {
            let mut h = 0.0;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(300.0, 400.0),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let top = ui.cursor().top();
                    nav_switch(app, ui);
                    h = ui.cursor().top() - top;
                });
            });
            h
        };
        for act in [
            Activity::Explorer,
            Activity::Search,
            Activity::Git,
            Activity::Debug,
            Activity::Settings,
        ] {
            app.activity = act;
            assert!(run(&mut app) < 60.0, "strip should be hidden on other tabs");
        }
        for act in [
            Activity::Extensions,
            Activity::GitLens,
            Activity::Docker,
            Activity::RestClient,
            Activity::Todos,
            Activity::Tasks,
            Activity::Database,
        ] {
            app.activity = act;
            assert!(
                run(&mut app) >= 80.0,
                "strip should be visible inside extensions"
            );
        }
    }

    #[test]
    fn oxide_themes_keep_text_readable() {
        // Relative luminance contrast of text and dim text on each island.
        fn lum(c: Color32) -> f32 {
            let f = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        }
        fn contrast(a: Color32, b: Color32) -> f32 {
            let (x, y) = (lum(a), lum(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        }
        for (name, kind) in crate::theme::ThemeKind::all() {
            if !name.starts_with("Oxide") {
                continue;
            }
            let t = kind.colors();
            assert!(t.ground.is_some(), "{name}");
            for surface in [t.bg, t.sidebar, t.ground()] {
                assert!(contrast(t.text, surface) >= 7.0, "{name} text");
                assert!(contrast(t.dim, surface) >= 3.0, "{name} dim");
            }
            for syntax in [t.keyword, t.typ, t.string, t.number] {
                assert!(contrast(syntax, t.bg) >= 3.0, "{name} syntax");
            }
        }
    }
}
