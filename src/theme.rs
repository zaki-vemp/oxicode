//! Application color themes. All rendering goes through these colors;
//! Official VS Code themes are loaded from vendored upstream JSONC sources.

use eframe::egui;

/// Identifies one of the built-in color themes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum ThemeKind {
    #[default]
    DarkModern,
    LightModern,
    DarkPlus,
    LightPlus,
    HighContrastDark,
    HighContrastLight,
    TokyoNight,
    Catppuccin,
    Monokai,
    SolarizedDark,
    SolarizedLight,
    OxideCarbon,
    OxideAlabaster,
    OxideBlueprint,
    OxideEmber,
    OxideTide,
    OxideGrove,
    OxideNoir,
    OxidePaper,
    OxideFrost,
}

impl ThemeKind {
    pub fn all() -> &'static [(&'static str, ThemeKind)] {
        &[
            ("Oxide Carbon", ThemeKind::OxideCarbon),
            ("Oxide Alabaster", ThemeKind::OxideAlabaster),
            ("Oxide Blueprint", ThemeKind::OxideBlueprint),
            ("Oxide Ember", ThemeKind::OxideEmber),
            ("Oxide Tide", ThemeKind::OxideTide),
            ("Oxide Grove", ThemeKind::OxideGrove),
            ("Oxide Noir", ThemeKind::OxideNoir),
            ("Oxide Paper", ThemeKind::OxidePaper),
            ("Oxide Frost", ThemeKind::OxideFrost),
            ("VS Code Dark Modern", ThemeKind::DarkModern),
            ("VS Code Light Modern", ThemeKind::LightModern),
            ("VS Code Dark+", ThemeKind::DarkPlus),
            ("VS Code Light+", ThemeKind::LightPlus),
            ("VS Code Dark High Contrast", ThemeKind::HighContrastDark),
            ("VS Code Light High Contrast", ThemeKind::HighContrastLight),
            ("Tokyo Night", ThemeKind::TokyoNight),
            ("Catppuccin Mocha", ThemeKind::Catppuccin),
            ("Monokai", ThemeKind::Monokai),
            ("Solarized Dark", ThemeKind::SolarizedDark),
            ("Solarized Light", ThemeKind::SolarizedLight),
        ]
    }

    pub fn name(self) -> &'static str {
        Self::all()
            .iter()
            .find(|(_, k)| *k == self)
            .map(|(n, _)| *n)
            .unwrap_or("VS Code Dark Modern")
    }

    pub fn colors(self) -> Theme {
        let official = match self {
            Self::DarkModern => Some(("dark_modern.json", false)),
            Self::LightModern => Some(("light_modern.json", true)),
            Self::DarkPlus => Some(("dark_plus.json", false)),
            Self::LightPlus => Some(("light_plus.json", true)),
            Self::HighContrastDark => Some(("hc_black.json", false)),
            Self::HighContrastLight => Some(("hc_light.json", true)),
            _ => None,
        };
        if let Some((file, light)) = official {
            let mut theme = crate::vscode_theme::builtin(file, light);
            theme.name = self.name().to_string();
            theme
        } else {
            self.base_colors()
        }
    }

    pub(crate) fn base_colors(self) -> Theme {
        match self {
            ThemeKind::DarkModern => Theme {
                name: "VS Code Dark Modern".into(),
                dark: true,
                comment_italics: false,
                activity_fg: rgb(0xd7, 0xd7, 0xd7),
                activity_dim: rgb(0x86, 0x86, 0x86),
                terminal_bg: rgb(0x18, 0x18, 0x18),
                terminal_fg: rgb(0xcc, 0xcc, 0xcc),
                bg: rgb(0x1f, 0x1f, 0x1f),
                panel: rgb(0x18, 0x18, 0x18),
                sidebar: rgb(0x18, 0x18, 0x18),
                activity: rgb(0x18, 0x18, 0x18),
                titlebar: rgb(0x18, 0x18, 0x18),
                tab_bg: rgb(0x18, 0x18, 0x18),
                tab_active: rgb(0x1f, 0x1f, 0x1f),
                status: rgb(0x18, 0x18, 0x18),
                status_fg: rgb(0xcc, 0xcc, 0xcc),
                border: rgb(0x2b, 0x2b, 0x2b),
                text: rgb(0xcc, 0xcc, 0xcc),
                dim: rgb(0x9d, 0x9d, 0x9d),
                gutter: rgb(0x6e, 0x76, 0x81),
                gutter_active: rgb(0xcc, 0xcc, 0xcc),
                accent: rgb(0x00, 0x78, 0xd4),
                focus_border: rgb(0x00, 0x78, 0xd4),
                line_hi: rgb(0x28, 0x28, 0x28),
                input_bg: rgb(0x31, 0x31, 0x31),
                input_border: rgb(0x3c, 0x3c, 0x3c),
                list_hover: rgb(0x2a, 0x2d, 0x2e),
                list_active: rgb(0x37, 0x37, 0x3d),
                list_focus: rgb(0x04, 0x39, 0x5e),
                widget_bg: rgb(0x20, 0x20, 0x20),
                widget_border: rgb(0x45, 0x45, 0x45),
                badge_bg: rgb(0x61, 0x61, 0x61),
                selection: rgb(0x26, 0x4f, 0x78),
                error: rgb(0xf8, 0x51, 0x49),
                warning: rgb(0xcc, 0xa7, 0x00),
                git_added: rgb(0x2e, 0xa0, 0x43),
                git_modified: rgb(0x00, 0x78, 0xd4),
                git_deleted: rgb(0xf8, 0x51, 0x49),
                git_untracked_fg: rgb(0x73, 0xc9, 0x91),
                git_modified_fg: rgb(0xe2, 0xc0, 0x8d),
                git_deleted_fg: rgb(0xc7, 0x4e, 0x39),
                git_ignored_fg: rgb(0x8c, 0x8c, 0x8c),
                find_match: rgb(0x9e, 0x6a, 0x03),
                keyword: rgb(86, 156, 214),
                typ: rgb(78, 201, 176),
                string: rgb(206, 145, 120),
                comment: rgb(106, 153, 85),
                number: rgb(181, 206, 168),
                macro_color: rgb(220, 220, 170),
                added: rgb(24, 83, 45),
                added_text: rgb(115, 220, 140),
                removed: rgb(100, 40, 40),
                removed_text: rgb(240, 140, 140),
                ground: None,
            },
            ThemeKind::TokyoNight => Theme {
                name: "Tokyo Night (native approximation)".into(),
                bg: rgb(0x1a, 0x1b, 0x26),
                panel: rgb(0x16, 0x16, 0x1e),
                sidebar: rgb(0x1a, 0x1b, 0x26),
                activity: rgb(0x16, 0x16, 0x1e),
                titlebar: rgb(0x16, 0x16, 0x1e),
                tab_bg: rgb(0x16, 0x16, 0x1e),
                tab_active: rgb(0x1a, 0x1b, 0x26),
                status: rgb(0x7a, 0xa2, 0xf7),
                status_fg: rgb(0x15, 0x16, 0x1e),
                border: rgb(0x29, 0x2e, 0x42),
                text: rgb(0xc0, 0xca, 0xf5),
                dim: rgb(0x56, 0x5f, 0x89),
                gutter: rgb(0x3b, 0x42, 0x61),
                accent: rgb(0x7a, 0xa2, 0xf7),
                line_hi: rgba(255, 255, 255, 12),
                keyword: rgb(187, 154, 247),
                typ: rgb(125, 207, 255),
                string: rgb(158, 206, 106),
                comment: rgb(86, 95, 137),
                number: rgb(255, 158, 100),
                macro_color: rgb(125, 207, 255),
                added: rgb(35, 80, 60),
                added_text: rgb(140, 230, 160),
                removed: rgb(95, 45, 60),
                removed_text: rgb(247, 140, 160),
                error: rgb(247, 118, 142),
                warning: rgb(224, 175, 104),
                ..ThemeKind::DarkModern.base_colors()
            },
            ThemeKind::Catppuccin => Theme {
                name: "Catppuccin Mocha (native approximation)".into(),
                bg: rgb(0x1e, 0x1e, 0x2e),
                panel: rgb(0x18, 0x18, 0x25),
                sidebar: rgb(0x18, 0x18, 0x25),
                activity: rgb(0x11, 0x11, 0x1b),
                titlebar: rgb(0x18, 0x18, 0x25),
                tab_bg: rgb(0x18, 0x18, 0x25),
                tab_active: rgb(0x1e, 0x1e, 0x2e),
                status: rgb(0xcb, 0xa6, 0xf7),
                status_fg: rgb(0x11, 0x11, 0x1b),
                border: rgb(0x31, 0x32, 0x44),
                text: rgb(0xcd, 0xd6, 0xf4),
                dim: rgb(0x6c, 0x70, 0x86),
                gutter: rgb(0x45, 0x47, 0x5a),
                accent: rgb(0xcb, 0xa6, 0xf7),
                line_hi: rgba(255, 255, 255, 12),
                keyword: rgb(203, 166, 247),
                typ: rgb(249, 226, 175),
                string: rgb(166, 227, 161),
                comment: rgb(108, 112, 134),
                number: rgb(250, 179, 135),
                macro_color: rgb(137, 180, 250),
                added: rgb(40, 85, 60),
                added_text: rgb(150, 230, 160),
                removed: rgb(100, 50, 60),
                removed_text: rgb(243, 139, 168),
                error: rgb(243, 139, 168),
                warning: rgb(249, 226, 175),
                ..ThemeKind::DarkModern.base_colors()
            },
            ThemeKind::Monokai => Theme {
                name: "Monokai (native approximation)".into(),
                bg: rgb(0x27, 0x28, 0x22),
                panel: rgb(0x1d, 0x1d, 0x1d),
                sidebar: rgb(0x22, 0x22, 0x22),
                activity: rgb(0x19, 0x19, 0x19),
                titlebar: rgb(0x1d, 0x1d, 0x1d),
                tab_bg: rgb(0x1d, 0x1d, 0x1d),
                tab_active: rgb(0x27, 0x28, 0x22),
                status: rgb(0xff, 0xd8, 0x66),
                status_fg: rgb(0x22, 0x22, 0x22),
                border: rgb(0x38, 0x38, 0x30),
                text: rgb(0xf8, 0xf8, 0xf2),
                dim: rgb(0x75, 0x71, 0x5e),
                gutter: rgb(0x49, 0x48, 0x3e),
                accent: rgb(0xff, 0xd8, 0x66),
                line_hi: rgba(255, 255, 255, 12),
                keyword: rgb(249, 38, 114),
                typ: rgb(102, 217, 239),
                string: rgb(230, 219, 116),
                comment: rgb(117, 113, 94),
                number: rgb(174, 129, 255),
                macro_color: rgb(166, 226, 46),
                added: rgb(50, 90, 55),
                added_text: rgb(170, 230, 150),
                removed: rgb(105, 50, 55),
                removed_text: rgb(249, 150, 150),
                error: rgb(249, 38, 114),
                warning: rgb(255, 216, 102),
                ..ThemeKind::DarkModern.base_colors()
            },
            ThemeKind::SolarizedDark => Palette {
                name: "Solarized Dark",
                dark: true,
                ground: 0x001f27,
                bg: 0x002b36,
                side: 0x00242e,
                raised: 0x073642,
                border: 0x0e4452,
                text: 0xa3b3b3,
                dim: 0x657b83,
                accent: 0x268bd2,
                selection: 0x0b4354,
                keyword: 0x859900,
                typ: 0xb58900,
                string: 0x2aa198,
                comment: 0x586e75,
                number: 0xd33682,
                macro_color: 0xcb4b16,
                error: 0xdc322f,
                warning: 0xb58900,
                ok: 0x859900,
            }
            .theme(),
            ThemeKind::SolarizedLight => Palette {
                name: "Solarized Light",
                dark: false,
                ground: 0xe3dcc8,
                bg: 0xfdf6e3,
                side: 0xeee8d5,
                raised: 0xe8e0ca,
                border: 0xd8cfb8,
                text: 0x475b62,
                dim: 0x657b83,
                accent: 0x268bd2,
                selection: 0xdce6d4,
                keyword: 0x859900,
                typ: 0xb58900,
                string: 0x2aa198,
                comment: 0x93a1a1,
                number: 0xd33682,
                macro_color: 0xcb4b16,
                error: 0xdc322f,
                warning: 0xb58900,
                ok: 0x859900,
            }
            .theme(),
            ThemeKind::OxideCarbon => Palette {
                name: "Oxide Carbon",
                dark: true,
                ground: 0x09090b,
                bg: 0x16161a,
                side: 0x111114,
                raised: 0x222228,
                border: 0x282830,
                text: 0xeceae4,
                dim: 0x969490,
                accent: 0xe85d3a,
                selection: 0x3b251f,
                keyword: 0xf0805a,
                typ: 0x5fd4c3,
                string: 0xa8d48a,
                comment: 0x737278,
                number: 0xf0b866,
                macro_color: 0x76b8f2,
                error: 0xf25f5c,
                warning: 0xebb347,
                ok: 0x65cf8a,
            }
            .theme(),
            ThemeKind::OxideAlabaster => Palette {
                name: "Oxide Alabaster",
                dark: false,
                ground: 0xe6e4de,
                bg: 0xfcfbf8,
                side: 0xf2f0eb,
                raised: 0xe9e6df,
                border: 0xd6d2c8,
                text: 0x1c1b18,
                dim: 0x636058,
                accent: 0x0e7a66,
                selection: 0xcde9e2,
                keyword: 0xb83c1c,
                typ: 0x0d6e6e,
                string: 0x3f7322,
                comment: 0x87837a,
                number: 0xa35b0a,
                macro_color: 0x1f5ea6,
                error: 0xc7302b,
                warning: 0xa8670a,
                ok: 0x227a44,
            }
            .theme(),
            ThemeKind::OxideBlueprint => Palette {
                name: "Oxide Blueprint",
                dark: true,
                ground: 0x080c12,
                bg: 0x131b26,
                side: 0x0e141d,
                raised: 0x1c2736,
                border: 0x243245,
                text: 0xe4ecf5,
                dim: 0x899bb0,
                accent: 0x3b9eff,
                selection: 0x1c3c63,
                keyword: 0x5bb0ff,
                typ: 0x5edcc6,
                string: 0x9fd68b,
                comment: 0x62748a,
                number: 0xf2b968,
                macro_color: 0xf08c6c,
                error: 0xf46868,
                warning: 0xf0bc4d,
                ok: 0x5dd395,
            }
            .theme(),
            ThemeKind::OxideEmber => Palette {
                name: "Oxide Ember",
                dark: true,
                ground: 0x0e0c0a,
                bg: 0x1a1714,
                side: 0x151310,
                raised: 0x26221d,
                border: 0x2d2823,
                text: 0xebe4da,
                dim: 0x9c9285,
                accent: 0xe8743b,
                selection: 0x4b2f1d,
                keyword: 0xf08a52,
                typ: 0xe6c27c,
                string: 0xa9c887,
                comment: 0x786c5e,
                number: 0xe9a65e,
                macro_color: 0x72c6b4,
                error: 0xf0634f,
                warning: 0xe9b24c,
                ok: 0x8fcf7e,
            }
            .theme(),
            ThemeKind::OxideTide => Palette {
                name: "Oxide Tide",
                dark: true,
                ground: 0x070d11,
                bg: 0x0f171c,
                side: 0x0b1317,
                raised: 0x18252c,
                border: 0x1d2c34,
                text: 0xd7e5eb,
                dim: 0x7f959f,
                accent: 0x2fd5bf,
                selection: 0x124349,
                keyword: 0x5fc9ff,
                typ: 0x80e1c4,
                string: 0xe8c27d,
                comment: 0x5d747e,
                number: 0xf6a076,
                macro_color: 0xff94a6,
                error: 0xf87474,
                warning: 0xf9c13c,
                ok: 0x5fd49a,
            }
            .theme(),
            ThemeKind::OxideGrove => Palette {
                name: "Oxide Grove",
                dark: true,
                ground: 0x0b100c,
                bg: 0x131a14,
                side: 0x0f1510,
                raised: 0x1d271e,
                border: 0x233125,
                text: 0xdde7d6,
                dim: 0x8b9b87,
                accent: 0x9dd45c,
                selection: 0x2d4321,
                keyword: 0x9dd45c,
                typ: 0x6dc6a2,
                string: 0xe9c470,
                comment: 0x687864,
                number: 0xf1a262,
                macro_color: 0x82bae2,
                error: 0xf26d5b,
                warning: 0xe8bd4e,
                ok: 0x9dd45c,
            }
            .theme(),
            ThemeKind::OxideNoir => Palette {
                name: "Oxide Noir",
                dark: true,
                ground: 0x000000,
                bg: 0x0a0a0a,
                side: 0x050505,
                raised: 0x171717,
                border: 0x202020,
                text: 0xededed,
                dim: 0x8c8c8c,
                accent: 0xf5b93e,
                selection: 0x3b2f13,
                keyword: 0xf5b93e,
                typ: 0x7fd4fd,
                string: 0xa2d9a9,
                comment: 0x5f5f5f,
                number: 0xf59a63,
                macro_color: 0xe2e2e2,
                error: 0xff6b6b,
                warning: 0xf5b93e,
                ok: 0x7ee2a0,
            }
            .theme(),
            ThemeKind::OxidePaper => Palette {
                name: "Oxide Paper",
                dark: false,
                ground: 0xe8e2d7,
                bg: 0xfbf9f4,
                side: 0xf3efe7,
                raised: 0xebe5da,
                border: 0xdcd4c6,
                text: 0x29241d,
                dim: 0x786e62,
                accent: 0x0f766e,
                selection: 0xcfe7e2,
                keyword: 0xb4471c,
                typ: 0x0f766e,
                string: 0x5b7a1f,
                comment: 0x998e7f,
                number: 0xa15f08,
                macro_color: 0x1d5fa8,
                error: 0xc2362c,
                warning: 0xa86a12,
                ok: 0x2f7d32,
            }
            .theme(),
            ThemeKind::OxideFrost => Palette {
                name: "Oxide Frost",
                dark: false,
                ground: 0xe2e7ed,
                bg: 0xffffff,
                side: 0xf5f7fa,
                raised: 0xedf1f5,
                border: 0xd8dfe7,
                text: 0x1b2430,
                dim: 0x65707e,
                accent: 0x2563eb,
                selection: 0xd2e2fd,
                keyword: 0x1d4ed8,
                typ: 0x0e7490,
                string: 0xb45309,
                comment: 0x8691a0,
                number: 0xc2410c,
                macro_color: 0xbe185d,
                error: 0xd93636,
                warning: 0xb7791f,
                ok: 0x1f8a4c,
            }
            .theme(),
            _ => ThemeKind::DarkModern.base_colors(),
        }
    }
}

