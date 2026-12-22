//! Line-oriented text buffer with a "last saved" snapshot.
//!
//! The buffer keeps the live (possibly unsaved) lines plus the exact lines
//! that were last written to disk. The diff view compares the two, so the
//! editor always knows what changed since the last save without any
//! external tooling.

/// Editable text plus its copy-on-write last-saved snapshot.
#[derive(Clone, Debug, Default)]
pub struct TextBuffer {
    lines: Vec<String>,
    /// `None` while clean (saved lines equal `lines`), avoiding a duplicate full-file copy.
    saved: Option<Vec<String>>,
    revision: u64,
    saved_revision: u64,
    dirty: bool,
}

impl TextBuffer {
    /// Build a buffer whose saved state equals the given text (e.g. after loading a file).
    pub fn from_text(text: &str) -> Self {
        let lines: Vec<String> = split_lines(text);
        Self {
            lines,
            saved: None,
            revision: 0,
            saved_revision: 1,
            dirty: false,
        }
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn saved_lines(&self) -> &[String] {
        self.saved.as_deref().unwrap_or(&self.lines)
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Monotonic counter bumped whenever the saved baseline changes.
    pub fn saved_revision(&self) -> u64 {
        self.saved_revision
    }

    /// Full current text with `\n` separators (no trailing newline added).
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Replace the whole live content (used when the UI editor commits a change).
    pub fn set_text(&mut self, text: &str) {
        let new_lines = split_lines(text);
        if self.saved.is_none() {
            if new_lines == self.lines {
                self.revision = self.revision.wrapping_add(1);
                return;
            }
            let prev = std::mem::replace(&mut self.lines, new_lines);
            self.saved = Some(prev);
            self.dirty = true;
        } else {
            self.lines = new_lines;
            self.dirty = self.saved.as_deref() != Some(self.lines.as_slice());
            if !self.dirty {
                self.saved = None;
            }
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// Mark the current content as saved (after a successful write to disk).
    pub fn mark_saved(&mut self) {
        self.saved = None;
        self.dirty = false;
        self.saved_revision = self.saved_revision.wrapping_add(1);
    }

    /// Revert live content to the last saved snapshot.
    pub fn revert(&mut self) {
        if let Some(saved) = self.saved.take() {
            self.lines = saved;
        }
        self.dirty = false;
        self.revision = self.revision.wrapping_add(1);
        self.saved_revision = self.saved_revision.wrapping_add(1);
    }

    /// Convert a char offset (as reported by egui cursors) to 0-based (line, col).
    pub fn line_col_from_offset(&self, mut offset: usize) -> (usize, usize) {
        for (i, line) in self.lines.iter().enumerate() {
            let chars = line_char_len(line);
            if offset <= chars {
                return (i, offset);
            }
            offset = offset.saturating_sub(chars + 1); // +1 for the newline
        }
        let last = self.lines.len().saturating_sub(1);
        (
            last,
            self.lines.get(last).map(|l| line_char_len(l)).unwrap_or(0),
        )
    }

    /// Convert a 0-based (line, col) to a char offset.
    pub fn offset_from_line_col(&self, line: usize, col: usize) -> usize {
        let mut offset = 0;
        for (i, l) in self.lines.iter().enumerate() {
            let chars = line_char_len(l);
            if i == line {
                return offset + col.min(chars);
            }
            offset += chars + 1;
        }
        offset
    }
}

#[inline]
fn line_char_len(s: &str) -> usize {
    if s.is_ascii() {
        s.len()
    } else {
        s.chars().count()
    }
}

fn split_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return vec![String::new()];
    }
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_buffer_is_clean() {
        let b = TextBuffer::from_text("fn main() {}\n");
        assert!(!b.is_dirty());
        assert_eq!(b.line_count(), 2);
    }

    #[test]
    fn edit_marks_dirty_and_revert_clears() {
        let mut b = TextBuffer::from_text("a\nb");
        b.set_text("a\nc");
        assert!(b.is_dirty());
        b.revert();
        assert!(!b.is_dirty());
        assert_eq!(b.text(), "a\nb");
    }

    #[test]
    fn mark_saved_clears_dirty() {
        let mut b = TextBuffer::from_text("a");
        b.set_text("b");
        b.mark_saved();
        assert!(!b.is_dirty());
    }

    #[test]
    fn offset_round_trip() {
        let b = TextBuffer::from_text("ab\ncde\nf");
        assert_eq!(b.line_col_from_offset(0), (0, 0));
        assert_eq!(b.line_col_from_offset(2), (0, 2));
        assert_eq!(b.line_col_from_offset(3), (1, 0));
        assert_eq!(b.offset_from_line_col(1, 2), 5);
    }

    #[test]
    fn cow_saved_snapshot_and_revision_tracking() {
        let mut b = TextBuffer::from_text("line1\nline2");
        assert!(b.saved.is_none());
        let rev0 = b.saved_revision();

        // Identical text keeps clean CoW state (no duplicate allocation).
        b.set_text("line1\nline2");
        assert!(!b.is_dirty());
        assert!(b.saved.is_none());
        assert_eq!(b.saved_revision(), rev0);

        // Diverging edit materializes saved baseline without bumping saved_revision.
        b.set_text("line1\nedited");
        assert!(b.is_dirty());
        assert!(b.saved.is_some());
        assert_eq!(b.saved_lines(), &["line1", "line2"]);
        assert_eq!(b.saved_revision(), rev0);

        // Editing back to original drops the saved copy automatically.
        b.set_text("line1\nline2");
        assert!(!b.is_dirty());
        assert!(b.saved.is_none());

        // Saving drops saved copy and bumps saved_revision.
        b.set_text("line1\nnew");
        b.mark_saved();
        assert!(!b.is_dirty());
        assert!(b.saved.is_none());
        assert!(b.saved_revision() > rev0);
        let rev1 = b.saved_revision();

        // Reverting restores saved lines and bumps saved_revision.
        b.set_text("temp");
        b.revert();
        assert!(!b.is_dirty());
        assert!(b.saved.is_none());
        assert_eq!(b.text(), "line1\nnew");
        assert!(b.saved_revision() > rev1);
    }

    #[test]
    fn unicode_offset_round_trip() {
        let b = TextBuffer::from_text("héllo\n🦀 rust\nend");
        assert_eq!(b.line_col_from_offset(5), (0, 5));
        assert_eq!(b.line_col_from_offset(6), (1, 0));
        assert_eq!(b.line_col_from_offset(8), (1, 2));
        assert_eq!(b.offset_from_line_col(1, 2), 8);
        assert_eq!(b.offset_from_line_col(2, 1), 14);
    }
}
