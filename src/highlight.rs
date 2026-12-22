//! Syntax highlighting: a small hand-written tokenizer plus an egui
//! [`LayoutJob`] builder. No tree-sitter, no WASM, no JavaScript — one
//! scanner per line family that is fast enough for interactive typing.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui;
use eframe::egui::text::{LayoutJob, TextFormat};

use crate::languages::Language;
use crate::theme::Theme;

/// Maximum document size (bytes) that receives full per-token syntax sections.
/// Above this threshold, the editor falls back to a single-section plain layout
/// so multi-megabyte logs or minified bundles never stall or exhaust memory.
const MAX_HIGHLIGHT_BYTES: usize = 512 * 1024;

/// Cap the `Galley::{num_vertices, num_indices}` reserve hint on newly laid-out
/// editor galleys so `epaint::Tessellator::tessellate_text` does not reserve
/// tens of megabytes for off-screen lines that get culled immediately on Frame 1.
const MAX_TESSELLATE_VERTICES_HINT: usize = 24_000;
const MAX_TESSELLATE_INDICES_HINT: usize = 36_000;

/// Keep the current editor's laid-out `Arc<egui::Galley>`. Laying out directly
/// through `epaint::text::layout` bypasses `epaint`'s internal `GalleyCache`,
/// eliminating per-frame `LayoutJob` hashing/cloning, per-paragraph child
/// galleys, and duplicate cache retention across tab switches.
#[derive(Default)]
pub struct HighlightCache(Option<CachedGalley>);

struct CachedGalley {
    language: Language,
    theme: Theme,
    font_size_bits: u32,
    dpi_bits: u32,
    text_len: usize,
    text_hash: u64,
    galley: Arc<egui::Galley>,
}

fn fast_text_hash(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for chunk in text.as_bytes().chunks(8) {
        let mut word = 0u64;
        for &b in chunk {
            word = (word << 8) | b as u64;
        }
        h ^= word;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h ^ (text.len() as u64)
}

impl HighlightCache {
    pub fn layout(
        &mut self,
        ui: &egui::Ui,
        text: &str,
        language: Language,
        theme: &Theme,
        font_size: f32,
    ) -> Arc<egui::Galley> {
        let font_size_bits = font_size.to_bits();
        let dpi_bits = ui.ctx().pixels_per_point().to_bits();
        let text_len = text.len();
        let text_hash = fast_text_hash(text);

        let hit = self.0.as_ref().is_some_and(|cached| {
            cached.language == language
                && cached.font_size_bits == font_size_bits
                && cached.dpi_bits == dpi_bits
                && cached.text_len == text_len
                && cached.text_hash == text_hash
                && cached.theme == *theme
                && cached.galley.job.text == text
        });
        if !hit {
            let mut job = layout_job(text, language, theme, font_size);
            job.text.shrink_to_fit();
            job.sections.shrink_to_fit();
            let mut galley = ui.fonts(|fonts| {
                let mut guard = fonts.lock();
                egui::epaint::text::layout(&mut guard.fonts, Arc::new(job))
            });
            // Reclaim Vec doubling slack from per-row glyph and mesh buffers.
            galley.rows.shrink_to_fit();
            for placed in &mut galley.rows {
                if let Some(row) = Arc::get_mut(&mut placed.row) {
                    row.glyphs.shrink_to_fit();
                    row.visuals.mesh.vertices.shrink_to_fit();
                    row.visuals.mesh.indices.shrink_to_fit();
                }
            }
            if galley.num_vertices > MAX_TESSELLATE_VERTICES_HINT {
                galley.num_vertices = MAX_TESSELLATE_VERTICES_HINT;
            }
            if galley.num_indices > MAX_TESSELLATE_INDICES_HINT {
                galley.num_indices = MAX_TESSELLATE_INDICES_HINT;
            }
            self.0 = Some(CachedGalley {
                language,
                theme: theme.clone(),
                font_size_bits,
                dpi_bits,
                text_len,
                text_hash,
                galley: Arc::new(galley),
            });
        }
        Arc::clone(&self.0.as_ref().expect("just populated").galley)
    }
}

/// Token classes produced by the scanner.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    Keyword,
    Type,
    Str,
    Comment,
    Number,
    Macro,
    Annotation,
    Punct,
    Ident,
    Whitespace,
}

