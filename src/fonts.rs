//! Font discovery, typography preferences, and egui font installation.
//!
//! Probes standard macOS, Linux, and Windows font directories without extra
//! crates, builds fallback chains so Unicode/codicon/seti glyphs always
//! resolve, and caches file bytes in memory so theme or size changes stay
//! instant.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui;
use serde::{Deserialize, Serialize};

pub const DEFAULT_EDITOR_FONT: &str = "VS Code Default";
pub const CUSTOM_FONT_LABEL: &str = "Custom Font File…";
pub const DEFAULT_UI_FONT: &str = "System Default";
pub const SAME_AS_EDITOR: &str = "Same as Editor";

/// Matches VS Code's `GOLDEN_LINE_HEIGHT_RATIO` (1.5 on macOS, 1.35 elsewhere).
pub fn default_line_height() -> f32 {
    if cfg!(target_os = "macos") {
        1.5
    } else {
        1.35
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineHighlight {
    #[default]
    All,
    Line,
    Gutter,
    None,
}

impl LineHighlight {
    pub const ALL: [Self; 4] = [Self::All, Self::Line, Self::Gutter, Self::None];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Line => "Line",
            Self::Gutter => "Gutter",
            Self::None => "None",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommentItalics {
    #[default]
    Theme,
    On,
    Off,
}

impl CommentItalics {
    pub const ALL: [Self; 3] = [Self::Theme, Self::On, Self::Off];

    pub fn label(self) -> &'static str {
        match self {
            Self::Theme => "Theme Default",
            Self::On => "On",
            Self::Off => "Off",
        }
    }

    pub fn resolve(self, theme_default: bool) -> bool {
        match self {
            Self::Theme => theme_default,
            Self::On => true,
            Self::Off => false,
        }
    }
}

/// Persisted typography & editor visual preferences.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontSettings {
    pub editor_font: String,
    pub editor_font_custom_path: Option<PathBuf>,
    pub editor_weight: String,
    pub ui_font: String,
    pub terminal_font: String,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub comment_italics: CommentItalics,
    pub bracket_colorization: bool,
    pub indent_guides: bool,
    pub match_brackets: bool,
    pub line_highlight: LineHighlight,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            editor_font: DEFAULT_EDITOR_FONT.to_string(),
            editor_font_custom_path: None,
            editor_weight: "Regular".to_string(),
            ui_font: DEFAULT_UI_FONT.to_string(),
            terminal_font: SAME_AS_EDITOR.to_string(),
            line_height: default_line_height(),
            letter_spacing: 0.0,
            comment_italics: CommentItalics::Theme,
            bracket_colorization: true,
            indent_guides: true,
            match_brackets: true,
            line_highlight: LineHighlight::All,
        }
    }
}

/// Hashable identity for font-table rebuilds.
pub type FontInstallKey = (String, Option<PathBuf>, String, String, String);

/// Hashable identity for layout & visual cache invalidation.
pub type FontSyntaxKey = (u32, u32, CommentItalics, bool, bool, bool, LineHighlight);

impl FontSettings {
    pub fn clamp(&mut self) {
        self.line_height = self.line_height.clamp(1.0, 2.2);
        self.letter_spacing = self.letter_spacing.clamp(-1.0, 4.0);
        if self.editor_font.trim().is_empty() {
            self.editor_font = DEFAULT_EDITOR_FONT.to_string();
        }
        if self.editor_weight.trim().is_empty() {
            self.editor_weight = "Regular".to_string();
        }
        if self.ui_font.trim().is_empty() {
            self.ui_font = DEFAULT_UI_FONT.to_string();
        }
        if self.terminal_font.trim().is_empty() {
            self.terminal_font = SAME_AS_EDITOR.to_string();
        }
    }

    /// Hashable identity for font-table rebuilds (excludes size/spacing/toggles
    /// that do not require reloading font bytes).
    pub fn install_key(&self) -> FontInstallKey {
        (
            self.editor_font.clone(),
            self.editor_font_custom_path.clone(),
            self.editor_weight.clone(),
            self.ui_font.clone(),
            self.terminal_font.clone(),
        )
    }

