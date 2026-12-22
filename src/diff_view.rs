//! Diff editor shared by the Git diff and the local "diff vs saved" view.
//!
//! Changed lines are paired side by side (or stacked inline) with the
//! words that changed picked out, syntax colours on both sides, a hatched
//! filler where one side has no line, unchanged regions folded away, an
//! overview ruler and per-hunk actions in the centre lane.

use crate::diff::{self, DiffTag};
use crate::highlight::{self, tokenize_line, SyntaxOptions, Tok};
use crate::icons::{self, ci};
use crate::languages::Language;
use crate::theme::{mix, Theme};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CursorIcon, FontId, Id, Rect, Response, Sense, Stroke, Ui,
};
use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

/// Unchanged lines kept around each change when folding.
const CONTEXT: usize = 3;
/// Shorter unchanged runs are never folded.
const MIN_FOLD: usize = 4;
/// Display budget per line; longer lines are cut for layout only.
const MAX_VIEW_CHARS: usize = 2000;
const TAB: usize = 4;
const TOOLBAR_H: f32 = 40.0;
const TITLES_H: f32 = 26.0;
const LANE_W: f32 = 46.0;
const RULER_W: f32 = 12.0;

// Codicons used only here.
const ARROW_UP: char = '\u{eaa1}';
const ARROW_DOWN: char = '\u{ea9a}';
const FOLD: char = '\u{eaf5}';
const UNFOLD: char = '\u{eb73}';
const DIFF_SINGLE: char = '\u{ec22}';

type Tokens = Vec<(Tok, Range<usize>)>;

/// Aligned rows for both layouts, computed once per pair of texts.
pub struct Model {
    /// Raw lines, used to build hunk results byte for byte.
    pub old: Vec<String>,
    pub new: Vec<String>,
    old_view: Vec<String>,
    new_view: Vec<String>,
    old_tok: Vec<Tokens>,
    new_tok: Vec<Tokens>,
    lang: Language,
    side: Vec<Row>,
    inline: Vec<Row>,
    pub hunks: Vec<Hunk>,
    pub added: usize,
    pub removed: usize,
    /// Longest display line, in characters.
    widest: usize,
}

#[derive(Clone, Default)]
struct Row {
    old: Option<usize>,
    new: Option<usize>,
    hunk: Option<usize>,
    /// Changed character ranges within the display line.
    old_marks: Vec<Range<usize>>,
    new_marks: Vec<Range<usize>>,
}

/// One block of consecutive changes: line ranges on each side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
    side_rows: Range<usize>,
    inline_rows: Range<usize>,
}

impl Model {
    pub fn build(old: Vec<String>, new: Vec<String>, lang: Language) -> Self {
        let rows = diff::diff_lines(&old, &new);
        let old_view: Vec<String> = old.iter().map(|l| expand(l)).collect();
        let new_view: Vec<String> = new.iter().map(|l| expand(l)).collect();
        let (mut side, mut inline, mut hunks) = (Vec::new(), Vec::new(), Vec::new());
        let (mut o, mut n, mut i) = (0usize, 0usize, 0usize);
        let (mut added, mut removed) = (0, 0);
        while i < rows.len() {
            if rows[i].tag == DiffTag::Equal {
                let r = Row {
                    old: rows[i].old_no,
                    new: rows[i].new_no,
                    ..Default::default()
                };
                side.push(r.clone());
                inline.push(r);
                o += 1;
                n += 1;
                i += 1;
                continue;
            }
            let (mut dels, mut ins) = (Vec::new(), Vec::new());
            while i < rows.len() && rows[i].tag != DiffTag::Equal {
                match rows[i].tag {
                    DiffTag::Delete => dels.push(rows[i].old_no.unwrap_or(o + dels.len())),
                    _ => ins.push(rows[i].new_no.unwrap_or(n + ins.len())),
                }
                i += 1;
            }
            let h = hunks.len();
            let side_start = side.len();
            let inline_start = inline.len();
            for k in 0..dels.len().max(ins.len()) {
                let (old_marks, new_marks) = match (dels.get(k), ins.get(k)) {
                    (Some(&a), Some(&b)) => word_marks(&old_view[a], &new_view[b]),
                    _ => (Vec::new(), Vec::new()),
                };
                side.push(Row {
                    old: dels.get(k).copied(),
                    new: ins.get(k).copied(),
                    hunk: Some(h),
                    old_marks,
                    new_marks,
                });
            }
            for (k, &d) in dels.iter().enumerate() {
                inline.push(Row {
                    old: Some(d),
                    hunk: Some(h),
                    old_marks: side[side_start + k].old_marks.clone(),
                    ..Default::default()
                });
            }
            for (k, &a) in ins.iter().enumerate() {
                inline.push(Row {
                    new: Some(a),
                    hunk: Some(h),
                    new_marks: side[side_start + k].new_marks.clone(),
                    ..Default::default()
                });
            }
            hunks.push(Hunk {
                old: o..o + dels.len(),
                new: n..n + ins.len(),
                side_rows: side_start..side.len(),
                inline_rows: inline_start..inline.len(),
            });
            o += dels.len();
            n += ins.len();
            removed += dels.len();
            added += ins.len();
        }
        let tokens = |lines: &[String]| {
            let mut state = None;
            lines
                .iter()
                .map(|l| tokenize_line(l, lang, &mut state))
                .collect::<Vec<_>>()
        };
        let widest = old_view
            .iter()
            .chain(&new_view)
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(0);
        Self {
            widest,
            old_tok: tokens(&old_view),
            new_tok: tokens(&new_view),
            lang,
            old,
            new,
            old_view,
            new_view,
            side,
            inline,
            hunks,
            added,
            removed,
        }
    }

