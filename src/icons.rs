//! VS Code codicons rendered from the bundled `@vscode/codicons` font
//! (src/assets/codicon.ttf, v0.0.45), plus a few painter helpers and the
//! colored per-language file chips.
//!
//! Font license: src/assets/codicon-LICENSE.txt.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind};

/// Codepoints from @vscode/codicons 0.0.45 `dist/codicon.css`.
/// (Some constants are reserved for upcoming phases.)
#[allow(dead_code)]
pub mod ci {
    pub const FILES: char = '\u{eaf0}';
    pub const SEARCH: char = '\u{ea6d}';
    pub const SOURCE_CONTROL: char = '\u{ea68}';
    pub const DEBUG_ALT: char = '\u{eb91}';
    pub const EXTENSIONS: char = '\u{eae6}';
    pub const ACCOUNT: char = '\u{eb99}';
    pub const SETTINGS_GEAR: char = '\u{eb51}';
    pub const NEW_FILE: char = '\u{ea7f}';
    pub const NEW_FOLDER: char = '\u{ea80}';
    pub const REFRESH: char = '\u{eb37}';
    pub const COLLAPSE_ALL: char = '\u{eac5}';
    pub const ELLIPSIS: char = '\u{ea7c}';
    pub const CHEVRON_RIGHT: char = '\u{eab6}';
    pub const CHEVRON_DOWN: char = '\u{eab4}';
    pub const CHEVRON_UP: char = '\u{eab7}';
    pub const CLOSE: char = '\u{ea76}';
    pub const REMOVE: char = '\u{eb3b}';
    pub const TARGET: char = '\u{ebf8}';
    pub const ADD: char = '\u{ea60}';
    pub const TRASH: char = '\u{ea81}';
    /// Codicons has no `kill` glyph in 0.0.45; VS Code uses the trash icon.
    pub const KILL: char = TRASH;
    pub const SPLIT_HORIZONTAL: char = '\u{eb56}';
    pub const TERMINAL: char = '\u{ea85}';
    pub const TERMINAL_BASH: char = '\u{ebca}';
    pub const LAYOUT_SIDEBAR_LEFT: char = '\u{ebf3}';
    pub const LAYOUT_SIDEBAR_LEFT_OFF: char = '\u{ec02}';
    pub const LAYOUT_PANEL: char = '\u{ebf2}';
    pub const LAYOUT_PANEL_OFF: char = '\u{ec01}';
    pub const ARROW_LEFT: char = '\u{ea9b}';
    pub const ARROW_RIGHT: char = '\u{ea9c}';
    pub const GIT_BRANCH: char = '\u{ec6f}';
    pub const SYNC: char = '\u{ea77}';
    pub const ERROR: char = '\u{ea87}';
    pub const WARNING: char = '\u{ea6c}';
    pub const INFO: char = '\u{ea74}';
    pub const BELL: char = '\u{eaa2}';
    pub const CHECK: char = '\u{eab2}';
    pub const DISCARD: char = '\u{eae2}';
    pub const CIRCLE_FILLED: char = '\u{ea71}';
    pub const FOLDER: char = '\u{ea83}';
    pub const FOLDER_OPENED: char = '\u{eaf7}';
    pub const FILE: char = '\u{ea7b}';
    pub const FILE_CODE: char = '\u{eae9}';
    pub const MARKDOWN: char = '\u{eb1d}';
    pub const JSON: char = '\u{eb0f}';
    pub const LOCK: char = '\u{ea75}';
    pub const GEAR: char = '\u{eaf8}';
    pub const SYMBOL_METHOD: char = '\u{ea8c}';
    pub const SYMBOL_CLASS: char = '\u{eb5b}';
    pub const SYMBOL_STRUCT: char = '\u{ea91}';
    pub const SYMBOL_VARIABLE: char = '\u{ea88}';
    pub const CASE_SENSITIVE: char = '\u{eab1}';
    pub const WHOLE_WORD: char = '\u{eb7e}';
    pub const REGEX: char = '\u{eb38}';
    pub const REPLACE: char = '\u{eb3d}';
    pub const REPLACE_ALL: char = '\u{eb3c}';
    pub const CLEAR_ALL: char = '\u{eabf}';
    pub const GO_TO_FILE: char = '\u{ea94}';
    pub const DIFF: char = '\u{eae1}';
    pub const GIT_COMMIT: char = '\u{eafc}';
    pub const DEBUG_START: char = '\u{ead3}';
    pub const PLAY: char = '\u{eb2c}';
    pub const COPY: char = '\u{ebcc}';
    pub const EDIT: char = '\u{ea73}';
    pub const LIST_TREE: char = '\u{eb86}';
    pub const LIST_FLAT: char = '\u{eb84}';
    pub const FILTER: char = '\u{eaf1}';
    pub const CLOUD_DOWNLOAD: char = '\u{eac2}';
    pub const LIGHTBULB: char = '\u{ea61}';
    pub const SYMBOL_FIELD: char = '\u{eb5f}';
    pub const SYMBOL_KEYWORD: char = '\u{eb62}';
    pub const SYMBOL_SNIPPET: char = '\u{eb66}';
    pub const SYMBOL_PROPERTY: char = '\u{eb65}';
    pub const SYMBOL_ENUM: char = '\u{ea95}';
    pub const SYMBOL_INTERFACE: char = '\u{eb61}';
    pub const SYMBOL_CONSTANT: char = '\u{eb5d}';
    pub const SYMBOL_NAMESPACE: char = '\u{ea8b}';
    pub const SYMBOL_STRING: char = '\u{eb8d}';
    pub const SYMBOL_COLOR: char = '\u{eb5c}';
    pub const SYMBOL_FILE: char = '\u{eb60}';
    pub const SYMBOL_EVENT: char = '\u{ea86}';
    pub const SYMBOL_OPERATOR: char = '\u{eb64}';
    pub const SYMBOL_ENUM_MEMBER: char = '\u{eb5e}';
    pub const SYMBOL_PARAMETER: char = '\u{ea92}';
    pub const SYMBOL_RULER: char = '\u{ea96}';
    pub const ARROW_SWAP: char = '\u{ebcb}';
    pub const GIT_COMPARE: char = '\u{ebfd}';
    pub const GIT_PULL_REQUEST: char = '\u{ea64}';
    pub const LINK_EXTERNAL: char = '\u{eb14}';
    pub const PIN: char = '\u{eb2b}';
    pub const PINNED: char = '\u{eba0}';
    pub const UNLOCK: char = '\u{eb72}';
    pub const HISTORY: char = '\u{ea82}';
    pub const REPO: char = '\u{ea62}';
    pub const ARROW_UP: char = '\u{eaa1}';
    pub const CHECK_ALL: char = '\u{ebb1}';
    pub const CIRCLE_SLASH: char = '\u{eabd}';
    pub const CODE: char = '\u{eac4}';
    pub const COMMENT: char = '\u{ea6b}';
    pub const CHAT_SPARKLE: char = '\u{ec4f}';
    pub const DEBUG_STOP: char = '\u{ead7}';
    pub const DIFF_ADDED: char = '\u{eadc}';
    pub const DIFF_MODIFIED: char = '\u{eade}';
    pub const DIFF_REMOVED: char = '\u{eadf}';
    pub const EDIT_CODE: char = '\u{ec68}';
    pub const LAYOUT_SIDEBAR_RIGHT: char = '\u{ebf4}';
    pub const LAYOUT_SIDEBAR_RIGHT_OFF: char = '\u{ec00}';
    pub const LOADING: char = '\u{eb19}';
    pub const PASS: char = '\u{eba4}';
    pub const PASS_FILLED: char = '\u{ebb3}';
    pub const PLUG: char = '\u{eb2d}';
    pub const ROBOT: char = '\u{ec20}';
    pub const SCREEN_FULL: char = '\u{eb4c}';
    pub const SCREEN_NORMAL: char = '\u{eb4d}';
    pub const SEND: char = '\u{ec0f}';
    pub const SHIELD: char = '\u{eb53}';
    pub const SPARKLE: char = '\u{ec10}';
    pub const SPARKLE_FILLED: char = '\u{ec21}';
    pub const STOP_CIRCLE: char = '\u{eba5}';
    pub const TOOLS: char = '\u{eb6d}';
    pub const ARCHIVE: char = '\u{ea98}';
    pub const BEAKER: char = '\u{ea79}';
    pub const BOOKMARK: char = '\u{eaa5}';
    pub const BRACKET_ERROR: char = '\u{ebe6}';
    pub const BROADCAST: char = '\u{eaa9}';
    pub const BUG: char = '\u{eaaf}';
    pub const CHECKLIST: char = '\u{eab3}';
    pub const CHIP: char = '\u{ec19}';
    pub const CLOUD: char = '\u{ebaa}';
    pub const COMPASS: char = '\u{ebd5}';
    pub const DASHBOARD: char = '\u{eacd}';
    pub const DATABASE: char = '\u{eace}';
    pub const DEBUG_PAUSE: char = '\u{ead1}';
    pub const DEBUG_RESTART: char = '\u{ead2}';
    pub const EXPORT: char = '\u{ebac}';
    pub const EYE: char = '\u{ea70}';
    pub const EYE_CLOSED: char = '\u{eae7}';
    pub const FLAME: char = '\u{eaf2}';
    pub const GIT_MERGE: char = '\u{eafe}';
    pub const GIT_STASH: char = '\u{ec6d}';
    pub const GLOBE: char = '\u{eb01}';
    pub const GRAPH: char = '\u{eb03}';
    pub const INSPECT: char = '\u{eb0c}';
    pub const KEY: char = '\u{eb11}';
    pub const LAYERS: char = '\u{ebd2}';
    pub const LINK: char = '\u{eb15}';
    pub const NOTE: char = '\u{eb26}';
    pub const OPEN_PREVIEW: char = '\u{eb28}';
    pub const ORGANIZATION: char = '\u{ea7e}';
    pub const OUTPUT: char = '\u{eb9d}';
    pub const PACKAGE: char = '\u{eb29}';
    pub const PERSON: char = '\u{ea67}';
    pub const PULSE: char = '\u{eb33}';
    pub const RADIO_TOWER: char = '\u{eb39}';
    pub const REMOTE: char = '\u{eb3a}';
    pub const ROCKET: char = '\u{eb45}';
    pub const RUN_ALL: char = '\u{eb9e}';
    pub const SAVE: char = '\u{eb4b}';
    pub const SERVER: char = '\u{eb50}';
    pub const SERVER_ENVIRONMENT: char = '\u{ebc1}';
    pub const SERVER_PROCESS: char = '\u{ebc2}';
    pub const STAR_EMPTY: char = '\u{ea6a}';
    pub const STAR_FULL: char = '\u{eb59}';
    pub const TABLE: char = '\u{ebb7}';
    pub const TAG: char = '\u{ea66}';
    pub const TASKLIST: char = '\u{eb67}';
    pub const TELESCOPE: char = '\u{eb69}';
    pub const VM: char = '\u{ea7a}';
    pub const WATCH: char = '\u{eb7c}';
    pub const ZAP: char = '\u{eb80}';
}

