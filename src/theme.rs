//! Application color themes. All rendering goes through these colors;
//! official VS Code themes are loaded from vendored upstream JSONC sources.

use eframe::egui;

/// Identifies one of the built-in color themes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum ThemeKind {
    #[default]
    DarkModern,
    LightModern,
    DarkPlus,
    LightPlus,
    DarkVs,
    LightVs,
    HighContrastDark,
    HighContrastLight,
    OneDarkPro,
    Dracula,
    GitHubDark,
    GitHubLight,
    GruvboxDark,
    Nord,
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
            ("VS Code Dark Modern", ThemeKind::DarkModern),
            ("VS Code Dark+", ThemeKind::DarkPlus),
            ("VS Code Dark (Visual Studio)", ThemeKind::DarkVs),
            ("VS Code Light Modern", ThemeKind::LightModern),
            ("VS Code Light+", ThemeKind::LightPlus),
            ("VS Code Light (Visual Studio)", ThemeKind::LightVs),
            ("VS Code Dark High Contrast", ThemeKind::HighContrastDark),
            ("VS Code Light High Contrast", ThemeKind::HighContrastLight),
            ("One Dark Pro", ThemeKind::OneDarkPro),
            ("Dracula", ThemeKind::Dracula),
            ("GitHub Dark Default", ThemeKind::GitHubDark),
            ("GitHub Light Default", ThemeKind::GitHubLight),
            ("Gruvbox Dark", ThemeKind::GruvboxDark),
            ("Nord", ThemeKind::Nord),
            ("Tokyo Night", ThemeKind::TokyoNight),
            ("Catppuccin Mocha", ThemeKind::Catppuccin),
            ("Monokai", ThemeKind::Monokai),
            ("Solarized Dark", ThemeKind::SolarizedDark),
            ("Solarized Light", ThemeKind::SolarizedLight),
            ("Oxide Carbon", ThemeKind::OxideCarbon),
            ("Oxide Alabaster", ThemeKind::OxideAlabaster),
            ("Oxide Blueprint", ThemeKind::OxideBlueprint),
            ("Oxide Ember", ThemeKind::OxideEmber),
            ("Oxide Tide", ThemeKind::OxideTide),
            ("Oxide Grove", ThemeKind::OxideGrove),
            ("Oxide Noir", ThemeKind::OxideNoir),
            ("Oxide Paper", ThemeKind::OxidePaper),
            ("Oxide Frost", ThemeKind::OxideFrost),
        ]
    }

    pub fn name(self) -> &'static str {
        Self::all()
            .iter()
            .find(|(_, k)| *k == self)
            .map(|(n, _)| *n)
            .unwrap_or("VS Code Dark Modern")
    }

    pub fn is_dark(self) -> bool {
        !matches!(
            self,
            Self::LightModern
                | Self::LightPlus
                | Self::LightVs
                | Self::HighContrastLight
                | Self::GitHubLight
                | Self::SolarizedLight
                | Self::OxideAlabaster
                | Self::OxidePaper
                | Self::OxideFrost
        )
    }

    pub fn colors(self) -> Theme {
        let official = match self {
            Self::DarkModern => Some(("dark_modern.json", false)),
            Self::LightModern => Some(("light_modern.json", true)),
            Self::DarkPlus => Some(("dark_plus.json", false)),
            Self::LightPlus => Some(("light_plus.json", true)),
            Self::DarkVs => Some(("dark_vs.json", false)),
            Self::LightVs => Some(("light_vs.json", true)),
            Self::HighContrastDark => Some(("hc_black.json", false)),
            Self::HighContrastLight => Some(("hc_light.json", true)),
            _ => None,
        };
        if let Some((file, light)) = official {
            let mut theme = crate::vscode_theme::builtin(file, light);
            theme.name = self.name().to_string();
            if self == Self::HighContrastDark {
                theme.brackets = [
                    rgb(0xff, 0xd7, 0x00),
                    rgb(0xda, 0x70, 0xd6),
                    rgb(0x87, 0xce, 0xfa),
                ];
            }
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
                tab_active_fg: rgb(0xff, 0xff, 0xff),
                tab_inactive_fg: rgb(0x9d, 0x9d, 0x9d),
                tab_border_top: rgb(0x00, 0x78, 0xd4),
                breadcrumb_fg: rgb(0xa6, 0xa6, 0xa6),
                status: rgb(0x18, 0x18, 0x18),
                status_fg: rgb(0xcc, 0xcc, 0xcc),
                border: rgb(0x2b, 0x2b, 0x2b),
                text: rgb(0xcc, 0xcc, 0xcc),
                dim: rgb(0x9d, 0x9d, 0x9d),
                gutter: rgb(0x6e, 0x76, 0x81),
                gutter_active: rgb(0xcc, 0xcc, 0xcc),
                accent: rgb(0x00, 0x78, 0xd4),
                focus_border: rgb(0x00, 0x78, 0xd4),
                cursor: rgb(0xae, 0xaf, 0xad),
                line_hi: rgb(0x28, 0x28, 0x28),
                line_hi_bg: rgba(0xff, 0xff, 0xff, 0x06),
                indent_guide: rgb(0x40, 0x40, 0x40),
                indent_guide_active: rgb(0x70, 0x70, 0x70),
                bracket_match_bg: rgba(0x00, 0x64, 0x00, 0x2a),
                bracket_match_border: rgb(0x88, 0x88, 0x88),
                input_bg: rgb(0x31, 0x31, 0x31),
                input_border: rgb(0x3c, 0x3c, 0x3c),
                list_hover: rgb(0x2a, 0x2d, 0x2e),
                list_active: rgb(0x37, 0x37, 0x3d),
                list_focus: rgb(0x04, 0x39, 0x5e),
                widget_bg: rgb(0x20, 0x20, 0x20),
                widget_border: rgb(0x45, 0x45, 0x45),
                badge_bg: rgb(0x61, 0x61, 0x61),
                selection: rgb(0x26, 0x4f, 0x78),
                selection_hi: rgba(0xad, 0xd6, 0xff, 0x26),
                error: rgb(0xf8, 0x51, 0x49),
                warning: rgb(0xcc, 0xa7, 0x00),
                diag_error: rgb(0xf1, 0x4c, 0x4c),
                diag_warning: rgb(0xcc, 0xa7, 0x00),
                diag_info: rgb(0x37, 0x94, 0xff),
                git_added: rgb(0x2e, 0xa0, 0x43),
                git_modified: rgb(0x00, 0x78, 0xd4),
                git_deleted: rgb(0xf8, 0x51, 0x49),
                git_untracked_fg: rgb(0x73, 0xc9, 0x91),
                git_modified_fg: rgb(0xe2, 0xc0, 0x8d),
                git_deleted_fg: rgb(0xc7, 0x4e, 0x39),
                git_ignored_fg: rgb(0x8c, 0x8c, 0x8c),
                find_match: rgb(0x9e, 0x6a, 0x03),
                keyword: rgb(0x56, 0x9c, 0xd6),
                control: rgb(0xc5, 0x86, 0xc0),
                func: rgb(0xdc, 0xdc, 0xaa),
                variable: rgb(0x9c, 0xdc, 0xfe),
                constant: rgb(0x4f, 0xc1, 0xff),
                typ: rgb(0x4e, 0xc9, 0xb0),
                string: rgb(0xce, 0x91, 0x78),
                escape: rgb(0xd7, 0xba, 0x7d),
                comment: rgb(0x6a, 0x99, 0x55),
                number: rgb(0xb5, 0xce, 0xa8),
                macro_color: rgb(0xdc, 0xdc, 0xaa),
                operator: rgb(0xd4, 0xd4, 0xd4),
                brackets: [
                    rgb(0xff, 0xd7, 0x00),
                    rgb(0xda, 0x70, 0xd6),
                    rgb(0x17, 0x9f, 0xff),
                ],
                added: rgb(24, 83, 45),
                added_text: rgb(115, 220, 140),
                removed: rgb(100, 40, 40),
                removed_text: rgb(240, 140, 140),
                ground: None,
            },
            ThemeKind::OneDarkPro => Theme {
                name: "One Dark Pro".into(),
                bg: rgb(0x28, 0x2c, 0x34),
                panel: rgb(0x21, 0x25, 0x2b),
                sidebar: rgb(0x21, 0x25, 0x2b),
                activity: rgb(0x21, 0x25, 0x2b),
                titlebar: rgb(0x21, 0x25, 0x2b),
                tab_bg: rgb(0x21, 0x25, 0x2b),
                tab_active: rgb(0x28, 0x2c, 0x34),
                tab_active_fg: rgb(0xd7, 0xda, 0xe0),
                tab_inactive_fg: rgb(0x7f, 0x84, 0x8e),
                tab_border_top: rgb(0x52, 0x8b, 0xff),
                breadcrumb_fg: rgb(0x7f, 0x84, 0x8e),
                terminal_bg: rgb(0x21, 0x25, 0x2b),
                terminal_fg: rgb(0xab, 0xb2, 0xbf),
                status: rgb(0x21, 0x25, 0x2b),
                status_fg: rgb(0x9d, 0xa5, 0xb4),
                border: rgb(0x18, 0x1a, 0x1f),
                text: rgb(0xab, 0xb2, 0xbf),
                dim: rgb(0x7f, 0x84, 0x8e),
                gutter: rgb(0x49, 0x51, 0x62),
                gutter_active: rgb(0xab, 0xb2, 0xbf),
                accent: rgb(0x52, 0x8b, 0xff),
                focus_border: rgb(0x52, 0x8b, 0xff),
                cursor: rgb(0x52, 0x8b, 0xff),
                line_hi: rgb(0x2c, 0x31, 0x3c),
                line_hi_bg: rgba(0x99, 0xbb, 0xff, 0x0a),
                indent_guide: rgb(0x3b, 0x40, 0x48),
                indent_guide_active: rgb(0x62, 0x67, 0x72),
                input_bg: rgb(0x1d, 0x1f, 0x23),
                input_border: rgb(0x18, 0x1a, 0x1f),
                list_hover: rgb(0x2c, 0x31, 0x3a),
                list_active: rgb(0x32, 0x38, 0x42),
                list_focus: rgb(0x2c, 0x31, 0x3a),
                widget_bg: rgb(0x21, 0x25, 0x2b),
                widget_border: rgb(0x3b, 0x40, 0x48),
                selection: rgb(0x3e, 0x44, 0x51),
                keyword: rgb(0xc6, 0x78, 0xdd),
                control: rgb(0xc6, 0x78, 0xdd),
                func: rgb(0x61, 0xaf, 0xef),
                variable: rgb(0xe0, 0x6c, 0x75),
                constant: rgb(0xd1, 0x9a, 0x66),
                typ: rgb(0xe5, 0xc0, 0x7b),
                string: rgb(0x98, 0xc3, 0x79),
                escape: rgb(0x56, 0xb6, 0xc2),
                comment: rgb(0x7f, 0x84, 0x8e),
                number: rgb(0xd1, 0x9a, 0x66),
                macro_color: rgb(0x61, 0xaf, 0xef),
                operator: rgb(0x56, 0xb6, 0xc2),
                brackets: [
                    rgb(0xe5, 0xc0, 0x7b),
                    rgb(0xc6, 0x78, 0xdd),
                    rgb(0x61, 0xaf, 0xef),
                ],
                error: rgb(0xe0, 0x6c, 0x75),
                warning: rgb(0xe5, 0xc0, 0x7b),
                diag_error: rgb(0xe0, 0x6c, 0x75),
                diag_warning: rgb(0xe5, 0xc0, 0x7b),
                diag_info: rgb(0x61, 0xaf, 0xef),
                comment_italics: true,
                ..ThemeKind::DarkModern.base_colors()
            },
            ThemeKind::Dracula => Theme {
                name: "Dracula".into(),
                bg: rgb(0x28, 0x2a, 0x36),
                panel: rgb(0x21, 0x22, 0x2c),
                sidebar: rgb(0x21, 0x22, 0x2c),
                activity: rgb(0x21, 0x22, 0x2c),
                titlebar: rgb(0x21, 0x22, 0x2c),
                tab_bg: rgb(0x21, 0x22, 0x2c),
                tab_active: rgb(0x28, 0x2a, 0x36),
                tab_active_fg: rgb(0xf8, 0xf8, 0xf2),
                tab_inactive_fg: rgb(0x62, 0x72, 0xa4),
                tab_border_top: rgb(0xbd, 0x93, 0xf9),
                breadcrumb_fg: rgb(0x95, 0x9f, 0xc4),
                terminal_bg: rgb(0x21, 0x22, 0x2c),
                terminal_fg: rgb(0xf8, 0xf8, 0xf2),
                status: rgb(0x19, 0x1a, 0x21),
                status_fg: rgb(0xf8, 0xf8, 0xf2),
                border: rgb(0x19, 0x1a, 0x21),
                text: rgb(0xf8, 0xf8, 0xf2),
                dim: rgb(0x95, 0x9f, 0xc4),
                gutter: rgb(0x62, 0x72, 0xa4),
                gutter_active: rgb(0xf8, 0xf8, 0xf2),
                accent: rgb(0xbd, 0x93, 0xf9),
                focus_border: rgb(0xbd, 0x93, 0xf9),
                cursor: rgb(0xf8, 0xf8, 0xf2),
                line_hi: rgb(0x44, 0x47, 0x5a),
                line_hi_bg: rgba(0x44, 0x47, 0x5a, 0x55),
                indent_guide: rgb(0x3b, 0x3f, 0x51),
                indent_guide_active: rgb(0x62, 0x72, 0xa4),
                input_bg: rgb(0x28, 0x2a, 0x36),
                input_border: rgb(0x44, 0x47, 0x5a),
                list_hover: rgb(0x44, 0x47, 0x5a),
                list_active: rgb(0x3c, 0x3f, 0x52),
                list_focus: rgb(0x44, 0x47, 0x5a),
                widget_bg: rgb(0x21, 0x22, 0x2c),
                widget_border: rgb(0x44, 0x47, 0x5a),
                selection: rgb(0x44, 0x47, 0x5a),
                keyword: rgb(0xff, 0x79, 0xc6),
                control: rgb(0xff, 0x79, 0xc6),
                func: rgb(0x50, 0xfa, 0x7b),
                variable: rgb(0xf8, 0xf8, 0xf2),
                constant: rgb(0xbd, 0x93, 0xf9),
                typ: rgb(0x8b, 0xe9, 0xfd),
                string: rgb(0xf1, 0xfa, 0x8c),
                escape: rgb(0xff, 0x79, 0xc6),
                comment: rgb(0x62, 0x72, 0xa4),
                number: rgb(0xbd, 0x93, 0xf9),
                macro_color: rgb(0x50, 0xfa, 0x7b),
                operator: rgb(0xff, 0x79, 0xc6),
                brackets: [
                    rgb(0xf8, 0xf8, 0xf2),
                    rgb(0xff, 0x79, 0xc6),
                    rgb(0x8b, 0xe9, 0xfd),
                ],
                error: rgb(0xff, 0x55, 0x55),
                warning: rgb(0xff, 0xb8, 0x6c),
                diag_error: rgb(0xff, 0x55, 0x55),
                diag_warning: rgb(0xff, 0xb8, 0x6c),
                diag_info: rgb(0x8b, 0xe9, 0xfd),
                comment_italics: false,
                ..ThemeKind::DarkModern.base_colors()
            },
            ThemeKind::GitHubDark => Palette {
                name: "GitHub Dark Default",
                dark: true,
                ground: 0x010409,
                bg: 0x0d1117,
                side: 0x010409,
                raised: 0x161b22,
                border: 0x30363d,
                text: 0xe6edf3,
                dim: 0x8b949e,
                accent: 0x2f81f7,
                selection: 0x1f3a5f,
                keyword: 0xff7b72,
                control: 0xff7b72,
                func: 0xd2a8ff,
                variable: 0xe6edf3,
                constant: 0x79c0ff,
                typ: 0xffa657,
                string: 0xa5d6ff,
                escape: 0x79c0ff,
                comment: 0x8b949e,
                number: 0x79c0ff,
                macro_color: 0xd2a8ff,
                error: 0xf85149,
                warning: 0xd29922,
                ok: 0x3fb950,
            }
            .theme(),
            ThemeKind::GitHubLight => Palette {
                name: "GitHub Light Default",
                dark: false,
                ground: 0xeef1f4,
                bg: 0xffffff,
                side: 0xf6f8fa,
                raised: 0xeaeef2,
                border: 0xd0d7de,
                text: 0x1f2328,
                dim: 0x656d76,
                accent: 0x0969da,
                selection: 0xd6e8ff,
                keyword: 0xcf222e,
                control: 0xcf222e,
                func: 0x8250df,
                variable: 0x1f2328,
                constant: 0x0550ae,
                typ: 0x953800,
                string: 0x0a3069,
                escape: 0x0550ae,
                comment: 0x6e7781,
                number: 0x0550ae,
                macro_color: 0x8250df,
                error: 0xcf222e,
                warning: 0x9a6700,
                ok: 0x1a7f37,
            }
            .theme(),
            ThemeKind::GruvboxDark => Palette {
                name: "Gruvbox Dark",
                dark: true,
                ground: 0x1d2021,
                bg: 0x282828,
                side: 0x1d2021,
                raised: 0x3c3836,
                border: 0x3c3836,
                text: 0xebdbb2,
                dim: 0xa89984,
                accent: 0xfe8019,
                selection: 0x504945,
                keyword: 0xfb4934,
                control: 0xfb4934,
                func: 0xb8bb26,
                variable: 0x83a598,
                constant: 0xd3869b,
                typ: 0xfabd2f,
                string: 0xb8bb26,
                escape: 0xfe8019,
                comment: 0x928374,
                number: 0xd3869b,
                macro_color: 0x8ec07c,
                error: 0xfb4934,
                warning: 0xfabd2f,
                ok: 0xb8bb26,
            }
            .theme(),
            ThemeKind::Nord => Palette {
                name: "Nord",
                dark: true,
                ground: 0x242933,
                bg: 0x2e3440,
                side: 0x292e39,
                raised: 0x3b4252,
                border: 0x3b4252,
                text: 0xd8dee9,
                dim: 0x81a1c1,
                accent: 0x88c0d0,
                selection: 0x434c5e,
                keyword: 0x81a1c1,
                control: 0x81a1c1,
                func: 0x88c0d0,
                variable: 0xd8dee9,
                constant: 0x8fbcbb,
                typ: 0x8fbcbb,
                string: 0xa3be8c,
                escape: 0xebcb8b,
                comment: 0x616e88,
                number: 0xb48ead,
                macro_color: 0x88c0d0,
                error: 0xbf616a,
                warning: 0xebcb8b,
                ok: 0xa3be8c,
            }
            .theme(),
            ThemeKind::TokyoNight => Theme {
                name: "Tokyo Night".into(),
                bg: rgb(0x1a, 0x1b, 0x26),
                panel: rgb(0x16, 0x16, 0x1e),
                sidebar: rgb(0x1a, 0x1b, 0x26),
                activity: rgb(0x16, 0x16, 0x1e),
                titlebar: rgb(0x16, 0x16, 0x1e),
                tab_bg: rgb(0x16, 0x16, 0x1e),
                tab_active: rgb(0x1a, 0x1b, 0x26),
                tab_active_fg: rgb(0xc0, 0xca, 0xf5),
                tab_inactive_fg: rgb(0x56, 0x5f, 0x89),
                tab_border_top: rgb(0x7a, 0xa2, 0xf7),
                breadcrumb_fg: rgb(0x78, 0x7c, 0x99),
                status: rgb(0x7a, 0xa2, 0xf7),
                status_fg: rgb(0x15, 0x16, 0x1e),
                border: rgb(0x29, 0x2e, 0x42),
                text: rgb(0xc0, 0xca, 0xf5),
                dim: rgb(0x56, 0x5f, 0x89),
                gutter: rgb(0x3b, 0x42, 0x61),
                gutter_active: rgb(0x73, 0x7a, 0xa2),
                accent: rgb(0x7a, 0xa2, 0xf7),
                cursor: rgb(0xc0, 0xca, 0xf5),
                line_hi: rgb(0x24, 0x28, 0x3b),
                line_hi_bg: rgba(0x29, 0x2e, 0x42, 0x66),
                indent_guide: rgb(0x23, 0x24, 0x33),
                indent_guide_active: rgb(0x3b, 0x42, 0x61),
                keyword: rgb(0xbb, 0x9a, 0xf7),
                control: rgb(0xbb, 0x9a, 0xf7),
                func: rgb(0x7a, 0xa2, 0xf7),
                variable: rgb(0xc0, 0xca, 0xf5),
                constant: rgb(0xff, 0x9e, 0x64),
                typ: rgb(0x2a, 0xc3, 0xde),
                string: rgb(0x9e, 0xce, 0x6a),
                escape: rgb(0x89, 0xdd, 0xff),
                comment: rgb(0x56, 0x5f, 0x89),
                number: rgb(0xff, 0x9e, 0x64),
                macro_color: rgb(0x7d, 0xcf, 0xff),
                operator: rgb(0x89, 0xdd, 0xff),
                brackets: [
                    rgb(0xff, 0x9e, 0x64),
                    rgb(0xbb, 0x9a, 0xf7),
                    rgb(0x7d, 0xcf, 0xff),
                ],
                added: rgb(35, 80, 60),
                added_text: rgb(140, 230, 160),
                removed: rgb(95, 45, 60),
                removed_text: rgb(247, 140, 160),
                error: rgb(247, 118, 142),
                warning: rgb(224, 175, 104),
                diag_error: rgb(247, 118, 142),
                diag_warning: rgb(224, 175, 104),
                diag_info: rgb(0x0d, 0xb9, 0xd7),
                ..ThemeKind::DarkModern.base_colors()
            },
            ThemeKind::Catppuccin => Theme {
                name: "Catppuccin Mocha".into(),
                bg: rgb(0x1e, 0x1e, 0x2e),
                panel: rgb(0x18, 0x18, 0x25),
                sidebar: rgb(0x18, 0x18, 0x25),
                activity: rgb(0x11, 0x11, 0x1b),
                titlebar: rgb(0x18, 0x18, 0x25),
                tab_bg: rgb(0x18, 0x18, 0x25),
                tab_active: rgb(0x1e, 0x1e, 0x2e),
                tab_active_fg: rgb(0xcd, 0xd6, 0xf4),
                tab_inactive_fg: rgb(0x6c, 0x70, 0x86),
                tab_border_top: rgb(0xcb, 0xa6, 0xf7),
                breadcrumb_fg: rgb(0x7f, 0x84, 0x9c),
                status: rgb(0xcb, 0xa6, 0xf7),
                status_fg: rgb(0x11, 0x11, 0x1b),
                border: rgb(0x31, 0x32, 0x44),
                text: rgb(0xcd, 0xd6, 0xf4),
                dim: rgb(0x6c, 0x70, 0x86),
                gutter: rgb(0x45, 0x47, 0x5a),
                gutter_active: rgb(0xb4, 0xbe, 0xfe),
                accent: rgb(0xcb, 0xa6, 0xf7),
                cursor: rgb(0xf5, 0xe0, 0xdc),
                line_hi: rgb(0x31, 0x32, 0x44),
                line_hi_bg: rgba(0xcd, 0xd6, 0xf4, 0x0f),
                indent_guide: rgb(0x31, 0x32, 0x44),
                indent_guide_active: rgb(0x58, 0x5b, 0x70),
                keyword: rgb(0xcb, 0xa6, 0xf7),
                control: rgb(0xcb, 0xa6, 0xf7),
                func: rgb(0x89, 0xb4, 0xfa),
                variable: rgb(0xcd, 0xd6, 0xf4),
                constant: rgb(0xfa, 0xb3, 0x87),
                typ: rgb(0xf9, 0xe2, 0xaf),
                string: rgb(0xa6, 0xe3, 0xa1),
                escape: rgb(0xf5, 0xc2, 0xe7),
                comment: rgb(0x6c, 0x70, 0x86),
                number: rgb(0xfa, 0xb3, 0x87),
                macro_color: rgb(0x89, 0xb4, 0xfa),
                operator: rgb(0x94, 0xe2, 0xd5),
                brackets: [
                    rgb(0xf3, 0x8b, 0xa8),
                    rgb(0xfa, 0xb3, 0x87),
                    rgb(0x89, 0xb4, 0xfa),
                ],
                added: rgb(40, 85, 60),
                added_text: rgb(150, 230, 160),
                removed: rgb(100, 50, 60),
                removed_text: rgb(243, 139, 168),
                error: rgb(243, 139, 168),
                warning: rgb(249, 226, 175),
                diag_error: rgb(243, 139, 168),
                diag_warning: rgb(249, 226, 175),
                diag_info: rgb(0x89, 0xb4, 0xfa),
                comment_italics: true,
                ..ThemeKind::DarkModern.base_colors()
            },
            ThemeKind::Monokai => Theme {
                name: "Monokai".into(),
                bg: rgb(0x27, 0x28, 0x22),
                panel: rgb(0x1d, 0x1d, 0x1d),
                sidebar: rgb(0x22, 0x22, 0x22),
                activity: rgb(0x19, 0x19, 0x19),
                titlebar: rgb(0x1d, 0x1d, 0x1d),
                tab_bg: rgb(0x1d, 0x1d, 0x1d),
                tab_active: rgb(0x27, 0x28, 0x22),
                tab_active_fg: rgb(0xf8, 0xf8, 0xf2),
                tab_inactive_fg: rgb(0x90, 0x90, 0x8a),
                tab_border_top: rgb(0xff, 0xd8, 0x66),
                breadcrumb_fg: rgb(0x90, 0x90, 0x8a),
                status: rgb(0xff, 0xd8, 0x66),
                status_fg: rgb(0x22, 0x22, 0x22),
                border: rgb(0x38, 0x38, 0x30),
                text: rgb(0xf8, 0xf8, 0xf2),
                dim: rgb(0x75, 0x71, 0x5e),
                gutter: rgb(0x90, 0x90, 0x8a),
                gutter_active: rgb(0xf8, 0xf8, 0xf2),
                accent: rgb(0xff, 0xd8, 0x66),
                cursor: rgb(0xf8, 0xf8, 0xf0),
                line_hi: rgb(0x3e, 0x3d, 0x32),
                line_hi_bg: rgba(0xff, 0xff, 0xff, 0x0a),
                indent_guide: rgb(0x3e, 0x3d, 0x32),
                indent_guide_active: rgb(0x75, 0x71, 0x5e),
                keyword: rgb(0xf9, 0x26, 0x72),
                control: rgb(0xf9, 0x26, 0x72),
                func: rgb(0xa6, 0xe2, 0x2e),
                variable: rgb(0xf8, 0xf8, 0xf2),
                constant: rgb(0xae, 0x81, 0xff),
                typ: rgb(0x66, 0xd9, 0xef),
                string: rgb(0xe6, 0xdb, 0x74),
                escape: rgb(0xae, 0x81, 0xff),
                comment: rgb(0x75, 0x71, 0x5e),
                number: rgb(0xae, 0x81, 0xff),
                macro_color: rgb(0xa6, 0xe2, 0x2e),
                operator: rgb(0xf9, 0x26, 0x72),
                brackets: [
                    rgb(0xff, 0xd8, 0x66),
                    rgb(0xf9, 0x26, 0x72),
                    rgb(0x66, 0xd9, 0xef),
                ],
                added: rgb(50, 90, 55),
                added_text: rgb(170, 230, 150),
                removed: rgb(105, 50, 55),
                removed_text: rgb(249, 150, 150),
                error: rgb(249, 38, 114),
                warning: rgb(255, 216, 102),
                diag_error: rgb(249, 38, 114),
                diag_warning: rgb(255, 216, 102),
                diag_info: rgb(0x66, 0xd9, 0xef),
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
                control: 0x859900,
                func: 0x268bd2,
                variable: 0x93a1a1,
                constant: 0xd33682,
                typ: 0xb58900,
                string: 0x2aa198,
                escape: 0xcb4b16,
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
                control: 0x859900,
                func: 0x268bd2,
                variable: 0x586e75,
                constant: 0xd33682,
                typ: 0xb58900,
                string: 0x2aa198,
                escape: 0xcb4b16,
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
                ground: 0x090b10,
                bg: 0x161a24,
                side: 0x10131a,
                raised: 0x212736,
                border: 0x2d3548,
                text: 0xedf0f6,
                dim: 0x9aa4b8,
                accent: 0xff6b3d,
                selection: 0x24426b,
                keyword: 0xff8462,
                control: 0xd592ff,
                func: 0xffda75,
                variable: 0x9cd4ff,
                constant: 0x59d2ff,
                typ: 0x4de0c8,
                string: 0xa0e084,
                escape: 0xffc166,
                comment: 0x6c7a93,
                number: 0xffb866,
                macro_color: 0x6bc1ff,
                error: 0xff6066,
                warning: 0xf7c34a,
                ok: 0x52db8c,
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
                control: 0x8a2c8a,
                func: 0x7c5b10,
                variable: 0x1f3a52,
                constant: 0x0c5f96,
                typ: 0x0d6e6e,
                string: 0x3f7322,
                escape: 0xa35b0a,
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
                control: 0xc792ea,
                func: 0xe8d084,
                variable: 0xb4d3f5,
                constant: 0x67d4ff,
                typ: 0x5edcc6,
                string: 0x9fd68b,
                escape: 0xf2b968,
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
                control: 0xd992bd,
                func: 0xead086,
                variable: 0xd9cfc0,
                constant: 0x72c6b4,
                typ: 0xe6c27c,
                string: 0xa9c887,
                escape: 0xf0a65e,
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
                control: 0xc996f0,
                func: 0xead18e,
                variable: 0xb7dae6,
                constant: 0x62dcff,
                typ: 0x80e1c4,
                string: 0xe8c27d,
                escape: 0xf6a076,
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
                control: 0xcba1e6,
                func: 0xead07d,
                variable: 0xc2d8c0,
                constant: 0x82bae2,
                typ: 0x6dc6a2,
                string: 0xe9c470,
                escape: 0xf1a262,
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
                control: 0xd591f0,
                func: 0xe8db8a,
                variable: 0xc8d8e8,
                constant: 0x7fd4fd,
                typ: 0x7fd4fd,
                string: 0xa2d9a9,
                escape: 0xf59a63,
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
                control: 0x883997,
                func: 0x78560c,
                variable: 0x1e3b4e,
                constant: 0x165e9e,
                typ: 0x0f766e,
                string: 0x5b7a1f,
                escape: 0xa15f08,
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
                control: 0x9333ea,
                func: 0x7c5308,
                variable: 0x0f2c59,
                constant: 0x0369a1,
                typ: 0x0e7490,
                string: 0xb45309,
                escape: 0xc2410c,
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

/// The core colors a palette theme is designed from. Every other surface is
/// derived so the theme stays one consistent system.
struct Palette {
    name: &'static str,
    dark: bool,
    /// Behind the Studio/Horizon islands: header, rail, status line, gaps.
    ground: u32,
    /// Editor surface.
    bg: u32,
    /// Side bar and panel surfaces.
    side: u32,
    /// Inputs, hovers, raised pills.
    raised: u32,
    border: u32,
    text: u32,
    dim: u32,
    accent: u32,
    selection: u32,
    keyword: u32,
    control: u32,
    func: u32,
    variable: u32,
    constant: u32,
    typ: u32,
    string: u32,
    escape: u32,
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

/// Blend two colours in egui's premultiplied space, so a translucent input
/// stays translucent instead of turning into near-black.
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
        let brackets = if self.dark {
            [c(self.func), c(self.control), c(self.constant)]
        } else {
            [c(self.accent), c(self.ok), c(self.string)]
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
            tab_active_fg: text,
            tab_inactive_fg: c(self.dim),
            tab_border_top: accent,
            breadcrumb_fg: c(self.dim),
            status: side,
            status_fg: c(self.dim),
            border: c(self.border),
            text,
            dim: c(self.dim),
            gutter: mix(c(self.dim), bg, 0.38),
            gutter_active: text,
            accent,
            focus_border: accent,
            cursor: accent,
            line_hi: mix(bg, text, if self.dark { 0.09 } else { 0.05 }),
            line_hi_bg: mix(bg, text, if self.dark { 0.045 } else { 0.03 }),
            indent_guide: mix(bg, text, if self.dark { 0.13 } else { 0.12 }),
            indent_guide_active: mix(bg, text, if self.dark { 0.34 } else { 0.28 }),
            bracket_match_bg: egui::Color32::from_rgba_unmultiplied(
                accent.r(),
                accent.g(),
                accent.b(),
                if self.dark { 36 } else { 28 },
            ),
            bracket_match_border: mix(c(self.dim), accent, 0.35),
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
            selection_hi: mix(bg, accent, 0.18),
            error: err,
            warning: warn,
            diag_error: err,
            diag_warning: warn,
            diag_info: accent,
            git_added: ok,
            git_modified: warn,
            git_deleted: err,
            git_untracked_fg: ok,
            git_modified_fg: warn,
            git_deleted_fg: err,
            git_ignored_fg: mix(c(self.dim), bg, 0.3),
            find_match: mix(bg, warn, 0.4),
            keyword: c(self.keyword),
            control: c(self.control),
            func: c(self.func),
            variable: c(self.variable),
            constant: c(self.constant),
            typ: c(self.typ),
            string: c(self.string),
            escape: c(self.escape),
            comment: c(self.comment),
            number: c(self.number),
            macro_color: c(self.macro_color),
            operator: mix(text, c(self.dim), 0.15),
            brackets,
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
    pub tab_active_fg: egui::Color32,
    pub tab_inactive_fg: egui::Color32,
    pub tab_border_top: egui::Color32,
    pub breadcrumb_fg: egui::Color32,
    pub status: egui::Color32,
    pub status_fg: egui::Color32,
    pub border: egui::Color32,
    pub text: egui::Color32,
    pub dim: egui::Color32,
    pub gutter: egui::Color32,
    pub gutter_active: egui::Color32,
    pub accent: egui::Color32,
    pub focus_border: egui::Color32,
    pub cursor: egui::Color32,
    pub line_hi: egui::Color32,
    pub line_hi_bg: egui::Color32,
    pub indent_guide: egui::Color32,
    pub indent_guide_active: egui::Color32,
    pub bracket_match_bg: egui::Color32,
    pub bracket_match_border: egui::Color32,
    pub input_bg: egui::Color32,
    pub input_border: egui::Color32,
    pub list_hover: egui::Color32,
    pub list_active: egui::Color32,
    pub list_focus: egui::Color32,
    pub widget_bg: egui::Color32,
    pub widget_border: egui::Color32,
    pub badge_bg: egui::Color32,
    pub selection: egui::Color32,
    pub selection_hi: egui::Color32,
    pub error: egui::Color32,
    pub warning: egui::Color32,
    pub diag_error: egui::Color32,
    pub diag_warning: egui::Color32,
    pub diag_info: egui::Color32,
    // Git gutter + SCM decorations.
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
    pub find_match: egui::Color32,
    pub keyword: egui::Color32,
    pub control: egui::Color32,
    pub func: egui::Color32,
    pub variable: egui::Color32,
    pub constant: egui::Color32,
    pub typ: egui::Color32,
    pub string: egui::Color32,
    pub escape: egui::Color32,
    pub comment: egui::Color32,
    pub number: egui::Color32,
    pub macro_color: egui::Color32,
    pub operator: egui::Color32,
    pub brackets: [egui::Color32; 3],
    pub added: egui::Color32,
    pub added_text: egui::Color32,
    pub removed: egui::Color32,
    pub removed_text: egui::Color32,
    /// Studio/Horizon layout ground behind the islands; derived when `None`.
    pub ground: Option<egui::Color32>,
}

impl Theme {
    /// The surface the Studio/Horizon islands float on.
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

/// Register fonts using the default VS Code font preferences.
pub fn install_fonts(ctx: &egui::Context) {
    crate::fonts::install(ctx, &crate::fonts::FontSettings::default());
}

fn luma(c: egui::Color32) -> u16 {
    c.r() as u16 * 3 + c.g() as u16 * 6 + c.b() as u16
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
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, theme.text);
    visuals.widgets.hovered.bg_stroke =
        egui::Stroke::new(1.0_f32, mix(theme.input_border, theme.accent, 0.45));
    visuals.widgets.active.bg_fill = theme.accent;
    visuals.widgets.active.weak_bg_fill = theme.accent;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, theme.accent);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(
        1.0_f32,
        if luma(theme.accent) > 1580 {
            egui::Color32::from_rgb(16, 16, 18)
        } else {
            egui::Color32::WHITE
        },
    );
    visuals.widgets.open.bg_fill = theme.widget_bg;
    visuals.widgets.open.weak_bg_fill = theme.widget_bg;
    visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, theme.text);
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, theme.focus_border);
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
    // Ensure selection foreground stays readable even on HC Black's white selection.
    let sel_fg =
        if theme.selection.a() > 200 && luma(theme.selection) > 1700 && luma(theme.text) > 1700 {
            theme.bg
        } else {
            theme.text
        };
    visuals.selection.stroke = egui::Stroke::new(1.5_f32, sel_fg);
    visuals.text_cursor.stroke = egui::Stroke::new(1.5_f32, theme.cursor);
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

    // OxideCode owns its color theme explicitly. Lock egui's theme preference
    // and populate both dark/light style slots so an OS light/dark theme event
    // on frame 1 (e.g. macOS Light Mode with a dark editor theme) never swaps
    // in egui's default white light_style behind our back.
    ctx.set_theme(if theme.dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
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
        style.animation_time = 0.16;
    }
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if theme.dark {
        egui::SystemTheme::Dark
    } else {
        egui::SystemTheme::Light
    }));
}