    /// Hashable identity for layout & visual cache invalidation.
    pub fn syntax_key(&self) -> FontSyntaxKey {
        (
            self.line_height.to_bits(),
            self.letter_spacing.to_bits(),
            self.comment_italics,
            self.bracket_colorization,
            self.indent_guides,
            self.match_brackets,
            self.line_highlight,
        )
    }
}

#[derive(Clone, Debug)]
pub struct FontFace {
    pub path: PathBuf,
    pub index: u32,
}

#[derive(Clone, Debug)]
pub struct FontFamilyEntry {
    pub name: String,
    pub weights: Vec<(String, FontFace)>,
    pub italic: Option<FontFace>,
}

impl FontFamilyEntry {
    pub fn face_for_weight(&self, weight: &str) -> &FontFace {
        self.weights
            .iter()
            .find(|(w, _)| w.eq_ignore_ascii_case(weight))
            .or_else(|| self.weights.iter().find(|(w, _)| w == "Regular"))
            .or_else(|| self.weights.first())
            .map(|(_, f)| f)
            .expect("font family entry always has at least one weight")
    }
}

pub struct FontCatalog {
    pub mono: Vec<FontFamilyEntry>,
    pub ui: Vec<FontFamilyEntry>,
    pub default_mono_paths: Vec<PathBuf>,
    pub default_ui_paths: Vec<PathBuf>,
    pub default_bold_paths: Vec<PathBuf>,
}

pub fn catalog() -> &'static FontCatalog {
    static CATALOG: OnceLock<FontCatalog> = OnceLock::new();
    CATALOG.get_or_init(discover_fonts)
}

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            dirs.push(PathBuf::from(home).join("Library/Fonts"));
        }
        dirs.push(PathBuf::from("/Library/Fonts"));
        dirs.push(PathBuf::from("/System/Library/Fonts"));
        dirs.push(PathBuf::from("/System/Library/Fonts/Supplemental"));
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Microsoft\\Windows\\Fonts"));
        }
        dirs.push(PathBuf::from("C:\\Windows\\Fonts"));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let h = PathBuf::from(home);
            dirs.push(h.join(".local/share/fonts"));
            dirs.push(h.join(".fonts"));
        }
        dirs.push(PathBuf::from("/usr/local/share/fonts"));
        dirs.push(PathBuf::from("/usr/share/fonts"));
    }
    dirs
}

fn collect_font_files(root: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_font_files(&path, depth - 1, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let lower = ext.to_ascii_lowercase();
            if matches!(lower.as_str(), "ttf" | "otf" | "ttc") {
                out.push(path);
            }
        }
    }
}

fn normalize_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

fn find_by_candidates(indexed: &[(String, PathBuf)], candidates: &[&str]) -> Option<FontFace> {
    for cand in candidates {
        let needle: String = cand
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        if let Some((_, p)) = indexed.iter().find(|(s, _)| s == &needle) {
            return Some(FontFace {
                path: p.clone(),
                index: 0,
            });
        }
    }
    None
}

struct CuratedMono {
    name: &'static str,
    weights: &'static [(&'static str, &'static [&'static str])],
    italic: &'static [&'static str],
}