/// Scan one line, returning (token, byte-range) pairs that tile the line.
/// `in_block` carries multi-line block-comment state across lines.
pub fn tokenize_line(
    line: &str,
    lang: Language,
    in_block: &mut Option<String>,
) -> Vec<(Tok, Range<usize>)> {
    let mut out = Vec::new();
    tokenize_line_into(line, lang, in_block, &mut out);
    out
}

fn tokenize_line_into(
    line: &str,
    lang: Language,
    in_block: &mut Option<String>,
    out: &mut Vec<(Tok, Range<usize>)>,
) {
    out.clear();
    let bytes = line.as_bytes();
    let mut i = 0usize;

    // Continuation of a block comment started on an earlier line.
    if let Some(close) = in_block.as_deref() {
        if let Some(end) = line.find(close) {
            let e = end + close.len();
            out.push((Tok::Comment, 0..e));
            i = e;
            *in_block = None;
        } else {
            out.push((Tok::Comment, 0..line.len()));
            return;
        }
    }

    // Line comment starter at this position?
    let is_line_comment = |s: &str| lang.line_comments().iter().any(|p| s.starts_with(p));

    if i == 0 {
        if lang == Language::Markdown {
            let t = line.trim_start();
            if t.starts_with('#') {
                out.push((Tok::Keyword, 0..line.len()));
                return;
            }
        }
        if let Some((start, end)) = line_key(line, lang) {
            if start > 0 {
                out.push((Tok::Whitespace, 0..start));
            }
            out.push((Tok::Keyword, start..end));
            i = end;
        }
    }

    while i < bytes.len() {
        let rest = &line[i..];

        // Block openers first: Lua's `--[[` also starts with its `--`.
        let block_opens = lang
            .block_comment()
            .is_some_and(|(open, _)| rest.starts_with(open));
        if !block_opens && is_line_comment(rest) {
            out.push((Tok::Comment, i..line.len()));
            break;
        }
        if let Some((open, close)) = lang.block_comment() {
            if rest.starts_with(open) {
                let after = i + open.len();
                if let Some(end) = line[after..].find(close) {
                    let e = after + end + close.len();
                    out.push((Tok::Comment, i..e));
                    i = e;
                    continue;
                }
                out.push((Tok::Comment, i..line.len()));
                *in_block = Some(close.to_string());
                break;
            }
        }

        let c = rest.chars().next().unwrap();
        let clen = c.len_utf8();

        // Rust lifetimes and loop labels (`'a`, `'outer:`) are not chars.
        if c == '\'' && lang == Language::Rust {
            if let Some(end) = rust_lifetime(rest) {
                out.push((Tok::Keyword, i..i + end));
                i += end;
                continue;
            }
        }

        // Strings.
        let prev_word = line[..i]
            .chars()
            .next_back()
            .is_some_and(|p| p.is_alphanumeric());
        let is_quote = match lang {
            Language::Plain => false,
            Language::Markdown => c == '`',
            // An apostrophe inside prose (`don't`) is not a string.
            _ if c == '\'' && prev_word && prose_apostrophes(lang) => false,
            _ => matches!(c, '"' | '\'' | '`'),
        };
        if is_quote {
            let mut j = i + clen;
            let mut closed = false;
            let mut chars = line[i..].char_indices().skip(1);
            while let Some((off, ch)) = chars.next() {
                if ch == '\\' {
                    chars.next(); // skip escaped char without scanning the rest of the line
                    continue;
                }
                if ch == c {
                    j = i + off + ch.len_utf8();
                    closed = true;
                    break;
                }
            }
            if !closed {
                j = line.len();
            }
            out.push((Tok::Str, i..j));
            i = j;
            continue;
        }

        // Numbers.
        if c.is_ascii_digit() {
            let mut j = i;
            while j < bytes.len() {
                let ch = bytes[j] as char;
                if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
                    j += 1;
                } else {
                    break;
                }
            }
            out.push((Tok::Number, i..j));
            i = j;
            continue;
        }

        // Identifiers / keywords / types / macros / annotations.
        if c.is_alphabetic() || c == '_' || c == '#' || c == '@' || c == '$' {
            let dashes =
                lang.is_markup() || matches!(lang, Language::Css | Language::Scss | Language::Less);
            let mut j = i;
            while j < bytes.len() {
                let ch2 = line[j..].chars().next().unwrap();
                if ch2.is_alphanumeric()
                    || matches!(ch2, '_' | '#' | '@' | '$')
                    || (dashes && j > i && matches!(ch2, '-' | ':' | '.'))
                {
                    j += ch2.len_utf8();
                } else {
                    break;
                }
            }
            // Markup names never end in punctuation (`a:` in `<a:b>` is fine,
            // `href.` at a sentence end is not part of the word).
            while dashes && j > i + 1 && matches!(bytes[j - 1], b'-' | b':' | b'.') {
                j -= 1;
            }
            let word = &line[i..j];
            let mut kind = classify_word(word, lang);
            if lang.is_markup() {
                let before = line[..i].trim_end_matches('/');
                if before.ends_with('<') {
                    kind = Tok::Keyword;
                } else if line[j..].starts_with('=') {
                    kind = Tok::Type;
                }
            }
            // Rust macro call: `name!`
            if kind == Tok::Ident && lang == Language::Rust && line[j..].starts_with('!') {
                out.push((Tok::Macro, i..j + 1));
                i = j + 1;
                continue;
            }
            out.push((kind, i..j));
            i = j;
            continue;
        }

        if c.is_whitespace() {
            let mut j = i + clen;
            while j < bytes.len() {
                let ch2 = line[j..].chars().next().unwrap();
                if ch2.is_whitespace() {
                    j += ch2.len_utf8();
                } else {
                    break;
                }
            }
            out.push((Tok::Whitespace, i..j));
            i = j;
            continue;
        }

        out.push((Tok::Punct, i..i + clen));
        i += clen;
    }
}

