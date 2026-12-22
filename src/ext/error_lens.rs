//! Error Lens built-in extension: renders LSP & compiler diagnostics inline
//! at the end of editor lines with soft color highlights, severity badges,
//! hover details (including `source(code)`), and click-to-copy / open-Problems actions.

use std::path::Path;

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Sense, Ui, Vec2};
use serde::{Deserialize, Serialize};

use crate::diagnostics::{Diagnostic, Severity};
use crate::ext::ui_shared::{truncate_str, with_alpha};
use crate::icons::{self, ci};
use crate::theme::Theme;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ErrorLensSettings {
    pub show_errors: bool,
    pub show_warnings: bool,
    pub show_info: bool,
    pub highlight_line: bool,
    pub show_gutter_icons: bool,
    pub max_message_len: usize,
}

impl Default for ErrorLensSettings {
    fn default() -> Self {
        Self {
            show_errors: true,
            show_warnings: true,
            show_info: true,
            highlight_line: true,
            show_gutter_icons: true,
            max_message_len: 96,
        }
    }
}

impl ErrorLensSettings {
    pub fn allows(&self, sev: Severity) -> bool {
        match sev {
            Severity::Error => self.show_errors,
            Severity::Warning => self.show_warnings,
            Severity::Info => self.show_info,
        }
    }
}

/// Action emitted when the user interacts with an inline Error Lens pill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorLensAction {
    CopyMessage(String),
    OpenProblems,
}

/// Summary of all visible diagnostics on a single editor line.
#[derive(Clone, Debug)]
pub struct LineDiagnosticSummary<'a> {
    pub primary: &'a Diagnostic,
    pub extra_count: usize,
}

fn severity_rank(sev: Severity) -> u8 {
    match sev {
        Severity::Error => 3,
        Severity::Warning => 2,
        Severity::Info => 1,
    }
}

/// Find the highest-severity visible diagnostic for `(active_path, rel, line_no)`.
pub fn line_summary<'a>(
    diagnostics: &'a [Diagnostic],
    active_path: &Path,
    rel: &str,
    line_no: usize,
    settings: &ErrorLensSettings,
) -> Option<LineDiagnosticSummary<'a>> {
    let active_str = active_path.to_string_lossy();
    let mut best: Option<&'a Diagnostic> = None;
    let mut total = 0usize;
    for d in diagnostics {
        if d.line != line_no || !settings.allows(d.severity) {
            continue;
        }
        if d.file != rel && !active_str.ends_with(d.file.as_str()) {
            continue;
        }
        total += 1;
        match best {
            None => best = Some(d),
            Some(cur) if severity_rank(d.severity) > severity_rank(cur.severity) => best = Some(d),
            _ => {}
        }
    }
    best.map(|primary| LineDiagnosticSummary {
        primary,
        extra_count: total.saturating_sub(1),
    })
}

/// Color accent for a diagnostic severity harmonized with the active theme.
pub fn severity_color(theme: &Theme, sev: Severity) -> Color32 {
    match sev {
        Severity::Error => theme.error,
        Severity::Warning => theme.warning,
        Severity::Info => theme.accent,
    }
}

/// Codicon glyph for a diagnostic severity.
pub fn severity_icon(sev: Severity) -> char {
    match sev {
        Severity::Error => ci::ERROR,
        Severity::Warning => ci::WARNING,
        Severity::Info => ci::INFO,
    }
}

