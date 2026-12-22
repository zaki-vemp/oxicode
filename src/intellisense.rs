//! Editor IntelliSense: completion popup, hover cards, signature help,
//! go to definition, and diagnostic squiggles. Language servers provide the
//! data when installed; otherwise completion falls back to language
//! keywords, words from the document, and snippets.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use serde_json::Value;

use crate::app::OxideApp;
use crate::icons::{self, ci};
use crate::languages::Language;
use crate::lsp::{self, text as pos, Event};

const HOVER_DELAY: Duration = Duration::from_millis(450);
const MAX_ROWS: usize = 12;
const ROW_H: f32 = 22.0;

#[derive(Default)]
pub struct Intellisense {
    seq: u64,
    popup: Option<Popup>,
    completion_seq: Option<u64>,
    resolve_seq: Option<(u64, usize)>,
    hover: Option<Hover>,
    signature: Option<Signature>,
    signature_seq: Option<u64>,
    definition_seq: Option<u64>,
    last_cursor: Option<(PathBuf, usize)>,
    squiggles: Option<Squiggles>,
    /// Ctrl+Space.
    pub completion_requested: bool,
    /// F12 / Go to Definition.
    pub definition_requested: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Server,
    Snippet,
    Keyword,
    Word,
}

struct Item {
    label: String,
    detail: String,
    documentation: String,
    kind: u8,
    insert: String,
    snippet: bool,
    filter: String,
    sort: String,
    /// LSP textEdit range: start char and how far it reached past the
    /// cursor when the request was made.
    edit: Option<(usize, usize)>,
    additional: Vec<lsp::TextEdit>,
    raw: Option<Value>,
    resolved: bool,
    source: Source,
}

struct Popup {
    path: PathBuf,
    anchor: usize,
    items: Vec<Item>,
    filtered: Vec<usize>,
    selected: usize,
    incomplete: bool,
    scroll_to_selected: bool,
    seq: u64,
}

struct Hover {
    path: PathBuf,
    word: (usize, usize),
    since: Instant,
    seq: Option<u64>,
    text: Option<String>,
}

struct Signature {
    path: PathBuf,
    line: usize,
    help: Value,
}

struct Squiggles {
    path: PathBuf,
    revision: u64,
    version: u64,
    marks: Vec<(usize, usize, u8, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    PageUp,
    PageDown,
    Accept,
    Close,
}

impl Intellisense {
    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    pub fn popup_open(&self) -> bool {
        self.popup.as_ref().is_some_and(|p| !p.filtered.is_empty())
    }

    pub fn close(&mut self) {
        self.popup = None;
        self.completion_seq = None;
        self.signature = None;
        self.signature_seq = None;
        self.hover = None;
    }
}

/// Before the TextEdit runs: steal navigation keys while a popup is open so
/// they move the selection instead of the caret.
pub fn take_keys(app: &mut OxideApp, ctx: &egui::Context) -> Vec<Key> {
    let popup = app.intellisense.popup_open();
    let signature = app.intellisense.signature.is_some();
    if !popup && !signature {
        return Vec::new();
    }
    let mut keys = Vec::new();
    ctx.input_mut(|input| {
        input.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            if !modifiers.is_none() {
                return true;
            }
            let action = match key {
                egui::Key::Escape => Some(Key::Close),
                egui::Key::ArrowDown if popup => Some(Key::Down),
                egui::Key::ArrowUp if popup => Some(Key::Up),
                egui::Key::PageDown if popup => Some(Key::PageDown),
                egui::Key::PageUp if popup => Some(Key::PageUp),
                egui::Key::Enter | egui::Key::Tab if popup => Some(Key::Accept),
                _ => None,
            };
            match action {
                Some(action) => {
                    if *pressed {
                        keys.push(action);
                    }
                    false
                }
                None => true,
            }
        });
    });
    keys
}