    /// Old text with hunk `h` taken from the new side (stage a hunk).
    pub fn apply_hunk(&self, h: usize) -> String {
        let k = &self.hunks[h];
        splice(&self.old, k.old.clone(), &self.new[k.new.clone()])
    }

    /// New text with hunk `h` put back as it was (revert or unstage a hunk).
    pub fn revert_hunk(&self, h: usize) -> String {
        let k = &self.hunks[h];
        splice(&self.new, k.new.clone(), &self.old[k.old.clone()])
    }
}

fn splice(base: &[String], range: Range<usize>, with: &[String]) -> String {
    base[..range.start]
        .iter()
        .chain(with)
        .chain(&base[range.end..])
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Tabs to spaces on 4-column stops; very long lines are cut for layout.
fn expand(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut col = 0;
    for c in line.chars() {
        if col >= MAX_VIEW_CHARS {
            break;
        }
        if c == '\t' {
            let n = TAB - col % TAB;
            out.extend(std::iter::repeat_n(' ', n));
            col += n;
        } else {
            out.push(c);
            col += 1;
        }
    }
    out
}

/// Words, whitespace runs and single punctuation, as (char range, byte range).
fn words(s: &str) -> Vec<(Range<usize>, Range<usize>)> {
    #[derive(PartialEq)]
    enum Class {
        Word,
        Space,
        Other,
    }
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            Class::Word
        } else if c.is_whitespace() {
            Class::Space
        } else {
            Class::Other
        }
    };
    let mut out: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let mut last: Option<Class> = None;
    for (ci, (bi, c)) in s.char_indices().enumerate() {
        let k = class(c);
        let joins = k != Class::Other && last.as_ref() == Some(&k);
        match out.last_mut() {
            Some((cr, br)) if joins => {
                cr.end = ci + 1;
                br.end = bi + c.len_utf8();
            }
            _ => out.push((ci..ci + 1, bi..bi + c.len_utf8())),
        }
        last = Some(k);
    }
    out
}

/// Character ranges that differ between a paired old and new line. Lines
/// with little in common get no marks: the line tint already says it all.
fn word_marks(a: &str, b: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let (wa, wb) = (words(a), words(b));
    let (n, m) = (wa.len(), wb.len());
    if n == 0 || m == 0 || n * m > 250_000 {
        return (Vec::new(), Vec::new());
    }
    let w = m + 1;
    let mut dp = vec![0u16; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * w + j] = if a[wa[i].1.clone()] == b[wb[j].1.clone()] {
                dp[(i + 1) * w + j + 1] + 1
            } else {
                dp[(i + 1) * w + j].max(dp[i * w + j + 1])
            };
        }
    }
    let (mut keep_a, mut keep_b) = (vec![false; n], vec![false; m]);
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[wa[i].1.clone()] == b[wb[j].1.clone()] {
            keep_a[i] = true;
            keep_b[j] = true;
            i += 1;
            j += 1;
        } else if dp[(i + 1) * w + j] >= dp[i * w + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    let kept: usize = wa
        .iter()
        .zip(&keep_a)
        .filter(|(_, k)| **k)
        .map(|(t, _)| t.0.len())
        .sum();
    let longest = a.chars().count().max(b.chars().count()).max(1);
    if kept * 4 < longest {
        return (Vec::new(), Vec::new());
    }
    let ranges = |ws: &[(Range<usize>, Range<usize>)], keep: &[bool]| {
        let mut out: Vec<Range<usize>> = Vec::new();
        for (t, k) in ws.iter().zip(keep) {
            if *k {
                continue;
            }
            match out.last_mut() {
                Some(r) if r.end == t.0.start => r.end = t.0.end,
                _ => out.push(t.0.clone()),
            }
        }
        out
    };
    (ranges(&wa, &keep_a), ranges(&wb, &keep_b))
}

/// Keeps one built model while its inputs stay the same.
#[derive(Default)]
pub struct Cache {
    key: u64,
    model: Option<Arc<Model>>,
}

impl Cache {
    pub fn get(&mut self, key: u64, build: impl FnOnce() -> Model) -> Arc<Model> {
        match &self.model {
            Some(m) if self.key == key => m.clone(),
            _ => {
                let m = Arc::new(build());
                self.key = key;
                self.model = Some(m.clone());
                m
            }
        }
    }
}

/// Layout choices that persist across files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub inline: bool,
    pub fold: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            inline: false,
            fold: true,
        }
    }
}

/// What the two sides are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Index -> working tree.
    Unstaged,
    /// HEAD -> index.
    Staged,
    /// Last save -> buffer.
    Saved,
    /// Historical commit diff (read-only).
    Commit,
}

pub struct Spec<'a> {
    pub id: Id,
    pub rel: &'a Path,
    pub kind: Kind,
    /// Custom `(left, right)` labels overriding `sides(kind)` for commit diffs.
    pub labels: Option<(&'a str, &'a str)>,
    /// Per-hunk buttons; off when a side is missing (deleted files).
    pub hunk_actions: bool,
    pub can_discard: bool,
    pub error: Option<&'a str>,
    /// Optional commit metadata shown in `Kind::Commit` toolbars.
    pub commit_author: Option<&'a str>,
    pub commit_pr: Option<u64>,
    pub has_commit_url: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Close,
    OpenFile,
    OpenCommitWeb,
    OpenPrWeb,
    InspectCommit,
    StageFile,
    UnstageFile,
    /// Unstaged: discard the file's changes. Saved: revert to the save.
    DiscardFile,
    StageHunk(usize),
    UnstageHunk(usize),
    /// Unstaged: discard the hunk on disk. Saved: revert it in the buffer.
    RevertHunk(usize),
}