/// Paint Error Lens row highlight + end-of-line inline diagnostic pill.
/// Returns `(painted_inline, optional_action)`.
#[allow(clippy::too_many_arguments)]
pub fn paint_line_overlay(
    ui: &mut Ui,
    painter: &egui::Painter,
    theme: &Theme,
    settings: &ErrorLensSettings,
    summary: &LineDiagnosticSummary<'_>,
    line_no: usize,
    row_top: f32,
    row_h: f32,
    line_left: f32,
    text_right: f32,
    max_x: f32,
) -> (bool, Option<ErrorLensAction>) {
    let sev = summary.primary.severity;
    let color = severity_color(theme, sev);

    // 1. Soft full-line background tint so the offending line stands out immediately.
    if settings.highlight_line && max_x > line_left {
        let alpha = match sev {
            Severity::Error => {
                if theme.dark {
                    0.11
                } else {
                    0.09
                }
            }
            Severity::Warning => {
                if theme.dark {
                    0.09
                } else {
                    0.08
                }
            }
            Severity::Info => {
                if theme.dark {
                    0.07
                } else {
                    0.06
                }
            }
        };
        let row_rect = Rect::from_min_max(
            Pos2::new(line_left, row_top),
            Pos2::new(max_x, row_top + row_h),
        );
        painter.rect_filled(row_rect, 0.0, with_alpha(color, alpha));
    }

    // 2. End-of-line inline diagnostic badge + message.
    let x = text_right + 18.0;
    let avail = max_x - x;
    if avail < 64.0 {
        return (false, None);
    }

    let first_line = summary
        .primary
        .message
        .lines()
        .next()
        .unwrap_or(&summary.primary.message)
        .trim();
    let extra = if summary.extra_count > 0 {
        format!(" (+{})", summary.extra_count)
    } else {
        String::new()
    };
    let display = format!(
        "{}{extra}",
        truncate_str(first_line, settings.max_message_len.max(20))
    );

    let mut job =
        egui::text::LayoutJob::simple_singleline(display, FontId::proportional(11.0), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width((avail - 24.0).max(20.0));
    let galley = painter.layout_job(job);
    let row_center = row_top + row_h / 2.0;
    let pill_w = (galley.size().x + 24.0).min(avail);
    let pill_h = (row_h - 2.0).clamp(15.0, 20.0);
    let pill_rect = Rect::from_min_size(
        Pos2::new(x, row_center - pill_h / 2.0),
        Vec2::new(pill_w, pill_h),
    );

    let origin = summary.primary.origin();
    let origin_tag = if origin.is_empty() {
        String::new()
    } else {
        format!(" [{origin}]")
    };
    let resp = ui
        .interact(
            pill_rect,
            ui.id().with(("error-lens-pill", line_no)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!(
            "{:?}{origin_tag} (Line {}, Col {}):\n{}\n\nClick to copy · Right-click to open Problems",
            sev, summary.primary.line, summary.primary.col, summary.primary.message
        ));

    let bg_alpha = if resp.hovered() {
        if theme.dark {
            0.22
        } else {
            0.16
        }
    } else if theme.dark {
        0.13
    } else {
        0.10
    };
    painter.rect_filled(pill_rect, 4.5, with_alpha(color, bg_alpha));
    if resp.hovered() {
        icons::rect_outline(painter, pill_rect, with_alpha(color, 0.45), 1.0, 4.5);
    }
    icons::codicon(
        painter,
        Pos2::new(pill_rect.left() + 9.0, pill_rect.center().y),
        severity_icon(sev),
        11.5,
        color,
    );
    painter.galley(
        Pos2::new(
            pill_rect.left() + 18.0,
            pill_rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );

    let action = if resp.secondary_clicked() {
        Some(ErrorLensAction::OpenProblems)
    } else if resp.clicked() {
        Some(ErrorLensAction::CopyMessage(
            summary.primary.message.clone(),
        ))
    } else {
        None
    };

    (true, action)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diag(file: &str, line: usize, sev: Severity, msg: &str) -> Diagnostic {
        Diagnostic {
            file: file.to_string(),
            line,
            col: 1,
            severity: sev,
            message: msg.to_string(),
            code: Some("E0308".to_string()),
            source: Some("rustc".to_string()),
        }
    }

    #[test]
    fn picks_highest_severity_and_counts_extras() {
        let diags = vec![
            diag("src/a.rs", 10, Severity::Info, "hint"),
            diag("src/a.rs", 10, Severity::Warning, "unused var"),
            diag("src/a.rs", 10, Severity::Error, "type mismatch"),
            diag("src/b.rs", 10, Severity::Error, "other file"),
        ];
        let settings = ErrorLensSettings::default();
        let summary = line_summary(
            &diags,
            Path::new("/proj/src/a.rs"),
            "src/a.rs",
            10,
            &settings,
        )
        .unwrap();
        assert_eq!(summary.primary.severity, Severity::Error);
        assert_eq!(summary.primary.message, "type mismatch");
        assert_eq!(summary.extra_count, 2);
    }

    #[test]
    fn respects_severity_filters() {
        let diags = vec![
            diag("src/a.rs", 5, Severity::Warning, "warn"),
            diag("src/a.rs", 5, Severity::Info, "info"),
        ];
        let settings = ErrorLensSettings {
            show_warnings: false,
            ..Default::default()
        };
        let summary = line_summary(
            &diags,
            Path::new("/proj/src/a.rs"),
            "src/a.rs",
            5,
            &settings,
        )
        .unwrap();
        assert_eq!(summary.primary.severity, Severity::Info);
        assert_eq!(summary.extra_count, 0);
    }
}
