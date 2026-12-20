//! Surgical Timespan Un-Patch modal UI, atomic apply, and 1-click rollback.
//!
//! Lets the user pick an earlier timespan from either the persistent local edit
//! timeline or Git commits/ranges, inspect every 3-way classified hunk (or
//! side-by-side proposed diff), and safely strip only untouched/approved code
//! with an automatic pre-patch rollback restore point.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Rect, Sense, Stroke, Ui,
    Vec2,
};

use crate::app::OxideApp;
use crate::diff_view::{self, Kind, Model, Prefs, Spec};
use crate::git::SpanFileData;
use crate::icons::{self, ci};
use crate::local_history::SnapshotKind;
use crate::theme::{mix, Theme};
use crate::timespan_patch::{
    self, FileLifecycle, FilePlan, FileSpec, HunkKind, HunkResolution, SpanPlan,
};
use crate::ui_menu::{self, BtnKind};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PatchSource {
    #[default]
    Local,
    Git,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewMode {
    #[default]
    Hunks,
    SideBySide,
}

#[derive(Default)]
pub struct PatchModalState {
    pub open: bool,
    pub source: PatchSource,
    /// Inclusive `(oldest_idx, newest_idx)` into `app.local_history.entries`.
    pub local_range: Option<(usize, usize)>,
    /// `(oldest_sha, newest_sha)` selected in Git mode.
    pub git_range: Option<(String, String)>,
    pending_git_tag: Option<u64>,
    loading: bool,
    pub plan: Option<SpanPlan>,
    pub selected_file: usize,
    pub view_mode: PreviewMode,
    expanded_details: HashSet<(usize, usize)>,
    diff_cache: diff_view::Cache,
    diff_prefs: Prefs,
    diff_gen: u64,
    banner: Option<(bool, String)>,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn fmt_age(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    let d = (now_unix() - ts).max(0);
    if d < 60 {
        "just now".into()
    } else if d < 3600 {
        format!("{}m ago", d / 60)
    } else if d < 86_400 {
        format!("{}h ago", d / 3600)
    } else {
        format!("{}d ago", d / 86_400)
    }
}

fn read_live_file(app: &OxideApp, root: &Path, rel: &Path) -> Option<String> {
    let abs = root.join(rel);
    if let Some(ws) = &app.workspace {
        if app.active.as_deref() == Some(abs.as_path())
            && app.editor_for.as_deref() == Some(abs.as_path())
        {
            return Some(app.editor_text.clone());
        }
        if let Some(buf) = ws.get(&abs) {
            return Some(buf.text());
        }
    }
    fs::read_to_string(&abs).ok()
}

fn workspace_root(app: &OxideApp) -> Option<PathBuf> {
    app.git
        .snapshot
        .as_ref()
        .map(|s| s.root.clone())
        .or_else(|| app.workspace.as_ref().map(|w| w.root.clone()))
}

fn has_unsaved_buffer(app: &OxideApp, root: &Path, rel: &Path) -> bool {
    let abs = root.join(rel);
    app.workspace
        .as_ref()
        .and_then(|w| w.get(&abs))
        .is_some_and(|b| b.is_dirty())
}

pub fn open(app: &mut OxideApp, source: PatchSource) {
    app.patch_ui.open = true;
    app.patch_ui.source = source;
    app.patch_ui.banner = None;
    app.patch_ui.selected_file = 0;
    app.patch_ui.expanded_details.clear();
    match source {
        PatchSource::Local => {
            if app.patch_ui.local_range.is_none() && !app.local_history.entries.is_empty() {
                let last = app.local_history.entries.len() - 1;
                app.patch_ui.local_range = Some((last, last));
            }
            build_local_plan(app);
        }
        PatchSource::Git => {
            if let Some(snap) = app.git.snapshot.clone() {
                app.git.request_history(&snap, false);
            }
            if let Some((oldest, newest)) = app.patch_ui.git_range.clone() {
                request_git_range(app, oldest, newest);
            } else if let Some(Ok(commits)) = &app.git.history {
                if let Some(first) = commits.first() {
                    let id = first.id.clone();
                    app.patch_ui.git_range = Some((id.clone(), id.clone()));
                    request_git_range(app, id.clone(), id);
                }
            }
        }
    }
}

pub fn open_for_git_commit(app: &mut OxideApp, commit_id: &str) {
    app.patch_ui.open = true;
    app.patch_ui.source = PatchSource::Git;
    app.patch_ui.banner = None;
    app.patch_ui.selected_file = 0;
    app.patch_ui.expanded_details.clear();
    app.patch_ui.git_range = Some((commit_id.to_owned(), commit_id.to_owned()));
    if let Some(snap) = app.git.snapshot.clone() {
        app.git.request_history(&snap, false);
    }
    request_git_range(app, commit_id.to_owned(), commit_id.to_owned());
}

fn request_git_range(app: &mut OxideApp, oldest: String, newest: String) {
    let Some(snap) = app.git.snapshot.clone() else {
        app.patch_ui.loading = false;
        app.patch_ui.banner = Some((false, "Open a Git repository to inspect commits.".into()));
        return;
    };
    let tag = app.git.request_range_files(&snap.root, oldest, newest);
    app.patch_ui.pending_git_tag = Some(tag);
    app.patch_ui.loading = true;
    app.patch_ui.banner = None;
}

pub fn accept_git_range(
    app: &mut OxideApp,
    id: u64,
    label: String,
    result: Result<Vec<SpanFileData>, String>,
) {
    if app.patch_ui.pending_git_tag != Some(id) {
        return;
    }
    app.patch_ui.pending_git_tag = None;
    app.patch_ui.loading = false;
    match result {
        Err(err) => {
            app.patch_ui.plan = None;
            app.patch_ui.banner = Some((false, err));
        }
        Ok(files) => {
            let Some(root) = workspace_root(app) else {
                return;
            };
            let plans: Vec<FilePlan> = files
                .into_iter()
                .map(|f| {
                    if let Some(err) = f.error {
                        return timespan_patch::error_plan(f.rel_path, err);
                    }
                    let current = read_live_file(app, &root, &f.rel_path);
                    timespan_patch::plan_file(FileSpec {
                        rel_path: f.rel_path,
                        original_path: f.original_path,
                        before: f.before,
                        after: f.after,
                        current,
                    })
                })
                .filter(|p| p.error.is_some() || !p.hunks.is_empty())
                .collect();
            app.patch_ui.plan = Some(SpanPlan {
                label,
                files: plans,
            });
            app.patch_ui.selected_file = 0;
            app.patch_ui.expanded_details.clear();
            app.patch_ui.diff_gen = app.patch_ui.diff_gen.wrapping_add(1);
        }
    }
}

pub fn build_local_plan(app: &mut OxideApp) {
    let Some((oldest, newest)) = app.patch_ui.local_range else {
        app.patch_ui.plan = None;
        return;
    };
    let Some(root) = workspace_root(app) else {
        app.patch_ui.plan = None;
        return;
    };
    let span = app.local_history.span_files(oldest, newest);
    let label = if oldest == newest {
        app.local_history
            .entries
            .get(oldest)
            .map(|e| format!("Local {} ({})", e.kind.label(), fmt_age(e.timestamp)))
            .unwrap_or_else(|| "Local snapshot".into())
    } else {
        let count = newest.saturating_sub(oldest) + 1;
        format!("{count} local snapshots")
    };
    let plans: Vec<FilePlan> = span
        .into_iter()
        .map(|(rel, before, after)| {
            let current = read_live_file(app, &root, &rel);
            timespan_patch::plan_file(FileSpec {
                rel_path: rel,
                original_path: None,
                before,
                after,
                current,
            })
        })
        .filter(|p| p.error.is_some() || !p.hunks.is_empty())
        .collect();
    app.patch_ui.plan = Some(SpanPlan {
        label,
        files: plans,
    });
    app.patch_ui.selected_file = 0;
    app.patch_ui.expanded_details.clear();
    app.patch_ui.diff_gen = app.patch_ui.diff_gen.wrapping_add(1);
}

pub fn apply_plan(app: &mut OxideApp) {
    let Some(root) = workspace_root(app) else {
        return;
    };
    let Some(plan) = app.patch_ui.plan.clone() else {
        return;
    };

    // Collect every file that will actually change.
    let mut ops: Vec<(PathBuf, PathBuf, Option<String>, Option<String>)> = Vec::new();
    for f in &plan.files {
        if !f.has_effective_changes() {
            continue;
        }
        let abs = root.join(&f.rel_path);
        let rollback_src = read_live_file(app, &root, &f.rel_path);
        let proposed = f.preview_text();
        if rollback_src != proposed {
            ops.push((f.rel_path.clone(), abs, rollback_src, proposed));
        }
    }
    if ops.is_empty() {
        app.patch_ui.banner = Some((false, "No hunks are selected to remove.".into()));
        return;
    }

    // 1. Save persistent rollback restore point BEFORE modifying anything.
    let rollback_files: Vec<(PathBuf, Option<String>)> = ops
        .iter()
        .map(|(rel, _, prev, _)| (rel.clone(), prev.clone()))
        .collect();
    if let Err(err) = app
        .local_history
        .save_rollback(plan.label.clone(), rollback_files)
    {
        app.patch_ui.banner = Some((
            false,
            format!("Aborted — could not save rollback point: {err}"),
        ));
        return;
    }

    // 2. Apply sequentially; revert already-written files on any error.
    let mut applied: Vec<(PathBuf, PathBuf, Option<String>)> = Vec::new();
    let mut write_err: Option<String> = None;
    for (rel, abs, prev, proposed) in &ops {
        let res = match proposed {
            Some(text) => {
                if let Some(parent) = abs.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                fs::write(abs, text.as_bytes())
            }
            None => {
                if abs.exists() {
                    fs::remove_file(abs)
                } else {
                    Ok(())
                }
            }
        };
        if let Err(err) = res {
            write_err = Some(format!("{}: {err}", rel.display()));
            break;
        }
        applied.push((rel.clone(), abs.clone(), prev.clone()));
    }

    if let Some(err) = write_err {
        for (_, abs, prev) in applied.into_iter().rev() {
            match prev {
                Some(text) => {
                    if let Some(parent) = abs.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = fs::write(&abs, text.as_bytes());
                }
                None => {
                    let _ = fs::remove_file(&abs);
                }
            }
        }
        let _ = app.local_history.pop_rollback();
        app.patch_ui.banner = Some((
            false,
            format!("Apply failed and reverted all changes: {err}"),
        ));
        return;
    }

    // 3. Synchronize open buffers, editor text, local history baselines & LSP.
    for (rel, abs, _, proposed) in &ops {
        match proposed {
            Some(text) => {
                app.local_history
                    .record_edit(rel, text, SnapshotKind::Rollback);
                if let Some(ws) = app.workspace.as_mut() {
                    if let Some(buf) = ws.get_mut(abs) {
                        buf.set_text(text);
                        buf.mark_saved();
                    }
                }
                if app.active.as_deref() == Some(abs.as_path()) {
                    app.editor_text = text.clone();
                    app.editor_for = Some(abs.clone());
                }
                app.lsp.did_save(abs, text);
            }
            None => {
                if let Some(ws) = app.workspace.as_mut() {
                    ws.close_buffer(abs);
                }
                app.tabs.retain(|p| p != abs);
                if app.active.as_deref() == Some(abs.as_path()) {
                    app.active = app.tabs.last().cloned();
                    app.editor_for = None;
                    app.editor_text.clear();
                }
            }
        }
    }
    app.highlight_cache = crate::highlight::HighlightCache::default();
    if let Some(ws) = app.workspace.as_ref() {
        app.git.request_status(ws.root.clone());
    }
    let count = ops.len();
    app.patch_ui.open = false;
    app.patch_ui.banner = None;
    app.status(format!(
        "Applied surgical un-patch to {count} file{} — 1-click Rollback available",
        if count == 1 { "" } else { "s" }
    ));
}

pub fn rollback_last(app: &mut OxideApp) {
    let Some(root) = workspace_root(app) else {
        return;
    };
    let Some(rp) = app.local_history.pop_rollback() else {
        app.status("No surgical un-patch rollback point available.".into());
        return;
    };
    let files = app.local_history.read_rollback_files(&rp);
    let mut restored = 0usize;
    let mut errors = Vec::new();
    for (rel, content) in files {
        let abs = root.join(&rel);
        match content {
            Some(text) => {
                if let Some(parent) = abs.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if let Err(err) = fs::write(&abs, text.as_bytes()) {
                    errors.push(format!("{}: {err}", rel.display()));
                    continue;
                }
                app.local_history.note_baseline(&rel, &text);
                if let Some(ws) = app.workspace.as_mut() {
                    if let Some(buf) = ws.get_mut(&abs) {
                        buf.set_text(&text);
                        buf.mark_saved();
                    }
                }
                if app.active.as_deref() == Some(abs.as_path()) {
                    app.editor_text = text.clone();
                    app.editor_for = Some(abs.clone());
                }
                app.lsp.did_save(&abs, &text);
                restored += 1;
            }
            None => {
                if abs.exists() {
                    if let Err(err) = fs::remove_file(&abs) {
                        errors.push(format!("{}: {err}", rel.display()));
                        continue;
                    }
                }
                if let Some(ws) = app.workspace.as_mut() {
                    ws.close_buffer(&abs);
                }
                app.tabs.retain(|p| p != &abs);
                if app.active.as_deref() == Some(abs.as_path()) {
                    app.active = app.tabs.last().cloned();
                    app.editor_for = None;
                    app.editor_text.clear();
                }
                restored += 1;
            }
        }
    }
    app.highlight_cache = crate::highlight::HighlightCache::default();
    if let Some(ws) = app.workspace.as_ref() {
        app.git.request_status(ws.root.clone());
    }
    if errors.is_empty() {
        app.patch_ui.banner = Some((
            true,
            format!(
                "Rolled back \"{}\" ({restored} file(s) restored).",
                rp.label
            ),
        ));
        app.status(format!(
            "Rolled back surgical un-patch ({restored} file{} restored)",
            if restored == 1 { "" } else { "s" }
        ));
    } else {
        app.patch_ui.banner = Some((
            false,
            format!("Partial rollback errors: {}", errors.join("; ")),
        ));
    }
}

pub fn show(app: &mut OxideApp, ctx: &egui::Context) {
    if !app.patch_ui.open {
        return;
    }
    let theme = app.theme.clone();
    let screen = ctx.screen_rect();
    let win_w = (screen.width() * 0.90).clamp(680.0, 1140.0);
    let win_h = (screen.height() * 0.84).clamp(460.0, 760.0);

    let mut open = !ui_menu::dialog_backdrop(ctx, "timespan-patch-backdrop", &theme);
    let mut switch_source: Option<PatchSource> = None;
    let mut do_apply = false;
    let mut do_rollback = false;
    let mut local_pick: Option<(usize, usize)> = None;
    let mut git_pick: Option<(String, String)> = None;

    ui_menu::dialog_window("timespan-patch-dialog", &theme, ctx)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(egui::vec2(win_w, win_h))
        .show(ctx, |ui| {
            let inner_h = win_h - 36.0;
            ui.set_min_size(egui::vec2(win_w - 36.0, inner_h));
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);

            // Header bar.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (ir, _) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), Sense::hover());
                ui.painter().rect_filled(
                    ir,
                    7.0,
                    Color32::from_rgba_unmultiplied(
                        theme.accent.r(),
                        theme.accent.g(),
                        theme.accent.b(),
                        if theme.dark { 48 } else { 32 },
                    ),
                );
                icons::codicon(ui.painter(), ir.center(), ci::HISTORY, 15.0, theme.accent);
                ui.label(
                    egui::RichText::new("Surgical Timespan Un-Patch")
                        .font(FontId::new(15.0, egui::FontFamily::Name("bold".into())))
                        .color(theme.text),
                );
                ui.add_space(6.0);
                for (src, label) in [
                    (PatchSource::Local, "Local Timeline"),
                    (PatchSource::Git, "Git Commits"),
                ] {
                    let on = app.patch_ui.source == src;
                    if pill_tab(ui, &theme, label, on).clicked() && !on {
                        switch_source = Some(src);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (cr, cresp) =
                        ui.allocate_exact_size(egui::vec2(26.0, 26.0), Sense::click());
                    let cresp = cresp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if cresp.hovered() {
                        ui.painter()
                            .rect_filled(cr, 6.0, ui_menu::hover_fill(&theme));
                    }
                    icons::codicon(ui.painter(), cr.center(), ci::CLOSE, 14.0, theme.dim);
                    if cresp.clicked() {
                        open = false;
                    }
                    if let Some(rp) = app.local_history.latest_rollback() {
                        if ui_menu::dialog_button(ui, &theme, "Rollback Last", BtnKind::Secondary)
                            .on_hover_text(format!(
                                "Restore {} file(s) from before \"{}\"",
                                rp.files.len(),
                                rp.label
                            ))
                            .clicked()
                        {
                            do_rollback = true;
                        }
                    }
                });
            });

            if let Some((ok, msg)) = &app.patch_ui.banner {
                let col = if *ok { theme.git_added } else { theme.error };
                Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(
                        col.r(),
                        col.g(),
                        col.b(),
                        26,
                    ))
                    .stroke(Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 90),
                    ))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(egui::RichText::new(msg).color(col).size(12.0));
                    });
            }

            ui_menu::separator(ui, &theme);

            // Body: left selector column + right review canvas.
            let footer_h = 46.0;
            let body_h = (ui.available_height() - footer_h).max(200.0);
            let left_w = 276.0_f32.min((win_w - 60.0) * 0.34);
            let right_w = (ui.available_width() - left_w - 14.0).max(240.0);
            let shift_held = ui.input(|i| i.modifiers.shift);

            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;

                // Left column: timespan picker + impacted files.
                ui.allocate_ui_with_layout(
                    egui::vec2(left_w, body_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        let picker_h = (body_h * 0.50).clamp(120.0, 290.0);
                        match app.patch_ui.source {
                            PatchSource::Local => {
                                local_pick =
                                    show_local_picker(app, ui, &theme, picker_h, shift_held);
                            }
                            PatchSource::Git => {
                                git_pick = show_git_picker(app, ui, &theme, picker_h, shift_held);
                            }
                        }
                        ui_menu::separator(ui, &theme);
                        show_files_list(app, ui, &theme);
                    },
                );

                // Vertical hairline divider.
                let (dr, _) = ui.allocate_exact_size(egui::vec2(1.0, body_h), Sense::hover());
                ui.painter().vline(
                    dr.left(),
                    dr.y_range(),
                    Stroke::new(1.0_f32, ui_menu::divider(&theme)),
                );

                // Right column: hunk review or side-by-side diff.
                ui.allocate_ui_with_layout(
                    egui::vec2(right_w, body_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        show_review_pane(app, ui, &theme, body_h);
                    },
                );
            });

            // Footer summary + actions.
            ui_menu::dialog_footer_space(ui, &theme);
            let counts = app
                .patch_ui
                .plan
                .as_ref()
                .map(SpanPlan::counts)
                .unwrap_or_default();
            let root = workspace_root(app);
            let any_unsaved =
                app.patch_ui
                    .plan
                    .as_ref()
                    .zip(root.as_ref())
                    .is_some_and(|(p, r)| {
                        p.files.iter().any(|f| {
                            f.has_effective_changes() && has_unsaved_buffer(app, r, &f.rel_path)
                        })
                    });
            ui.horizontal(|ui| {
                let file_word = if counts.files_affected == 1 {
                    "file"
                } else {
                    "files"
                };
                let mut summary = format!(
                    "{} {file_word} · {} clean · {} overwritten skipped",
                    counts.files_affected, counts.clean_selected, counts.overwritten_skipped
                );
                if counts.partial_total > 0 {
                    summary.push_str(&format!(
                        " · {} partial ({} selected)",
                        counts.partial_total, counts.partial_active
                    ));
                }
                if any_unsaved {
                    summary.push_str("  •  includes unsaved buffer");
                }
                ui.label(egui::RichText::new(summary).color(theme.dim).size(11.5));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let can_apply = counts.files_affected > 0 && !app.patch_ui.loading;
                    ui.add_enabled_ui(can_apply, |ui| {
                        if ui_menu::dialog_button(
                            ui,
                            &theme,
                            "Apply Surgical Un-Patch",
                            BtnKind::Primary,
                        )
                        .clicked()
                        {
                            do_apply = true;
                        }
                    });
                    if ui_menu::dialog_button(ui, &theme, "Cancel", BtnKind::Secondary).clicked() {
                        open = false;
                    }
                });
            });
        });

    if let Some(src) = switch_source {
        open_source(app, src);
    }
    if let Some(range) = local_pick {
        app.patch_ui.local_range = Some(range);
        app.patch_ui.banner = None;
        build_local_plan(app);
    }
    if let Some((oldest, newest)) = git_pick {
        app.patch_ui.git_range = Some((oldest.clone(), newest.clone()));
        request_git_range(app, oldest, newest);
    }
    if do_rollback {
        rollback_last(app);
    } else if do_apply {
        apply_plan(app);
    }
    if !open {
        app.patch_ui.open = false;
    }
}