/// Formats where single quotes mostly appear as apostrophes in prose.
fn prose_apostrophes(lang: Language) -> bool {
    lang.is_markup()
        || matches!(
            lang,
            Language::Properties
                | Language::Yaml
                | Language::Dockerfile
                | Language::Makefile
                | Language::Shell
                | Language::CMake
                | Language::Toml
        )
}

/// Byte length of a Rust lifetime or label at the start of `rest`, if the
/// quote does not open a char literal (`'a'`, `'\n'`).
fn rust_lifetime(rest: &str) -> Option<usize> {
    let mut chars = rest.char_indices().skip(1);
    let (_, first) = chars.next()?;
    if !(first.is_alphabetic() || first == '_') {
        return None;
    }
    let mut end = 1 + first.len_utf8();
    for (offset, ch) in chars {
        if ch.is_alphanumeric() || ch == '_' {
            end = offset + ch.len_utf8();
        } else if ch == '\'' {
            return None;
        } else {
            break;
        }
    }
    Some(end)
}

/// The key at the start of a key/value line: `key:` (YAML, Makefile
/// targets, CSS properties) or `KEY=` (.env, .properties, TOML, Makefile
/// variables). Returns its byte range.
fn line_key(line: &str, lang: Language) -> Option<(usize, usize)> {
    let css = matches!(lang, Language::Css | Language::Scss | Language::Less);
    if !lang.has_line_keys() && !css {
        return None;
    }
    let mut start = line.len() - line.trim_start().len();
    if lang == Language::Yaml {
        while line[start..].starts_with("- ") {
            start += 2;
            start += line[start..].len() - line[start..].trim_start().len();
        }
    }
    if lang == Language::Properties && line[start..].starts_with("export ") {
        start += "export ".len();
    }
    let bytes = line.as_bytes();
    let mut end = start;
    while end < bytes.len() {
        let b = bytes[end];
        let ok = b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'_' | b'-' | b'.' | b'/' | b'$' | b'(' | b')' | b'%' | b'*'
            )
            || (b >= 0x80);
        if !ok {
            break;
        }
        end += 1;
    }
    while end > start && !line.is_char_boundary(end) {
        end -= 1;
    }
    if end == start {
        return None;
    }
    let after = line[end..].trim_start();
    let colon = after.starts_with(':')
        && (after.len() == 1
            || after[1..].starts_with([' ', '\t', '=', ':'])
            || lang == Language::Makefile);
    let equals = after.starts_with('=')
        || after.starts_with(":=")
        || after.starts_with("?=")
        || after.starts_with("+=");
    let hit = match lang {
        Language::Yaml => colon,
        Language::Properties | Language::Toml => equals || (lang == Language::Properties && colon),
        Language::Makefile => colon || equals,
        _ => colon && !line.contains('{') && !line.trim_start().starts_with('&'),
    };
    hit.then_some((start, end))
}

