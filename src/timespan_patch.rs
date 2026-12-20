//! 3-way surgical reverse-patch engine for removing code written during an
//! earlier timespan without clobbering newer edits made afterwards.
//!
//! All analysis is anchored on `after` (the state right at the end of the
//! selected timespan):
//! - `diff(after -> before)` captures the inverse of the timespan.
//! - `diff(after -> current)` captures edits made after the timespan.
//!
//! Each synchronized region is classified as:
//! - [`HunkKind::Clean`]: untouched since the timespan (auto-selected to remove).
//! - [`HunkKind::AlreadyReverted`]: already equals `before` (no-op).
//! - [`HunkKind::Overwritten`]: none of the timespan's lines survive (auto-skipped).
//! - [`HunkKind::PartialOverlap`]: some timespan lines still survive alongside
//!   newer edits (defaults to `KeepCurrent`; user may pick `StripUntouched` or
//!   `RestoreBefore`).

use std::ops::Range;
use std::path::PathBuf;

use crate::diff::{self, DiffTag};

const FALLBACK_LINE_LIMIT: usize = 20_000;

/// Inputs for planning one file's surgical un-patch.
#[derive(Clone, Debug)]
pub struct FileSpec {
    pub rel_path: PathBuf,
    #[allow(dead_code)]
    pub original_path: Option<PathBuf>,
    /// File contents just before the timespan (`None` if created in span).
    pub before: Option<String>,
    /// File contents right after the timespan (`None` if deleted in span).
    pub after: Option<String>,
    /// Live file contents right now (open buffer or disk; `None` if absent).
    pub current: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileLifecycle {
    Modified,
    CreatedInSpan,
    DeletedInSpan,
    DeletedLater,
    RecreatedLater,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HunkKind {
    Clean,
    PartialOverlap,
    Overwritten,
    AlreadyReverted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HunkResolution {
    KeepCurrent,
    Remove,
    StripUntouched,
    RestoreBefore,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchHunk {
    pub id: usize,
    pub kind: HunkKind,
    pub resolution: HunkResolution,
    /// Line range in `FilePlan::current_lines` replaced by this hunk.
    pub current_range: Range<usize>,
    pub before_lines: Vec<String>,
    pub after_lines: Vec<String>,
    pub current_lines: Vec<String>,
    /// Surgically stripped replacement (keeps newer lines while dropping
    /// verbatim timespan-introduced lines), when distinct from both `current`
    /// and `before`.
    pub stripped_lines: Option<Vec<String>>,
}

impl PatchHunk {
    pub fn is_active(&self) -> bool {
        self.resolution != HunkResolution::KeepCurrent
    }

    pub fn replacement_lines(&self) -> &[String] {
        match self.resolution {
            HunkResolution::KeepCurrent => &self.current_lines,
            HunkResolution::Remove | HunkResolution::RestoreBefore => &self.before_lines,
            HunkResolution::StripUntouched => self
                .stripped_lines
                .as_deref()
                .unwrap_or(&self.current_lines),
        }
    }
}

#[derive(Clone, Debug)]
pub struct FilePlan {
    pub rel_path: PathBuf,
    pub included: bool,
    pub lifecycle: FileLifecycle,
    pub hunks: Vec<PatchHunk>,
    pub current_lines: Vec<String>,
    pub before_whole: Option<String>,
    pub after_whole: Option<String>,
    pub current_whole: Option<String>,
    pub crlf: bool,
    pub trailing_newline: bool,
    pub fallback_warning: bool,
    pub error: Option<String>,
}

impl FilePlan {
    pub fn has_effective_changes(&self) -> bool {
        if !self.included || self.error.is_some() {
            return false;
        }
        self.preview_text() != self.current_whole
    }

    pub fn count_by_kind(&self, kind: HunkKind) -> usize {
        self.hunks.iter().filter(|h| h.kind == kind).count()
    }

    /// Reconstruct the proposed file contents (`None` means delete file).
    pub fn preview_text(&self) -> Option<String> {
        if self.error.is_some() {
            return self.current_whole.clone();
        }
        match self.lifecycle {
            FileLifecycle::CreatedInSpan => {
                // Clean untouched creation: single Remove hunk deletes the file.
                if self.hunks.len() == 1
                    && self.current_whole == self.after_whole
                    && self.hunks[0].resolution == HunkResolution::Remove
                {
                    return None;
                }
            }
            FileLifecycle::DeletedInSpan => {
                if self.hunks.first().is_some_and(|h| h.is_active()) {
                    return self.before_whole.clone();
                }
                return None;
            }
            FileLifecycle::RecreatedLater => {
                if self
                    .hunks
                    .first()
                    .is_some_and(|h| h.resolution == HunkResolution::RestoreBefore)
                {
                    return self.before_whole.clone();
                }
                return self.current_whole.clone();
            }
            FileLifecycle::DeletedLater => return None,
            FileLifecycle::Modified => {}
        }

        if self.hunks.iter().all(|h| !h.is_active()) {
            return self.current_whole.clone();
        }
        let mut out: Vec<String> = Vec::with_capacity(self.current_lines.len());
        let mut pos = 0usize;
        for h in &self.hunks {
            let start = h.current_range.start.min(self.current_lines.len());
            let end = h.current_range.end.min(self.current_lines.len());
            if start > pos {
                out.extend_from_slice(&self.current_lines[pos..start]);
            }
            out.extend_from_slice(h.replacement_lines());
            pos = end;
        }
        if pos < self.current_lines.len() {
            out.extend_from_slice(&self.current_lines[pos..]);
        }
        Some(join_lines_preserving_eol(
            &out,
            self.crlf,
            self.trailing_newline,
        ))
    }
}

#[derive(Clone, Debug)]
pub struct SpanPlan {
    pub label: String,
    pub files: Vec<FilePlan>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlanCounts {
    pub files_affected: usize,
    pub clean_selected: usize,
    pub partial_total: usize,
    pub partial_active: usize,
    pub overwritten_skipped: usize,
}

impl SpanPlan {
    pub fn counts(&self) -> PlanCounts {
        let mut c = PlanCounts::default();
        for f in &self.files {
            if f.has_effective_changes() {
                c.files_affected += 1;
            }
            for h in &f.hunks {
                match h.kind {
                    HunkKind::Clean if f.included && h.is_active() => c.clean_selected += 1,
                    HunkKind::PartialOverlap => {
                        c.partial_total += 1;
                        if f.included && h.is_active() {
                            c.partial_active += 1;
                        }
                    }
                    HunkKind::Overwritten if !h.is_active() => c.overwritten_skipped += 1,
                    _ => {}
                }
            }
        }
        c
    }
}

/// Split text into lines while remembering CRLF vs LF and trailing newline.
pub fn split_lines_exact(text: &str) -> (Vec<String>, bool, bool) {
    if text.is_empty() {
        return (Vec::new(), false, false);
    }
    let crlf = text.contains("\r\n");
    let trailing_newline = text.ends_with('\n');
    let body = if trailing_newline {
        let s = &text[..text.len() - 1];
        s.strip_suffix('\r').unwrap_or(s)
    } else {
        text
    };
    let lines = body
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_owned())
        .collect();
    (lines, crlf, trailing_newline)
}

/// Rejoin lines using the original EOL style and trailing newline presence.
pub fn join_lines_preserving_eol(lines: &[String], crlf: bool, trailing_newline: bool) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let sep = if crlf { "\r\n" } else { "\n" };
    let mut out = lines.join(sep);
    if trailing_newline {
        out.push_str(sep);
    }
    out
}

/// Build an error placeholder plan for a file whose diff could not be read
/// (binary, oversized, invalid UTF-8).
pub fn error_plan(rel_path: PathBuf, error: String) -> FilePlan {
    FilePlan {
        rel_path,
        included: false,
        lifecycle: FileLifecycle::Modified,
        hunks: Vec::new(),
        current_lines: Vec::new(),
        before_whole: None,
        after_whole: None,
        current_whole: None,
        crlf: false,
        trailing_newline: false,
        fallback_warning: false,
        error: Some(error),
    }
}

/// Plan surgical reversal of one file's timespan change against `current`.
pub fn plan_file(spec: FileSpec) -> FilePlan {
    if spec.before == spec.after {
        return FilePlan {
            rel_path: spec.rel_path,
            included: false,
            lifecycle: FileLifecycle::Modified,
            hunks: Vec::new(),
            current_lines: Vec::new(),
            before_whole: spec.before,
            after_whole: spec.after,
            current_whole: spec.current,
            crlf: false,
            trailing_newline: false,
            fallback_warning: false,
            error: None,
        };
    }

    match (&spec.before, &spec.after, &spec.current) {
        // File was created during the timespan.
        (None, Some(after), None) => {
            let (after_lines, _, _) = split_lines_exact(after);
            FilePlan {
                rel_path: spec.rel_path,
                included: false,
                lifecycle: FileLifecycle::CreatedInSpan,
                hunks: vec![PatchHunk {
                    id: 0,
                    kind: HunkKind::Overwritten,
                    resolution: HunkResolution::KeepCurrent,
                    current_range: 0..0,
                    before_lines: Vec::new(),
                    after_lines,
                    current_lines: Vec::new(),
                    stripped_lines: None,
                }],
                current_lines: Vec::new(),
                before_whole: None,
                after_whole: spec.after,
                current_whole: None,
                crlf: false,
                trailing_newline: false,
                fallback_warning: false,
                error: None,
            }
        }
        (None, Some(after), Some(current)) if current == after => {
            let (cur_lines, crlf, trailing) = split_lines_exact(current);
            FilePlan {
                rel_path: spec.rel_path,
                included: true,
                lifecycle: FileLifecycle::CreatedInSpan,
                hunks: vec![PatchHunk {
                    id: 0,
                    kind: HunkKind::Clean,
                    resolution: HunkResolution::Remove,
                    current_range: 0..cur_lines.len(),
                    before_lines: Vec::new(),
                    after_lines: cur_lines.clone(),
                    current_lines: cur_lines.clone(),
                    stripped_lines: None,
                }],
                current_lines: cur_lines,
                before_whole: None,
                after_whole: spec.after,
                current_whole: spec.current,
                crlf,
                trailing_newline: trailing,
                fallback_warning: false,
                error: None,
            }
        }
        // Created in span, then modified later -> line-level 3-way against ""
        // so later additions survive instead of deleting the whole file.
        (None, Some(after), Some(current)) => {
            let mut plan = plan_modified(spec.rel_path, "", after, current);
            plan.lifecycle = FileLifecycle::CreatedInSpan;
            plan.before_whole = None;
            plan
        }

        // File was deleted during the timespan.
        (Some(before), None, None) => {
            let (before_lines, crlf, trailing) = split_lines_exact(before);
            FilePlan {
                rel_path: spec.rel_path,
                included: true,
                lifecycle: FileLifecycle::DeletedInSpan,
                hunks: vec![PatchHunk {
                    id: 0,
                    kind: HunkKind::Clean,
                    resolution: HunkResolution::Remove,
                    current_range: 0..0,
                    before_lines,
                    after_lines: Vec::new(),
                    current_lines: Vec::new(),
                    stripped_lines: None,
                }],
                current_lines: Vec::new(),
                before_whole: spec.before,
                after_whole: None,
                current_whole: None,
                crlf,
                trailing_newline: trailing,
                fallback_warning: false,
                error: None,
            }
        }
        (Some(before), None, Some(current)) if current == before => {
            let (cur_lines, crlf, trailing) = split_lines_exact(current);
            FilePlan {
                rel_path: spec.rel_path,
                included: false,
                lifecycle: FileLifecycle::DeletedInSpan,
                hunks: vec![PatchHunk {
                    id: 0,
                    kind: HunkKind::AlreadyReverted,
                    resolution: HunkResolution::KeepCurrent,
                    current_range: 0..cur_lines.len(),
                    before_lines: cur_lines.clone(),
                    after_lines: Vec::new(),
                    current_lines: cur_lines.clone(),
                    stripped_lines: None,
                }],
                current_lines: cur_lines,
                before_whole: spec.before,
                after_whole: None,
                current_whole: spec.current,
                crlf,
                trailing_newline: trailing,
                fallback_warning: false,
                error: None,
            }
        }
        (Some(before), None, Some(current)) => {
            let (before_lines, _, _) = split_lines_exact(before);
            let (cur_lines, crlf, trailing) = split_lines_exact(current);
            FilePlan {
                rel_path: spec.rel_path,
                included: false,
                lifecycle: FileLifecycle::RecreatedLater,
                hunks: vec![PatchHunk {
                    id: 0,
                    kind: HunkKind::PartialOverlap,
                    resolution: HunkResolution::KeepCurrent,
                    current_range: 0..cur_lines.len(),
                    before_lines,
                    after_lines: Vec::new(),
                    current_lines: cur_lines.clone(),
                    stripped_lines: None,
                }],
                current_lines: cur_lines,
                before_whole: spec.before,
                after_whole: None,
                current_whole: spec.current,
                crlf,
                trailing_newline: trailing,
                fallback_warning: false,
                error: None,
            }
        }

        // File modified in span, deleted later -> skip cleanly.
        (Some(_), Some(_), None) => FilePlan {
            rel_path: spec.rel_path,
            included: false,
            lifecycle: FileLifecycle::DeletedLater,
            hunks: vec![PatchHunk {
                id: 0,
                kind: HunkKind::Overwritten,
                resolution: HunkResolution::KeepCurrent,
                current_range: 0..0,
                before_lines: Vec::new(),
                after_lines: Vec::new(),
                current_lines: Vec::new(),
                stripped_lines: None,
            }],
            current_lines: Vec::new(),
            before_whole: spec.before,
            after_whole: spec.after,
            current_whole: None,
            crlf: false,
            trailing_newline: false,
            fallback_warning: false,
            error: None,
        },

        // Standard modification across all three states.
        (Some(before), Some(after), Some(current)) => {
            plan_modified(spec.rel_path, before, after, current)
        }

        (None, None, _) => unreachable!("handled by before == after"),
    }
}

fn plan_modified(rel_path: PathBuf, before: &str, after: &str, current: &str) -> FilePlan {
    let (before_lines, _, _) = split_lines_exact(before);
    let (after_lines, _, _) = split_lines_exact(after);
    let (current_lines, crlf, trailing_newline) = split_lines_exact(current);

    let (chunks, fallback_warning) = merge3_chunks(&before_lines, &after_lines, &current_lines);
    let mut hunks = Vec::with_capacity(chunks.len());
    for (id, (a_range, b_range, c_range)) in chunks.into_iter().enumerate() {
        let a_slice = &after_lines[a_range];
        let b_slice = &before_lines[b_range];
        let c_slice = &current_lines[c_range.clone()];
        if a_slice == b_slice {
            continue;
        }
        let (kind, resolution, stripped_lines) = if c_slice == a_slice {
            if fallback_warning {
                (HunkKind::PartialOverlap, HunkResolution::KeepCurrent, None)
            } else {
                (HunkKind::Clean, HunkResolution::Remove, None)
            }
        } else if c_slice == b_slice {
            (HunkKind::AlreadyReverted, HunkResolution::KeepCurrent, None)
        } else {
            let stripped = compute_surgical_strip(b_slice, a_slice, c_slice);
            let survives = has_surviving_nontrivial_span_line(b_slice, a_slice, c_slice);
            if stripped.is_some() || survives {
                (
                    HunkKind::PartialOverlap,
                    HunkResolution::KeepCurrent,
                    stripped,
                )
            } else {
                (HunkKind::Overwritten, HunkResolution::KeepCurrent, None)
            }
        };
        hunks.push(PatchHunk {
            id,
            kind,
            resolution,
            current_range: c_range,
            before_lines: b_slice.to_vec(),
            after_lines: a_slice.to_vec(),
            current_lines: c_slice.to_vec(),
            stripped_lines,
        });
    }

    let included = hunks.iter().any(PatchHunk::is_active);
    FilePlan {
        rel_path,
        included,
        lifecycle: FileLifecycle::Modified,
        hunks,
        current_lines,
        before_whole: Some(before.to_owned()),
        after_whole: Some(after.to_owned()),
        current_whole: Some(current.to_owned()),
        crlf,
        trailing_newline,
        fallback_warning,
        error: None,
    }
}

#[derive(Clone, Debug)]
struct Edit {
    a_range: Range<usize>,
    b_range: Range<usize>,
}

fn diff_edits(a: &[String], b: &[String]) -> (Vec<Edit>, bool) {
    let rows = diff::diff_lines(a, b);
    let mut fallback = a.len() + b.len() > FALLBACK_LINE_LIMIT;
    let mut edits = Vec::new();
    let (mut ai, mut bi) = (0usize, 0usize);
    let mut i = 0usize;
    while i < rows.len() {
        if rows[i].tag == DiffTag::Equal {
            ai += 1;
            bi += 1;
            i += 1;
            continue;
        }
        let a_start = ai;
        let b_start = bi;
        while i < rows.len() && rows[i].tag != DiffTag::Equal {
            if rows[i].old_no.is_none() && rows[i].new_no.is_none() {
                fallback = true;
            }
            match rows[i].tag {
                DiffTag::Delete => ai += 1,
                DiffTag::Insert => bi += 1,
                DiffTag::Equal => unreachable!(),
            }
            i += 1;
        }
        edits.push(Edit {
            a_range: a_start..ai,
            b_range: b_start..bi,
        });
    }
    (edits, fallback)
}

type MergeChunk = (Range<usize>, Range<usize>, Range<usize>);

/// Partition `after` into synchronized regions where `after -> before` edits
/// overlap or abut `after -> current` edits.
fn merge3_chunks(
    before: &[String],
    after: &[String],
    current: &[String],
) -> (Vec<MergeChunk>, bool) {
    let (undo_edits, fb1) = diff_edits(after, before);
    let (later_edits, fb2) = diff_edits(after, current);
    let mut chunks = Vec::new();
    let (mut ui, mut li) = (0usize, 0usize);
    let (mut a_cursor, mut b_cursor, mut c_cursor) = (0usize, 0usize, 0usize);

    while ui < undo_edits.len() || li < later_edits.len() {
        let pick_undo = match (undo_edits.get(ui), later_edits.get(li)) {
            (Some(u), Some(l)) => u.a_range.start <= l.a_range.start,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => break,
        };
        let a_start = if pick_undo {
            undo_edits[ui].a_range.start
        } else {
            later_edits[li].a_range.start
        };
        let gap = a_start - a_cursor;
        let b_start = b_cursor + gap;
        let c_start = c_cursor + gap;

        let mut a_end = a_start;
        let mut last_undo_a = a_start;
        let mut last_undo_b = b_start;
        let mut last_later_a = a_start;
        let mut last_later_c = c_start;
        let mut has_undo = false;

        let overlaps = |a_s: usize, a_e: usize, edit_start: usize| {
            if a_s == a_e {
                edit_start == a_s
            } else {
                edit_start < a_e
            }
        };

        loop {
            let mut progressed = false;
            while ui < undo_edits.len() && overlaps(a_start, a_end, undo_edits[ui].a_range.start) {
                let e = &undo_edits[ui];
                a_end = a_end.max(e.a_range.end);
                last_undo_a = e.a_range.end;
                last_undo_b = e.b_range.end;
                ui += 1;
                has_undo = true;
                progressed = true;
            }
            while li < later_edits.len() && overlaps(a_start, a_end, later_edits[li].a_range.start)
            {
                let e = &later_edits[li];
                a_end = a_end.max(e.a_range.end);
                last_later_a = e.a_range.end;
                last_later_c = e.b_range.end;
                li += 1;
                progressed = true;
            }
            if !progressed {
                break;
            }
        }

        let b_end = last_undo_b + (a_end - last_undo_a);
        let c_end = last_later_c + (a_end - last_later_a);
        a_cursor = a_end;
        b_cursor = b_end;
        c_cursor = c_end;

        if has_undo {
            chunks.push((a_start..a_end, b_start..b_end, c_start..c_end));
        }
    }

    (chunks, fb1 || fb2)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineOrigin {
    FromBefore,
    PureInsert,
    Replace(usize),
}

struct ReplaceGroup {
    b_sub: Vec<String>,
    a_start: usize,
    a_len: usize,
}

fn tag_after_origins(
    b_slice: &[String],
    a_slice: &[String],
) -> (Vec<LineOrigin>, Vec<ReplaceGroup>) {
    let rows = diff::diff_lines(b_slice, a_slice);
    let mut origins = Vec::with_capacity(a_slice.len());
    let mut groups = Vec::new();
    let mut i = 0usize;
    let (mut bi, mut ai) = (0usize, 0usize);
    while i < rows.len() {
        if rows[i].tag == DiffTag::Equal {
            origins.push(LineOrigin::FromBefore);
            bi += 1;
            ai += 1;
            i += 1;
            continue;
        }
        let b_start = bi;
        let a_start = ai;
        while i < rows.len() && rows[i].tag != DiffTag::Equal {
            match rows[i].tag {
                DiffTag::Delete => bi += 1,
                DiffTag::Insert => ai += 1,
                DiffTag::Equal => unreachable!(),
            }
            i += 1;
        }
        let b_len = bi - b_start;
        let a_len = ai - a_start;
        if b_len == 0 {
            origins.extend(std::iter::repeat_n(LineOrigin::PureInsert, a_len));
        } else if a_len > 0 {
            let gid = groups.len();
            groups.push(ReplaceGroup {
                b_sub: b_slice[b_start..bi].to_vec(),
                a_start,
                a_len,
            });
            origins.extend(std::iter::repeat_n(LineOrigin::Replace(gid), a_len));
        }
    }
    (origins, groups)
}

fn is_trivial_line(line: &str) -> bool {
    let t = line.trim();
    t.is_empty() || matches!(t, "{" | "}" | "};" | ");" | ")" | "]" | "," | ";")
}

fn has_surviving_nontrivial_span_line(
    b_slice: &[String],
    a_slice: &[String],
    c_slice: &[String],
) -> bool {
    let (origins, _) = tag_after_origins(b_slice, a_slice);
    let ac = diff::diff_lines(a_slice, c_slice);
    let mut ai = 0usize;
    for r in ac {
        match r.tag {
            DiffTag::Equal => {
                if origins
                    .get(ai)
                    .is_some_and(|o| *o != LineOrigin::FromBefore)
                    && !is_trivial_line(&a_slice[ai])
                {
                    return true;
                }
                ai += 1;
            }
            DiffTag::Delete => ai += 1,
            DiffTag::Insert => {}
        }
    }
    false
}

/// Surgically extract a clean candidate that preserves lines added/rewritten
/// after the timespan while dropping verbatim pure-insert lines from the
/// timespan and reverting fully intact replacement sub-blocks.
fn compute_surgical_strip(
    b_slice: &[String],
    a_slice: &[String],
    c_slice: &[String],
) -> Option<Vec<String>> {
    let (origins, groups) = tag_after_origins(b_slice, a_slice);
    let ac = diff::diff_lines(a_slice, c_slice);

    let mut out: Vec<String> = Vec::with_capacity(c_slice.len());
    let mut ai = 0usize;
    let mut ci = 0usize;
    let mut i = 0usize;

    while i < ac.len() {
        match ac[i].tag {
            DiffTag::Insert => {
                out.push(c_slice[ci].clone());
                ci += 1;
                i += 1;
            }
            DiffTag::Delete => {
                ai += 1;
                i += 1;
            }
            DiffTag::Equal => {
                let origin = origins.get(ai).copied().unwrap_or(LineOrigin::FromBefore);
                match origin {
                    LineOrigin::FromBefore => {
                        out.push(c_slice[ci].clone());
                        ai += 1;
                        ci += 1;
                        i += 1;
                    }
                    LineOrigin::PureInsert => {
                        // Drop verbatim line introduced in the timespan.
                        ai += 1;
                        ci += 1;
                        i += 1;
                    }
                    LineOrigin::Replace(gid) => {
                        let g = &groups[gid];
                        // Revert only if the entire replacement group survived
                        // verbatim and contiguously in `c_slice`.
                        let intact = ai == g.a_start
                            && i + g.a_len <= ac.len()
                            && ac[i..i + g.a_len].iter().all(|r| r.tag == DiffTag::Equal);
                        if intact {
                            out.extend_from_slice(&g.b_sub);
                            ai += g.a_len;
                            ci += g.a_len;
                            i += g.a_len;
                        } else {
                            out.push(c_slice[ci].clone());
                            ai += 1;
                            ci += 1;
                            i += 1;
                        }
                    }
                }
            }
        }
    }

    if out != c_slice && out != b_slice {
        Some(out)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(before: Option<&str>, after: Option<&str>, current: Option<&str>) -> FileSpec {
        FileSpec {
            rel_path: PathBuf::from("src/lib.rs"),
            original_path: None,
            before: before.map(str::to_owned),
            after: after.map(str::to_owned),
            current: current.map(str::to_owned),
        }
    }

    #[test]
    fn removes_clean_shifted_addition() {
        let p = plan_file(spec(
            Some("a\nb\nc\n"),
            Some("a\ntemp\nb\nc\n"),
            Some("header\na\ntemp\nb\nc\nfooter\n"),
        ));
        assert_eq!(p.lifecycle, FileLifecycle::Modified);
        assert_eq!(p.hunks.len(), 1);
        assert_eq!(p.hunks[0].kind, HunkKind::Clean);
        assert_eq!(p.hunks[0].resolution, HunkResolution::Remove);
        assert_eq!(
            p.preview_text().as_deref(),
            Some("header\na\nb\nc\nfooter\n")
        );
    }

    #[test]
    fn reverses_clean_modification_keeping_unrelated_edits() {
        let p = plan_file(spec(
            Some("fn a() { 1 }\nfn b() { 2 }\n"),
            Some("fn a() { 99 }\nfn b() { 2 }\n"),
            Some("fn a() { 99 }\nfn b() { 200 }\n"),
        ));
        assert_eq!(p.hunks.len(), 1);
        assert_eq!(p.hunks[0].kind, HunkKind::Clean);
        assert_eq!(
            p.preview_text().as_deref(),
            Some("fn a() { 1 }\nfn b() { 200 }\n")
        );
    }

    #[test]
    fn skips_fully_overwritten_block() {
        let p = plan_file(spec(
            Some("let x = 1;\n"),
            Some("let x = 999;\n"),
            Some("let x = 42;\n"),
        ));
        assert_eq!(p.hunks.len(), 1);
        assert_eq!(p.hunks[0].kind, HunkKind::Overwritten);
        assert_eq!(p.hunks[0].resolution, HunkResolution::KeepCurrent);
        assert!(!p.included);
        assert_eq!(p.preview_text().as_deref(), Some("let x = 42;\n"));
    }

    #[test]
    fn partial_overlap_offers_surgical_strip() {
        let p = plan_file(spec(
            Some("a\nb\n"),
            Some("a\ndebug\ntemp\nb\n"),
            Some("a\ndebug\nreal_fix\nb\n"),
        ));
        assert_eq!(p.hunks.len(), 1);
        assert_eq!(p.hunks[0].kind, HunkKind::PartialOverlap);
        assert_eq!(p.hunks[0].resolution, HunkResolution::KeepCurrent);
        assert_eq!(
            p.hunks[0].stripped_lines.as_deref(),
            Some(&["real_fix".to_owned()][..])
        );

        let mut p = p;
        p.included = true;
        p.hunks[0].resolution = HunkResolution::StripUntouched;
        assert_eq!(p.preview_text().as_deref(), Some("a\nreal_fix\nb\n"));
    }

    #[test]
    fn partial_overlap_strips_debug_next_to_new_edit() {
        let p = plan_file(spec(
            Some("start\nend\n"),
            Some("start\nlog1\nlog2\nend\n"),
            Some("start\nlog1\nnew_logic\nlog2\nend\n"),
        ));
        assert_eq!(p.hunks.len(), 1);
        assert_eq!(p.hunks[0].kind, HunkKind::PartialOverlap);
        assert_eq!(p.hunks[0].resolution, HunkResolution::KeepCurrent);
        let mut p = p;
        p.included = true;
        p.hunks[0].resolution = HunkResolution::StripUntouched;
        assert_eq!(p.preview_text().as_deref(), Some("start\nnew_logic\nend\n"));
    }

    #[test]
    fn detects_already_manually_reverted_hunk() {
        let p = plan_file(spec(Some("a\nb\n"), Some("a\ntemp\nb\n"), Some("a\nb\n")));
        assert_eq!(p.hunks.len(), 1);
        assert_eq!(p.hunks[0].kind, HunkKind::AlreadyReverted);
        assert!(!p.has_effective_changes());
    }

    #[test]
    fn created_in_span_clean_delete_vs_modified_later() {
        let clean = plan_file(spec(None, Some("new\n"), Some("new\n")));
        assert_eq!(clean.lifecycle, FileLifecycle::CreatedInSpan);
        assert_eq!(clean.hunks[0].kind, HunkKind::Clean);
        assert_eq!(clean.preview_text(), None);

        let edited = plan_file(spec(None, Some("temp\n"), Some("temp\nimportant_later\n")));
        assert_eq!(edited.lifecycle, FileLifecycle::CreatedInSpan);
        // Line 0 ("temp") is intact while line 1 ("important_later") was appended after it,
        // so stripping removes "temp" cleanly and preserves "important_later".
        assert_eq!(edited.hunks[0].kind, HunkKind::Clean);
        assert_eq!(edited.preview_text().as_deref(), Some("important_later\n"));
    }

    #[test]
    fn deleted_in_span_clean_restore_vs_recreated_later() {
        let clean = plan_file(spec(Some("orig\n"), None, None));
        assert_eq!(clean.lifecycle, FileLifecycle::DeletedInSpan);
        assert_eq!(clean.hunks[0].kind, HunkKind::Clean);
        assert_eq!(clean.preview_text().as_deref(), Some("orig\n"));

        let recreated = plan_file(spec(Some("orig\n"), None, Some("replacement\n")));
        assert_eq!(recreated.lifecycle, FileLifecycle::RecreatedLater);
        assert_eq!(recreated.hunks[0].kind, HunkKind::PartialOverlap);
        assert_eq!(recreated.preview_text().as_deref(), Some("replacement\n"));
    }

    #[test]
    fn preserves_crlf_and_missing_trailing_newline() {
        let p = plan_file(spec(
            Some("a\r\nb\r\nc"),
            Some("a\r\ntemp\r\nb\r\nc"),
            Some("a\r\ntemp\r\nb\r\nc"),
        ));
        assert!(p.crlf);
        assert!(!p.trailing_newline);
        assert_eq!(p.preview_text().as_deref(), Some("a\r\nb\r\nc"));

        let p2 = plan_file(spec(Some("a\nb\n"), Some("a\nt\nb\n"), Some("a\nt\nb\n")));
        assert!(!p2.crlf);
        assert!(p2.trailing_newline);
        assert_eq!(p2.preview_text().as_deref(), Some("a\nb\n"));
    }

    #[test]
    fn toggles_individual_hunks_independently() {
        let mut p = plan_file(spec(
            Some("1\n2\n3\n4\n5\n6\n7\n"),
            Some("1\nX\n3\n4\n5\nY\n7\n"),
            Some("1\nX\n3\n4\n5\nY\n7\n"),
        ));
        assert_eq!(p.hunks.len(), 2);
        p.hunks[1].resolution = HunkResolution::KeepCurrent;
        assert_eq!(p.preview_text().as_deref(), Some("1\n2\n3\n4\n5\nY\n7\n"));
    }
}