/// Everything after the TextEdit ran this frame.
#[allow(clippy::too_many_arguments)]
pub fn after_edit(
    app: &mut OxideApp,
    ctx: &egui::Context,
    ui: &egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    view: egui::Rect,
    active: &Path,
    lang: Language,
    keys: Vec<Key>,
) {
    let editor_id = output.response.id;
    let cursor = output
        .state
        .cursor
        .char_range()
        .map(|r| r.primary.index)
        .unwrap_or(0);
    let changed = output.response.changed();
    let revision = app
        .workspace
        .as_ref()
        .and_then(|w| w.get(active))
        .map(|b| b.revision())
        .unwrap_or(0);
    let root = app.workspace.as_ref().map(|w| w.root.clone());

    // Keep the server's copy of the document current.
    let wants_request =
        app.intellisense.completion_requested || app.intellisense.definition_requested || changed;
    if let Some(root) = &root {
        let text = &app.editor_text;
        app.lsp
            .sync(active, root, revision, &|| text.clone(), wants_request);
    }

    handle_events(app, ctx, editor_id, active, cursor, revision);

    let chars: Vec<char> = app.editor_text.chars().collect();
    let dashes = matches!(
        lang,
        Language::Css | Language::Scss | Language::Less | Language::Yaml | Language::Properties
    ) || lang.is_markup();

    // Popup keyboard navigation and accept.
    let mut accept = None;
    for key in keys {
        if key == Key::Close {
            app.intellisense.close();
            continue;
        }
        if let Some(popup) = app.intellisense.popup.as_mut() {
            let n = popup.filtered.len();
            if n == 0 {
                continue;
            }
            popup.scroll_to_selected = true;
            match key {
                Key::Down => popup.selected = (popup.selected + 1) % n,
                Key::Up => popup.selected = (popup.selected + n - 1) % n,
                Key::PageDown => popup.selected = (popup.selected + MAX_ROWS).min(n - 1),
                Key::PageUp => popup.selected = popup.selected.saturating_sub(MAX_ROWS),
                Key::Accept => accept = Some(popup.filtered[popup.selected]),
                Key::Close => {}
            }
        }
    }

    // What the user typed this frame.
    let typed = changed
        .then(|| {
            ctx.input(|i| {
                i.events.iter().rev().find_map(|e| match e {
                    egui::Event::Text(t) => t.chars().last(),
                    _ => None,
                })
            })
        })
        .flatten();

    let moved = app
        .intellisense
        .last_cursor
        .as_ref()
        .is_some_and(|(p, c)| p == active && *c != cursor);
    if !changed && moved {
        // Caret moved by click or arrows: suggestions no longer apply.
        app.intellisense.popup = None;
        app.intellisense.completion_seq = None;
        let line = line_of(&chars, cursor);
        if app
            .intellisense
            .signature
            .as_ref()
            .is_some_and(|s| s.line != line)
        {
            app.intellisense.signature = None;
        }
    }
    app.intellisense.last_cursor = Some((active.to_path_buf(), cursor));

    let lsp_ready = app.lsp.is_ready(active);
    let triggers = app.lsp.trigger_characters(active, "completionProvider");
    let sig_triggers = app.lsp.trigger_characters(active, "signatureHelpProvider");

    let mut request = None;
    if std::mem::take(&mut app.intellisense.completion_requested) {
        request = Some(None);
    } else if let Some(ch) = typed {
        if triggers.iter().any(|t| t.ends_with(ch)) && lsp_ready {
            request = Some(Some(ch));
        } else if pos::is_word_char(ch, dashes) {
            // Ask again unless a complete list for this word is already open.
            let complete_here = app
                .intellisense
                .popup
                .as_ref()
                .is_some_and(|p| p.path == active && p.anchor <= cursor && !p.incomplete);
            if !complete_here {
                request = Some(None);
            }
        } else {
            app.intellisense.popup = None;
            app.intellisense.completion_seq = None;
        }
        if sig_triggers.iter().any(|t| t.ends_with(ch)) && lsp_ready {
            let seq = app.intellisense.next_seq();
            if app
                .lsp
                .signature_help(active, pos::char_to_lsp(&app.editor_text, cursor), seq)
            {
                app.intellisense.signature_seq = Some(seq);
            }
        } else if ch == ')' {
            app.intellisense.signature = None;
        }
    } else if changed {
        // Deletions: keep filtering, close once the word is gone.
        if let Some(popup) = &app.intellisense.popup {
            if cursor <= popup.anchor && typed.is_none() {
                app.intellisense.popup = None;
            }
        }
    }

    if let Some(trigger) = request {
        open_completion(app, active, lang, &chars, cursor, dashes, trigger);
    }

    // Refilter against the current word.
    if let Some(popup) = app.intellisense.popup.as_mut() {
        if popup.path != active || cursor < popup.anchor {
            app.intellisense.popup = None;
        } else {
            let prefix: String = chars[popup.anchor..cursor.min(chars.len())]
                .iter()
                .collect();
            filter(popup, &prefix);
            if popup.filtered.is_empty()
                && popup.seq == 0
                && app.intellisense.completion_seq.is_none()
            {
                app.intellisense.popup = None;
            }
        }
    }

    if let Some(index) = accept {
        apply_completion(app, ctx, editor_id, active, index, cursor);
        return;
    }

    resolve_selected(app, active);

    // Go to definition: F12 or Ctrl+click.
    let ctrl_click = output.response.clicked() && ctx.input(|i| i.modifiers.command);
    if std::mem::take(&mut app.intellisense.definition_requested) || ctrl_click {
        go_to_definition(app, active, lang, &chars, cursor, dashes);
    }

    paint_squiggles(app, ui, output, view, active, revision);
    hover(app, ctx, ui, output, view, active, &chars, dashes);
    show_popup(app, ctx, output, editor_id, active, cursor);
    show_signature(app, ctx, output, active, cursor);
}

fn line_of(chars: &[char], idx: usize) -> usize {
    chars[..idx.min(chars.len())]
        .iter()
        .filter(|c| **c == '\n')
        .count()
}

fn open_completion(
    app: &mut OxideApp,
    active: &Path,
    lang: Language,
    chars: &[char],
    cursor: usize,
    dashes: bool,
    trigger: Option<char>,
) {
    let anchor = pos::word_start(chars, cursor, dashes);
    let seq = app.intellisense.next_seq();
    let sent = app.lsp.completion(
        active,
        pos::char_to_lsp(&app.editor_text, cursor),
        trigger,
        seq,
    );
    if sent {
        app.intellisense.completion_seq = Some(seq);
    }
    // Local items show at once (and stay if there is no server).
    let keep = app
        .intellisense
        .popup
        .as_ref()
        .filter(|p| p.path == active && p.anchor == anchor)
        .map(|p| p.seq);
    if keep.is_some() && sent {
        return;
    }
    let mut items = if sent && trigger.is_some() {
        Vec::new()
    } else {
        local_items(app, active, lang, chars, anchor, cursor, dashes, !sent)
    };
    if items.is_empty() && !sent {
        app.intellisense.popup = None;
        return;
    }
    items.sort_by(|a, b| a.sort.cmp(&b.sort));
    let mut popup = Popup {
        path: active.to_path_buf(),
        anchor,
        filtered: Vec::new(),
        items,
        selected: 0,
        incomplete: false,
        scroll_to_selected: true,
        seq: 0,
    };
    let prefix: String = chars[anchor..cursor.min(chars.len())].iter().collect();
    filter(&mut popup, &prefix);
    app.intellisense.popup = Some(popup);
}