fn open_source(app: &mut OxideApp, src: PatchSource) {
    app.patch_ui.source = src;
    app.patch_ui.banner = None;
    open(app, src);
}

fn show_local_picker(
    app: &OxideApp,
    ui: &mut Ui,
    theme: &Theme,
    height: f32,
    shift_held: bool,
) -> Option<(usize, usize)> {
    let mut picked = None;
    ui.label(
        egui::RichText::new("LOCAL EDIT TIMELINE")
            .font(FontId::new(10.5, egui::FontFamily::Name("bold".into())))
            .color(theme.dim),
    );
    // Quick window chips.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let now = now_unix();
        for (lbl, secs) in [
            ("15m", 15 * 60),
            ("1h", 3600),
            ("4h", 4 * 3600),
            ("Today", 24 * 3600),
        ] {
            if mini_chip(ui, theme, lbl, false).clicked() {
                if let Some(r) = app.local_history.entries_in_window(now - secs) {
                    picked = Some(r);
                }
            }
        }
    });
    let entries = &app.local_history.entries;
    if entries.is_empty() {
        ui.label(
            egui::RichText::new(
                "No local snapshots yet. Save a file or pause typing for 15s to start capturing snapshots.",
            )
            .color(theme.dim)
            .size(11.5),
        );
        return picked;
    }
    let cur = app.patch_ui.local_range;
    egui::ScrollArea::vertical()
        .id_salt("patch-local-list")
        .max_height((height - 52.0).max(70.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (idx, e) in entries.iter().enumerate().rev() {
                let in_range = cur.is_some_and(|(lo, hi)| idx >= lo && idx <= hi);
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let p = ui.painter();
                if in_range {
                    p.rect_filled(rect, 6.0, ui_menu::open_fill(theme));
                } else if resp.hovered() {
                    p.rect_filled(rect, 6.0, ui_menu::hover_fill(theme));
                }
                let fname = Path::new(&e.rel_path)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| e.rel_path.clone());
                p.text(
                    egui::pos2(rect.left() + 8.0, rect.top() + 9.0),
                    egui::Align2::LEFT_CENTER,
                    fname,
                    FontId::proportional(11.5),
                    theme.text,
                );
                p.text(
                    egui::pos2(rect.right() - 8.0, rect.top() + 9.0),
                    egui::Align2::RIGHT_CENTER,
                    format!("+{} −{}", e.added, e.removed),
                    FontId::monospace(10.0),
                    theme.dim,
                );
                p.text(
                    egui::pos2(rect.left() + 8.0, rect.bottom() - 9.0),
                    egui::Align2::LEFT_CENTER,
                    format!("{} · {}", e.kind.label(), fmt_age(e.timestamp)),
                    FontId::proportional(10.0),
                    theme.dim,
                );
                if resp.clicked() {
                    picked = if shift_held {
                        cur.map(|(lo, hi)| (lo.min(idx), hi.max(idx)))
                            .or(Some((idx, idx)))
                    } else {
                        Some((idx, idx))
                    };
                }
            }
        });
    picked
}