/// Draw crisp vector GitLens toolbar glyphs matching the editor title bar:
/// - `prev_rev`: `←○-` (Open Previous Revision)
/// - `commit_info`: `-○-` (Inspect Commit / Blame Details)
/// - `next_rev`: `-○→` (Open Next Revision)
/// - `gitlens_mark`: circle with branch node inside (Toggle Inline Blame / GitLens)
pub fn paint_prev_rev(p: &egui::Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    let c = egui::pos2(center.x + 1.5, center.y);
    let r = 3.2;
    p.circle_stroke(c, r, s);
    p.line_segment(
        [egui::pos2(c.x + r, c.y), egui::pos2(center.x + 7.5, c.y)],
        s,
    );
    p.line_segment(
        [egui::pos2(center.x - 7.5, c.y), egui::pos2(c.x - r, c.y)],
        s,
    );
    p.line_segment(
        [
            egui::pos2(center.x - 7.5, c.y),
            egui::pos2(center.x - 4.7, c.y - 2.6),
        ],
        s,
    );
    p.line_segment(
        [
            egui::pos2(center.x - 7.5, c.y),
            egui::pos2(center.x - 4.7, c.y + 2.6),
        ],
        s,
    );
}

pub fn paint_commit_info(p: &egui::Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    let r = 3.2;
    p.circle_stroke(center, r, s);
    p.line_segment(
        [
            egui::pos2(center.x - 7.2, center.y),
            egui::pos2(center.x - r, center.y),
        ],
        s,
    );
    p.line_segment(
        [
            egui::pos2(center.x + r, center.y),
            egui::pos2(center.x + 7.2, center.y),
        ],
        s,
    );
}