const CURATED_MONO: &[CuratedMono] = &[
    CuratedMono {
        name: "Menlo",
        weights: &[("Regular", &["Menlo"])],
        italic: &[],
    },
    CuratedMono {
        name: "SF Mono",
        weights: &[
            (
                "Regular",
                &["SFNSMono", "SFMono-Regular", "SF-Mono-Regular"],
            ),
            ("Light", &["SFMono-Light", "SF-Mono-Light"]),
            ("Medium", &["SFMono-Medium", "SF-Mono-Medium"]),
            ("SemiBold", &["SFMono-Semibold", "SF-Mono-Semibold"]),
        ],
        italic: &[
            "SFNSMonoItalic",
            "SFMono-RegularItalic",
            "SF-Mono-RegularItalic",
        ],
    },
    CuratedMono {
        name: "Monaco",
        weights: &[("Regular", &["Monaco"])],
        italic: &[],
    },
    CuratedMono {
        name: "Consolas",
        weights: &[("Regular", &["consola", "Consolas"])],
        italic: &["consolai", "Consolas-Italic"],
    },
    CuratedMono {
        name: "Cascadia Code",
        weights: &[
            ("Regular", &["CascadiaCode", "CascadiaCode-Regular"]),
            ("Light", &["CascadiaCode-Light"]),
            ("SemiBold", &["CascadiaCode-SemiBold"]),
        ],
        italic: &["CascadiaCodeItalic", "CascadiaCode-Italic"],
    },
    CuratedMono {
        name: "Cascadia Mono",
        weights: &[("Regular", &["CascadiaMono", "CascadiaMono-Regular"])],
        italic: &["CascadiaMonoItalic", "CascadiaMono-Italic"],
    },
    CuratedMono {
        name: "JetBrains Mono",
        weights: &[
            (
                "Regular",
                &[
                    "JetBrainsMono-Regular",
                    "JetBrainsMonoNL-Regular",
                    "JetBrainsMonoNerdFont-Regular",
                    "JetBrainsMonoNerdFontMono-Regular",
                ],
            ),
            ("Light", &["JetBrainsMono-Light", "JetBrainsMonoNL-Light"]),
            (
                "Medium",
                &["JetBrainsMono-Medium", "JetBrainsMonoNL-Medium"],
            ),
            (
                "SemiBold",
                &["JetBrainsMono-SemiBold", "JetBrainsMonoNL-SemiBold"],
            ),
        ],
        italic: &[
            "JetBrainsMono-Italic",
            "JetBrainsMonoNL-Italic",
            "JetBrainsMonoNerdFont-Italic",
        ],
    },
    CuratedMono {
        name: "Fira Code",
        weights: &[
            (
                "Regular",
                &[
                    "FiraCode-Regular",
                    "FiraCodeNerdFont-Regular",
                    "FiraCodeNerdFontMono-Regular",
                ],
            ),
            ("Light", &["FiraCode-Light"]),
            ("Retina", &["FiraCode-Retina"]),
            ("Medium", &["FiraCode-Medium"]),
            ("SemiBold", &["FiraCode-SemiBold"]),
        ],
        italic: &[],
    },
    CuratedMono {
        name: "Source Code Pro",
        weights: &[
            ("Regular", &["SourceCodePro-Regular"]),
            ("Light", &["SourceCodePro-Light"]),
            ("Medium", &["SourceCodePro-Medium"]),
            (
                "SemiBold",
                &["SourceCodePro-Semibold", "SourceCodePro-SemiBold"],
            ),
        ],
        italic: &["SourceCodePro-It", "SourceCodePro-Italic"],
    },
    CuratedMono {
        name: "IBM Plex Mono",
        weights: &[
            ("Regular", &["IBMPlexMono-Regular"]),
            ("Light", &["IBMPlexMono-Light"]),
            ("Medium", &["IBMPlexMono-Medium"]),
            ("SemiBold", &["IBMPlexMono-SemiBold"]),
        ],
        italic: &["IBMPlexMono-Italic"],
    },
    CuratedMono {
        name: "Geist Mono",
        weights: &[
            ("Regular", &["GeistMono-Regular"]),
            ("Light", &["GeistMono-Light"]),
            ("Medium", &["GeistMono-Medium"]),
            ("SemiBold", &["GeistMono-SemiBold"]),
        ],
        italic: &[],
    },
    CuratedMono {
        name: "Hack",
        weights: &[("Regular", &["Hack-Regular", "HackNerdFont-Regular"])],
        italic: &["Hack-Italic", "HackNerdFont-Italic"],
    },
    CuratedMono {
        name: "Iosevka",
        weights: &[
            ("Regular", &["Iosevka-Regular", "IosevkaNerdFont-Regular"]),
            ("Medium", &["Iosevka-Medium"]),
            ("SemiBold", &["Iosevka-SemiBold"]),
        ],
        italic: &["Iosevka-Italic"],
    },
    CuratedMono {
        name: "Inconsolata",
        weights: &[("Regular", &["Inconsolata-Regular", "Inconsolata"])],
        italic: &[],
    },
    CuratedMono {
        name: "Roboto Mono",
        weights: &[
            ("Regular", &["RobotoMono-Regular"]),
            ("Medium", &["RobotoMono-Medium"]),
        ],
        italic: &["RobotoMono-Italic"],
    },
    CuratedMono {
        name: "MesloLGS NF",
        weights: &[("Regular", &["MesloLGSNF-Regular", "MesloLGS NF Regular"])],
        italic: &["MesloLGSNF-Italic", "MesloLGS NF Italic"],
    },
    CuratedMono {
        name: "Ubuntu Mono",
        weights: &[("Regular", &["UbuntuMono-R", "UbuntuMono-Regular"])],
        italic: &["UbuntuMono-RI", "UbuntuMono-Italic"],
    },
    CuratedMono {
        name: "Victor Mono",
        weights: &[
            ("Regular", &["VictorMono-Regular"]),
            ("Medium", &["VictorMono-Medium"]),
        ],
        italic: &["VictorMono-Italic"],
    },
    CuratedMono {
        name: "Berkeley Mono",
        weights: &[("Regular", &["BerkeleyMono-Regular", "TX-02-Regular"])],
        italic: &["BerkeleyMono-Italic"],
    },
    CuratedMono {
        name: "DejaVu Sans Mono",
        weights: &[("Regular", &["DejaVuSansMono"])],
        italic: &["DejaVuSansMono-Oblique"],
    },
    CuratedMono {
        name: "Liberation Mono",
        weights: &[("Regular", &["LiberationMono-Regular"])],
        italic: &["LiberationMono-Italic"],
    },
    CuratedMono {
        name: "Noto Sans Mono",
        weights: &[("Regular", &["NotoSansMono-Regular"])],
        italic: &[],
    },
    CuratedMono {
        name: "Droid Sans Mono",
        weights: &[("Regular", &["DroidSansMono"])],
        italic: &[],
    },
    CuratedMono {
        name: "Andale Mono",
        weights: &[("Regular", &["AndaleMono", "andalemo"])],
        italic: &[],
    },
    CuratedMono {
        name: "Courier New",
        weights: &[("Regular", &["CourierNew", "cour"])],
        italic: &["CourierNewItalic", "couri"],
    },
];