/// Keywords, snippets and document words.
#[allow(clippy::too_many_arguments)]
fn local_items(
    app: &OxideApp,
    active: &Path,
    lang: Language,
    chars: &[char],
    anchor: usize,
    cursor: usize,
    dashes: bool,
    with_words: bool,
) -> Vec<Item> {
    let mut items = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let language_id = crate::snippets::language_id(active);
    for ext in &app.extensions {
        for snippet in &ext.snippets {
            if snippet.language == language_id && seen.insert(snippet.prefix.clone()) {
                items.push(item(
                    &snippet.prefix,
                    &snippet.label,
                    &snippet.body,
                    15,
                    &snippet.body,
                    true,
                    Source::Snippet,
                ));
            }
        }
    }
    if !with_words {
        return items;
    }
    for kw in lang.keywords() {
        let kw = kw.trim_start_matches(['@', '!']);
        if kw.len() > 1 && seen.insert(kw.to_string()) {
            items.push(item(kw, "keyword", "", 14, kw, false, Source::Keyword));
        }
    }
    // Words in the document, skipping the one being typed.
    let mut i = 0;
    let mut words = 0;
    while i < chars.len() && words < 5000 {
        if pos::is_word_char(chars[i], dashes)
            && (i == 0 || !pos::is_word_char(chars[i - 1], dashes))
        {
            let mut j = i;
            while j < chars.len() && pos::is_word_char(chars[j], dashes) {
                j += 1;
            }
            if !(i == anchor && j >= cursor) && j - i >= 3 && !chars[i].is_ascii_digit() {
                let word: String = chars[i..j].iter().collect();
                if seen.insert(word.clone()) {
                    words += 1;
                    items.push(item(&word, "", "", 1, &word, false, Source::Word));
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    items
}

fn item(
    label: &str,
    detail: &str,
    documentation: &str,
    kind: u8,
    insert: &str,
    snippet: bool,
    source: Source,
) -> Item {
    let rank = match source {
        Source::Server => '0',
        Source::Snippet => '1',
        Source::Keyword => '2',
        Source::Word => '3',
    };
    Item {
        label: label.to_string(),
        detail: detail.to_string(),
        documentation: documentation.to_string(),
        kind,
        insert: insert.to_string(),
        snippet,
        filter: label.to_string(),
        sort: format!("{rank}{label}"),
        edit: None,
        additional: Vec::new(),
        raw: None,
        resolved: true,
        source,
    }
}

fn server_item(raw: Value, text: &str, cursor: usize) -> Option<Item> {
    let label = raw.get("label")?.as_str()?.to_string();
    let str_of = |key: &str| raw.get(key).and_then(Value::as_str).map(str::to_string);
    let mut detail = str_of("detail").unwrap_or_default();
    if let Some(details) = raw.get("labelDetails") {
        if detail.is_empty() {
            detail = details
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
        }
    }
    let label_suffix = raw
        .pointer("/labelDetails/detail")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let documentation = raw
        .get("documentation")
        .map(pos::markup_to_text)
        .unwrap_or_default();
    let edit = raw.get("textEdit").and_then(lsp::parse_edit);
    let insert = edit
        .as_ref()
        .map(|e| e.text.clone())
        .or_else(|| str_of("insertText"))
        .unwrap_or_else(|| label.clone());
    let range = edit.as_ref().map(|e| {
        let start = pos::lsp_to_char(text, e.start.0, e.start.1);
        let end = pos::lsp_to_char(text, e.end.0, e.end.1);
        (start.min(cursor), end.saturating_sub(cursor))
    });
    let additional = raw
        .get("additionalTextEdits")
        .and_then(Value::as_array)
        .map(|edits| edits.iter().filter_map(lsp::parse_edit).collect())
        .unwrap_or_default();
    let deprecated = raw
        .get("deprecated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some(Item {
        filter: str_of("filterText").unwrap_or_else(|| label.clone()),
        sort: format!(
            "0{}{}",
            if deprecated { "~" } else { "" },
            str_of("sortText").unwrap_or_else(|| label.clone())
        ),
        label: format!("{label}{label_suffix}"),
        detail,
        documentation,
        kind: raw.get("kind").and_then(Value::as_u64).unwrap_or(1) as u8,
        insert,
        snippet: raw.get("insertTextFormat").and_then(Value::as_u64) == Some(2),
        edit: range,
        additional,
        resolved: false,
        raw: Some(raw),
        source: Source::Server,
    })
}

/// Rank matches: exact-case prefix, any-case prefix, then subsequence.
fn score(candidate: &str, prefix: &str) -> Option<u32> {
    if prefix.is_empty() {
        return Some(0);
    }
    if candidate.starts_with(prefix) {
        return Some(0);
    }
    let lower = candidate.to_lowercase();
    let want = prefix.to_lowercase();
    if lower.starts_with(&want) {
        return Some(1);
    }
    // Subsequence whose first character matches the start of the candidate
    // or of a word part (camelCase, snake_case).
    let cand: Vec<char> = candidate.chars().collect();
    let mut want_chars = want.chars().peekable();
    let mut gaps = 0u32;
    let mut first = true;
    for (i, c) in cand.iter().enumerate() {
        let Some(&w) = want_chars.peek() else { break };
        if c.to_lowercase().eq(std::iter::once(w)) {
            if first {
                let boundary = i == 0
                    || c.is_uppercase()
                    || matches!(cand[i - 1], '_' | '-' | '.' | '$' | ':');
                if !boundary {
                    continue;
                }
                first = false;
            }
            want_chars.next();
        } else if !first {
            gaps += 1;
        }
    }
    want_chars.peek().is_none().then_some(2 + gaps.min(50))
}

fn filter(popup: &mut Popup, prefix: &str) {
    let selected = popup
        .filtered
        .get(popup.selected)
        .map(|&i| popup.items[i].label.clone());
    let mut ranked: Vec<(u32, usize)> = popup
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| !(item.source == Source::Word && item.filter == prefix))
        .filter_map(|(i, item)| score(&item.filter, prefix).map(|s| (s, i)))
        .collect();
    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| popup.items[a.1].sort.cmp(&popup.items[b.1].sort))
    });
    popup.filtered = ranked.into_iter().map(|(_, i)| i).take(300).collect();
    popup.selected = selected
        .and_then(|label| {
            popup
                .filtered
                .iter()
                .position(|&i| popup.items[i].label == label)
        })
        .filter(|_| !prefix.is_empty())
        .unwrap_or(0);
}