fn show_git_picker(
    app: &OxideApp,
    ui: &mut Ui,
    theme: &Theme,
    height: f32,
    shift_held: bool,
) -> Option<(String, String)> {
    let mut picked = None;
    ui.label(
        egui::RichText::new("GIT COMMIT RANGE (Shift-click for span)")
            .font(FontId::new(10.5, egui::FontFamily::Name("bold".into())))
            .color(theme.dim),
    );
    let commits: Vec<crate::git::Commit> = app
        .git
        .history
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .cloned()
        .unwrap_or_default();

    // Quick chips.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let now = now_unix();
        if mini_chip(ui, theme, "HEAD", false).clicked() {
            if let Some(first) = commits.first() {
                picked = Some((first.id.clone(), first.id.clone()));
            }
        }
        for (lbl, secs) in [("1h", 3600), ("Today", 24 * 3600)] {
            if mini_chip(ui, theme, lbl, false).clicked() {
                let in_win: Vec<&crate::git::Commit> =
                    commits.iter().filter(|c| c.time >= now - secs).collect();
                if let (Some(newest), Some(oldest)) = (in_win.first(), in_win.last()) {
                    picked = Some((oldest.id.clone(), newest.id.clone()));
                }
            }
        }
    });

    if commits.is_empty() {
        ui.label(
            egui::RichText::new("No Git history loaded for this workspace.")
                .color(theme.dim)
                .size(11.5),
        );
        return picked;
    }

    let range_indices = app
        .patch_ui
        .git_range
        .as_ref()
        .and_then(|(oldest, newest)| {
            let oi = commits.iter().position(|c| &c.id == oldest)?;
            let ni = commits.iter().position(|c| &c.id == newest)?;
            Some((ni.min(oi), ni.max(oi)))
        });

    egui::ScrollArea::vertical()
        .id_salt("patch-git-list")
        .max_height((height - 52.0).max(70.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (idx, c) in commits.iter().enumerate() {
                let in_range = range_indices.is_some_and(|(lo, hi)| idx >= lo && idx <= hi);
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let p = ui.painter();
                if in_range {
                    p.rect_filled(rect, 6.0, ui_menu::open_fill(theme));
                } else if resp.hovered() {
                    p.rect_filled(rect, 6.0, ui_menu::hover_fill(theme));
                }
                let mut job = egui::text::LayoutJob::simple_singleline(
                    c.subject.clone(),
                    FontId::proportional(11.5),
                    theme.text,
                );
                job.wrap =
                    egui::text::TextWrapping::truncate_at_width((rect.width() - 16.0).max(20.0));
                let g = p.layout_job(job);
                p.galley(
                    egui::pos2(rect.left() + 8.0, rect.top() + 4.0),
                    g,
                    theme.text,
                );
                let short = &c.id[..c.id.len().min(7)];
                p.text(
                    egui::pos2(rect.left() + 8.0, rect.bottom() - 9.0),
                    egui::Align2::LEFT_CENTER,
                    format!("{short} · {} · {}", c.author, fmt_age(c.time)),
                    FontId::proportional(10.0),
                    theme.dim,
                );
                if resp.clicked() {
                    picked = if shift_held {
                        if let Some((lo, hi)) = range_indices {
                            let new_lo = lo.min(idx);
                            let new_hi = hi.max(idx);
                            Some((commits[new_hi].id.clone(), commits[new_lo].id.clone()))
                        } else {
                            Some((c.id.clone(), c.id.clone()))
                        }
                    } else {
                        Some((c.id.clone(), c.id.clone()))
                    };
                }
            }
        });
    picked
}