#[derive(Clone, Default)]
struct State {
    expanded: HashSet<usize>,
    current: usize,
    started: bool,
    /// Item index to bring into view next frame.
    reveal: Option<usize>,
    /// Absolute offset requested by the overview ruler.
    offset: Option<f32>,
    /// Shared horizontal scroll of both panes' code, in points.
    hscroll: f32,
}

enum Item {
    Row(usize),
    Fold(Range<usize>),
}

/// Rows to draw: unchanged runs away from changes collapse into one fold
/// row unless expanded. Also maps every row to the item that shows it.
fn items(rows: &[Row], fold: bool, expanded: &HashSet<usize>) -> (Vec<Item>, Vec<usize>) {
    let n = rows.len();
    let mut keep = vec![!fold; n];
    if fold {
        for (i, r) in rows.iter().enumerate() {
            if r.hunk.is_some() {
                for k in &mut keep[i.saturating_sub(CONTEXT)..(i + CONTEXT + 1).min(n)] {
                    *k = true;
                }
            }
        }
    }
    let (mut out, mut map) = (Vec::new(), vec![0; n]);
    let mut i = 0;
    while i < n {
        if keep[i] {
            map[i] = out.len();
            out.push(Item::Row(i));
            i += 1;
            continue;
        }
        let start = i;
        while i < n && !keep[i] {
            i += 1;
        }
        if i - start < MIN_FOLD || expanded.contains(&start) {
            for (r, m) in map.iter_mut().enumerate().take(i).skip(start) {
                *m = out.len();
                out.push(Item::Row(r));
            }
        } else {
            for m in &mut map[start..i] {
                *m = out.len();
            }
            out.push(Item::Fold(start..i));
        }
    }
    (out, map)
}

struct Palette {
    del_line: Color32,
    del_word: Color32,
    add_line: Color32,
    add_word: Color32,
    filler: Color32,
    hatch: Color32,
    lane: Color32,
    fold: Color32,
}

impl Palette {
    fn new(t: &Theme) -> Self {
        Self {
            del_line: mix(t.bg, t.git_deleted, 0.13),
            del_word: mix(t.bg, t.git_deleted, 0.34),
            add_line: mix(t.bg, t.git_added, 0.13),
            add_word: mix(t.bg, t.git_added, 0.34),
            filler: mix(t.bg, t.text, 0.025),
            hatch: mix(t.bg, t.text, 0.11),
            lane: mix(t.bg, t.sidebar, 0.6),
            fold: mix(t.bg, t.accent, 0.07),
        }
    }
}

/// Draw the diff editor filling `ui`; returns what the user asked for.
pub fn show(
    ui: &mut Ui,
    model: &Model,
    theme: &Theme,
    font_size: f32,
    prefs: &mut Prefs,
    spec: &Spec<'_>,
) -> Option<Action> {
    show_with_options(
        ui,
        model,
        theme,
        font_size,
        SyntaxOptions::simple(theme),
        prefs,
        spec,
    )
}

