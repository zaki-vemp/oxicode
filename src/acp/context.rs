//! Structured context attachments for agent prompts (files, editor selections,
//! pasted text snippets, and custom user notes).

use std::path::PathBuf;

use crate::icons::ci;

/// Maximum UTF-8 byte length included per Selection / Pasted / Custom block.
const MAX_CONTEXT_BYTES: usize = 200 * 1024;

/// One context chip attached to the composer or recorded on a sent message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContextItem {
    File {
        path: PathBuf,
        rel: String,
    },
    Selection {
        rel: String,
        start_line: usize,
        end_line: usize,
        text: String,
    },
    Pasted {
        text: String,
    },
    Custom {
        title: String,
        text: String,
    },
}

impl ContextItem {
    /// Short chip label rendered inside the composer and user message bubbles.
    pub fn label(&self) -> String {
        match self {
            Self::File { rel, .. } => rel.rsplit(['/', '\\']).next().unwrap_or(rel).to_string(),
            Self::Selection {
                rel,
                start_line,
                end_line,
                ..
            } => {
                let file = rel.rsplit(['/', '\\']).next().unwrap_or(rel);
                format!("{file} {start_line}-{end_line}")
            }
            Self::Pasted { text } => {
                let n = text.lines().count().max(1);
                format!("Pasted text · {n} lines")
            }
            Self::Custom { title, .. } => {
                let t = title.trim();
                if t.is_empty() {
                    "Note".into()
                } else {
                    t.to_string()
                }
            }
        }
    }

    /// Hover tooltip giving fuller context for the chip.
    pub fn tooltip(&self) -> String {
        match self {
            Self::File { rel, .. } => rel.clone(),
            Self::Selection {
                rel,
                start_line,
                end_line,
                ..
            } => format!("{rel}:{start_line}-{end_line}"),
            Self::Pasted { text } => {
                format!(
                    "Pasted snippet ({} lines, {} chars) - click to edit",
                    text.lines().count().max(1),
                    text.chars().count()
                )
            }
            Self::Custom { title, text } => {
                let heading = if title.trim().is_empty() {
                    "Note"
                } else {
                    title.trim()
                };
                format!(
                    "{heading} ({} lines) - click to edit",
                    text.lines().count().max(1)
                )
            }
        }
    }

    /// Codicon glyph for this chip kind.
    pub fn glyph(&self) -> char {
        match self {
            Self::File { .. } => ci::FILE_CODE,
            Self::Selection { .. } => ci::CODE,
            Self::Pasted { .. } => ci::COPY,
            Self::Custom { .. } => ci::COMMENT,
        }
    }
}

/// Assemble the prompt string sent to an ACP server or streaming CLI bridge.
///
/// Format:
/// - `[Workspace context]` bullet list for active file and attached workspace files
/// - One fenced block per Selection / Pasted / Custom item (`~~~~` if text contains ```` ``` ````)
/// - Blank line, then `user_text`
pub fn build_prompt(
    user_text: &str,
    active: Option<(&str, usize)>,
    items: &[ContextItem],
) -> String {
    let mut header_bullets = Vec::new();
    let mut seen_files = Vec::new();

    if let Some((rel, line)) = active {
        header_bullets.push(format!("Active editor file: `{rel}` (cursor line {line})"));
        seen_files.push(rel.to_string());
    }
    for item in items {
        if let ContextItem::File { rel, .. } = item {
            if !seen_files.iter().any(|existing| existing == rel) {
                header_bullets.push(format!("Attached context file: `{rel}`"));
                seen_files.push(rel.clone());
            }
        }
    }

    let mut out = String::new();
    if !header_bullets.is_empty() {
        out.push_str("[Workspace context]\n");
        for bullet in &header_bullets {
            out.push_str("- ");
            out.push_str(bullet);
            out.push('\n');
        }
        out.push('\n');
    }

    for item in items {
        let (heading, body) = match item {
            ContextItem::File { .. } => continue,
            ContextItem::Selection {
                rel,
                start_line,
                end_line,
                text,
            } => (
                format!("Selection from `{rel}` lines {start_line}-{end_line}:"),
                text.as_str(),
            ),
            ContextItem::Pasted { text } => ("Pasted text:".to_string(), text.as_str()),
            ContextItem::Custom { title, text } => {
                let label = if title.trim().is_empty() {
                    "Note"
                } else {
                    title.trim()
                };
                (format!("Note \"{label}\":"), text.as_str())
            }
        };
        let truncated = truncate_bytes(body, MAX_CONTEXT_BYTES);
        let fence = if truncated.contains("```") {
            "~~~~"
        } else {
            "```"
        };
        out.push_str(&heading);
        out.push('\n');
        out.push_str(fence);
        out.push('\n');
        out.push_str(&truncated);
        if !truncated.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(fence);
        out.push_str("\n\n");
    }

    out.push_str(user_text);
    out
}