fn show_files_list(app: &mut OxideApp, ui: &mut Ui, theme: &Theme) {
    ui.label(
        egui::RichText::new("IMPACTED FILES")
            .font(FontId::new(10.5, egui::FontFamily::Name("bold".into())))
            .color(theme.dim),
    );
    let Some(plan) = app.patch_ui.plan.as_mut() else {
        ui.label(
            egui::RichText::new("Select a snapshot or commit above.")
                .color(theme.dim)
                .size(11.5),
        );
        return;
    };
    if plan.files.is_empty() {
        ui.label(
            egui::RichText::new("No file differences in this timespan.")
                .color(theme.dim)
                .size(11.5),
        );
        return;
    }
    let mut selected = app.patch_ui.selected_file;
    let mut dirty = false;
    egui::ScrollArea::vertical()
        .id_salt("patch-files-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (idx, f) in plan.files.iter_mut().enumerate() {
                let is_sel = idx == selected;
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let p = ui.painter();
                if is_sel {
                    p.rect_filled(rect, 6.0, ui_menu::open_fill(theme));
                } else if resp.hovered() {
                    p.rect_filled(rect, 6.0, ui_menu::hover_fill(theme));
                }
                let box_r = Rect::from_center_size(
                    egui::pos2(rect.left() + 12.0, rect.center().y),
                    egui::vec2(14.0, 14.0),
                );
                let can_inc = f.error.is_none() && !f.hunks.is_empty();
                if f.included && can_inc {
                    p.rect_filled(box_r, 3.5, theme.accent);
                    icons::codicon(
                        p,
                        box_r.center(),
                        ci::CHECK,
                        10.5,
                        ui_menu::ink_on(theme.accent),
                    );
                } else {
                    icons::rect_outline(p, box_r, mix(theme.sidebar, theme.text, 0.2), 1.0, 3.5);
                }
                let name = f
                    .rel_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let ir = Rect::from_center_size(
                    egui::pos2(box_r.right() + 11.0, rect.center().y),
                    egui::vec2(13.0, 13.0),
                );
                icons::draw_file_icon(p, ir, &name);
                let clean = f.count_by_kind(HunkKind::Clean);
                let partial = f.count_by_kind(HunkKind::PartialOverlap);
                let over = f.count_by_kind(HunkKind::Overwritten);
                let mut rx = rect.right() - 6.0;
                for (n, col) in [
                    (over, theme.dim),
                    (partial, theme.warning),
                    (clean, theme.git_added),
                ] {
                    if n == 0 {
                        continue;
                    }
                    let txt = n.to_string();
                    let g = p.layout_no_wrap(txt, FontId::monospace(9.5), col);
                    let br = Rect::from_min_size(
                        egui::pos2(rx - g.size().x - 8.0, rect.center().y - 7.5),
                        egui::vec2(g.size().x + 8.0, 15.0),
                    );
                    p.rect_filled(
                        br,
                        4.0,
                        Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 34),
                    );
                    p.galley(
                        egui::pos2(
                            br.center().x - g.size().x / 2.0,
                            br.center().y - g.size().y / 2.0,
                        ),
                        g,
                        col,
                    );
                    rx = br.left() - 3.0;
                }
                let mut job = egui::text::LayoutJob::simple_singleline(
                    name,
                    FontId::proportional(11.5),
                    if f.error.is_some() {
                        theme.error
                    } else {
                        theme.text
                    },
                );
                job.wrap =
                    egui::text::TextWrapping::truncate_at_width((rx - ir.right() - 8.0).max(16.0));
                let g = p.layout_job(job);
                p.galley(
                    egui::pos2(ir.right() + 5.0, rect.center().y - g.size().y / 2.0),
                    g,
                    theme.text,
                );
                if resp.clicked() {
                    if can_inc
                        && resp
                            .interact_pointer_pos()
                            .is_some_and(|pos| pos.x <= box_r.right() + 4.0)
                    {
                        f.included = !f.included;
                        dirty = true;
                    } else {
                        selected = idx;
                    }
                }
                resp.on_hover_text(f.rel_path.display().to_string());
            }
        });
    if selected != app.patch_ui.selected_file {
        app.patch_ui.selected_file = selected;
        app.patch_ui.diff_gen = app.patch_ui.diff_gen.wrapping_add(1);
    }
    if dirty {
        app.patch_ui.diff_gen = app.patch_ui.diff_gen.wrapping_add(1);
    }
}