pub fn paint_next_rev(p: &egui::Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.35_f32, color);
    let c = egui::pos2(center.x - 1.5, center.y);
    let r = 3.2;
    p.circle_stroke(c, r, s);
    p.line_segment(
        [egui::pos2(center.x - 7.5, c.y), egui::pos2(c.x - r, c.y)],
        s,
    );
    p.line_segment(
        [egui::pos2(c.x + r, c.y), egui::pos2(center.x + 7.5, c.y)],
        s,
    );
    p.line_segment(
        [
            egui::pos2(center.x + 7.5, c.y),
            egui::pos2(center.x + 4.7, c.y - 2.6),
        ],
        s,
    );
    p.line_segment(
        [
            egui::pos2(center.x + 7.5, c.y),
            egui::pos2(center.x + 4.7, c.y + 2.6),
        ],
        s,
    );
}

pub fn paint_gitlens(p: &egui::Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.25_f32, color);
    p.circle_stroke(center, 6.8, s);
    let top = egui::pos2(center.x - 1.8, center.y - 3.2);
    let bot = egui::pos2(center.x - 1.8, center.y + 3.2);
    let side = egui::pos2(center.x + 2.4, center.y - 0.6);
    p.line_segment([top, bot], s);
    p.line_segment([bot, side], s);
    p.circle_filled(top, 1.45, color);
    p.circle_filled(bot, 1.45, color);
    p.circle_filled(side, 1.45, color);
}