/// Draw the diff editor with explicit syntax & typography options.
pub fn show_with_options(
    ui: &mut Ui,
    model: &Model,
    theme: &Theme,
    font_size: f32,
    opts: SyntaxOptions,
    prefs: &mut Prefs,
    spec: &Spec<'_>,
) -> Option<Action> {
    let mut state: State = ui.data(|d| d.get_temp(spec.id)).unwrap_or_default();
    let mut action = None;
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    state.current = state.current.min(model.hunks.len().saturating_sub(1));

    // Alt+F5 / Shift+Alt+F5, as in VS Code.
    let (next_key, prev_key) = ui.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::ALT, egui::Key::F5),
            i.consume_key(egui::Modifiers::ALT | egui::Modifiers::SHIFT, egui::Key::F5),
        )
    });
    let mut nav: Option<bool> = None;
    if next_key {
        nav = Some(true);
    } else if prev_key {
        nav = Some(false);
    }

    toolbar(
        ui,
        model,
        theme,
        prefs,
        spec,
        &mut state,
        &mut nav,
        &mut action,
    );
    let inline = prefs.inline;
    let rows = if inline { &model.inline } else { &model.side };
    let (list, row_item) = items(rows, prefs.fold, &state.expanded);
    let first_item = |h: usize| {
        let k = &model.hunks[h];
        let r = if inline {
            k.inline_rows.start
        } else {
            k.side_rows.start
        };
        row_item.get(r).copied().unwrap_or(0)
    };
    if !state.started {
        state.started = true;
        if !model.hunks.is_empty() {
            state.reveal = Some(first_item(0));
        }
    }
    if let Some(forward) = nav {
        if !model.hunks.is_empty() {
            let n = model.hunks.len();
            state.current = if forward {
                (state.current + 1) % n
            } else {
                (state.current + n - 1) % n
            };
            state.reveal = Some(first_item(state.current));
        }
    }

    if let Some(err) = spec.error {
        message(ui, theme, ci::INFO, err);
        ui.data_mut(|d| d.insert_temp(spec.id, state));
        return action;
    }
    if model.hunks.is_empty() {
        message(
            ui,
            theme,
            ci::CHECK,
            "No changes. Both sides are identical.",
        );
        ui.data_mut(|d| d.insert_temp(spec.id, state));
        return action;
    }

    let pal = Palette::new(theme);
    let font = FontId::monospace(font_size);
    let (row_h, char_w) = ui.fonts(|f| {
        let base_h = opts.line_height.unwrap_or_else(|| f.row_height(&font));
        (
            (base_h + 2.0).max(f.row_height(&font) + 4.0),
            f.glyph_width(&font, '0') + opts.letter_spacing,
        )
    });
    let digits = model
        .old
        .len()
        .max(model.new.len())
        .max(1)
        .to_string()
        .len() as f32;
    let num_w = digits * char_w + 18.0;

    if !inline {
        pane_titles(ui, theme, spec);
    }

    let full = ui.available_rect_before_wrap();
    let ruler = Rect::from_min_max(pos2(full.right() - RULER_W, full.top()), full.max);
    let mut body = full;
    body.max.x = ruler.left();

    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(spec.id.with("scroll"))
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(item) = state.reveal.take() {
        // Near the top: keep line 1 in view rather than scrolling a little.
        let y = if (item + 1) as f32 * row_h < body.height() * 0.7 {
            0.0
        } else {
            item.saturating_sub(CONTEXT) as f32 * row_h
        };
        scroll = scroll.vertical_scroll_offset(y);
    } else if let Some(y) = state.offset.take() {
        scroll = scroll.vertical_scroll_offset(y.max(0.0));
    }
    let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body));
    body_ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let width = body.width();
    // Horizontal scrolling moves the code of both panes together.
    let code_w = if inline {
        width - LANE_W - num_w * 2.0 - 28.0
    } else {
        (width - LANE_W) / 2.0 - num_w - 14.0
    };
    let max_h = (model.widest as f32 * char_w + 24.0 - code_w).max(0.0);
    if ui.rect_contains_pointer(body) {
        let dx = ui.input(|i| i.smooth_scroll_delta.x);
        state.hscroll -= dx;
    }
    state.hscroll = state.hscroll.clamp(0.0, max_h);
    let hscroll = state.hscroll;
    let output = scroll.show_rows(&mut body_ui, row_h, list.len(), |ui, visible| {
        for item in &list[visible] {
            let (rect, resp) = ui.allocate_exact_size(vec2(width, row_h), Sense::click());
            match item {
                Item::Fold(range) => {
                    if fold_row(ui, rect, &resp, theme, &pal, range.len()) {
                        state.expanded.insert(range.start);
                    }
                }
                Item::Row(r) => {
                    let row = &rows[*r];
                    let geo = Geo {
                        font: &font,
                        opts,
                        num_w,
                        row_h,
                        hscroll,
                    };
                    if inline {
                        inline_row(ui, rect, model, row, theme, &pal, &geo);
                    } else {
                        side_row(ui, rect, model, row, theme, &pal, &geo);
                    }
                    if let Some(h) = row.hunk {
                        let first = if inline {
                            model.hunks[h].inline_rows.start
                        } else {
                            model.hunks[h].side_rows.start
                        };
                        if *r == first && spec.hunk_actions {
                            let lane = if inline {
                                Rect::from_min_size(rect.min, vec2(LANE_W, row_h))
                            } else {
                                let half = (rect.width() - LANE_W) / 2.0;
                                Rect::from_min_size(
                                    pos2(rect.left() + half, rect.top()),
                                    vec2(LANE_W, row_h),
                                )
                            };
                            if let Some(a) = hunk_buttons(ui, lane, theme, spec, h) {
                                state.current = h;
                                action = Some(a);
                            }
                        }
                    }
                }
            }
        }
    });

    // Overview ruler: every hunk at its place in the whole list.
    let content_h = (list.len() as f32 * row_h).max(1.0);
    let p = ui.painter_at(ruler);
    p.rect_filled(ruler, 0.0, mix(theme.bg, theme.text, 0.025));
    p.vline(
        ruler.left(),
        ruler.y_range(),
        Stroke::new(1.0_f32, theme.border),
    );
    let scale = ruler.height() / content_h.max(ruler.height());
    for k in &model.hunks {
        let rr = if inline {
            k.inline_rows.clone()
        } else {
            k.side_rows.clone()
        };
        let ir = &row_item;
        let y0 = ruler.top() + ir[rr.start] as f32 * row_h * scale;
        let y1 = (ruler.top() + (ir[rr.end - 1] + 1) as f32 * row_h * scale).max(y0 + 3.0);
        let mid = ruler.center().x;
        let has_del = !k.old.is_empty();
        let has_add = !k.new.is_empty();
        let l = Rect::from_x_y_ranges(ruler.left() + 2.0..=mid, y0..=y1);
        let r = Rect::from_x_y_ranges(mid..=ruler.right() - 1.0, y0..=y1);
        match (has_del, has_add) {
            (true, true) => {
                p.rect_filled(l, 0.0, theme.git_deleted);
                p.rect_filled(r, 0.0, theme.git_added);
            }
            (true, false) => {
                p.rect_filled(l.union(r), 0.0, theme.git_deleted);
            }
            _ => {
                p.rect_filled(l.union(r), 0.0, theme.git_added);
            }
        }
    }
    let view_h = output.inner_rect.height();
    if content_h > view_h {
        let top = ruler.top() + output.state.offset.y * scale;
        let thumb = Rect::from_x_y_ranges(
            ruler.x_range(),
            top..=(top + view_h * scale).min(ruler.bottom()),
        );
        p.rect_filled(thumb, 0.0, theme.text.gamma_multiply(0.09));
    }
    let r = ui.interact(ruler, spec.id.with("ruler"), Sense::click_and_drag());
    if let Some(pos) = r.interact_pointer_pos() {
        if r.clicked() || r.dragged() {
            let frac = ((pos.y - ruler.top()) / ruler.height()).clamp(0.0, 1.0);
            state.offset = Some(frac * content_h - view_h / 2.0);
            ui.ctx().request_repaint();
        }
    }

    ui.data_mut(|d| d.insert_temp(spec.id, state));
    action
}

struct Geo<'a> {
    font: &'a FontId,
    opts: SyntaxOptions,
    num_w: f32,
    row_h: f32,
    hscroll: f32,
}