const CURATED_UI: &[(&str, &[&str])] = &[
    ("SF Pro", &["SFNS"]),
    ("Segoe UI", &["segoeui"]),
    ("Helvetica Neue", &["HelveticaNeue"]),
    ("Helvetica", &["Helvetica"]),
    ("Avenir Next", &["AvenirNext"]),
    ("Inter", &["Inter-Regular", "Inter"]),
    ("Roboto", &["Roboto-Regular"]),
    ("Ubuntu", &["Ubuntu-R", "Ubuntu-Regular"]),
    ("Noto Sans", &["NotoSans-Regular"]),
    ("Liberation Sans", &["LiberationSans-Regular"]),
    ("DejaVu Sans", &["DejaVuSans"]),
    ("Arial", &["Arial", "arial"]),
];

fn default_mono_paths() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    let list: &[&str] = &[
        "/System/Library/Fonts/Menlo.ttc",
        "/System/Library/Fonts/Monaco.ttf",
        "/System/Library/Fonts/Supplemental/Courier New.ttf",
    ];
    #[cfg(target_os = "windows")]
    let list: &[&str] = &[
        "C:\\Windows\\Fonts\\consola.ttf",
        "C:\\Windows\\Fonts\\cour.ttf",
    ];
    #[cfg(all(unix, not(target_os = "macos")))]
    let list: &[&str] = &[
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
    ];
    // Load only the single best system font per role so multi-MB collections
    // (e.g. macOS SFNS.ttf + Helvetica.ttc, or 3 Linux families) are not
    // duplicated into FontDefinitions and ab_glyph simultaneously.
    list.iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
        .into_iter()
        .collect()
}