pub fn paint_fork_compare(p: &egui::Painter, center: Pos2, color: Color32) {
    let s = Stroke::new(1.25_f32, color);
    let l = egui::pos2(center.x - 3.6, center.y - 4.0);
    let r = egui::pos2(center.x + 3.6, center.y - 4.0);
    let b = egui::pos2(center.x, center.y + 4.2);
    p.circle_stroke(l, 1.8, s);
    p.circle_stroke(r, 1.8, s);
    p.circle_stroke(b, 1.8, s);
    let mid_y = center.y + 0.1;
    p.line_segment(
        [egui::pos2(l.x, l.y + 1.8), egui::pos2(l.x, mid_y - 0.8)],
        s,
    );
    p.line_segment(
        [egui::pos2(r.x, r.y + 1.8), egui::pos2(r.x, mid_y - 0.8)],
        s,
    );
    p.line_segment([egui::pos2(l.x, mid_y), egui::pos2(r.x, mid_y)], s);
    p.line_segment([egui::pos2(b.x, mid_y), egui::pos2(b.x, b.y - 1.8)], s);
}

pub fn rect_outline(p: &egui::Painter, r: Rect, c: Color32, w: f32, rounding: f32) {
    p.rect_stroke(r, rounding, Stroke::new(w, c), StrokeKind::Inside);
}

/// Paint a codicon glyph centered at `center`.
pub fn codicon(p: &egui::Painter, center: Pos2, glyph: char, size: f32, color: Color32) {
    p.text(
        center,
        egui::Align2::CENTER_CENTER,
        glyph.to_string(),
        egui::FontId::new(size, egui::FontFamily::Name("codicon".into())),
        color,
    );
}

/// A 22x22 codicon button (VS Code toolbar icon) with hover background.
pub fn icon_button(
    ui: &mut egui::Ui,
    glyph: char,
    tooltip: &str,
    theme: &crate::theme::Theme,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 5.0, Color32::from_rgba_unmultiplied(90, 93, 94, 79));
    }
    codicon(ui.painter(), rect.center(), glyph, 16.0, theme.text);
    resp.on_hover_text(tooltip)
}

/// Draw a file icon based on filename/language: codicons for well-known
/// types, colored letter chips for the rest (as in the file tree).
pub fn draw_file_icon(p: &egui::Painter, r: Rect, filename: &str) {
    let lower = filename.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let size = r.height() + 2.0;
    let c = r.center();
    if name == ".gitignore" {
        codicon(
            p,
            c,
            ci::GIT_BRANCH,
            size,
            Color32::from_rgb(0xf1, 0x4e, 0x32),
        );
    } else if name.ends_with(".md") {
        codicon(
            p,
            c,
            ci::MARKDOWN,
            size,
            Color32::from_rgb(0x51, 0x9a, 0xba),
        );
    } else if name.ends_with(".lock") {
        codicon(p, c, ci::LOCK, size, Color32::from_rgb(0x8c, 0x8c, 0x8c));
    } else if name.ends_with(".json") {
        codicon(p, c, ci::JSON, size, Color32::from_rgb(0xcb, 0xcb, 0x41));
    } else if name.ends_with(".toml") || name == ".cargo" || name.ends_with(".cfg") {
        codicon(p, c, ci::GEAR, size, Color32::from_rgb(0x6d, 0x80, 0x86));
    } else {
        let lang = crate::languages::Language::from_path(filename);
        if lang == crate::languages::Language::Plain {
            codicon(p, c, ci::FILE, size, Color32::from_rgb(0x8c, 0x8c, 0x8c));
        } else {
            let (bg, fg) = language_color(lang);
            file_chip(p, r, bg, lang.badge(), fg);
        }
    }
}