fn handle_events(
    app: &mut OxideApp,
    ctx: &egui::Context,
    editor_id: egui::Id,
    active: &Path,
    cursor: usize,
    revision: u64,
) {
    let events: Vec<Event> = std::mem::take(&mut app.lsp.events);
    for event in events {
        match event {
            Event::Completion {
                path,
                seq,
                items,
                incomplete,
            } => {
                if app.intellisense.completion_seq != Some(seq) || path != active {
                    continue;
                }
                app.intellisense.completion_seq = None;
                let text = app.editor_text.clone();
                let chars: Vec<char> = text.chars().collect();
                let lang = Language::from_path(&active.to_string_lossy());
                let dashes = lang.is_markup()
                    || matches!(
                        lang,
                        Language::Css | Language::Scss | Language::Less | Language::Yaml
                    );
                let mut server: Vec<Item> = items
                    .into_iter()
                    .filter_map(|raw| server_item(raw, &text, cursor))
                    .collect();
                let anchor = server
                    .iter()
                    .filter_map(|i| i.edit.map(|(start, _)| start))
                    .min()
                    .unwrap_or_else(|| pos::word_start(&chars, cursor, dashes));
                // Keep snippets from extensions alongside server results.
                let keep: Vec<Item> = app
                    .intellisense
                    .popup
                    .take()
                    .filter(|p| p.path == active)
                    .map(|p| {
                        p.items
                            .into_iter()
                            .filter(|i| i.source == Source::Snippet)
                            .collect()
                    })
                    .unwrap_or_default();
                server.extend(keep);
                if server.is_empty() {
                    continue;
                }
                let mut popup = Popup {
                    path,
                    anchor: anchor.min(cursor),
                    items: server,
                    filtered: Vec::new(),
                    selected: 0,
                    incomplete,
                    scroll_to_selected: true,
                    seq,
                };
                let prefix: String = chars[popup.anchor..cursor.min(chars.len())]
                    .iter()
                    .collect();
                filter(&mut popup, &prefix);
                app.intellisense.popup = Some(popup);
            }
            Event::Resolved { seq, index, item } => {
                let Some(popup) = app.intellisense.popup.as_mut() else {
                    continue;
                };
                if popup.seq != seq {
                    continue;
                }
                if let Some(target) = popup.items.get_mut(index) {
                    target.resolved = true;
                    if let Some(detail) = item.get("detail").and_then(Value::as_str) {
                        target.detail = detail.to_string();
                    }
                    if let Some(doc) = item.get("documentation") {
                        target.documentation = pos::markup_to_text(doc);
                    }
                    if let Some(edits) = item.get("additionalTextEdits").and_then(Value::as_array) {
                        target.additional = edits.iter().filter_map(lsp::parse_edit).collect();
                    }
                }
            }
            Event::Hover { path, seq, text } => {
                if let Some(hover) = app.intellisense.hover.as_mut() {
                    if hover.path == path && hover.seq == Some(seq) {
                        hover.text = Some(text);
                    }
                }
            }
            Event::Signature { path, seq, help } => {
                if app.intellisense.signature_seq != Some(seq) || path != active {
                    continue;
                }
                let line = line_of(&app.editor_text.chars().collect::<Vec<_>>(), cursor);
                app.intellisense.signature = help
                    .filter(|h| {
                        h.get("signatures")
                            .and_then(Value::as_array)
                            .is_some_and(|s| !s.is_empty())
                    })
                    .map(|help| Signature { path, line, help });
            }
            Event::Definition { seq, targets } => {
                if app.intellisense.definition_seq.take() != Some(seq) {
                    continue;
                }
                match targets.into_iter().next() {
                    Some((path, line, col)) => {
                        let col = if path == active {
                            let idx = pos::lsp_to_char(&app.editor_text, line, col);
                            let chars: Vec<char> = app.editor_text.chars().collect();
                            idx - chars[..idx]
                                .iter()
                                .rposition(|c| *c == '\n')
                                .map(|p| p + 1)
                                .unwrap_or(0)
                        } else {
                            col as usize
                        };
                        app.goto_location_col(&path, line as usize + 1, col + 1);
                    }
                    None => app.status("No definition found".into()),
                }
            }
            Event::Formatting {
                path,
                revision: at,
                edits,
            } => {
                if path != active || at != revision {
                    continue;
                }
                if edits.is_empty() {
                    app.status("Document is already formatted".into());
                    continue;
                }
                let text = app.editor_text.clone();
                let mut edits: Vec<(usize, usize, String)> = edits
                    .into_iter()
                    .map(|e| {
                        (
                            pos::lsp_to_char(&text, e.start.0, e.start.1),
                            pos::lsp_to_char(&text, e.end.0, e.end.1),
                            e.text,
                        )
                    })
                    .collect();
                let new = apply_edits(&text, &mut edits);
                set_text(app, ctx, editor_id, active, new, cursor);
                app.status("Formatted document".into());
            }
        }
    }
}

/// Apply char-range edits (any order) and return the new text.
fn apply_edits(text: &str, edits: &mut [(usize, usize, String)]) -> String {
    edits.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    let mut out = text.to_string();
    for (start, end, new) in edits.iter() {
        let s = pos::char_to_byte(&out, *start);
        let e = pos::char_to_byte(&out, (*end).max(*start));
        out.replace_range(s..e, new);
    }
    out
}

fn set_text(
    app: &mut OxideApp,
    ctx: &egui::Context,
    editor_id: egui::Id,
    active: &Path,
    text: String,
    cursor: usize,
) {
    let len = text.chars().count();
    app.editor_text = text;
    if let Some(buf) = app.workspace.as_mut().and_then(|w| w.get_mut(active)) {
        buf.set_text(&app.editor_text);
    }
    set_cursor(ctx, editor_id, cursor.min(len)..cursor.min(len));
    ctx.request_repaint();
}

fn set_cursor(ctx: &egui::Context, editor_id: egui::Id, range: std::ops::Range<usize>) {
    let mut state = egui::TextEdit::load_state(ctx, editor_id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(range.start),
        CCursor::new(range.end),
    )));
    state.store(ctx, editor_id);
    ctx.memory_mut(|m| m.request_focus(editor_id));
}

fn apply_completion(
    app: &mut OxideApp,
    ctx: &egui::Context,
    editor_id: egui::Id,
    active: &Path,
    index: usize,
    cursor: usize,
) {
    let Some(popup) = app.intellisense.popup.take() else {
        return;
    };
    app.intellisense.completion_seq = None;
    let Some(item) = popup.items.get(index) else {
        return;
    };
    let text = app.editor_text.clone();
    let (start, tail) = item.edit.unwrap_or((popup.anchor, 0));
    let total = text.chars().count();
    let end = (cursor + tail).min(total);
    let start = start.min(cursor);

    let (insert, selection) = if item.snippet {
        match crate::snippets::expand(&item.insert, active, "") {
            Ok(expansion) => (expansion.text, Some(expansion.selection)),
            Err(_) => (strip_snippet(&item.insert), None),
        }
    } else {
        (item.insert.clone(), None)
    };
    let inserted = insert.chars().count();

    let mut edits = vec![(start, end, insert)];
    let mut shift: isize = 0;
    for extra in &item.additional {
        let s = pos::lsp_to_char(&text, extra.start.0, extra.start.1);
        let e = pos::lsp_to_char(&text, extra.end.0, extra.end.1);
        // Ignore edits that overlap the main one.
        if e <= start || s >= end {
            if e <= start {
                shift += extra.text.chars().count() as isize - (e - s) as isize;
            }
            edits.push((s, e, extra.text.clone()));
        }
    }
    let new = apply_edits(&text, &mut edits);
    let base = (start as isize + shift).max(0) as usize;
    let caret = match selection {
        Some(sel) => base + sel.start..base + sel.end,
        None => base + inserted..base + inserted,
    };
    let len = new.chars().count();
    app.editor_text = new;
    if let Some(buf) = app.workspace.as_mut().and_then(|w| w.get_mut(active)) {
        buf.set_text(&app.editor_text);
    }
    set_cursor(ctx, editor_id, caret.start.min(len)..caret.end.min(len));
    app.intellisense.last_cursor = Some((active.to_path_buf(), caret.end.min(len)));
    // Method completions often end in `(`: offer parameter hints right away.
    let ends_with_paren = app.editor_text.chars().nth(caret.end.saturating_sub(1)) == Some('(');
    if ends_with_paren || item.kind == 2 || item.kind == 3 {
        let seq = app.intellisense.next_seq();
        let at = pos::char_to_lsp(&app.editor_text, caret.end.min(len));
        let root = app.workspace.as_ref().map(|w| w.root.clone());
        if let (Some(root), Some(rev)) = (
            root,
            app.workspace
                .as_ref()
                .and_then(|w| w.get(active))
                .map(|b| b.revision()),
        ) {
            let text = &app.editor_text;
            app.lsp.sync(active, &root, rev, &|| text.clone(), true);
        }
        if app.lsp.signature_help(active, at, seq) {
            app.intellisense.signature_seq = Some(seq);
        }
    }
    ctx.request_repaint();
}