fn default_ui_paths() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    let list: &[&str] = &[
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
    ];
    #[cfg(target_os = "windows")]
    let list: &[&str] = &["C:\\Windows\\Fonts\\segoeui.ttf"];
    #[cfg(all(unix, not(target_os = "macos")))]
    let list: &[&str] = &[
        "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    list.iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
        .into_iter()
        .collect()
}

fn default_bold_paths() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    let list: &[&str] = &["/System/Library/Fonts/Supplemental/Arial Bold.ttf"];
    #[cfg(target_os = "windows")]
    let list: &[&str] = &["C:\\Windows\\Fonts\\segoeuib.ttf"];
    #[cfg(all(unix, not(target_os = "macos")))]
    let list: &[&str] = &[
        "/usr/share/fonts/truetype/ubuntu/Ubuntu-B.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    ];
    list.iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
        .into_iter()
        .collect()
}

fn discover_fonts() -> FontCatalog {
    let mut files = Vec::new();
    for dir in font_dirs() {
        collect_font_files(&dir, 4, &mut files);
    }
    let indexed: Vec<(String, PathBuf)> = files
        .iter()
        .map(|p| (normalize_stem(p), p.clone()))
        .collect();

    let mut used = std::collections::HashSet::new();
    let mut mono = Vec::new();
    for spec in CURATED_MONO {
        let mut weights = Vec::new();
        for (wname, cands) in spec.weights {
            if let Some(face) = find_by_candidates(&indexed, cands) {
                used.insert(face.path.clone());
                weights.push(((*wname).to_string(), face));
            }
        }
        if !weights.is_empty() {
            let italic = find_by_candidates(&indexed, spec.italic);
            mono.push(FontFamilyEntry {
                name: spec.name.to_string(),
                weights,
                italic,
            });
        }
    }

    // Pick up any additional user-installed monospace fonts cleanly.
    let mut extra = Vec::new();
    for (stem, path) in &indexed {
        if used.contains(path) {
            continue;
        }
        let raw_stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let looks_mono = [
            "mono",
            "code",
            "consol",
            "iosevka",
            "inconsolata",
            "meslo",
            "terminus",
        ]
        .iter()
        .any(|k| stem.contains(k));
        let skip_variant = [
            "bold",
            "italic",
            "oblique",
            "light",
            "thin",
            "black",
            "heavy",
            "extra",
            "semi",
            "condensed",
            "narrow",
            "emoji",
            "symbols",
            "braille",
            "arabic",
            "cjk",
        ]
        .iter()
        .any(|k| stem.contains(k));
        if looks_mono && !skip_variant {
            let clean = raw_stem
                .trim_end_matches("-Regular")
                .trim_end_matches("Regular")
                .trim_end_matches(['-', '_', ' '])
                .replace(['-', '_'], " ");
            if !clean.is_empty()
                && !mono.iter().any(|m| m.name.eq_ignore_ascii_case(&clean))
                && !extra
                    .iter()
                    .any(|(n, _): &(String, _)| n.eq_ignore_ascii_case(&clean))
            {
                extra.push((clean, path.clone()));
            }
        }
    }
    extra.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, path) in extra.into_iter().take(24) {
        mono.push(FontFamilyEntry {
            name,
            weights: vec![("Regular".to_string(), FontFace { path, index: 0 })],
            italic: None,
        });
    }

    let mut ui = Vec::new();
    for (name, cands) in CURATED_UI {
        if let Some(face) = find_by_candidates(&indexed, cands) {
            ui.push(FontFamilyEntry {
                name: (*name).to_string(),
                weights: vec![("Regular".to_string(), face)],
                italic: None,
            });
        }
    }

    FontCatalog {
        mono,
        ui,
        default_mono_paths: default_mono_paths(),
        default_ui_paths: default_ui_paths(),
        default_bold_paths: default_bold_paths(),
    }
}