#[allow(clippy::too_many_arguments)]
fn toolbar(
    ui: &mut Ui,
    model: &Model,
    theme: &Theme,
    prefs: &mut Prefs,
    spec: &Spec<'_>,
    state: &mut State,
    nav: &mut Option<bool>,
    action: &mut Option<Action>,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TOOLBAR_H), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, theme.bg);
    p.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0_f32, theme.border),
    );

    // Right cluster first so the path never runs under the buttons.
    let mut right = rect.shrink2(vec2(10.0, 0.0));
    let cy = rect.center().y;
    let button = |right: &mut Rect, glyph: char, tip: &str, on: bool, enabled: bool| -> bool {
        let r = Rect::from_center_size(pos2(right.right() - 13.0, cy), vec2(26.0, 26.0));
        right.max.x -= 28.0;
        icon_button(ui, r, glyph, tip, on, enabled, theme).clicked()
    };
    if button(&mut right, ci::CLOSE, "Close Diff", false, true) {
        *action = Some(Action::Close);
    }
    match spec.kind {
        Kind::Unstaged => {
            if button(
                &mut right,
                ci::DISCARD,
                "Discard Changes in File…",
                false,
                spec.can_discard,
            ) {
                *action = Some(Action::DiscardFile);
            }
            if button(&mut right, ci::ADD, "Stage File", false, true) {
                *action = Some(Action::StageFile);
            }
        }
        Kind::Staged => {
            if button(&mut right, ci::REMOVE, "Unstage File", false, true) {
                *action = Some(Action::UnstageFile);
            }
        }
        Kind::Saved => {
            if button(
                &mut right,
                ci::DISCARD,
                "Revert File to Last Save",
                false,
                model.added + model.removed > 0,
            ) {
                *action = Some(Action::DiscardFile);
            }
        }
        Kind::Commit => {
            if spec.has_commit_url
                && button(
                    &mut right,
                    ci::LINK_EXTERNAL,
                    "Open Commit on Web",
                    false,
                    true,
                )
            {
                *action = Some(Action::OpenCommitWeb);
            }
            if let Some(pr) = spec.commit_pr {
                if spec.has_commit_url
                    && button(
                        &mut right,
                        ci::GIT_PULL_REQUEST,
                        &format!("Open Pull Request #{pr}"),
                        false,
                        true,
                    )
                {
                    *action = Some(Action::OpenPrWeb);
                }
            }
            if button(
                &mut right,
                ci::GIT_COMMIT,
                "Show Commit & PR Details",
                false,
                true,
            ) {
                *action = Some(Action::InspectCommit);
            }
        }
    }
    if spec.kind != Kind::Saved && button(&mut right, ci::GO_TO_FILE, "Open File", false, true) {
        *action = Some(Action::OpenFile);
    }
    right.max.x -= 6.0;
    divider(ui, right.right() + 3.0, rect, theme);
    right.max.x -= 6.0;
    if button(
        &mut right,
        if prefs.inline {
            ci::SPLIT_HORIZONTAL
        } else {
            DIFF_SINGLE
        },
        if prefs.inline {
            "Show Side by Side"
        } else {
            "Show Inline"
        },
        false,
        true,
    ) {
        prefs.inline = !prefs.inline;
        state.reveal = None;
    }
    if button(
        &mut right,
        if prefs.fold { UNFOLD } else { FOLD },
        if prefs.fold {
            "Show Unchanged Regions"
        } else {
            "Collapse Unchanged Regions"
        },
        prefs.fold,
        true,
    ) {
        prefs.fold = !prefs.fold;
        state.expanded.clear();
    }
    right.max.x -= 6.0;
    divider(ui, right.right() + 3.0, rect, theme);
    right.max.x -= 6.0;
    let has = !model.hunks.is_empty();
    if button(&mut right, ARROW_DOWN, "Next Change (Alt+F5)", false, has) {
        *nav = Some(true);
    }
    if button(
        &mut right,
        ARROW_UP,
        "Previous Change (Shift+Alt+F5)",
        false,
        has,
    ) {
        *nav = Some(false);
    }
    if has {
        let txt = format!("{} of {}", state.current + 1, model.hunks.len());
        let g = p.layout_no_wrap(txt, FontId::proportional(11.5), theme.dim);
        p.galley(
            pos2(
                right.right() - g.size().x - 4.0,
                rect.center().y - g.size().y / 2.0,
            ),
            g.clone(),
            theme.dim,
        );
        right.max.x -= g.size().x + 10.0;
    }

    // Left: file, comparison, counts.
    let mut x = rect.left() + 14.0;
    let name = spec
        .rel
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ir = Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(16.0, 16.0));
    icons::draw_file_icon(&p, ir, &name);
    x += 24.0;
    let limit = right.right() - 8.0;
    let mut put = |text: String, font: FontId, color: Color32, gap: f32| {
        if x >= limit {
            return;
        }
        let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(limit - x);
        let g = p.layout_job(job);
        let w = g.size().x;
        p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, color);
        x += w + gap;
    };
    put(
        name,
        FontId::new(13.0, egui::FontFamily::Name("bold".into())),
        theme.text,
        8.0,
    );
    if let Some(dir) = spec.rel.parent().filter(|d| !d.as_os_str().is_empty()) {
        put(
            dir.to_string_lossy().into_owned(),
            FontId::proportional(12.0),
            theme.dim,
            12.0,
        );
    }
    let (from, to) = spec.labels.unwrap_or_else(|| sides(spec.kind));
    put(
        format!("{from}  →  {to}"),
        FontId::proportional(11.5),
        mix(theme.dim, theme.bg, 0.15),
        14.0,
    );
    if spec.error.is_none() {
        put(
            format!("+{}", model.added),
            FontId::monospace(11.5),
            theme.git_added,
            6.0,
        );
        put(
            format!("−{}", model.removed),
            FontId::monospace(11.5),
            theme.git_deleted,
            12.0,
        );
    }
    if let Some(author) = spec.commit_author {
        put(
            author.to_owned(),
            FontId::proportional(11.5),
            theme.dim,
            8.0,
        );
    }
    if let Some(pr) = spec.commit_pr {
        put(
            format!("PR #{pr}"),
            FontId::proportional(11.5),
            theme.accent,
            6.0,
        );
    }
}

