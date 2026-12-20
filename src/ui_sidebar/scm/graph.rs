//! History is ordered topologically. A lane tracks the next parent expected
//! on that line, so a merge splits into lanes and a shared ancestor joins them.

use super::*;
use crate::git::Commit;

#[derive(Default)]
struct Lanes<'a>(Vec<&'a str>);

impl<'a> Lanes<'a> {
    fn advance(&mut self, id: &str, parents: &'a [String]) -> (usize, Vec<(usize, usize)>) {
        let lane = self
            .0
            .iter()
            .position(|&next| next == id)
            .unwrap_or(self.0.len());
        let mut next = self.0.clone();
        if lane < next.len() {
            next.remove(lane);
        }
        for parent in parents.iter().rev() {
            if !next.contains(&parent.as_str()) {
                next.insert(lane, parent);
            }
        }
        let mut edges = Vec::new();
        for (to, target) in next.iter().enumerate() {
            if let Some(from) = self.0.iter().position(|id| id == target) {
                edges.push((from, to));
            }
            if parents.iter().any(|p| p == target) {
                edges.push((lane, to));
            }
        }
        self.0 = next;
        (lane, edges)
    }
}

// Follow only the mainline within the loaded history when requested.
fn visible_commits(commits: &[Commit], first_parent: bool) -> Vec<&Commit> {
    let mut next = commits.first().map(|c| &c.id);
    commits
        .iter()
        .filter(|c| {
            if first_parent && next != Some(&c.id) {
                return false;
            }
            next = c.parents.first();
            true
        })
        .collect()
}

fn history_filter(ui: &Ui, header: &mut Rect, first_parent: &mut bool, theme: &Theme) {
    let name = if *first_parent {
        "First Parent"
    } else {
        "Auto"
    };
    let width: f32 = if *first_parent { 86.0 } else { 53.0 };
    let mut r = *header;
    r.min.x = r.right() - width.min((r.width() - 70.0).max(22.0));
    header.max.x = r.left();
    let resp = ui
        .interact(r, ui.id().with("history-filter"), Sense::click())
        .on_hover_text("History Filter");
    if resp.hovered() {
        ui.painter()
            .rect_filled(r.shrink2(vec2(0.0, 3.0)), 4.0, theme.list_hover);
    }
    icons::codicon(
        ui.painter(),
        r.left_center() + vec2(10.0, 0.0),
        ci::GIT_BRANCH,
        16.0,
        theme.text,
    );
    if r.width() >= width {
        r.min.x += 19.0;
        label(ui, r, name, FontId::proportional(12.0), theme.text);
    }
    ui_menu::popup_menu(&resp, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_min_width(180.0);
        if ui_menu::check_item(ui, theme, !*first_parent, "Auto", "").clicked() {
            *first_parent = false;
            ui.close();
        }
        if ui_menu::check_item(ui, theme, *first_parent, "First Parent", "").clicked() {
            *first_parent = true;
            ui.close();
        }
    });
}