fn classify_word(word: &str, lang: Language) -> Tok {
    if word.starts_with('#') || word.starts_with('@') {
        return Tok::Annotation;
    }
    let hit = if lang.keywords_case_insensitive() {
        let lower = word.to_ascii_lowercase();
        lang.keywords().iter().any(|k| *k == lower)
    } else {
        lang.keywords().contains(&word)
    };
    if hit {
        return Tok::Keyword;
    }
    // Capitalized identifiers read as types; SCREAMING as constants.
    if word.chars().next().is_some_and(|c| c.is_uppercase()) {
        return Tok::Type;
    }
    Tok::Ident
}

/// Extract outline symbols (label, 1-based line) for the sidebar Outline
/// view and breadcrumbs. Deliberately simple line-pattern matching.
pub fn symbols(text: &str, lang: Language) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let t = raw.trim();
        let label = match lang {
            Language::Rust => rust_symbol(t),
            Language::Python if t.starts_with("def ") || t.starts_with("class ") => {
                let rest = t.trim_start_matches("def ").trim_start_matches("class ");
                Some(format!(
                    "{} {}",
                    if t.starts_with("def") { "fn" } else { "class" },
                    first_word(rest)
                ))
            }
            Language::Go => go_symbol(t),
            Language::JavaScript
            | Language::TypeScript
            | Language::Vue
            | Language::Svelte
            | Language::Astro => decl_symbol(
                t,
                &[
                    "function",
                    "class",
                    "interface",
                    "enum",
                    "type",
                    "namespace",
                ],
            )
            .or_else(|| js_const_function(t)),
            Language::Php | Language::Blade => {
                decl_symbol(t, &["function", "class", "interface", "trait", "enum"])
            }
            Language::Kotlin => decl_symbol(
                t,
                &[
                    "fun",
                    "class",
                    "interface",
                    "object",
                    "enum class",
                    "typealias",
                ],
            ),
            Language::Java | Language::CSharp | Language::Dart | Language::Groovy => decl_symbol(
                t,
                &[
                    "class",
                    "interface",
                    "enum",
                    "record",
                    "mixin",
                    "extension",
                    "struct",
                    "def",
                ],
            )
            .or_else(|| c_like_method(t)),
            Language::Swift => decl_symbol(
                t,
                &["func", "class", "struct", "enum", "protocol", "extension"],
            ),
            Language::Ruby => decl_symbol(t, &["def", "class", "module"]),
            Language::Lua => decl_symbol(t, &["function"]),
            Language::Proto => decl_symbol(t, &["message", "service", "enum", "rpc"]),
            Language::GraphQl => decl_symbol(
                t,
                &[
                    "type",
                    "interface",
                    "enum",
                    "input",
                    "union",
                    "scalar",
                    "query",
                    "mutation",
                ],
            ),
            Language::Hcl => decl_symbol(t, &["resource", "data", "module", "variable", "output"])
                .map(|label| label.replace('"', "")),
            Language::Makefile => line_key(raw, lang)
                .filter(|_| !raw.starts_with([' ', '\t']) && t.contains(':') && !t.contains('='))
                .map(|(start, end)| format!("target {}", &raw[start..end])),
            Language::Dockerfile => t
                .strip_prefix("FROM ")
                .map(|rest| format!("stage {}", rest.trim())),
            Language::Markdown if t.starts_with('#') => {
                Some(t.trim_start_matches('#').trim().to_string())
            }
            _ => None,
        };
        if let Some(label) = label {
            out.push((truncate_label(&label), i + 1));
        }
    }
    out
}