fn sides(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Unstaged => ("Index", "Working Tree"),
        Kind::Staged => ("HEAD", "Staged"),
        Kind::Saved => ("Last Save", "Current"),
        Kind::Commit => ("Parent", "Commit"),
    }
}

fn divider(ui: &Ui, x: f32, rect: Rect, theme: &Theme) {
    ui.painter().vline(
        x,
        rect.center().y - 9.0..=rect.center().y + 9.0,
        Stroke::new(1.0_f32, theme.border),
    );
}

fn icon_button(
    ui: &Ui,
    r: Rect,
    glyph: char,
    tip: &str,
    on: bool,
    enabled: bool,
    theme: &Theme,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(r, ui.id().with(("diff-tool", tip)), sense);
    let resp = if enabled {
        resp.on_hover_text(tip)
            .on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    let p = ui.painter();
    if on {
        p.rect_filled(r.shrink(2.0), 5.0, mix(theme.bg, theme.accent, 0.16));
    } else if enabled && resp.hovered() {
        p.rect_filled(r.shrink(2.0), 5.0, theme.list_active);
    }
    let color = if !enabled {
        theme.dim.gamma_multiply(0.45)
    } else if on {
        theme.accent
    } else {
        theme.text
    };
    icons::codicon(p, r.center(), glyph, 16.0, color);
    resp
}

/// Small labels over each pane, so it is always clear which side is which.
fn pane_titles(ui: &mut Ui, theme: &Theme, spec: &Spec<'_>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), TITLES_H), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, theme.bg);
    p.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0_f32, theme.border),
    );
    let w = rect.width() - RULER_W;
    let half = (w - LANE_W) / 2.0;
    let (from, to) = spec.labels.unwrap_or_else(|| sides(spec.kind));
    for (x, label, color) in [
        (rect.left(), from, theme.git_deleted),
        (rect.left() + half + LANE_W, to, theme.git_added),
    ] {
        p.circle_filled(pos2(x + 16.0, rect.center().y), 3.0, color);
        p.text(
            pos2(x + 26.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(11.5),
            theme.dim,
        );
    }
    let lane = Rect::from_x_y_ranges(
        rect.left() + half..=rect.left() + half + LANE_W,
        rect.y_range(),
    );
    p.rect_filled(lane, 0.0, Palette::new(theme).lane);
}

fn message(ui: &mut Ui, theme: &Theme, glyph: char, text: &str) {
    let rect = ui.available_rect_before_wrap();
    let p = ui.painter_at(rect);
    let c = pos2(
        rect.center().x,
        rect.top() + rect.height().min(420.0) * 0.45,
    );
    icons::codicon(&p, c - vec2(0.0, 22.0), glyph, 28.0, theme.dim);
    p.text(
        c + vec2(0.0, 12.0),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        theme.dim,
    );
}

fn fold_row(
    ui: &Ui,
    rect: Rect,
    resp: &Response,
    theme: &Theme,
    pal: &Palette,
    count: usize,
) -> bool {
    let p = ui.painter_at(rect);
    let hovered = resp.hovered();
    let band = rect.shrink2(vec2(0.0, 2.0));
    p.rect_filled(
        band,
        0.0,
        if hovered {
            mix(pal.fold, theme.accent, 0.12)
        } else {
            pal.fold
        },
    );
    let color = if hovered { theme.text } else { theme.dim };
    icons::codicon(
        &p,
        pos2(rect.left() + 22.0, rect.center().y),
        UNFOLD,
        14.0,
        color,
    );
    p.text(
        pos2(rect.left() + 38.0, rect.center().y),
        Align2::LEFT_CENTER,
        format!(
            "{count} unchanged line{}",
            if count == 1 { "" } else { "s" }
        ),
        FontId::proportional(11.5),
        color,
    );
    let clicked = resp.clicked();
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    clicked
}

/// Diagonal stripes for "no line on this side", continuous across rows.
fn hatch(p: &egui::Painter, rect: Rect, pal: &Palette) {
    p.rect_filled(rect, 0.0, pal.filler);
    let step = 7.0;
    let p = p.with_clip_rect(rect.intersect(p.clip_rect()));
    let first = ((rect.left() + rect.top()) / step).floor() as i64;
    let last = ((rect.right() + rect.bottom()) / step).ceil() as i64;
    for k in first..=last {
        let c = k as f32 * step;
        p.line_segment(
            [
                pos2(c - rect.bottom(), rect.bottom()),
                pos2(c - rect.top(), rect.top()),
            ],
            Stroke::new(1.0_f32, pal.hatch),
        );
    }
}

/// Syntax-coloured line with word marks painted behind the changed parts.
#[allow(clippy::too_many_arguments)]
fn code(
    p: &egui::Painter,
    x: f32,
    rect: Rect,
    text: &str,
    tokens: &Tokens,
    marks: &[Range<usize>],
    mark_color: Color32,
    theme: &Theme,
    font: &FontId,
    lang: Language,
    opts: SyntaxOptions,
) {
    let mut job = egui::text::LayoutJob::default();
    let base = egui::text::TextFormat {
        font_id: font.clone(),
        color: theme.text,
        extra_letter_spacing: opts.letter_spacing,
        line_height: opts.line_height,
        ..Default::default()
    };
    let mut depth = 0usize;
    highlight::append_line_tokens(
        &mut job, text, tokens, lang, theme, &base, opts, &mut depth, None,
    );
    job.wrap.max_width = f32::INFINITY;
    let galley = p.layout_job(job);
    let top = rect.center().y - galley.size().y / 2.0;
    for m in marks {
        let a = galley
            .pos_from_cursor(egui::text::CCursor::new(m.start))
            .left();
        let b = galley
            .pos_from_cursor(egui::text::CCursor::new(m.end))
            .left();
        let r = Rect::from_x_y_ranges(
            x + a..=x + b.max(a + 2.0),
            rect.top() + 1.0..=rect.bottom() - 1.0,
        );
        p.rect_filled(r, 2.0, mark_color);
    }
    p.galley(pos2(x, top), galley, theme.text);
}