pub fn weights_for_editor_font(settings: &FontSettings) -> Vec<String> {
    if settings.editor_font == DEFAULT_EDITOR_FONT || settings.editor_font == CUSTOM_FONT_LABEL {
        return vec!["Regular".to_string()];
    }
    catalog()
        .mono
        .iter()
        .find(|e| e.name == settings.editor_font)
        .map(|e| e.weights.iter().map(|(w, _)| w.clone()).collect())
        .unwrap_or_else(|| vec!["Regular".to_string()])
}

pub fn has_real_editor_italic(settings: &FontSettings) -> bool {
    if settings.editor_font == CUSTOM_FONT_LABEL {
        return false;
    }
    catalog()
        .mono
        .iter()
        .find(|e| e.name == settings.editor_font)
        .is_some_and(|e| e.italic.is_some())
}

type FontDataCache = Mutex<HashMap<(PathBuf, u32), Arc<egui::FontData>>>;

fn read_font_cached(path: &Path, index: u32) -> Option<Arc<egui::FontData>> {
    static CACHE: OnceLock<FontDataCache> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let cache_key = (path.to_path_buf(), index);
    if let Ok(guard) = cache.lock() {
        if let Some(data) = guard.get(&cache_key) {
            return Some(Arc::clone(data));
        }
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() > 64 * 1024 * 1024 {
        return None;
    }
    let mut data = egui::FontData::from_owned(bytes);
    data.index = index;
    let arc = Arc::new(data);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(cache_key, Arc::clone(&arc));
    }
    Some(arc)
}

fn insert_font(
    fonts: &mut egui::FontDefinitions,
    face: &FontFace,
    loaded: &mut Vec<(PathBuf, u32, String)>,
) -> Option<String> {
    if let Some((_, _, name)) = loaded
        .iter()
        .find(|(p, idx, _)| p == &face.path && *idx == face.index)
    {
        return Some(name.clone());
    }
    let data = read_font_cached(&face.path, face.index)?;
    let key = format!("file:{}#{}", face.path.display(), face.index);
    fonts.font_data.insert(key.clone(), data);
    loaded.push((face.path.clone(), face.index, key.clone()));
    Some(key)
}

fn push_unique(target: &mut Vec<String>, names: &[String]) {
    for n in names {
        if !target.contains(n) {
            target.push(n.clone());
        }
    }
}