fn show_review_pane(app: &mut OxideApp, ui: &mut Ui, theme: &Theme, body_h: f32) {
    if app.patch_ui.loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                egui::RichText::new("Analyzing 3-way diff against current files…")
                    .color(theme.dim)
                    .size(12.5),
            );
        });
        return;
    }
    let Some(plan) = app.patch_ui.plan.as_mut() else {
        ui.label(
            egui::RichText::new("Choose a local snapshot or Git commit range to analyze.")
                .color(theme.dim)
                .size(12.5),
        );
        return;
    };
    let idx = app
        .patch_ui
        .selected_file
        .min(plan.files.len().saturating_sub(1));
    let Some(file) = plan.files.get_mut(idx) else {
        ui.label(
            egui::RichText::new("No changed files in this selection.")
                .color(theme.dim)
                .size(12.5),
        );
        return;
    };

    // File header + Hunks / Side-by-Side toggle.
    let mut bumped = false;
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(file.rel_path.display().to_string())
                .font(FontId::new(13.0, egui::FontFamily::Name("bold".into())))
                .color(theme.text),
        );
        let life = match file.lifecycle {
            FileLifecycle::CreatedInSpan => Some("Created in span"),
            FileLifecycle::DeletedInSpan => Some("Deleted in span"),
            FileLifecycle::DeletedLater => Some("Deleted later"),
            FileLifecycle::RecreatedLater => Some("Recreated later"),
            FileLifecycle::Modified => None,
        };
        if let Some(tag) = life {
            ui.label(
                egui::RichText::new(format!("· {tag}"))
                    .color(theme.warning)
                    .size(11.0),
            );
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (mode, lbl) in [
                (PreviewMode::SideBySide, "Side-by-Side"),
                (PreviewMode::Hunks, "Hunk Review"),
            ] {
                let on = app.patch_ui.view_mode == mode;
                if pill_tab(ui, theme, lbl, on).clicked() && !on {
                    app.patch_ui.view_mode = mode;
                    bumped = true;
                }
            }
        });
    });

    if let Some(err) = &file.error {
        ui.label(egui::RichText::new(err).color(theme.error).size(12.0));
        return;
    }
    if file.fallback_warning {
        ui.label(
            egui::RichText::new(
                "Large diff fallback triggered — clean hunks downgraded to manual review for safety.",
            )
            .color(theme.warning)
            .size(11.5),
        );
    }

    match app.patch_ui.view_mode {
        PreviewMode::Hunks => {
            egui::ScrollArea::vertical()
                .id_salt("patch-hunks-scroll")
                .max_height((body_h - 36.0).max(120.0))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    for h in &mut file.hunks {
                        let key = (idx, h.id);
                        let expanded = app.patch_ui.expanded_details.contains(&key);
                        let (changed_res, toggle_expand) = render_hunk_card(ui, theme, h, expanded);
                        if changed_res {
                            if h.is_active() {
                                file.included = true;
                            }
                            bumped = true;
                        }
                        if toggle_expand {
                            if expanded {
                                app.patch_ui.expanded_details.remove(&key);
                            } else {
                                app.patch_ui.expanded_details.insert(key);
                            }
                        }
                    }
                });
        }
        PreviewMode::SideBySide => {
            let proposed = file.preview_text();
            let lang = crate::languages::Language::from_path(&file.rel_path.to_string_lossy());
            let key = app.patch_ui.diff_gen.wrapping_mul(31) ^ (idx as u64);
            let old_lines = diff_view::lines(file.current_whole.as_deref());
            let new_lines = diff_view::lines(proposed.as_deref());
            let model = app
                .patch_ui
                .diff_cache
                .get(key, || Model::build(old_lines, new_lines, lang));
            let spec = Spec {
                id: egui::Id::new(("patch-preview-diff", &file.rel_path, idx)),
                rel: &file.rel_path,
                kind: Kind::Commit,
                labels: Some(("Current", "After Un-Patch")),
                hunk_actions: false,
                can_discard: false,
                error: None,
                commit_author: None,
                commit_pr: None,
                has_commit_url: false,
            };
            let _ = diff_view::show(
                ui,
                &model,
                theme,
                app.font_size.min(13.0),
                &mut app.patch_ui.diff_prefs,
                &spec,
            );
        }
    }

    if bumped {
        app.patch_ui.diff_gen = app.patch_ui.diff_gen.wrapping_add(1);
    }
}