fn number(
    p: &egui::Painter,
    right: f32,
    rect: Rect,
    n: Option<usize>,
    color: Color32,
    font: &FontId,
) {
    if let Some(n) = n {
        p.text(
            pos2(right, rect.center().y),
            Align2::RIGHT_CENTER,
            (n + 1).to_string(),
            font.clone(),
            color,
        );
    }
}

fn side_row(
    ui: &Ui,
    rect: Rect,
    model: &Model,
    row: &Row,
    theme: &Theme,
    pal: &Palette,
    geo: &Geo<'_>,
) {
    let half = (rect.width() - LANE_W) / 2.0;
    let left = Rect::from_min_size(rect.min, vec2(half, geo.row_h));
    let lane = Rect::from_min_size(pos2(left.right(), rect.top()), vec2(LANE_W, geo.row_h));
    let right = Rect::from_min_max(pos2(lane.right(), rect.top()), rect.max);
    let changed = row.hunk.is_some();
    let p = ui.painter();
    p.rect_filled(lane, 0.0, pal.lane);
    for (pane, line, view, tok, marks, line_bg, word_bg, accent) in [
        (
            left,
            row.old,
            &model.old_view,
            &model.old_tok,
            &row.old_marks,
            pal.del_line,
            pal.del_word,
            theme.git_deleted,
        ),
        (
            right,
            row.new,
            &model.new_view,
            &model.new_tok,
            &row.new_marks,
            pal.add_line,
            pal.add_word,
            theme.git_added,
        ),
    ] {
        let pp = ui.painter_at(pane);
        match line {
            None => hatch(&pp, pane, pal),
            Some(l) => {
                if changed {
                    pp.rect_filled(pane, 0.0, line_bg);
                    pp.rect_filled(
                        Rect::from_min_size(pane.min, vec2(3.0, pane.height())),
                        0.0,
                        accent,
                    );
                }
                let num_color = if changed {
                    mix(theme.gutter, accent, 0.55)
                } else {
                    theme.gutter
                };
                number(
                    &pp,
                    pane.left() + geo.num_w,
                    pane,
                    Some(l),
                    num_color,
                    geo.font,
                );
                let x = pane.left() + geo.num_w + 14.0;
                let code_rect = Rect::from_min_max(pos2(x, pane.top()), pane.max);
                let cp = ui.painter_at(code_rect);
                code(
                    &cp,
                    x - geo.hscroll,
                    pane,
                    &view[l],
                    &tok[l],
                    if changed { marks } else { &[] },
                    word_bg,
                    theme,
                    geo.font,
                    model.lang,
                    geo.opts,
                );
            }
        }
    }
    p.vline(
        lane.left(),
        rect.y_range(),
        Stroke::new(1.0_f32, theme.border),
    );
    p.vline(
        lane.right(),
        rect.y_range(),
        Stroke::new(1.0_f32, theme.border),
    );
}

fn inline_row(
    ui: &Ui,
    rect: Rect,
    model: &Model,
    row: &Row,
    theme: &Theme,
    pal: &Palette,
    geo: &Geo<'_>,
) {
    let p = ui.painter_at(rect);
    let lane = Rect::from_min_size(rect.min, vec2(LANE_W, geo.row_h));
    p.rect_filled(lane, 0.0, pal.lane);
    let (bg, word, accent, sign) = match (row.old, row.new, row.hunk.is_some()) {
        (Some(_), None, true) => (Some(pal.del_line), pal.del_word, theme.git_deleted, "−"),
        (None, Some(_), true) => (Some(pal.add_line), pal.add_word, theme.git_added, "+"),
        _ => (None, pal.add_word, theme.gutter, ""),
    };
    let body = Rect::from_min_max(pos2(lane.right(), rect.top()), rect.max);
    if let Some(bg) = bg {
        p.rect_filled(body, 0.0, bg);
        p.rect_filled(
            Rect::from_min_size(body.min, vec2(3.0, body.height())),
            0.0,
            accent,
        );
    }
    let num_color = if bg.is_some() {
        mix(theme.gutter, accent, 0.55)
    } else {
        theme.gutter
    };
    let x0 = body.left();
    number(&p, x0 + geo.num_w, rect, row.old, num_color, geo.font);
    number(&p, x0 + geo.num_w * 2.0, rect, row.new, num_color, geo.font);
    p.text(
        pos2(x0 + geo.num_w * 2.0 + 14.0, rect.center().y),
        Align2::CENTER_CENTER,
        sign,
        geo.font.clone(),
        accent,
    );
    let x = x0 + geo.num_w * 2.0 + 28.0;
    let code_rect = Rect::from_min_max(pos2(x, rect.top()), rect.max);
    let cp = ui.painter_at(code_rect);
    let (view, tok, line, marks) = match (row.old, row.new) {
        (Some(l), None) => (&model.old_view, &model.old_tok, l, &row.old_marks),
        (_, Some(l)) => (&model.new_view, &model.new_tok, l, &row.new_marks),
        (None, None) => return,
    };
    code(
        &cp,
        x - geo.hscroll,
        rect,
        &view[line],
        &tok[line],
        if bg.is_some() { marks } else { &[] },
        word,
        theme,
        geo.font,
        model.lang,
        geo.opts,
    );
    p.vline(
        lane.right(),
        rect.y_range(),
        Stroke::new(1.0_f32, theme.border),
    );
}