/// Register codicon, seti, and the selected editor/UI/terminal fonts into egui.
pub fn install(ctx: &egui::Context, settings: &FontSettings) {
    let cat = catalog();
    let mut fonts = egui::FontDefinitions::default();
    let mut loaded = Vec::new();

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

    let default_mono: Vec<String> = cat
        .default_mono_paths
        .iter()
        .filter_map(|p| {
            insert_font(
                &mut fonts,
                &FontFace {
                    path: p.clone(),
                    index: 0,
                },
                &mut loaded,
            )
        })
        .collect();
    let default_ui: Vec<String> = cat
        .default_ui_paths
        .iter()
        .filter_map(|p| {
            insert_font(
                &mut fonts,
                &FontFace {
                    path: p.clone(),
                    index: 0,
                },
                &mut loaded,
            )
        })
        .collect();
    let default_bold: Vec<String> = cat
        .default_bold_paths
        .iter()
        .filter_map(|p| {
            insert_font(
                &mut fonts,
                &FontFace {
                    path: p.clone(),
                    index: 0,
                },
                &mut loaded,
            )
        })
        .collect();

    // Editor monospace family (also bound to FontFamily::Monospace).
    let mut editor_primary: Vec<String> = Vec::new();
    let mut editor_italic_primary: Vec<String> = Vec::new();
    if settings.editor_font == CUSTOM_FONT_LABEL {
        if let Some(path) = &settings.editor_font_custom_path {
            if let Some(name) = insert_font(
                &mut fonts,
                &FontFace {
                    path: path.clone(),
                    index: 0,
                },
                &mut loaded,
            ) {
                editor_primary.push(name);
            }
        }
    } else if settings.editor_font != DEFAULT_EDITOR_FONT {
        if let Some(entry) = cat.mono.iter().find(|e| e.name == settings.editor_font) {
            let face = entry.face_for_weight(&settings.editor_weight);
            if let Some(name) = insert_font(&mut fonts, face, &mut loaded) {
                editor_primary.push(name);
            }
            if let Some(it) = &entry.italic {
                if let Some(name) = insert_font(&mut fonts, it, &mut loaded) {
                    editor_italic_primary.push(name);
                }
            }
        }
    }

    let mut mono_chain = Vec::new();
    push_unique(&mut mono_chain, &editor_primary);
    push_unique(&mut mono_chain, &default_mono);
    if let Some(egui_mono) = fonts.families.get(&egui::FontFamily::Monospace) {
        push_unique(&mut mono_chain, egui_mono);
    }
    fonts
        .families
        .insert(egui::FontFamily::Monospace, mono_chain.clone());

    let mut italic_chain = Vec::new();
    push_unique(&mut italic_chain, &editor_italic_primary);
    push_unique(&mut italic_chain, &mono_chain);
    fonts
        .families
        .insert(egui::FontFamily::Name("editor-italic".into()), italic_chain);

    // Terminal monospace family.
    let mut term_chain = Vec::new();
    if settings.terminal_font != SAME_AS_EDITOR {
        if let Some(entry) = cat.mono.iter().find(|e| e.name == settings.terminal_font) {
            if let Some(name) =
                insert_font(&mut fonts, entry.face_for_weight("Regular"), &mut loaded)
            {
                term_chain.push(name);
            }
        }
    }
    push_unique(&mut term_chain, &mono_chain);
    fonts
        .families
        .insert(egui::FontFamily::Name("terminal-mono".into()), term_chain);

    // UI proportional family.
    let mut ui_primary = Vec::new();
    if settings.ui_font != DEFAULT_UI_FONT {
        if let Some(entry) = cat.ui.iter().find(|e| e.name == settings.ui_font) {
            if let Some(name) =
                insert_font(&mut fonts, entry.face_for_weight("Regular"), &mut loaded)
            {
                ui_primary.push(name);
            }
        }
    }
    let mut prop_chain = Vec::new();
    push_unique(&mut prop_chain, &ui_primary);
    push_unique(&mut prop_chain, &default_ui);
    if let Some(egui_prop) = fonts.families.get(&egui::FontFamily::Proportional) {
        push_unique(&mut prop_chain, egui_prop);
    }
    fonts
        .families
        .insert(egui::FontFamily::Proportional, prop_chain.clone());

    // `bold` and `scm-bold` must always resolve: egui panics on undefined families.
    let mut bold_chain = Vec::new();
    push_unique(&mut bold_chain, &default_bold);
    push_unique(&mut bold_chain, &prop_chain);
    let mut scm_bold = bold_chain.clone();
    if let (Some(first), Some(regular)) = (scm_bold.first(), default_ui.first()) {
        if scm_bold.len() > 1 && fonts.font_data[first].font == fonts.font_data[regular].font {
            scm_bold.remove(0);
        }
    }
    fonts
        .families
        .insert(egui::FontFamily::Name("scm-bold".into()), scm_bold);
    fonts
        .families
        .insert(egui::FontFamily::Name("bold".into()), bold_chain);

    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_clamp_and_resolve_comment_italics() {
        let mut s = FontSettings {
            line_height: 5.0,
            letter_spacing: -9.0,
            comment_italics: CommentItalics::On,
            ..Default::default()
        };
        s.clamp();
        assert_eq!(s.line_height, 2.2);
        assert_eq!(s.letter_spacing, -1.0);
        assert!(s.comment_italics.resolve(false));
        assert!(!CommentItalics::Off.resolve(true));
        assert!(CommentItalics::Theme.resolve(true));
        assert!(!CommentItalics::Theme.resolve(false));
    }

    #[test]
    fn default_line_height_matches_vscode() {
        let lh = default_line_height();
        if cfg!(target_os = "macos") {
            assert_eq!(lh, 1.5);
        } else {
            assert_eq!(lh, 1.35);
        }
    }
}