/// The few colors an Oxide theme is designed from. Every other surface is
/// derived, so the six themes stay one consistent system.
struct Palette {
    name: &'static str,
    dark: bool,
    /// Behind the Studio islands: header, rail, status line, gaps.
    ground: u32,
    /// Editor island.
    bg: u32,
    /// Side bar and panel islands.
    side: u32,
    /// Inputs, hovers, raised pills.
    raised: u32,
    border: u32,
    text: u32,
    dim: u32,
    accent: u32,
    selection: u32,
    keyword: u32,
    typ: u32,
    string: u32,
    comment: u32,
    number: u32,
    macro_color: u32,
    error: u32,
    warning: u32,
    ok: u32,
}

fn hex(v: u32) -> egui::Color32 {
    egui::Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Linear blend of two opaque colors, `t` = 0 gives `a`.
/// Blend two colours. Works in egui's premultiplied space, so a translucent
/// input stays translucent instead of turning into near-black.
pub fn mix(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    egui::Color32::from_rgba_premultiplied(
        f(a.r(), b.r()),
        f(a.g(), b.g()),
        f(a.b(), b.b()),
        f(a.a(), b.a()),
    )
}

impl Palette {
    fn theme(&self) -> Theme {
        let c = hex;
        let (bg, side, text, accent) = (c(self.bg), c(self.side), c(self.text), c(self.accent));
        let (err, warn, ok) = (c(self.error), c(self.warning), c(self.ok));
        let ink = if self.dark {
            egui::Color32::BLACK
        } else {
            egui::Color32::WHITE
        };
        Theme {
            name: self.name.into(),
            dark: self.dark,
            comment_italics: true,
            activity_fg: text,
            activity_dim: c(self.dim),
            terminal_bg: side,
            terminal_fg: mix(text, side, 0.08),
            bg,
            panel: side,
            sidebar: side,
            activity: side,
            titlebar: side,
            tab_bg: side,
            tab_active: bg,
            status: side,
            status_fg: c(self.dim),
            border: c(self.border),
            text,
            dim: c(self.dim),
            gutter: mix(c(self.dim), bg, 0.38),
            gutter_active: text,
            accent,
            focus_border: accent,
            line_hi: mix(bg, text, if self.dark { 0.035 } else { 0.03 }),
            input_bg: c(self.raised),
            input_border: c(self.border),
            list_hover: mix(side, text, 0.05),
            list_active: mix(side, accent, 0.16),
            list_focus: mix(side, accent, 0.24),
            widget_bg: if self.dark {
                mix(c(self.raised), ink, 0.25)
            } else {
                bg
            },
            widget_border: mix(c(self.border), text, 0.08),
            badge_bg: if self.dark {
                mix(accent, egui::Color32::BLACK, 0.25)
            } else {
                mix(accent, egui::Color32::WHITE, 0.72)
            },
            selection: c(self.selection),
            error: err,
            warning: warn,
            git_added: ok,
            git_modified: warn,
            git_deleted: err,
            git_untracked_fg: ok,
            git_modified_fg: warn,
            git_deleted_fg: err,
            git_ignored_fg: mix(c(self.dim), bg, 0.3),
            find_match: mix(bg, warn, 0.4),
            keyword: c(self.keyword),
            typ: c(self.typ),
            string: c(self.string),
            comment: c(self.comment),
            number: c(self.number),
            macro_color: c(self.macro_color),
            added: mix(bg, ok, 0.16),
            added_text: ok,
            removed: mix(bg, err, 0.16),
            removed_text: err,
            ground: Some(c(self.ground)),
        }
    }
}

fn rgb(r: u8, g: u8, b: u8) -> egui::Color32 {
    egui::Color32::from_rgb(r, g, b)
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Concrete RGB values for every UI surface and syntax token.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub dark: bool,
    pub comment_italics: bool,
    pub activity_fg: egui::Color32,
    pub activity_dim: egui::Color32,
    pub terminal_bg: egui::Color32,
    pub terminal_fg: egui::Color32,
    pub bg: egui::Color32,
    pub panel: egui::Color32,
    pub sidebar: egui::Color32,
    pub activity: egui::Color32,
    pub titlebar: egui::Color32,
    pub tab_bg: egui::Color32,
    pub tab_active: egui::Color32,
    pub status: egui::Color32,
    pub status_fg: egui::Color32,
    pub border: egui::Color32,
    pub text: egui::Color32,
    pub dim: egui::Color32,
    pub gutter: egui::Color32,
    pub gutter_active: egui::Color32,
    pub accent: egui::Color32,
    pub focus_border: egui::Color32,
    pub line_hi: egui::Color32,
    pub input_bg: egui::Color32,
    pub input_border: egui::Color32,
    pub list_hover: egui::Color32,
    pub list_active: egui::Color32,
    pub list_focus: egui::Color32,
    pub widget_bg: egui::Color32,
    pub widget_border: egui::Color32,
    pub badge_bg: egui::Color32,
    pub selection: egui::Color32,
    pub error: egui::Color32,
    pub warning: egui::Color32,
    // Git gutter + SCM decorations, consumed by phases 3–4.
    #[allow(dead_code)]
    pub git_added: egui::Color32,
    #[allow(dead_code)]
    pub git_modified: egui::Color32,
    #[allow(dead_code)]
    pub git_deleted: egui::Color32,
    #[allow(dead_code)]
    pub git_untracked_fg: egui::Color32,
    pub git_modified_fg: egui::Color32,
    #[allow(dead_code)]
    pub git_deleted_fg: egui::Color32,
    pub git_ignored_fg: egui::Color32,
    // Editor find-highlight color, consumed by phase 4.
    #[allow(dead_code)]
    pub find_match: egui::Color32,
    pub keyword: egui::Color32,
    pub typ: egui::Color32,
    pub string: egui::Color32,
    pub comment: egui::Color32,
    pub number: egui::Color32,
    pub macro_color: egui::Color32,
    pub added: egui::Color32,
    pub added_text: egui::Color32,
    pub removed: egui::Color32,
    pub removed_text: egui::Color32,
    /// Studio layout ground behind the islands; derived when `None`.
    pub ground: Option<egui::Color32>,
}

impl Theme {
    /// The surface the Studio islands float on.
    pub fn ground(&self) -> egui::Color32 {
        self.ground.unwrap_or_else(|| {
            if self.dark {
                mix(self.sidebar, egui::Color32::BLACK, 0.38)
            } else {
                mix(self.sidebar, egui::Color32::BLACK, 0.07)
            }
        })
    }

    /// Raised pills and hovers on the ground.
    pub fn raised(&self) -> egui::Color32 {
        mix(
            self.ground(),
            self.text,
            if self.dark { 0.09 } else { 0.07 },
        )
    }
}

/// Register the codicon font plus any system UI/monospace fonts that exist
/// on this platform. Missing files are silently skipped; egui defaults
/// remain as the fallback glyphs.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    fonts.font_data.insert(
        "codicon".to_owned(),
        egui::FontData::from_static(include_bytes!("assets/codicon.ttf")).into(),
    );
    fonts.families.insert(
        egui::FontFamily::Name("codicon".into()),
        vec!["codicon".to_owned()],
    );

    fonts.font_data.insert(
        "seti".to_owned(),
        egui::FontData::from_static(include_bytes!("assets/seti.ttf")).into(),
    );
    fonts.families.insert(
        egui::FontFamily::Name("seti".into()),
        vec!["seti".to_owned()],
    );

    #[cfg(target_os = "linux")]
    const UI_FONTS: &[&str] = &[
        "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    #[cfg(target_os = "macos")]
    const UI_FONTS: &[&str] = &[
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
    ];
    #[cfg(target_os = "windows")]
    const UI_FONTS: &[&str] = &["C:\\Windows\\Fonts\\segoeui.ttf"];

    #[cfg(target_os = "linux")]
    const MONO_FONTS: &[&str] = &["/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"];
    #[cfg(target_os = "macos")]
    const MONO_FONTS: &[&str] = &["/System/Library/Fonts/Menlo.ttc"];
    #[cfg(target_os = "windows")]
    const MONO_FONTS: &[&str] = &["C:\\Windows\\Fonts\\consola.ttf"];

    #[cfg(target_os = "linux")]
    const BOLD_FONTS: &[&str] = &[
        "/usr/share/fonts/truetype/ubuntu/Ubuntu-B.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    ];
    #[cfg(target_os = "macos")]
    const BOLD_FONTS: &[&str] = &[];
    #[cfg(target_os = "windows")]
    const BOLD_FONTS: &[&str] = &["C:\\Windows\\Fonts\\segoeuib.ttf"];

    // Load only the first available font per role so multi-MB system font
    // collections (e.g. macOS SFNS.ttf + Helvetica.ttc, or 3 Linux families)
    // are not duplicated into FontDefinitions and ab_glyph simultaneously.
    let load_first = |fonts: &mut egui::FontDefinitions,
                      paths: &[&str],
                      skip_equal_to: Option<&str>|
     -> Vec<String> {
        let skip_bytes = skip_equal_to.and_then(|k| fonts.font_data.get(k).map(|d| d.font.clone()));
        for path in paths {
            if let Ok(bytes) = std::fs::read(path) {
                if let Some(ref existing) = skip_bytes {
                    if existing.as_ref() == bytes.as_slice() {
                        continue;
                    }
                }
                let name = format!("file:{path}");
                fonts
                    .font_data
                    .insert(name.clone(), egui::FontData::from_owned(bytes).into());
                return vec![name];
            }
        }
        Vec::new()
    };

    let ui_fonts = load_first(&mut fonts, UI_FONTS, None);
    let mono_fonts = load_first(&mut fonts, MONO_FONTS, None);
    // Skip any bold font path that aliases the exact same variable font bytes as the regular UI font.
    let bold_fonts = load_first(&mut fonts, BOLD_FONTS, ui_fonts.first().map(String::as_str));

    let insert_front = |family: &mut Vec<String>, names: &[String]| {
        for (i, n) in names.iter().enumerate() {
            family.insert(i.min(family.len()), n.clone());
        }
    };
    if let Some(prop) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        insert_front(prop, &ui_fonts);
    }
    if let Some(mono) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
        insert_front(mono, &mono_fonts);
    }
    // `bold` must always resolve: egui panics on undefined families.
    let mut bold = bold_fonts;
    bold.extend(
        fonts.families[&egui::FontFamily::Proportional]
            .iter()
            .cloned(),
    );
    let scm_bold = bold.clone();
    fonts
        .families
        .insert(egui::FontFamily::Name("scm-bold".into()), scm_bold);
    fonts
        .families
        .insert(egui::FontFamily::Name("bold".into()), bold);

    ctx.set_fonts(fonts);
}

