//! Position helpers. The editor addresses text by `char` index; LSP uses
//! zero-based lines and UTF-16 code unit columns.

use std::path::{Path, PathBuf};

/// Editor char index -> LSP (line, UTF-16 column).
pub fn char_to_lsp(text: &str, char_idx: usize) -> (u32, u32) {
    let (mut line, mut col) = (0u32, 0u32);
    for (i, ch) in text.chars().enumerate() {
        if i == char_idx {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 0;
        } else {
            col += ch.len_utf16() as u32;
        }
    }
    (line, col)
}

/// LSP (line, UTF-16 column) -> editor char index, clamped to the line end.
pub fn lsp_to_char(text: &str, line: u32, col16: u32) -> usize {
    let mut idx = 0usize;
    let mut cur_line = 0u32;
    let mut chars = text.chars().peekable();
    while cur_line < line {
        match chars.next() {
            Some('\n') => {
                cur_line += 1;
                idx += 1;
            }
            Some(_) => idx += 1,
            None => return idx,
        }
    }
    let mut units = 0u32;
    while let Some(&ch) = chars.peek() {
        if ch == '\n' || units >= col16 {
            break;
        }
        units += ch.len_utf16() as u32;
        idx += 1;
        chars.next();
    }
    idx
}

/// Byte offset of a char index (clamped to the end of the text).
pub fn char_to_byte(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(text.len())
}

/// Whether `ch` continues an identifier for completion purposes.
pub fn is_word_char(ch: char, dashes: bool) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$' || (dashes && ch == '-')
}

/// Start (char index) of the identifier that ends at `cursor`.
pub fn word_start(chars: &[char], cursor: usize, dashes: bool) -> usize {
    let mut start = cursor.min(chars.len());
    while start > 0 && is_word_char(chars[start - 1], dashes) {
        start -= 1;
    }
    start
}

/// Char range of the identifier around `idx`, if any.
pub fn word_at(chars: &[char], idx: usize, dashes: bool) -> Option<(usize, usize)> {
    let idx = idx.min(chars.len());
    let mut start = idx;
    while start > 0 && is_word_char(chars[start - 1], dashes) {
        start -= 1;
    }
    let mut end = idx;
    while end < chars.len() && is_word_char(chars[end], dashes) {
        end += 1;
    }
    (end > start).then_some((start, end))
}

/// `file://` URI for a path, percent-encoding everything outside the
/// unreserved set (servers compare URIs as strings).
pub fn path_to_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !raw.starts_with('/') {
        out.push('/');
    }
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~' | b':') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Inverse of [`path_to_uri`] for `file://` URIs.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                decoded.push(v);
                i += 3;
                continue;
            }
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    let s = String::from_utf8(decoded).ok()?;
    // `file:///C:/x` on Windows.
    let s = if s.len() > 2 && s.as_bytes()[0] == b'/' && s.as_bytes()[2] == b':' {
        s[1..].to_string()
    } else {
        s
    };
    Some(PathBuf::from(s))
}

/// Flatten LSP hover/documentation content (MarkupContent, MarkedString or
/// arrays of them) into plain text, keeping code blocks readable.
pub fn markup_to_text(value: &serde_json::Value) -> String {
    use serde_json::Value;
    let text = match value {
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .map(markup_to_text)
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        Value::Object(map) => map
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        _ => String::new(),
    };
    clean_markdown(&text)
}

/// Drop Markdown fences, rules, links, emphasis and escapes; keep the
/// text. Code inside fences is kept as written. Runs of blank lines
/// collapse to one.
fn clean_markdown(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_fence = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        let line = if in_fence {
            line.to_string()
        } else if t == "---" || t == "***" || t == "___" {
            String::new()
        } else {
            clean_inline(line)
                .replace("\\_", "_")
                .replace("\\*", "*")
                .replace("\\<", "<")
                .replace("\\>", ">")
                .replace("&nbsp;", " ")
        };
        let blank = line.trim().is_empty();
        if blank && out.last().is_none_or(|l| l.trim().is_empty()) {
            continue;
        }
        out.push(line);
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// `[text](url)` becomes `text`; inline code ticks and `*`/`**`
/// emphasis markers are dropped. Escaped characters stay for the caller.
fn clean_inline(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            out.push(c);
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '[' {
            if let Some(close) = chars[i + 1..].iter().position(|&c| c == ']') {
                let end = i + 1 + close;
                if chars.get(end + 1) == Some(&'(') {
                    if let Some(paren) = chars[end + 2..].iter().position(|&c| c == ')') {
                        out.extend(chars[i + 1..end].iter().filter(|&&c| c != '`'));
                        i = end + 3 + paren;
                        continue;
                    }
                }
            }
        }
        if c == '`' {
            i += 1;
            continue;
        }
        // Emphasis: a `*` touching a word on one side. A bullet "* " or a
        // lone " * " (multiplication) is kept.
        if c == '*' {
            let prev = i.checked_sub(1).map(|p| chars[p]);
            let next = chars.get(i + 1).copied();
            let solid = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
            let bullet = prev.is_none_or(char::is_whitespace)
                && next.is_some_and(char::is_whitespace)
                && out.trim().is_empty();
            if !bullet && (solid(prev) || solid(next)) {
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_markdown_reads_as_plain_text() {
        let md = "```go\nfunc strings.ToUpper(s string) string\n```\n\n---\n\nToUpper returns *s* with `Unicode` letters.\n\n\n---\n\n[`strings.ToUpper` on pkg.go.dev](https://pkg.go.dev/strings#ToUpper)";
        assert_eq!(
            clean_markdown(md),
            "func strings.ToUpper(s string) string\n\nToUpper returns s with Unicode letters.\n\nstrings.ToUpper on pkg.go.dev"
        );
        assert_eq!(
            clean_inline("*@param* `index` - a * b"),
            "@param index - a * b"
        );
        assert_eq!(clean_inline("* item **bold**"), "* item bold");
        // Code in fences keeps its stars and ticks.
        assert_eq!(
            clean_markdown("```\nlet p = *ptr; `x`\n```"),
            "let p = *ptr; `x`"
        );
    }

    #[test]
    fn utf16_round_trip_with_astral_chars() {
        let text = "fn a() {}\nlet s = \"😀x\";\n";
        let idx = text.chars().position(|c| c == 'x').unwrap();
        let (line, col) = char_to_lsp(text, idx);
        assert_eq!((line, col), (1, 11));
        assert_eq!(lsp_to_char(text, line, col), idx);
        // Past the end of a line clamps to the newline.
        assert_eq!(lsp_to_char(text, 0, 99), 9);
        assert_eq!(lsp_to_char(text, 9, 0), text.chars().count());
    }

    #[test]
    fn uri_round_trip_and_words() {
        let path = Path::new("/home/me/My Project/src/a#b.rs");
        let uri = path_to_uri(path);
        assert_eq!(uri, "file:///home/me/My%20Project/src/a%23b.rs");
        assert_eq!(uri_to_path(&uri).unwrap(), path);
        let chars: Vec<char> = "let foo_bar = $x-y".chars().collect();
        assert_eq!(word_start(&chars, 11, false), 4);
        assert_eq!(word_at(&chars, 5, false), Some((4, 11)));
        assert_eq!(word_at(&chars, 15, true), Some((14, 18)));
    }

    #[test]
    fn markup_text_is_flattened() {
        let v = serde_json::json!({"kind": "markdown", "value": "```rust\nfn main()\n```\n---\nRuns \\_it\\_"});
        assert_eq!(markup_to_text(&v), "fn main()\n\nRuns _it_");
    }
}