/// Declaration modifiers skipped before the declaration keyword.
const MODIFIERS: &[&str] = &[
    "export",
    "default",
    "public",
    "private",
    "protected",
    "internal",
    "static",
    "final",
    "abstract",
    "async",
    "override",
    "open",
    "data",
    "sealed",
    "suspend",
    "inline",
    "local",
    "declare",
    "readonly",
    "virtual",
    "partial",
    "const",
    "external",
    "factory",
    "operator",
    "inner",
    "value",
    "annotation",
    "lateinit",
    "tailrec",
    "infix",
    "synchronized",
    "native",
    "@objc",
    "mutating",
    "fileprivate",
    "unsafe",
    "extern",
    "pub",
];

fn strip_modifiers(mut t: &str) -> &str {
    loop {
        let before = t;
        for m in MODIFIERS {
            if let Some(rest) = t.strip_prefix(m) {
                if rest.starts_with(' ') {
                    t = rest.trim_start();
                }
            }
        }
        if before == t {
            return t;
        }
    }
}

/// `kind name` for lines like `export default class Foo` or `fun bar(`.
fn decl_symbol(t: &str, kinds: &[&str]) -> Option<String> {
    let t = strip_modifiers(t);
    for kind in kinds {
        if let Some(rest) = t.strip_prefix(kind).and_then(|r| r.strip_prefix(' ')) {
            let rest = rest.trim_start();
            // Kotlin extension functions and generics: `fun <T> List<T>.name(`.
            let rest = if rest.starts_with('<') {
                rest.split_once("> ").map(|(_, r)| r).unwrap_or(rest)
            } else {
                rest
            };
            let rest = rest
                .rsplit_once('.')
                .filter(|(_, r)| r.contains('('))
                .map_or(rest, |(_, r)| r);
            let rest = rest.trim_start_matches(['&', '"', '\'']);
            let name = first_word(rest.trim_start_matches('$'));
            if !name.is_empty() {
                return Some(format!(
                    "{} {name}",
                    kind.rsplit(' ').next().unwrap_or(kind)
                ));
            }
        }
    }
    None
}

/// `const name = (…) =>` and `const name = function`.
fn js_const_function(t: &str) -> Option<String> {
    let t = t.strip_prefix("export ").unwrap_or(t).trim_start();
    let rest = ["const ", "let ", "var "]
        .iter()
        .find_map(|kw| t.strip_prefix(kw))?;
    let (name, value) = rest.split_once('=')?;
    let value = value.trim_start();
    let is_fn = value.starts_with("function")
        || value.starts_with("async")
        || value.contains("=>") && (value.starts_with('(') || value.starts_with(first_word(value)));
    let name = first_word(name.trim());
    (is_fn && !name.is_empty()).then(|| format!("function {name}"))
}

/// Methods in C-like languages: `public List<Foo> name(Args) {`.
fn c_like_method(t: &str) -> Option<String> {
    let t = strip_modifiers(t);
    if !(t.ends_with('{') || t.ends_with(") {") || t.ends_with("=>")) {
        return None;
    }
    let head = t.split('(').next()?;
    let first = first_word(head);
    if matches!(
        first,
        "if" | "for"
            | "while"
            | "switch"
            | "catch"
            | "return"
            | "else"
            | "new"
            | "try"
            | "do"
            | "synchronized"
            | "using"
            | "foreach"
            | "when"
            | "lock"
            | "throw"
    ) || !t.contains('(')
        || head.contains('=')
        || head.split_whitespace().count() < 2
    {
        return None;
    }
    let name = head.split_whitespace().last()?;
    let name = first_word(name);
    (!name.is_empty()).then(|| format!("method {name}"))
}