fn render_hunk_card(
    ui: &mut Ui,
    theme: &Theme,
    h: &mut timespan_patch::PatchHunk,
    expanded: bool,
) -> (bool, bool) {
    let (badge, bcol) = match h.kind {
        HunkKind::Clean => ("Clean Removal", theme.git_added),
        HunkKind::PartialOverlap => ("Partially Overwritten — Review", theme.warning),
        HunkKind::Overwritten => ("Already Overwritten (Skipped)", theme.dim),
        HunkKind::AlreadyReverted => ("Already Reverted", theme.dim),
    };
    let mut changed = false;
    let mut toggle_details = false;

    Frame::NONE
        .fill(mix(
            ui_menu::surface(theme),
            theme.text,
            if theme.dark { 0.03 } else { 0.015 },
        ))
        .stroke(Stroke::new(
            1.0_f32,
            if h.kind == HunkKind::PartialOverlap {
                Color32::from_rgba_unmultiplied(bcol.r(), bcol.g(), bcol.b(), 105)
            } else {
                ui_menu::border(theme)
            },
        ))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;

            ui.horizontal(|ui| {
                // Status pill.
                let g = ui
                    .painter()
                    .layout_no_wrap(badge.into(), FontId::proportional(10.5), bcol);
                let (br, _) =
                    ui.allocate_exact_size(egui::vec2(g.size().x + 12.0, 18.0), Sense::hover());
                ui.painter().rect_filled(
                    br,
                    4.5,
                    Color32::from_rgba_unmultiplied(bcol.r(), bcol.g(), bcol.b(), 34),
                );
                ui.painter().galley(
                    egui::pos2(
                        br.center().x - g.size().x / 2.0,
                        br.center().y - g.size().y / 2.0,
                    ),
                    g,
                    bcol,
                );
                let ln_label = if h.current_range.is_empty() {
                    format!("At line {}", h.current_range.start + 1)
                } else {
                    format!(
                        "Lines {}–{}",
                        h.current_range.start + 1,
                        h.current_range.end
                    )
                };
                ui.label(
                    egui::RichText::new(ln_label)
                        .monospace()
                        .size(10.5)
                        .color(theme.dim),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if matches!(h.kind, HunkKind::PartialOverlap | HunkKind::Overwritten)
                        && mini_chip(
                            ui,
                            theme,
                            if expanded {
                                "Hide 3-Way"
                            } else {
                                "3-Way Details"
                            },
                            expanded,
                        )
                        .clicked()
                    {
                        toggle_details = true;
                    }
                    match h.kind {
                        HunkKind::Clean => {
                            for (res, lbl) in [
                                (HunkResolution::KeepCurrent, "Keep"),
                                (HunkResolution::Remove, "Remove"),
                            ] {
                                if mini_chip(ui, theme, lbl, h.resolution == res).clicked()
                                    && h.resolution != res
                                {
                                    h.resolution = res;
                                    changed = true;
                                }
                            }
                        }
                        HunkKind::PartialOverlap => {
                            if mini_chip(
                                ui,
                                theme,
                                "Restore Before",
                                h.resolution == HunkResolution::RestoreBefore,
                            )
                            .clicked()
                                && h.resolution != HunkResolution::RestoreBefore
                            {
                                h.resolution = HunkResolution::RestoreBefore;
                                changed = true;
                            }
                            if h.stripped_lines.is_some()
                                && mini_chip(
                                    ui,
                                    theme,
                                    "Strip Old Lines",
                                    h.resolution == HunkResolution::StripUntouched,
                                )
                                .clicked()
                                && h.resolution != HunkResolution::StripUntouched
                            {
                                h.resolution = HunkResolution::StripUntouched;
                                changed = true;
                            }
                            if mini_chip(
                                ui,
                                theme,
                                "Keep Current",
                                h.resolution == HunkResolution::KeepCurrent,
                            )
                            .clicked()
                                && h.resolution != HunkResolution::KeepCurrent
                            {
                                h.resolution = HunkResolution::KeepCurrent;
                                changed = true;
                            }
                        }
                        HunkKind::Overwritten => {
                            if mini_chip(
                                ui,
                                theme,
                                "Restore Before",
                                h.resolution == HunkResolution::RestoreBefore,
                            )
                            .clicked()
                                && h.resolution != HunkResolution::RestoreBefore
                            {
                                h.resolution = HunkResolution::RestoreBefore;
                                changed = true;
                            }
                            if mini_chip(
                                ui,
                                theme,
                                "Keep Current",
                                h.resolution == HunkResolution::KeepCurrent,
                            )
                            .clicked()
                                && h.resolution != HunkResolution::KeepCurrent
                            {
                                h.resolution = HunkResolution::KeepCurrent;
                                changed = true;
                            }
                        }
                        HunkKind::AlreadyReverted => {}
                    }
                });
            });

            // Code preview of current -> chosen replacement.
            let target = h.replacement_lines();
            code_block(
                ui,
                theme,
                if h.is_active() { &h.current_lines } else { &[] },
                target,
                h.is_active(),
            );

            if expanded {
                ui_menu::separator(ui, theme);
                three_way_section(
                    ui,
                    theme,
                    "Before timespan",
                    &h.before_lines,
                    theme.git_added,
                );
                three_way_section(
                    ui,
                    theme,
                    "Written in timespan",
                    &h.after_lines,
                    theme.warning,
                );
                three_way_section(ui, theme, "Current file", &h.current_lines, theme.text);
            }
        });

    (changed, toggle_details)
}