/// Plain text of an LSP snippet when expansion is not possible.
fn strip_snippet(snippet: &str) -> String {
    let mut out = String::new();
    let mut chars = snippet.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            }
            '$' if chars.peek() == Some(&'{') => {
                chars.next();
                while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                    chars.next();
                }
                if chars.peek() == Some(&':') {
                    chars.next();
                }
                let mut depth = 1;
                for n in chars.by_ref() {
                    match n {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    if depth > 0 {
                        out.push(n);
                    }
                }
            }
            '$' if chars.peek().is_some_and(|c| c.is_ascii_digit()) => {
                while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                    chars.next();
                }
            }
            _ => out.push(c),
        }
    }
    out
}

fn resolve_selected(app: &mut OxideApp, active: &Path) {
    let Some(popup) = app.intellisense.popup.as_ref() else {
        return;
    };
    let Some(&index) = popup.filtered.get(popup.selected) else {
        return;
    };
    let item = &popup.items[index];
    if item.resolved || app.intellisense.resolve_seq == Some((popup.seq, index)) {
        return;
    }
    let (seq, raw) = (popup.seq, item.raw.clone());
    app.intellisense.resolve_seq = Some((seq, index));
    if let Some(raw) = raw {
        app.lsp.resolve(active, raw, seq, index);
    }
}

fn go_to_definition(
    app: &mut OxideApp,
    active: &Path,
    lang: Language,
    chars: &[char],
    cursor: usize,
    dashes: bool,
) {
    if app.lsp.is_ready(active) {
        let seq = app.intellisense.next_seq();
        if app
            .lsp
            .definition(active, pos::char_to_lsp(&app.editor_text, cursor), seq)
        {
            app.intellisense.definition_seq = Some(seq);
            return;
        }
    }
    // No server: jump to a matching declaration in this file.
    let Some((s, e)) = pos::word_at(chars, cursor, dashes) else {
        return;
    };
    let word: String = chars[s..e].iter().collect();
    let symbols = crate::highlight::symbols(&app.editor_text, lang);
    match symbols
        .iter()
        .find(|(label, _)| label.rsplit(' ').next() == Some(word.as_str()))
    {
        Some((_, line)) => {
            let path = active.to_path_buf();
            app.goto_location(&path, *line);
        }
        None => {
            let hint = app
                .lsp
                .status(active)
                .map(|s| s.detail)
                .unwrap_or_else(|| "No language server for this file type.".into());
            app.status(format!("No definition found for `{word}`. {hint}"));
        }
    }
}

fn severity_color(theme: &crate::theme::Theme, severity: u8) -> egui::Color32 {
    match severity {
        1 => theme.diag_error,
        2 => theme.diag_warning,
        _ => theme.diag_info,
    }
}

fn paint_squiggles(
    app: &mut OxideApp,
    ui: &egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    view: egui::Rect,
    active: &Path,
    revision: u64,
) {
    let version = app.lsp.diagnostics_version;
    let stale = !app
        .intellisense
        .squiggles
        .as_ref()
        .is_some_and(|s| s.path == active && s.revision == revision && s.version == version);
    if stale {
        let marks = app
            .lsp
            .diagnostics
            .get(active)
            .map(|diags| {
                diags
                    .iter()
                    .map(|d| {
                        let s = pos::lsp_to_char(&app.editor_text, d.start.0, d.start.1);
                        let e = pos::lsp_to_char(&app.editor_text, d.end.0, d.end.1);
                        let message = match &d.source {
                            Some(src) => format!("{} ({src})", d.message),
                            None => d.message.clone(),
                        };
                        (s, e.max(s), d.severity, message)
                    })
                    .collect()
            })
            .unwrap_or_default();
        app.intellisense.squiggles = Some(Squiggles {
            path: active.to_path_buf(),
            revision,
            version,
            marks,
        });
    }
    let Some(squiggles) = &app.intellisense.squiggles else {
        return;
    };
    if squiggles.marks.is_empty() {
        return;
    }
    let galley = &output.galley;
    let origin = output.galley_pos.to_vec2();
    let painter = ui.painter_at(view);
    for (s, e, severity, _) in &squiggles.marks {
        if *severity > 2 {
            continue; // hints and infos stay quiet, as in VS Code
        }
        let a = galley.pos_from_cursor(CCursor::new(*s)).translate(origin);
        if a.bottom() < view.top() || a.top() > view.bottom() {
            continue;
        }
        let row = galley.layout_from_cursor(CCursor::new(*s)).row;
        let row_right = galley
            .rows
            .get(row)
            .map(|r| r.rect().right() + origin.x)
            .unwrap_or(a.right());
        let b = galley.pos_from_cursor(CCursor::new(*e)).translate(origin);
        let mut right = if (b.top() - a.top()).abs() < 1.0 {
            b.left()
        } else {
            row_right
        };
        if right - a.left() < 4.0 {
            right = a.left() + 6.0;
        }
        let color = severity_color(&app.theme, *severity);
        let y = a.bottom() - 1.5;
        let mut points = Vec::new();
        let mut x = a.left();
        let step = 1.5_f32;
        while x <= right {
            let phase = (x - a.left()) * (std::f32::consts::TAU / 6.0);
            points.push(egui::pos2(x, y + phase.sin() * 1.35));
            x += step;
        }
        painter.add(egui::Shape::line(points, egui::Stroke::new(1.0_f32, color)));
    }
}