/// Go functions, methods (`func (r *T) Name(`) and types.
fn go_symbol(t: &str) -> Option<String> {
    if let Some(rest) = t.strip_prefix("func ") {
        let rest = if rest.starts_with('(') {
            rest.split_once(')').map(|(_, r)| r.trim_start())?
        } else {
            rest
        };
        let name = first_word(rest);
        return (!name.is_empty()).then(|| format!("func {name}"));
    }
    let rest = t.strip_prefix("type ")?;
    let name = first_word(rest);
    (!name.is_empty()).then(|| format!("type {name}"))
}

fn rust_symbol(t: &str) -> Option<String> {
    for kw in [
        "pub async fn ",
        "async fn ",
        "pub fn ",
        "fn ",
        "pub struct ",
        "struct ",
        "pub enum ",
        "enum ",
        "pub trait ",
        "trait ",
        "pub const ",
        "const ",
    ] {
        if let Some(rest) = t.strip_prefix(kw) {
            let kind = kw
                .trim()
                .trim_start_matches("pub ")
                .trim_start_matches("async ")
                .trim();
            let name = first_word(rest.trim_start_matches("async "));
            return Some(format!("{kind} {name}"));
        }
    }
    if let Some(rest) = t.strip_prefix("impl ") {
        return Some(format!("impl {}", first_word(rest)));
    }
    None
}

fn first_word(s: &str) -> &str {
    let end = s
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    &s[..end]
}

fn truncate_label(s: &str) -> String {
    if s.chars().count() > 42 {
        format!("{}…", s.chars().take(41).collect::<String>())
    } else {
        s.to_string()
    }
}

/// Append text, extending the previous section when the format matches.
/// Plain identifiers, punctuation and whitespace share one format, so this
/// cuts the section count (and per-frame hashing) several times over.
fn append_merged(job: &mut LayoutJob, text: &str, format: TextFormat) {
    if let Some(last) = job.sections.last_mut() {
        if last.format == format && last.byte_range.end == job.text.len() {
            job.text.push_str(text);
            last.byte_range.end = job.text.len();
            return;
        }
    }
    job.append(text, 0.0, format);
}