fn truncate_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut s = text[..end].to_string();
    s.push_str("\n[truncated]");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_workspace_context_and_blocks() {
        let items = vec![
            ContextItem::File {
                path: PathBuf::from("/repo/src/lib.rs"),
                rel: "src/lib.rs".into(),
            },
            ContextItem::Selection {
                rel: "src/main.rs".into(),
                start_line: 10,
                end_line: 14,
                text: "fn main() {}".into(),
            },
            ContextItem::Pasted {
                text: "error[E0308]: mismatched types\nline 2".into(),
            },
            ContextItem::Custom {
                title: "Constraint".into(),
                text: "Keep API unchanged".into(),
            },
        ];

        let prompt = build_prompt("Fix this", Some(("src/main.rs", 12)), &items);
        assert!(prompt.contains("[Workspace context]"));
        assert!(prompt.contains("Active editor file: `src/main.rs` (cursor line 12)"));
        assert!(prompt.contains("Attached context file: `src/lib.rs`"));
        assert!(
            prompt.contains("Selection from `src/main.rs` lines 10-14:\n```\nfn main() {}\n```")
        );
        assert!(prompt.contains("Pasted text:\n```\nerror[E0308]: mismatched types\nline 2\n```"));
        assert!(prompt.contains("Note \"Constraint\":\n```\nKeep API unchanged\n```"));
        assert!(prompt.ends_with("\n\nFix this"));
    }

    #[test]
    fn switches_fence_when_body_contains_backticks() {
        let items = vec![ContextItem::Pasted {
            text: "example:\n```rust\nfn x() {}\n```".into(),
        }];
        let prompt = build_prompt("Review", None, &items);
        assert!(prompt.contains("~~~~\nexample:\n```rust\nfn x() {}\n```\n~~~~"));
    }

    #[test]
    fn truncates_oversized_context_safely() {
        let big = "é".repeat(MAX_CONTEXT_BYTES);
        let items = vec![ContextItem::Pasted { text: big }];
        let prompt = build_prompt("Check", None, &items);
        assert!(prompt.contains("\n[truncated]\n```"));
    }

    #[test]
    fn chip_labels_match_expected_format() {
        assert_eq!(
            ContextItem::File {
                path: PathBuf::from("src/acp/mod.rs"),
                rel: "src/acp/mod.rs".into(),
            }
            .label(),
            "mod.rs"
        );
        assert_eq!(
            ContextItem::Selection {
                rel: "src/ui_agent/mod.rs".into(),
                start_line: 3,
                end_line: 9,
                text: "a\nb".into(),
            }
            .label(),
            "mod.rs 3-9"
        );
        assert_eq!(
            ContextItem::Pasted {
                text: "1\n2\n3".into(),
            }
            .label(),
            "Pasted text · 3 lines"
        );
        assert_eq!(
            ContextItem::Custom {
                title: "  ".into(),
                text: "hi".into(),
            }
            .label(),
            "Note"
        );
    }
}