#[allow(clippy::too_many_arguments)]
fn hover(
    app: &mut OxideApp,
    ctx: &egui::Context,
    ui: &egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    view: egui::Rect,
    active: &Path,
    chars: &[char],
    dashes: bool,
) {
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let busy = ctx.input(|i| i.pointer.any_down()) || app.intellisense.popup_open();
    let Some(pointer) = pointer.filter(|p| view.contains(*p) && output.response.hovered() && !busy)
    else {
        app.intellisense.hover = None;
        return;
    };
    let origin = output.galley_pos.to_vec2();
    let idx = output
        .galley
        .cursor_from_pos((pointer - origin).to_vec2())
        .index;
    // The pointer must be over the word itself, not past the line end.
    let word = pos::word_at(chars, idx, dashes).filter(|(s, e)| {
        let a = output
            .galley
            .pos_from_cursor(CCursor::new(*s))
            .translate(origin);
        let b = output
            .galley
            .pos_from_cursor(CCursor::new(*e))
            .translate(origin);
        pointer.x >= a.left()
            && pointer.x <= b.left() + 1.0
            && pointer.y >= a.top()
            && pointer.y <= a.bottom()
    });
    let diag: Vec<(u8, String)> = app
        .intellisense
        .squiggles
        .as_ref()
        .map(|s| {
            s.marks
                .iter()
                .filter(|(s, e, _, _)| idx >= *s && idx <= (*e).max(*s + 1))
                .map(|(_, _, sev, m)| (*sev, m.clone()))
                .collect()
        })
        .unwrap_or_default();
    let Some(word) = word.or_else(|| (!diag.is_empty()).then_some((idx, idx + 1))) else {
        app.intellisense.hover = None;
        return;
    };
    let fresh = !app
        .intellisense
        .hover
        .as_ref()
        .is_some_and(|h| h.path == active && h.word == word);
    if fresh {
        app.intellisense.hover = Some(Hover {
            path: active.to_path_buf(),
            word,
            since: Instant::now(),
            seq: None,
            text: None,
        });
    }
    let (since, requested) = {
        let h = app.intellisense.hover.as_ref().unwrap();
        (h.since, h.seq.is_some())
    };
    if since.elapsed() < HOVER_DELAY {
        ctx.request_repaint_after(HOVER_DELAY - since.elapsed() + Duration::from_millis(10));
        return;
    }
    if !requested && app.lsp.is_ready(active) {
        let seq = app.intellisense.next_seq();
        let at = pos::char_to_lsp(&app.editor_text, idx);
        if app.lsp.hover(active, at, seq) {
            app.intellisense.hover.as_mut().unwrap().seq = Some(seq);
        }
    }
    let text = app
        .intellisense
        .hover
        .as_ref()
        .and_then(|h| h.text.clone())
        .filter(|t| !t.trim().is_empty());
    if diag.is_empty() && text.is_none() {
        return;
    }
    let theme = app.theme.clone();
    let font = egui::FontId::monospace((app.font_size - 1.0).max(10.0));
    egui::Tooltip::always_open(
        ctx.clone(),
        ui.layer_id(),
        egui::Id::new("editor-hover"),
        egui::PopupAnchor::Position(pointer + egui::vec2(0.0, 14.0)),
    )
    .gap(4.0)
    .show(|ui| {
        ui.set_max_width(560.0);
        ui.set_max_height(420.0);
        for (severity, message) in &diag {
            ui.horizontal_top(|ui| {
                let glyph = match severity {
                    1 => ci::ERROR,
                    2 => ci::WARNING,
                    _ => ci::INFO,
                };
                ui.label(
                    egui::RichText::new(glyph.to_string())
                        .family(egui::FontFamily::Name("codicon".into()))
                        .color(severity_color(&theme, *severity)),
                );
                ui.label(egui::RichText::new(message).color(theme.text));
            });
        }
        if let Some(text) = &text {
            if !diag.is_empty() {
                ui.separator();
            }
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(text)
                            .font(font.clone())
                            .color(theme.text),
                    );
                });
        }
    });
}

fn kind_icon(kind: u8) -> (char, egui::Color32) {
    let purple = egui::Color32::from_rgb(0xb1, 0x80, 0xd7);
    let blue = egui::Color32::from_rgb(0x75, 0xbe, 0xff);
    let orange = egui::Color32::from_rgb(0xee, 0x9d, 0x28);
    let grey = egui::Color32::from_rgb(0xc5, 0xc5, 0xc5);
    match kind {
        2..=4 => (ci::SYMBOL_METHOD, purple),
        5 => (ci::SYMBOL_FIELD, blue),
        6 => (ci::SYMBOL_VARIABLE, blue),
        7 => (ci::SYMBOL_CLASS, orange),
        8 => (ci::SYMBOL_INTERFACE, blue),
        9 => (ci::SYMBOL_NAMESPACE, grey),
        10 => (ci::SYMBOL_PROPERTY, grey),
        11 => (ci::SYMBOL_RULER, grey),
        12 | 20 => (ci::SYMBOL_ENUM_MEMBER, blue),
        13 => (ci::SYMBOL_ENUM, orange),
        14 => (ci::SYMBOL_KEYWORD, grey),
        15 => (ci::SYMBOL_SNIPPET, grey),
        16 => (ci::SYMBOL_COLOR, grey),
        17 | 18 => (ci::SYMBOL_FILE, grey),
        19 => (ci::FOLDER, grey),
        21 => (ci::SYMBOL_CONSTANT, grey),
        22 => (ci::SYMBOL_STRUCT, orange),
        23 => (ci::SYMBOL_EVENT, orange),
        24 => (ci::SYMBOL_OPERATOR, grey),
        25 => (ci::SYMBOL_PARAMETER, grey),
        _ => (ci::SYMBOL_STRING, grey),
    }
}