/// Colored file-type chip used for the programming languages.
pub fn file_chip(p: &egui::Painter, r: Rect, bg: Color32, label: &str, fg: Color32) {
    p.rect_filled(r, 3.0, bg);
    p.text(
        r.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::monospace(8.5),
        fg,
    );
}

/// Per-language chip colors (dark bg, bright fg).
pub fn language_color(lang: crate::languages::Language) -> (Color32, Color32) {
    use crate::languages::Language as L;
    match lang {
        L::Rust => (
            Color32::from_rgb(84, 44, 34),
            Color32::from_rgb(255, 150, 110),
        ),
        L::Python => (
            Color32::from_rgb(38, 62, 92),
            Color32::from_rgb(140, 190, 255),
        ),
        L::JavaScript => (
            Color32::from_rgb(92, 82, 30),
            Color32::from_rgb(255, 225, 110),
        ),
        L::TypeScript => (
            Color32::from_rgb(30, 62, 104),
            Color32::from_rgb(120, 180, 255),
        ),
        L::Go => (
            Color32::from_rgb(28, 84, 96),
            Color32::from_rgb(110, 220, 240),
        ),
        L::C | L::Cpp => (
            Color32::from_rgb(44, 62, 104),
            Color32::from_rgb(150, 190, 255),
        ),
        L::CSharp => (
            Color32::from_rgb(70, 44, 104),
            Color32::from_rgb(200, 160, 255),
        ),
        L::Java => (
            Color32::from_rgb(96, 58, 30),
            Color32::from_rgb(255, 180, 110),
        ),
        L::Kotlin => (
            Color32::from_rgb(84, 48, 110),
            Color32::from_rgb(210, 160, 255),
        ),
        L::Swift => (
            Color32::from_rgb(100, 56, 32),
            Color32::from_rgb(255, 170, 110),
        ),
        L::Ruby => (
            Color32::from_rgb(96, 34, 40),
            Color32::from_rgb(255, 140, 140),
        ),
        L::Php => (
            Color32::from_rgb(56, 56, 100),
            Color32::from_rgb(170, 170, 255),
        ),
        L::Html => (
            Color32::from_rgb(100, 54, 30),
            Color32::from_rgb(255, 170, 110),
        ),
        L::Css => (
            Color32::from_rgb(30, 74, 110),
            Color32::from_rgb(120, 200, 255),
        ),
        L::Json => (
            Color32::from_rgb(90, 78, 34),
            Color32::from_rgb(240, 210, 120),
        ),
        L::Toml => (
            Color32::from_rgb(88, 60, 40),
            Color32::from_rgb(255, 190, 130),
        ),
        L::Yaml => (
            Color32::from_rgb(92, 40, 50),
            Color32::from_rgb(255, 150, 160),
        ),
        L::Markdown => (
            Color32::from_rgb(40, 70, 110),
            Color32::from_rgb(140, 200, 255),
        ),
        L::Shell => (
            Color32::from_rgb(40, 84, 54),
            Color32::from_rgb(140, 240, 170),
        ),
        L::Sql => (
            Color32::from_rgb(44, 78, 98),
            Color32::from_rgb(140, 210, 250),
        ),
        L::Xml => (
            Color32::from_rgb(96, 64, 34),
            Color32::from_rgb(255, 190, 120),
        ),
        L::Dockerfile => (
            Color32::from_rgb(30, 78, 104),
            Color32::from_rgb(120, 200, 255),
        ),
        L::Scss | L::Less => (
            Color32::from_rgb(96, 36, 70),
            Color32::from_rgb(255, 140, 200),
        ),
        L::Vue => (
            Color32::from_rgb(30, 84, 60),
            Color32::from_rgb(120, 230, 170),
        ),
        L::Svelte | L::Blade => (
            Color32::from_rgb(104, 38, 30),
            Color32::from_rgb(255, 140, 110),
        ),
        L::Astro => (
            Color32::from_rgb(70, 40, 104),
            Color32::from_rgb(220, 160, 255),
        ),
        L::Makefile | L::CMake => (
            Color32::from_rgb(96, 60, 30),
            Color32::from_rgb(255, 180, 110),
        ),
        L::Lua | L::Dart | L::Nix => (
            Color32::from_rgb(30, 54, 104),
            Color32::from_rgb(130, 170, 255),
        ),
        L::Groovy => (
            Color32::from_rgb(30, 74, 90),
            Color32::from_rgb(120, 210, 230),
        ),
        L::Properties => (
            Color32::from_rgb(70, 70, 70),
            Color32::from_rgb(210, 210, 210),
        ),
        L::Proto | L::GraphQl | L::Hcl => (
            Color32::from_rgb(84, 40, 92),
            Color32::from_rgb(230, 150, 240),
        ),
        L::Plain => (
            Color32::from_rgb(66, 70, 80),
            Color32::from_rgb(190, 195, 208),
        ),
    }
}