fn code_block(
    ui: &mut Ui,
    theme: &Theme,
    removed: &[String],
    kept_or_added: &[String],
    active: bool,
) {
    Frame::NONE
        .fill(theme.bg)
        .stroke(Stroke::new(1.0_f32, ui_menu::divider(theme)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 1.0;
            let mut shown = 0usize;
            for line in removed.iter().take(6) {
                shown += 1;
                ui.label(
                    egui::RichText::new(format!("− {line}"))
                        .monospace()
                        .size(11.0)
                        .color(theme.git_deleted),
                );
            }
            for line in kept_or_added.iter().take(6) {
                shown += 1;
                let (prefix, col) = if active {
                    ("+ ", theme.git_added)
                } else {
                    ("  ", theme.dim)
                };
                ui.label(
                    egui::RichText::new(format!("{prefix}{line}"))
                        .monospace()
                        .size(11.0)
                        .color(col),
                );
            }
            if shown == 0 {
                ui.label(
                    egui::RichText::new("(empty)")
                        .monospace()
                        .size(10.5)
                        .color(theme.dim),
                );
            }
            let total = removed.len() + kept_or_added.len();
            if total > 12 {
                ui.label(
                    egui::RichText::new(format!("… {} more line(s)", total - 12))
                        .size(10.5)
                        .color(theme.dim),
                );
            }
        });
}