fn show_popup(
    app: &mut OxideApp,
    ctx: &egui::Context,
    output: &egui::text_edit::TextEditOutput,
    editor_id: egui::Id,
    active: &Path,
    cursor: usize,
) {
    let Some(popup) = app.intellisense.popup.as_mut() else {
        return;
    };
    if popup.filtered.is_empty() {
        return;
    }
    let theme = app.theme.clone();
    let origin = output.galley_pos.to_vec2();
    let caret = output
        .galley
        .pos_from_cursor(CCursor::new(popup.anchor))
        .translate(origin);
    let rows = popup.filtered.len().min(MAX_ROWS);
    let list_h = rows as f32 * ROW_H + 8.0;
    let screen = ctx.screen_rect();
    let below = caret.bottom() + 2.0;
    let y = if below + list_h > screen.bottom() - 30.0 {
        (caret.top() - list_h - 2.0).max(screen.top())
    } else {
        below
    };
    let list_w = 440.0;
    let x = (caret.left() - 26.0)
        .min(screen.right() - list_w - 8.0)
        .max(screen.left());
    let mut clicked = None;
    let font = egui::FontId::monospace(app.font_size.clamp(11.0, 15.0));
    let selected = popup.selected;
    let scroll = std::mem::take(&mut popup.scroll_to_selected);
    let area = egui::Area::new(egui::Id::new("completion-popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(x, y))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(theme.widget_bg)
                .stroke(egui::Stroke::new(1.0_f32, theme.widget_border))
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ui.set_width(list_w);
                    // An Area lays out inside last frame's size, so a list
                    // that grew (3 rows -> 12) would stay clipped without this.
                    ui.set_max_height(rows as f32 * ROW_H);
                    egui::ScrollArea::vertical()
                        .max_height(rows as f32 * ROW_H)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for (row, &index) in popup.filtered.iter().enumerate() {
                                let item = &popup.items[index];
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(list_w, ROW_H),
                                    egui::Sense::click(),
                                );
                                if !ui.is_rect_visible(rect) {
                                    continue;
                                }
                                let p = ui.painter();
                                if row == selected {
                                    p.rect_filled(rect, 3.0, theme.list_active);
                                    if scroll {
                                        ui.scroll_to_rect(rect, None);
                                    }
                                } else if resp.hovered() {
                                    p.rect_filled(rect, 3.0, theme.list_hover);
                                }
                                let (glyph, color) = kind_icon(item.kind);
                                icons::codicon(
                                    p,
                                    egui::pos2(rect.left() + 12.0, rect.center().y),
                                    glyph,
                                    15.0,
                                    color,
                                );
                                let label =
                                    p.layout_no_wrap(item.label.clone(), font.clone(), theme.text);
                                let label_w = label.size().x;
                                p.galley(
                                    egui::pos2(
                                        rect.left() + 26.0,
                                        rect.center().y - label.size().y / 2.0,
                                    ),
                                    label,
                                    theme.text,
                                );
                                if !item.detail.is_empty() {
                                    let room = list_w - 26.0 - label_w - 24.0;
                                    if room > 40.0 {
                                        let detail: String =
                                            item.detail.lines().next().unwrap_or("").to_string();
                                        let g = p.layout_no_wrap(
                                            detail,
                                            egui::FontId::proportional(12.0),
                                            theme.dim,
                                        );
                                        let w = g.size().x.min(room);
                                        let clip = egui::Rect::from_min_max(
                                            egui::pos2(rect.right() - 8.0 - w, rect.top()),
                                            egui::pos2(rect.right() - 8.0, rect.bottom()),
                                        );
                                        ui.painter_at(clip).galley(
                                            egui::pos2(
                                                clip.left(),
                                                rect.center().y - g.size().y / 2.0,
                                            ),
                                            g,
                                            theme.dim,
                                        );
                                    }
                                }
                                if resp.clicked() {
                                    clicked = Some((row, index));
                                }
                            }
                        });
                });
        });
    // Details of the selected item beside the list.
    let selected_item = popup.filtered.get(selected).map(|&i| &popup.items[i]);
    if let Some(item) = selected_item {
        let doc = item.documentation.trim();
        let detail = item.detail.trim();
        if !doc.is_empty() || detail.len() > 30 {
            let list = area.response.rect;
            let doc_w = 360.0;
            let doc_x = if list.right() + doc_w + 4.0 < screen.right() {
                list.right() + 4.0
            } else {
                (list.left() - doc_w - 4.0).max(screen.left())
            };
            egui::Area::new(egui::Id::new("completion-doc"))
                .order(egui::Order::Foreground)
                .fixed_pos(egui::pos2(doc_x, list.top()))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(theme.widget_bg)
                        .stroke(egui::Stroke::new(1.0_f32, theme.widget_border))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_max_width(doc_w);
                            ui.set_max_height(300.0);
                            egui::ScrollArea::vertical()
                                .max_height(300.0)
                                .show(ui, |ui| {
                                    if !detail.is_empty() {
                                        ui.label(
                                            egui::RichText::new(detail)
                                                .font(egui::FontId::monospace(12.0))
                                                .color(theme.text),
                                        );
                                    }
                                    if !doc.is_empty() {
                                        if !detail.is_empty() {
                                            ui.add_space(4.0);
                                        }
                                        ui.label(
                                            egui::RichText::new(doc).size(12.5).color(theme.dim),
                                        );
                                    }
                                });
                        });
                });
        }
    }
    if let Some((row, index)) = clicked {
        if let Some(popup) = app.intellisense.popup.as_mut() {
            popup.selected = row;
        }
        apply_completion(app, ctx, editor_id, active, index, cursor);
    }
}