/// Build a colored [`LayoutJob`] for the whole document.
pub fn layout_job(text: &str, lang: Language, theme: &Theme, font_size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let base = TextFormat {
        font_id: egui::FontId::monospace(font_size),
        color: theme.text,
        ..Default::default()
    };
    if text.len() > MAX_HIGHLIGHT_BYTES || lang == Language::Plain {
        job.append(text, 0.0, base);
        job.wrap.max_width = f32::INFINITY;
        return job;
    }

    job.text.reserve(text.len() + 64);
    job.sections.reserve((text.len() / 24).min(16_384));

    let fmt = |tok: Tok| {
        let mut f = base.clone();
        f.color = match tok {
            Tok::Keyword => theme.keyword,
            Tok::Type => theme.typ,
            Tok::Str => theme.string,
            Tok::Comment => theme.comment,
            Tok::Number => theme.number,
            Tok::Macro => theme.macro_color,
            Tok::Annotation => theme.accent,
            Tok::Punct | Tok::Ident | Tok::Whitespace => theme.text,
        };
        f.italics = tok == Tok::Comment && theme.comment_italics;
        f
    };

    let mut in_block: Option<String> = None;
    let mut tok_buf: Vec<(Tok, Range<usize>)> = Vec::with_capacity(32);
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        // Keep the original line (possibly empty) so row alignment is exact.
        let show = if line.is_empty() { " " } else { line };
        tokenize_line_into(line, lang, &mut in_block, &mut tok_buf);
        for (tok, range) in tok_buf.drain(..) {
            append_merged(&mut job, &show[range], fmt(tok));
        }
        if lines.peek().is_some() {
            append_merged(&mut job, "\n", base.clone());
        }
    }
    // Match egui's code-editor tab behavior expectations.
    job.wrap.max_width = f32::INFINITY;
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(line: &str, lang: Language) -> Vec<(Tok, String)> {
        let mut st = None;
        tokenize_line(line, lang, &mut st)
            .into_iter()
            .map(|(t, r)| (t, line[r].to_string()))
            .collect()
    }

    #[test]
    fn rust_keywords_types_and_macros() {
        let toks = kinds("let mut editor: String = vec![1]; // hi", Language::Rust);
        let get = |w: &str| toks.iter().find(|(_, s)| s == w).map(|(t, _)| *t);
        assert_eq!(get("let"), Some(Tok::Keyword));
        assert_eq!(get("mut"), Some(Tok::Keyword));
        assert_eq!(get("String"), Some(Tok::Type));
        assert_eq!(get("vec!"), Some(Tok::Macro));
        assert_eq!(get("1"), Some(Tok::Number));
        assert!(toks.iter().any(|(t, _)| *t == Tok::Comment));
    }

    #[test]
    fn strings_and_comments() {
        let toks = kinds(r#"let s = "hi"; # hello"#, Language::Python);
        assert!(toks.iter().any(|(t, _)| *t == Tok::Str));
        assert!(toks.iter().any(|(t, _)| *t == Tok::Comment));
    }

    #[test]
    fn block_comments_span_lines() {
        let mut st = None;
        let a = tokenize_line("/* start", Language::Rust, &mut st);
        assert!(st.is_some());
        assert!(a.iter().all(|(t, _)| *t == Tok::Comment));
        let b = tokenize_line("still comment */ let x = 1;", Language::Rust, &mut st);
        assert!(st.is_none());
        assert!(b.iter().any(|(t, _)| *t == Tok::Keyword));
    }
    #[test]
    #[ignore = "manual scanner benchmark; run with --ignored --nocapture --test-threads=1"]
    fn hardening_measure_minified_strings() {
        for entries in [1_000, 2_000, 4_000] {
            let text = format!("{{{}}}", vec![r#""key":"value""#; entries].join(","));
            let mut durations = Vec::new();
            for _ in 0..5 {
                let start = std::time::Instant::now();
                let tokens = tokenize_line(std::hint::black_box(&text), Language::Json, &mut None);
                std::hint::black_box(tokens);
                durations.push(start.elapsed().as_micros());
            }
            durations.sort_unstable();
            println!(
                "HARDENING_METRIC {}",
                serde_json::json!({"case":"minified_strings","entries":entries,"bytes":text.len(),"median_us":durations[2],"samples_us":durations})
            );
        }
    }
    #[test]
    fn perf_001_strings_preserve_escaped_unicode_and_unclosed_tail() {
        let line = r#""猫 \"hello\"" "second""#;
        let strings: Vec<_> = tokenize_line(line, Language::Json, &mut None)
            .into_iter()
            .filter(|(token, _)| *token == Tok::Str)
            .map(|(_, range)| &line[range])
            .collect();
        assert_eq!(strings, vec![r#""猫 \"hello\"""#, r#""second""#]);
        let tail = "\"unfinished\\";
        let tokens = tokenize_line(tail, Language::Json, &mut None);
        assert_eq!(tokens, vec![(Tok::Str, 0..tail.len())]);
    }

    #[test]
    fn rust_lifetimes_are_not_strings() {
        let k = kinds("fn f<'a>(x: &'a str) -> char { 'x' }", Language::Rust);
        assert!(k.contains(&(Tok::Keyword, "'a".into())));
        assert!(k.contains(&(Tok::Str, "'x'".into())));
        assert!(
            k.contains(&(Tok::Keyword, "str".into())) || k.contains(&(Tok::Ident, "str".into()))
        );
    }

    #[test]
    fn keys_tags_and_comments_for_config_and_markup() {
        assert_eq!(
            kinds("  image: nginx:1.25", Language::Yaml)[1],
            (Tok::Keyword, "image".into())
        );
        assert_eq!(
            kinds("- name: web", Language::Yaml)[1],
            (Tok::Keyword, "name".into())
        );
        assert_eq!(
            kinds("DB_HOST=localhost", Language::Properties)[0],
            (Tok::Keyword, "DB_HOST".into())
        );
        assert_eq!(
            kinds("build: deps", Language::Makefile)[0],
            (Tok::Keyword, "build".into())
        );
        assert_eq!(
            kinds("  color: red;", Language::Scss)[1],
            (Tok::Keyword, "color".into())
        );
        let html = kinds("<my-card v-if=\"ok\" />", Language::Vue);
        assert!(html.contains(&(Tok::Keyword, "my-card".into())));
        assert!(html.contains(&(Tok::Type, "v-if".into())));
        let lua = kinds("--[[ block ]] local x = 1 -- tail", Language::Lua);
        assert_eq!(lua[0], (Tok::Comment, "--[[ block ]]".into()));
        assert_eq!(lua.last().unwrap(), &(Tok::Comment, "-- tail".into()));
        let prose = kinds("# don't break", Language::Properties);
        assert_eq!(prose, vec![(Tok::Comment, "# don't break".into())]);
        let env = kinds("MSG=don't stop", Language::Properties);
        assert!(!env.iter().any(|(t, _)| *t == Tok::Str));
        assert_eq!(
            kinds("FROM node:20 AS build", Language::Dockerfile)[0],
            (Tok::Keyword, "FROM".into())
        );
    }

    #[test]
    fn outline_symbols_for_common_languages() {
        let labels = |text: &str, lang| -> Vec<String> {
            symbols(text, lang)
                .into_iter()
                .map(|(label, _)| label)
                .collect()
        };
        assert_eq!(
            labels(
                "func (s *Server) Start() error {\ntype Config struct {",
                Language::Go
            ),
            ["func Start", "type Config"]
        );
        assert_eq!(
            labels(
                "data class User(val id: Int)\nsuspend fun load() {",
                Language::Kotlin
            ),
            ["class User", "fun load"]
        );
        assert_eq!(
            labels(
                "public class App {\n    public static void main(String[] args) {",
                Language::Java
            ),
            ["class App", "method main"]
        );
        assert_eq!(labels("final class UserController extends Controller\n    public function index(Request $r)", Language::Php), ["class UserController", "function index"]);
        assert_eq!(
            labels(
                "export const load = async () => {\nexport default function Page() {",
                Language::TypeScript
            ),
            ["function load", "function Page"]
        );
        assert_eq!(
            labels("local function setup(opts)", Language::Lua),
            ["function setup"]
        );
    }

    #[test]
    fn highlight_cache_reuses_galley_and_caps_large_vertex_hints() {
        let ctx = egui::Context::default();
        let theme = crate::theme::ThemeKind::DarkModern.colors();
        let mut cache = HighlightCache::default();
        let sample = "/* block\n\ncomment */\nfn main() {\n    let x = 42;\n}\n";

        let mut g1 = None;
        let mut g2 = None;
        let mut g3 = None;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                g1 = Some(cache.layout(ui, sample, Language::Rust, &theme, 13.0));
                g2 = Some(cache.layout(ui, sample, Language::Rust, &theme, 13.0));
                g3 = Some(cache.layout(ui, "fn other() {}", Language::Rust, &theme, 13.0));
            });
        });
        assert!(Arc::ptr_eq(g1.as_ref().unwrap(), g2.as_ref().unwrap()));
        assert!(!Arc::ptr_eq(g1.as_ref().unwrap(), g3.as_ref().unwrap()));

        // Large file: vertex/index reserve hints are capped immediately on Frame 1
        // because layout bypasses epaint::GalleyCache.
        let big = "fn sample_line(arg: usize) -> usize { arg + 1 }\n".repeat(1_200);
        let mut capped_vertices = usize::MAX;
        let mut capped_indices = usize::MAX;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let g = cache.layout(ui, &big, Language::Rust, &theme, 13.0);
                capped_vertices = g.num_vertices;
                capped_indices = g.num_indices;
            });
        });
        assert!(capped_vertices <= MAX_TESSELLATE_VERTICES_HINT);
        assert!(capped_indices <= MAX_TESSELLATE_INDICES_HINT);
    }
}