pub(super) fn show(
    app: &mut OxideApp,
    ui: &mut Ui,
    snap: &GitSnapshot,
    view: &mut View,
    theme: &Theme,
) {
    let mut header = row(ui, HEADER).shrink2(vec2(7.0, 0.0));
    let more = tool(ui, &mut header, ci::ELLIPSIS, "Graph Options", theme);
    let refresh = tool(ui, &mut header, ci::REFRESH, "Refresh Graph", theme).clicked();
    let reveal = tool(ui, &mut header, ci::TARGET, "Go to Current Commit", theme).clicked();
    ui_menu::popup_menu_end(&more, theme).show(|ui| {
        ui_menu::apply_style(ui, theme);
        ui.set_min_width(196.0);
        if ui_menu::check_item(ui, theme, !view.hide_authors, "Show Author", "").clicked() {
            view.hide_authors = !view.hide_authors;
            ui.close();
        }
        ui_menu::separator(ui, theme);
        if ui_menu::item(ui, theme, Some(ci::COPY), "Copy Branch Name", "", true).clicked() {
            ui.ctx().copy_text(snap.branch.clone());
            ui.close();
        }
    });
    history_filter(ui, &mut header, &mut view.first_parent, theme);
    section(ui, header, "Graph", &mut view.graph_closed, theme);
    if reveal || refresh {
        view.graph_closed = false;
    }
    if view.graph_closed {
        return;
    }
    if refresh {
        app.git.request_status(snap.root.clone());
    }
    app.git.request_history(snap, refresh);
    let commits = match &app.git.history {
        Some(Ok(commits)) => commits,
        result => {
            let msg = match result {
                Some(Err(error)) => error.as_str(),
                _ if snap.head.is_none() => "No commits yet.",
                _ => "Loading history…",
            };
            let r = row(ui, ROW).shrink2(vec2(12.0, 0.0));
            label(ui, r, msg, FontId::proportional(13.0), theme.dim);
            return;
        }
    };

    let commits = visible_commits(commits, view.first_parent);
    let expanded_id = view.expanded_commit.clone();
    let head_id = snap.head.clone().unwrap_or_default();
    let idle = !app.git.action_pending();

    struct DrawRow {
        id: String,
        parents: Vec<String>,
        subject: String,
        author: String,
        date: String,
        time: i64,
        lane: usize,
        edges: Vec<(usize, usize)>,
        active_lanes: Vec<usize>,
        lane_count: usize,
        max_lane: usize,
    }
    let mut rows = Vec::with_capacity(commits.len());
    {
        let mut lanes = Lanes::default();
        for c in &commits {
            let parents = if view.first_parent {
                &c.parents[..c.parents.len().min(1)]
            } else {
                &c.parents
            };
            let (lane, edges) = lanes.advance(&c.id, parents);
            let max_lane = edges
                .iter()
                .flat_map(|&(f, t)| [f, t])
                .fold(lane.max(lanes.0.len().saturating_sub(1)), usize::max);
            rows.push(DrawRow {
                id: c.id.clone(),
                parents: c.parents.clone(),
                subject: c.subject.clone(),
                author: c.author.clone(),
                date: c.date.clone(),
                time: c.time,
                lane,
                edges,
                active_lanes: (0..lanes.0.len()).collect(),
                lane_count: lanes.0.len(),
                max_lane,
            });
        }
    }
    if let Some(ref cid) = expanded_id {
        app.git
            .request_commit_files(&snap.root, cid, view.compare_to_head && cid != &head_id);
    }

    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("history")
        .auto_shrink([false, false]);
    if reveal {
        scroll = scroll.vertical_scroll_offset(0.0);
    }
    let web_base = crate::git_menu::repo_web_url(app);
    let mut pending_inspect: Option<String> = None;
    let mut pending_unpatch: Option<String> = None;
    let mut pending = None;
    let mut pending_diff: Option<(crate::git::Commit, crate::git::CommitFile, bool)> = None;
    let mut pending_open: Option<std::path::PathBuf> = None;
    let mut toggle_expand: Option<String> = None;
    let mut set_mode: Option<bool> = None;
    let blue = if theme.dark {
        Color32::from_rgb(84, 168, 255)
    } else {
        Color32::from_rgb(0, 100, 190)
    };
    let colors = [
        blue,
        theme.git_modified_fg,
        theme.git_untracked_fg,
        theme.error,
    ];

    scroll.show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, drow) in rows.iter().enumerate() {
            let is_head = drow.id == head_id;
            let is_expanded = expanded_id.as_deref() == Some(drow.id.as_str());
            let r = row(ui, ROW).shrink2(vec2(4.0, 0.0));
            if ui.is_rect_visible(r) {
                let resp = ui
                    .interact(r, ui.id().with(&drow.id), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if is_expanded {
                    ui.painter().rect_filled(r, 4.0, theme.list_active);
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 4.0, theme.list_hover);
                }
                let color = colors[drow.lane % colors.len()];
                let x = |n: usize| r.left() + 9.0 + 14.0 * n as f32;
                let mid = r.center().y;
                let p = ui.painter_at(r);
                if i > 0 {
                    p.vline(x(drow.lane), r.top()..=mid, (1.5_f32, color));
                }
                for &(from, to) in &drow.edges {
                    let start = if from == drow.lane { mid } else { r.top() };
                    p.line_segment(
                        [pos2(x(from), start), pos2(x(to), r.bottom())],
                        (1.5_f32, colors[to % colors.len()]),
                    );
                }
                let dot = pos2(x(drow.lane), mid);
                if i == 0 {
                    p.circle(dot, 5.0, theme.sidebar, (2.0_f32, color));
                } else {
                    p.circle_filled(dot, 4.0, color);
                }
                let mut text = r;
                text.min.x = x(drow.max_lane) + 11.0;
                text.max.x -= 5.0;
                if i == 0 {
                    let name = &snap.branch;
                    let width = (p
                        .layout_no_wrap(name.clone(), FontId::proportional(12.0), theme.text)
                        .size()
                        .x
                        + 24.0)
                        .min(r.width() * 0.45);
                    let badge = Rect::from_center_size(
                        text.right_center() - vec2(width / 2.0, 0.0),
                        vec2(width, 18.0),
                    );
                    p.rect_filled(badge, 9.0, blue);
                    icons::codicon(
                        &p,
                        badge.left_center() + vec2(9.0, 0.0),
                        ci::TARGET,
                        16.0,
                        theme.sidebar,
                    );
                    let mut branch = badge;
                    branch.min.x += 18.0;
                    branch.max.x -= 4.0;
                    label(ui, branch, name, FontId::proportional(12.0), theme.sidebar);
                    text.max.x = badge.left() - 6.0;
                }
                let font = if i == 0 || is_expanded {
                    bold(12.5)
                } else {
                    FontId::proportional(13.0)
                };
                let end = label(ui, text, &drow.subject, font, theme.text);
                text.min.x = end + 6.0;
                if !view.hide_authors && text.width() > 14.0 {
                    label(
                        ui,
                        text,
                        &drow.author,
                        FontId::proportional(12.0),
                        theme.dim,
                    );
                }
                if resp.clicked() {
                    toggle_expand = Some(drow.id.clone());
                }
                let commit_for_menu = Commit {
                    id: drow.id.clone(),
                    parents: drow.parents.clone(),
                    subject: drow.subject.clone(),
                    author: drow.author.clone(),
                    date: drow.date.clone(),
                    time: drow.time,
                };
                if let Some(Some(act)) = ui_menu::context_menu(&resp, theme)
                    .show(|ui| {
                        let pr = app
                            .git
                            .commit_details(&commit_for_menu.id)
                            .and_then(|r| r.as_ref().ok())
                            .and_then(|d| d.pr_number)
                            .or_else(|| {
                                crate::git_menu::extract_pr_number(&commit_for_menu.subject, "")
                            });
                        let out = commit_menu(
                            ui,
                            &commit_for_menu,
                            theme,
                            idle,
                            is_head,
                            web_base.as_deref(),
                            pr,
                        );
                        if out.3 {
                            pending_unpatch = Some(drow.id.clone());
                        }
                        if out.2 {
                            pending_inspect = Some(drow.id.clone());
                        }
                        if out.1 {
                            view.expanded_commit = Some(drow.id.clone());
                            set_mode = Some(true);
                        }
                        out.0
                    })
                    .map(|r| r.inner)
                {
                    pending = Some(act);
                }
                resp.on_hover_text(format!(
                    "{}\n{} • {}\n{}\nClick to view changed files • Right-click for actions",
                    drow.subject, drow.author, drow.date, drow.id
                ));
            }
            if is_expanded {
                let to_head = view.compare_to_head && !is_head;
                let commit_obj = Commit {
                    id: drow.id.clone(),
                    parents: drow.parents.clone(),
                    subject: drow.subject.clone(),
                    author: drow.author.clone(),
                    date: drow.date.clone(),
                    time: drow.time,
                };
                let start_y = ui.cursor().top();
                let full_w = ui.available_width();
                let indent = (4.0 + 9.0 + 14.0 * drow.lane_count.max(1) as f32).min(full_w * 0.35);
                let inner_w = (full_w - indent - 12.0).max(60.0);
                let card = ui.horizontal(|ui| {
                    ui.add_space(indent);
                    egui::Frame::NONE
                        .fill(theme.list_hover)
                        .stroke(egui::Stroke::new(1.0_f32, theme.border))
                        .corner_radius(egui::CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width((inner_w - 12.0).max(50.0));
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let short_id = &drow.id[..drow.id.len().min(7)];
                                let card_pr = app
                                    .git
                                    .commit_details(&drow.id)
                                    .and_then(|r| r.as_ref().ok())
                                    .and_then(|d| d.pr_number)
                                    .or_else(|| {
                                        crate::git_menu::extract_pr_number(&drow.subject, "")
                                    });
                                app.git.request_commit_details(&snap.root, &drow.id);
                                ui.horizontal(|ui| {
                                    let mr = ui
                                        .add(
                                            egui::Label::new(
                                                egui::RichText::new(format!(
                                                    "{short_id} · {}",
                                                    drow.date
                                                ))
                                                .monospace()
                                                .size(10.5)
                                                .color(theme.dim),
                                            )
                                            .sense(Sense::click())
                                            .truncate(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text("Show commit & PR details");
                                    if mr.clicked() {
                                        pending_inspect = Some(drow.id.clone());
                                    }
                                    if let (Some(web), Some(pr)) = (&web_base, card_pr) {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new(format!("#{pr}"))
                                                        .size(10.0)
                                                        .color(theme.accent),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(format!(
                                                "Open Pull Request #{pr} on web"
                                            ))
                                            .clicked()
                                        {
                                            crate::git_menu::open_url(&crate::git_menu::pr_url(
                                                web, pr,
                                            ));
                                        }
                                    }
                                    if !is_head {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = 2.0;
                                                for (lbl, mode) in
                                                    [("To HEAD", true), ("In Commit", false)]
                                                {
                                                    let on = view.compare_to_head == mode;
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                egui::RichText::new(lbl)
                                                                    .size(10.0)
                                                                    .color(if on {
                                                                        theme.accent
                                                                    } else {
                                                                        theme.dim
                                                                    }),
                                                            )
                                                            .frame(on),
                                                        )
                                                        .clicked()
                                                        && !on
                                                    {
                                                        set_mode = Some(mode);
                                                    }
                                                }
                                            },
                                        );
                                    }
                                });
                                match app.git.commit_files(&drow.id, to_head) {
                                    None => {
                                        ui.label(
                                            egui::RichText::new("Loading changed files…")
                                                .size(11.5)
                                                .color(theme.dim),
                                        );
                                    }
                                    Some(Err(e)) => {
                                        ui.label(
                                            egui::RichText::new(e.as_str())
                                                .size(11.5)
                                                .color(theme.error),
                                        );
                                    }
                                    Some(Ok(files)) if files.is_empty() => {
                                        ui.label(
                                            egui::RichText::new("No file changes.")
                                                .size(11.5)
                                                .color(theme.dim),
                                        );
                                    }
                                    Some(Ok(files)) => {
                                        const MAX_INLINE_FILES: usize = 30;
                                        let show_all_id =
                                            ui.id().with(("scm-commit-all", &drow.id, to_head));
                                        let show_all = ui.data(|d| {
                                            d.get_temp::<bool>(show_all_id).unwrap_or(false)
                                        });
                                        let shown_len = if show_all {
                                            files.len()
                                        } else {
                                            files.len().min(MAX_INLINE_FILES)
                                        };
                                        let hidden = files.len().saturating_sub(shown_len);
                                        for file in &files[..shown_len] {
                                            let fr = row(ui, 20.0);
                                            let fresp = ui
                                                .interact(
                                                    fr,
                                                    ui.id().with(("gf", &drow.id, &file.path)),
                                                    Sense::click(),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            if fresp.hovered() {
                                                ui.painter().rect_filled(
                                                    fr,
                                                    3.0,
                                                    theme.list_active,
                                                );
                                            }
                                            let (ch, col) = match file.status {
                                                'A' => ('A', theme.git_untracked_fg),
                                                'D' => ('D', theme.git_deleted_fg),
                                                'R' => ('R', theme.git_untracked_fg),
                                                'C' => ('C', theme.git_untracked_fg),
                                                _ => ('M', theme.git_modified_fg),
                                            };
                                            ui.painter().text(
                                                fr.right_center() - vec2(10.0, 0.0),
                                                Align2::CENTER_CENTER,
                                                ch,
                                                bold(9.5),
                                                col,
                                            );
                                            let name = file
                                                .path
                                                .file_name()
                                                .unwrap_or_default()
                                                .to_string_lossy();
                                            icons::scm_file_icon(
                                                ui.painter(),
                                                fr.left_center() + vec2(10.0, 0.0),
                                                &name,
                                                theme.dark,
                                            );
                                            let mut area = fr;
                                            area.min.x += 22.0;
                                            area.max.x -= 22.0;
                                            let end = label(
                                                ui,
                                                area,
                                                &name,
                                                FontId::proportional(12.0),
                                                if file.status == 'D' {
                                                    theme.dim
                                                } else {
                                                    theme.text
                                                },
                                            );
                                            area.min.x = end + 5.0;
                                            if let Some(dir) = file
                                                .path
                                                .parent()
                                                .filter(|d| !d.as_os_str().is_empty())
                                            {
                                                if area.width() > 14.0 {
                                                    label(
                                                        ui,
                                                        area,
                                                        &dir.to_string_lossy(),
                                                        FontId::proportional(11.0),
                                                        theme.dim,
                                                    );
                                                }
                                            }
                                            if fresp.clicked() {
                                                pending_diff = Some((
                                                    commit_obj.clone(),
                                                    file.clone(),
                                                    to_head,
                                                ));
                                            }
                                            let abs = snap.root.join(&file.path);
                                            ui_menu::context_menu(&fresp, theme).show(|ui| {
                                                ui_menu::apply_style(ui, theme);
                                                ui.set_min_width(214.0);
                                                if ui_menu::item(
                                                    ui,
                                                    theme,
                                                    Some(ci::DIFF),
                                                    "Open Changes in Commit",
                                                    "",
                                                    true,
                                                )
                                                .clicked()
                                                {
                                                    pending_diff = Some((
                                                        commit_obj.clone(),
                                                        file.clone(),
                                                        false,
                                                    ));
                                                    ui.close();
                                                }
                                                if !is_head
                                                    && ui_menu::item(
                                                        ui,
                                                        theme,
                                                        Some(ci::DIFF),
                                                        "Compare with Latest (HEAD)",
                                                        "",
                                                        true,
                                                    )
                                                    .clicked()
                                                {
                                                    pending_diff = Some((
                                                        commit_obj.clone(),
                                                        file.clone(),
                                                        true,
                                                    ));
                                                    ui.close();
                                                }
                                                if ui_menu::item(
                                                    ui,
                                                    theme,
                                                    Some(ci::GO_TO_FILE),
                                                    "Open File",
                                                    "",
                                                    abs.is_file(),
                                                )
                                                .clicked()
                                                {
                                                    pending_open = Some(abs.clone());
                                                    ui.close();
                                                }
                                            });
                                            fresp.on_hover_text(file.path.display().to_string());
                                        }
                                        if hidden > 0 {
                                            let mr = row(ui, 18.0);
                                            let mresp = ui
                                                .interact(
                                                    mr,
                                                    show_all_id.with("btn"),
                                                    Sense::click(),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            if mresp.hovered() {
                                                ui.painter().rect_filled(mr, 3.0, theme.list_hover);
                                            }
                                            label(
                                                ui,
                                                mr.shrink2(vec2(6.0, 0.0)),
                                                &format!("Show {hidden} more files…"),
                                                FontId::proportional(11.0),
                                                theme.accent,
                                            );
                                            if mresp.clicked() {
                                                ui.data_mut(|d| d.insert_temp(show_all_id, true));
                                            }
                                        }
                                    }
                                }
                            });
                        });
                });
                let end_y = card.response.rect.bottom() + 3.0;
                ui.add_space(3.0);
                let left_base = card.response.rect.left() + 4.0;
                for &li in &drow.active_lanes {
                    ui.painter().vline(
                        left_base + 9.0 + 14.0 * li as f32,
                        start_y..=end_y,
                        (1.5_f32, colors[li % colors.len()]),
                    );
                }
            }
        }
    });
    if let Some(mode) = set_mode {
        view.compare_to_head = mode;
        if let Some(ref cid) = view.expanded_commit {
            if cid != &head_id {
                app.git.request_commit_files(&snap.root, cid, mode);
            }
        }
    }
    if let Some(cid) = toggle_expand {
        if view.expanded_commit.as_deref() == Some(cid.as_str()) {
            view.expanded_commit = None;
        } else {
            app.git
                .request_commit_files(&snap.root, &cid, view.compare_to_head && cid != head_id);
            view.expanded_commit = Some(cid);
        }
    }
    if let Some((commit, file, to_head)) = pending_diff {
        crate::git_menu::open_commit_file_diff(app, snap, &commit, &file, to_head);
    }
    if let Some(abs) = pending_open {
        app.open_file(&abs);
    }
    if let Some(cid) = pending_unpatch {
        crate::ui_patch::open_for_git_commit(app, &cid);
    }
    if let Some(cid) = pending_inspect {
        app.git.request_commit_details(&snap.root, &cid);
        app.gitlens_commit = Some(cid);
    }
    if let Some(act) = pending {
        crate::git_menu::apply_commit_act(app, act);
    }
}