fn show_signature(
    app: &mut OxideApp,
    ctx: &egui::Context,
    output: &egui::text_edit::TextEditOutput,
    active: &Path,
    cursor: usize,
) {
    let Some(sig) = &app.intellisense.signature else {
        return;
    };
    if sig.path != active {
        return;
    }
    let signatures = sig.help["signatures"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let active_sig = sig.help["activeSignature"].as_u64().unwrap_or(0) as usize;
    let Some(signature) = signatures.get(active_sig).or_else(|| signatures.first()) else {
        return;
    };
    let label = signature["label"].as_str().unwrap_or_default().to_string();
    let active_param = signature
        .get("activeParameter")
        .or_else(|| sig.help.get("activeParameter"))
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let range = signature["parameters"]
        .as_array()
        .and_then(|params| params.get(active_param))
        .and_then(|p| match &p["label"] {
            Value::String(s) => label.find(s.as_str()).map(|start| start..start + s.len()),
            Value::Array(pair) => {
                let a = pair.first()?.as_u64()? as usize;
                let b = pair.get(1)?.as_u64()? as usize;
                // Offsets are UTF-16; map through chars for safety.
                let to_byte = |units: usize| {
                    let mut seen = 0;
                    for (byte, ch) in label.char_indices() {
                        if seen >= units {
                            return byte;
                        }
                        seen += ch.len_utf16();
                    }
                    label.len()
                };
                Some(to_byte(a)..to_byte(b))
            }
            _ => None,
        });
    let doc = signature
        .get("documentation")
        .map(pos::markup_to_text)
        .unwrap_or_default();
    let theme = app.theme.clone();
    let font = egui::FontId::monospace(app.font_size.clamp(11.0, 15.0));
    let mut job = LayoutJob::default();
    let plain = TextFormat {
        font_id: font.clone(),
        color: theme.text,
        ..Default::default()
    };
    let strong = TextFormat {
        font_id: font,
        color: theme.accent,
        underline: egui::Stroke::new(1.0_f32, theme.accent),
        ..Default::default()
    };
    match range {
        Some(r)
            if r.end <= label.len()
                && label.is_char_boundary(r.start)
                && label.is_char_boundary(r.end) =>
        {
            job.append(&label[..r.start], 0.0, plain.clone());
            job.append(&label[r.clone()], 0.0, strong);
            job.append(&label[r.end..], 0.0, plain);
        }
        _ => job.append(&label, 0.0, plain),
    }
    let caret = output
        .galley
        .pos_from_cursor(CCursor::new(cursor))
        .translate(output.galley_pos.to_vec2());
    egui::Area::new(egui::Id::new("signature-help"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(egui::pos2(caret.left() - 8.0, caret.top() - 2.0))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(theme.widget_bg)
                .stroke(egui::Stroke::new(1.0_f32, theme.widget_border))
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    ui.set_max_width(620.0);
                    ui.set_max_height(200.0);
                    ui.label(job);
                    let first = doc.lines().next().unwrap_or("").trim();
                    if !first.is_empty() {
                        ui.label(egui::RichText::new(first).size(12.0).color(theme.dim));
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoring_prefers_prefix_then_word_parts() {
        assert_eq!(score("println", "pri"), Some(0));
        assert_eq!(score("Println", "pri"), Some(1));
        assert!(score("to_string", "ts").is_some());
        assert!(score("getElementById", "gebi").is_some());
        assert_eq!(score("abc", "x"), None);
        // A subsequence must start at a word boundary.
        assert_eq!(score("display", "isp"), None);
    }

    #[test]
    fn edits_apply_in_any_order_and_snippets_strip() {
        let mut edits = vec![
            (0, 0, "use x;\n".to_string()),
            (10, 13, "foo()".to_string()),
        ];
        assert_eq!(
            apply_edits("fn main(){abc}", &mut edits),
            "use x;\nfn main(){foo()}"
        );
        assert_eq!(strip_snippet("push(${1:value})$0"), "push(value)");
        assert_eq!(
            strip_snippet("fn ${1:name}(${2}) {\n\t$0\n}"),
            "fn name() {\n\t\n}"
        );
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;

    fn frame(app: &mut OxideApp, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| crate::ui_editor::show(app, ctx));
    }

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn typing_opens_word_completion_and_enter_accepts() {
        let dir = std::env::temp_dir().join(format!("oxide-intellisense-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.rs");
        std::fs::write(&file, "fn main() {\n    let total_value = 1;\n    tot\n}\n").unwrap();
        let ctx = egui::Context::default();
        let mut app = OxideApp::empty(&ctx);
        app.lsp.enabled = false;
        app.open_folder(&dir);
        app.open_file(&file);
        let active = app.active.clone().unwrap();
        frame(&mut app, &ctx, vec![]);

        // Caret after `tot`, editor focused.
        let id = egui::Id::new(("source-editor", &active));
        let caret = app.editor_text.find("tot\n").unwrap() + 3;
        let caret = app.editor_text[..caret].chars().count();
        set_cursor(&ctx, id, caret..caret);
        frame(&mut app, &ctx, vec![]);

        frame(&mut app, &ctx, vec![egui::Event::Text("a".into())]);
        let popup = app
            .intellisense
            .popup
            .as_ref()
            .expect("popup opens while typing");
        let first = &popup.items[popup.filtered[0]];
        assert_eq!(first.label, "total_value");

        frame(&mut app, &ctx, vec![key(egui::Key::Enter)]);
        assert!(
            app.editor_text.contains("    total_value\n"),
            "{}",
            app.editor_text
        );
        assert!(app.intellisense.popup.is_none());
        // Enter was consumed by the popup: no newline was inserted.
        assert_eq!(app.editor_text.lines().count(), 4);

        // Escape closes an open popup without editing.
        frame(&mut app, &ctx, vec![egui::Event::Text(" ".into())]);
        frame(&mut app, &ctx, vec![egui::Event::Text("m".into())]);
        assert!(app.intellisense.popup_open());
        let before = app.editor_text.clone();
        frame(&mut app, &ctx, vec![key(egui::Key::Escape)]);
        assert!(!app.intellisense.popup_open());
        assert_eq!(app.editor_text, before);
        // Close the workspace first; Windows refuses to delete a folder
        // a background git or watcher handle still has open.
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn server_completions_fill_the_popup() {
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let dir =
            std::env::temp_dir().join(format!("oxide-intellisense-lsp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("server.py");
        std::fs::write(&script, crate::lsp::tests::MOCK_SERVER).unwrap();
        std::env::set_var("OXIDE_LSP_LUA", format!("python3 -I {}", script.display()));
        let file = dir.join("init.lua");
        std::fs::write(&file, "local x = 1\n").unwrap();
        let ctx = egui::Context::default();
        let mut app = OxideApp::empty(&ctx);
        app.open_folder(&dir);
        app.open_file(&file);
        let active = app.active.clone().unwrap();
        let id = egui::Id::new(("source-editor", &active));
        let deadline = Instant::now() + Duration::from_secs(15);
        while !app.lsp.is_ready(&active) {
            frame(&mut app, &ctx, vec![]);
            app.lsp.poll();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let end = app.editor_text.chars().count();
        set_cursor(&ctx, id, end..end);
        frame(&mut app, &ctx, vec![]);
        frame(&mut app, &ctx, vec![egui::Event::Text("b".into())]);
        while !app
            .intellisense
            .popup
            .as_ref()
            .is_some_and(|p| p.items.iter().any(|i| i.source == Source::Server))
        {
            app.lsp.poll();
            frame(&mut app, &ctx, vec![]);
            assert!(Instant::now() < deadline, "no server completion");
            std::thread::sleep(Duration::from_millis(10));
        }
        let popup = app.intellisense.popup.as_ref().unwrap();
        assert_eq!(popup.items[popup.filtered[0]].label, "build");
        frame(&mut app, &ctx, vec![key(egui::Key::Tab)]);
        assert!(
            app.editor_text.ends_with("\nbuild"),
            "{:?}",
            app.editor_text
        );
        app.lsp.shutdown_all();
        std::env::remove_var("OXIDE_LSP_LUA");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