/// Stage / revert / unstage buttons drawn on a hunk's first row.
fn hunk_buttons(ui: &Ui, lane: Rect, theme: &Theme, spec: &Spec<'_>, h: usize) -> Option<Action> {
    let buttons: &[(char, &str, Action)] = match spec.kind {
        Kind::Unstaged => &[
            (ci::ADD, "Stage Change", Action::StageHunk(h)),
            (ci::DISCARD, "Discard Change", Action::RevertHunk(h)),
        ],
        Kind::Staged => &[(ci::REMOVE, "Unstage Change", Action::UnstageHunk(h))],
        Kind::Saved => &[(ci::DISCARD, "Revert Change", Action::RevertHunk(h))],
        Kind::Commit => &[],
    };
    let size = 20.0;
    let total = buttons.len() as f32 * size + (buttons.len() as f32 - 1.0) * 2.0;
    let mut x = lane.center().x - total / 2.0;
    let mut out = None;
    for (glyph, tip, act) in buttons {
        let r = Rect::from_min_size(pos2(x, lane.center().y - size / 2.0), vec2(size, size));
        x += size + 2.0;
        let resp = ui
            .interact(r, spec.id.with(("hunk", h, *tip)), Sense::click())
            .on_hover_text(*tip)
            .on_hover_cursor(CursorIcon::PointingHand);
        let p = ui.painter();
        let (bg, fg) = if resp.hovered() {
            (theme.accent, on_accent(theme.accent))
        } else {
            (mix(theme.bg, theme.text, 0.08), theme.text)
        };
        p.rect_filled(r, 5.0, bg);
        icons::codicon(p, r.center(), *glyph, 14.0, fg);
        if resp.clicked() {
            out = Some(*act);
        }
    }
    out
}

fn on_accent(c: Color32) -> Color32 {
    if c.r() as u16 * 3 + c.g() as u16 * 6 + c.b() as u16 > 1600 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

/// Split text into lines exactly as `join("\n")` restores it; a missing
/// side has no lines at all.
pub fn lines(text: Option<&str>) -> Vec<String> {
    text.map(|t| t.split('\n').map(str::to_owned).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(a: &str, b: &str) -> Model {
        Model::build(lines(Some(a)), lines(Some(b)), Language::Rust)
    }

    #[test]
    fn modified_lines_pair_side_by_side() {
        let m = model("a\nold line\nc\n", "a\nnew line\nc\n");
        assert_eq!(m.hunks.len(), 1);
        let paired: Vec<_> = m.side.iter().filter(|r| r.hunk.is_some()).collect();
        assert_eq!(paired.len(), 1);
        assert_eq!((paired[0].old, paired[0].new), (Some(1), Some(1)));
        // Only the changed word is marked, not the shared " line".
        assert_eq!(paired[0].old_marks, vec![0..3]);
        assert_eq!(paired[0].new_marks, vec![0..3]);
        // Inline stacks the deletion above the insertion.
        let inl: Vec<_> = m.inline.iter().filter(|r| r.hunk.is_some()).collect();
        assert_eq!((inl[0].old, inl[0].new), (Some(1), None));
        assert_eq!((inl[1].old, inl[1].new), (None, Some(1)));
    }

    #[test]
    fn uneven_blocks_leave_filler_on_the_short_side() {
        let m = model("a\nb\nz\n", "a\nx\ny\nw\nz\n");
        let block: Vec<_> = m.side.iter().filter(|r| r.hunk.is_some()).collect();
        assert_eq!(block.len(), 3);
        assert!(block[1].old.is_none() && block[2].old.is_none());
        assert_eq!((m.added, m.removed), (3, 1));
    }

    #[test]
    fn hunks_apply_and_revert_byte_for_byte() {
        let old = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";
        let new = "one\nTWO\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\n";
        let m = model(old, new);
        assert_eq!(m.hunks.len(), 2);
        // Staging only the first hunk takes TWO but not eleven.
        assert_eq!(
            m.apply_hunk(0),
            "one\nTWO\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n"
        );
        // Reverting the second keeps TWO and drops eleven.
        assert_eq!(
            m.revert_hunk(1),
            "one\nTWO\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n"
        );
        // Applying every hunk reproduces the new text exactly.
        let all = model(old, new);
        let staged = Model::build(
            lines(Some(&all.apply_hunk(0))),
            lines(Some(new)),
            Language::Rust,
        );
        assert_eq!(staged.apply_hunk(0), new);
    }

    #[test]
    fn unrelated_lines_get_no_word_marks() {
        let (a, b) = word_marks("let total = compute(x);", "}");
        assert!(a.is_empty() && b.is_empty());
    }

    #[test]
    fn folding_keeps_context_and_counts_hidden_rows() {
        let old: String = (0..40).map(|i| format!("l{i}\n")).collect();
        let new = old.replace("l20\n", "changed\n");
        let m = model(&old, &new);
        let (list, map) = items(&m.side, true, &HashSet::new());
        let folds: Vec<_> = list
            .iter()
            .filter_map(|i| match i {
                Item::Fold(r) => Some(r.len()),
                Item::Row(_) => None,
            })
            .collect();
        // 41 rows (40 lines and the empty one after the last newline): the
        // change is row 20, so rows 0..17 and 24..41 fold away.
        assert_eq!(folds, vec![17, 17]);
        assert_eq!(map.len(), m.side.len());
        let (all, _) = items(&m.side, false, &HashSet::new());
        assert_eq!(all.len(), m.side.len());
    }

    #[test]
    fn tabs_expand_to_stops() {
        assert_eq!(expand("\tx"), "    x");
        assert_eq!(expand("ab\tc"), "ab  c");
    }
}