fn commit_menu(
    ui: &mut Ui,
    c: &Commit,
    theme: &Theme,
    idle: bool,
    is_head: bool,
    web_base: Option<&str>,
    pr_number: Option<u64>,
) -> (Option<crate::git_menu::CommitAct>, bool, bool, bool) {
    ui_menu::apply_style(ui, theme);
    ui.set_width(256.0);
    let short_id: String = c.id.chars().take(12).collect();
    let sub = format!("{} · {}", c.author, c.date);
    ui_menu::info_header(ui, theme, &c.subject, Some(&sub), Some(&short_id));
    ui_menu::separator(ui, theme);
    let mut compare_head = false;
    let mut inspect = false;
    let mut unpatch = false;
    if ui_menu::item(
        ui,
        theme,
        Some(ci::GIT_COMMIT),
        "Commit & PR Details…",
        "",
        true,
    )
    .clicked()
    {
        inspect = true;
        ui.close();
    }
    if ui_menu::item(
        ui,
        theme,
        Some(ci::HISTORY),
        "Surgical Un-Patch This Commit…",
        "",
        true,
    )
    .clicked()
    {
        unpatch = true;
        ui.close();
    }
    if let Some(web) = web_base {
        let c_url = crate::git_menu::commit_url(web, &c.id);
        if ui_menu::item(
            ui,
            theme,
            Some(ci::LINK_EXTERNAL),
            "Open Commit on Web",
            "",
            true,
        )
        .clicked()
        {
            crate::git_menu::open_url(&c_url);
            ui.close();
        }
        if let Some(n) = pr_number {
            let p_url = crate::git_menu::pr_url(web, n);
            if ui_menu::item(
                ui,
                theme,
                Some(ci::GIT_PULL_REQUEST),
                &format!("Open Pull Request #{n}"),
                "",
                true,
            )
            .clicked()
            {
                crate::git_menu::open_url(&p_url);
                ui.close();
            }
        }
        if ui_menu::item(ui, theme, Some(ci::COPY), "Copy Commit Link", "", true).clicked() {
            ui.ctx().copy_text(c_url);
            ui.close();
        }
    }
    if !is_head
        && ui_menu::item(
            ui,
            theme,
            Some(ci::DIFF),
            "Show Changes to Latest (HEAD)",
            "",
            true,
        )
        .clicked()
    {
        compare_head = true;
        ui.close();
    }
    if ui_menu::item(ui, theme, Some(ci::COPY), "Copy Commit ID", "", true).clicked() {
        ui.ctx().copy_text(c.id.clone());
        ui.close();
    }
    if ui_menu::item(ui, theme, Some(ci::COPY), "Copy Commit Subject", "", true).clicked() {
        ui.ctx().copy_text(c.subject.clone());
        ui.close();
    }
    ui_menu::separator(ui, theme);
    (
        crate::git_menu::commit_menu(ui, theme, &c.id, idle),
        compare_head,
        inspect,
        unpatch,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_parent_skips_merged_branch() {
        let commit = |id: &str, parents: &str| Commit {
            id: id.into(),
            parents: parents.split_whitespace().map(String::from).collect(),
            subject: String::new(),
            author: String::new(),
            date: String::new(),
            time: 0,
        };
        let history = [
            commit("merge", "left right"),
            commit("right", "base"),
            commit("left", "base"),
            commit("base", ""),
        ];
        let ids = visible_commits(&history, true)
            .into_iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(ids, ["merge", "left", "base"]);
        assert_eq!(visible_commits(&history, false).len(), 4);
    }

    #[test]
    fn merge_lanes_join_at_shared_parent() {
        let parents = ["left".to_string(), "right".to_string()];
        let base = ["base".to_string()];
        let mut lanes = Lanes::default();
        assert_eq!(lanes.advance("merge", &parents), (0, vec![(0, 0), (0, 1)]));
        lanes.advance("left", &base);
        assert_eq!(lanes.advance("right", &base), (1, vec![(0, 0), (1, 0)]));
        assert_eq!(lanes.advance("base", &[]), (0, vec![]));
        assert!(lanes.0.is_empty());
    }
}