#[cfg(test)]
mod tests {
    use super::{mix, ThemeKind};
    use eframe::egui::{self, Color32};

    #[test]
    fn mix_keeps_translucent_colours_translucent() {
        let faint = Color32::from_rgba_unmultiplied(255, 255, 255, 20);
        let out = mix(faint, Color32::from_rgb(200, 100, 0), 0.0);
        assert_eq!(out, faint);
        let half = mix(Color32::BLACK, Color32::WHITE, 0.5);
        assert_eq!(half.a(), 255);
        assert!((127..=128).contains(&half.r()));
    }

    #[test]
    fn is_dark_matches_resolved_theme() {
        for (name, kind) in ThemeKind::all() {
            assert_eq!(kind.is_dark(), kind.colors().dark, "{name}");
        }
    }

    #[test]
    fn os_light_theme_event_never_clobbers_dark_elevated_visuals() {
        let ctx = egui::Context::default();
        let dark = ThemeKind::DarkModern.colors();
        super::apply(&ctx, &dark, 14.0, true);

        // Simulate macOS/Windows Light Mode delivering system_theme = Light on frame 1.
        let input = egui::RawInput {
            system_theme: Some(egui::Theme::Light),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            let v = &ctx.style().visuals;
            assert!(
                v.dark_mode,
                "dark editor theme must stay dark under OS Light Mode"
            );
            assert_eq!(v.panel_fill, dark.ground());
            assert_eq!(v.extreme_bg_color, dark.input_bg);
        });
    }
}