fn three_way_section(ui: &mut Ui, theme: &Theme, title: &str, lines: &[String], color: Color32) {
    ui.label(egui::RichText::new(title).size(10.5).color(theme.dim));
    let text = if lines.is_empty() {
        "(empty)".to_owned()
    } else {
        lines.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    };
    ui.label(
        egui::RichText::new(text)
            .monospace()
            .size(10.5)
            .color(color),
    );
}

fn pill_tab(ui: &mut Ui, theme: &Theme, label: &str, active: bool) -> egui::Response {
    let g = ui.painter().layout_no_wrap(
        label.into(),
        FontId::proportional(11.5),
        if active { theme.accent } else { theme.dim },
    );
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 18.0, 24.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if active {
        p.rect_filled(
            rect,
            6.0,
            Color32::from_rgba_unmultiplied(
                theme.accent.r(),
                theme.accent.g(),
                theme.accent.b(),
                if theme.dark { 46 } else { 30 },
            ),
        );
    } else if resp.hovered() {
        p.rect_filled(rect, 6.0, ui_menu::hover_fill(theme));
    }
    p.galley(
        egui::pos2(
            rect.center().x - g.size().x / 2.0,
            rect.center().y - g.size().y / 2.0,
        ),
        g,
        if active {
            theme.accent
        } else if resp.hovered() {
            theme.text
        } else {
            theme.dim
        },
    );
    resp
}

fn mini_chip(ui: &mut Ui, theme: &Theme, label: &str, active: bool) -> egui::Response {
    let g = ui.painter().layout_no_wrap(
        label.into(),
        FontId::proportional(10.5),
        if active { theme.accent } else { theme.dim },
    );
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 12.0, 20.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if active {
        p.rect_filled(
            rect,
            5.0,
            Color32::from_rgba_unmultiplied(
                theme.accent.r(),
                theme.accent.g(),
                theme.accent.b(),
                if theme.dark { 46 } else { 30 },
            ),
        );
    } else if resp.hovered() {
        p.rect_filled(rect, 5.0, ui_menu::hover_fill(theme));
    } else {
        icons::rect_outline(p, rect, ui_menu::divider(theme), 1.0, 5.0);
    }
    p.galley(
        egui::pos2(
            rect.center().x - g.size().x / 2.0,
            rect.center().y - g.size().y / 2.0,
        ),
        g,
        if active {
            theme.accent
        } else if resp.hovered() {
            theme.text
        } else {
            theme.dim
        },
    );
    resp
}