/// Seti glyphs render at approximately 150% of the 13px label size.
pub fn scm_file_icon(p: &egui::Painter, center: Pos2, file: &str, dark: bool) {
    use crate::languages::Language as L;
    let blue = 0x519aba;
    let orange = 0xe37933;
    let yellow = 0xcbcb41;
    let grey = 0x6d8086;
    let purple = 0xa074c4;
    let (glyph, rgb) = match file.to_ascii_lowercase().as_str() {
        "readme" | "readme.md" | "readme.txt" => ('\u{e04d}', blue),
        "makefile" => ('\u{e05f}', orange),
        ".gitignore" | ".gitattributes" | ".gitmodules" => ('\u{e034}', 0x41535b),
        name if name.ends_with(".lock") => ('\u{e05d}', 0x8dc149),
        name if name.ends_with(".jsx") || name.ends_with(".tsx") => ('\u{e07d}', blue),
        _ => match L::from_path(file) {
            L::Plain => ('\u{e023}', 0xd4d7d6),
            L::Rust => ('\u{e082}', grey),
            L::Python => ('\u{e07b}', blue),
            L::JavaScript => ('\u{e051}', yellow),
            L::TypeScript => ('\u{e099}', blue),
            L::Go => ('\u{e03a}', blue),
            L::C => ('\u{e00c}', blue),
            L::Cpp => ('\u{e01a}', blue),
            L::CSharp => ('\u{e00b}', blue),
            L::Java => ('\u{e050}', 0xcc3e44),
            L::Kotlin => ('\u{e058}', orange),
            L::Swift => ('\u{e092}', orange),
            L::Ruby => ('\u{e081}', 0xcc3e44),
            L::Php => ('\u{e070}', purple),
            L::Html => ('\u{e048}', orange),
            L::Css => ('\u{e01d}', blue),
            L::Json => ('\u{e055}', yellow),
            L::Toml => ('\u{e019}', grey),
            L::Yaml => ('\u{e0a7}', purple),
            L::Markdown => ('\u{e060}', blue),
            L::Shell => ('\u{e089}', 0x8dc149),
            L::Sql => ('\u{e022}', 0xf55385),
            L::Xml => ('\u{e0a5}', orange),
            L::Dockerfile => ('\u{e025}', blue),
            L::Scss => ('\u{e01d}', 0xf55385),
            L::Less => ('\u{e01d}', blue),
            L::Vue => ('\u{e048}', 0x8dc149),
            L::Svelte => ('\u{e048}', 0xcc3e44),
            L::Astro => ('\u{e048}', purple),
            L::Blade => ('\u{e070}', 0xcc3e44),
            L::Makefile | L::CMake => ('\u{e05f}', orange),
            L::Groovy | L::Properties => ('\u{e019}', grey),
            L::Proto | L::Hcl => ('\u{e019}', purple),
            L::Lua | L::Dart | L::Nix => ('\u{e023}', blue),
            L::GraphQl => ('\u{e023}', 0xf55385),
        },
    };
    let color = Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
    p.text(
        center,
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::new(20.0, egui::FontFamily::Name("seti".into())),
        if dark {
            color
        } else {
            color.lerp_to_gamma(Color32::BLACK, 0.1)
        },
    );
}