/// Apply the theme to egui's global visuals plus the editor font size.
pub fn apply(ctx: &egui::Context, theme: &Theme, font_size: f32, studio: bool) {
    let mut visuals = if theme.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = theme.panel;
    visuals.window_fill = crate::ui_menu::surface(theme);
    visuals.window_stroke = egui::Stroke::new(1.0_f32, crate::ui_menu::border(theme));
    visuals.window_corner_radius = egui::CornerRadius::same(10);
    visuals.menu_corner_radius = egui::CornerRadius::same(8);
    visuals.extreme_bg_color = theme.input_bg;
    visuals.code_bg_color = theme.bg;
    visuals.faint_bg_color = theme.widget_bg;
    visuals.widgets.noninteractive.bg_fill = theme.panel;
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, theme.text);
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, theme.input_border);
    visuals.widgets.inactive.bg_fill = theme.input_bg;
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, theme.text);
    visuals.widgets.inactive.weak_bg_fill = theme.input_bg;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, theme.input_border);
    visuals.widgets.hovered.bg_fill = theme.list_hover;
    visuals.widgets.hovered.weak_bg_fill = theme.list_hover;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, theme.input_border);
    visuals.widgets.active.bg_fill = theme.accent;
    visuals.widgets.open.bg_fill = theme.widget_bg;
    for w in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        w.corner_radius = egui::CornerRadius::same(2);
    }
    visuals.selection.bg_fill = theme.selection;
    // egui also uses selection.stroke as selectable-label foreground; keep
    // it readable on both light and dark selection backgrounds.
    visuals.selection.stroke = egui::Stroke::new(1.5_f32, theme.text);
    visuals.window_shadow = crate::ui_menu::dialog_shadow(theme);
    visuals.popup_shadow = crate::ui_menu::shadow(theme);
    if studio {
        // Islands float on the ground; the clear color shows in the gaps.
        visuals.panel_fill = theme.ground();
        visuals.window_corner_radius = egui::CornerRadius::same(12);
        visuals.menu_corner_radius = egui::CornerRadius::same(10);
        for w in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            w.corner_radius = egui::CornerRadius::same(6);
        }
        visuals.window_shadow = crate::ui_menu::dialog_shadow(theme);
        visuals.popup_shadow = crate::ui_menu::shadow(theme);
    }
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::monospace(font_size),
    );
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(11.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, egui::FontId::proportional(16.0));
    // Slim VS Code-like scrollbars.
    style.spacing.scroll.bar_width = 10.0;
    style.spacing.scroll.handle_min_length = 36.0;
    style.spacing.scroll.bar_inner_margin = 0.0;
    style.spacing.scroll.bar_outer_margin = 0.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.dormant_handle_opacity = 0.4;
    style.spacing.scroll.active_handle_opacity = 0.55;
    style.spacing.scroll.interact_handle_opacity = 0.8;
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(8.0, 3.0);
    style.spacing.window_margin = egui::Margin::same(12);
    style.spacing.menu_margin = egui::Margin::same(5);
    if studio {
        style.spacing.scroll.bar_width = 8.0;
        // Panels slide instead of snapping; still well under 200 ms.
        style.animation_time = 0.16;
    }
    ctx.set_style(style);
}

#[cfg(test)]
mod tests {
    use super::mix;
    use eframe::egui::Color32;

    #[test]
    fn mix_keeps_translucent_colours_translucent() {
        let faint = Color32::from_rgba_unmultiplied(255, 255, 255, 20);
        let out = mix(faint, Color32::from_rgb(200, 100, 0), 0.0);
        assert_eq!(out, faint);
        let half = mix(Color32::BLACK, Color32::WHITE, 0.5);
        assert_eq!(half.a(), 255);
        assert!((127..=128).contains(&half.r()));
    }
}
