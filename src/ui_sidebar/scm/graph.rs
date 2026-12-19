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
    egui::Popup::menu(&resp).show(|ui| {
        menu_style_accent(ui, theme);
        ui.set_min_width(152.0);
        ui.selectable_value(first_parent, false, "Auto");
        ui.selectable_value(first_parent, true, "First Parent");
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
    egui::Popup::menu(&more).show(|ui| {
        menu_style_accent(ui, theme);
        ui.set_min_width(155.0);
        if ui
            .selectable_label(!view.hide_authors, "Show Author")
            .clicked()
        {
            view.hide_authors = !view.hide_authors;
        }
        if ui.button("Copy Branch Name").clicked() {
            ui.ctx().copy_text(snap.branch.clone());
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
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt("history")
        .auto_shrink([false, false]);
    if reveal {
        scroll = scroll.vertical_scroll_offset(0.0);
    }
    let idle = !app.git.action_pending();
    let mut pending = None;
    scroll.show_rows(ui, ROW, commits.len(), |ui, visible| {
        let mut lanes = Lanes::default();
        // Walk the hidden prefix to recover the lanes at the top of the viewport.
        for (i, c) in commits.iter().enumerate().take(visible.end) {
            let parents = if view.first_parent {
                &c.parents[..c.parents.len().min(1)]
            } else {
                &c.parents
            };
            let (lane, edges) = lanes.advance(&c.id, parents);
            if i < visible.start {
                continue;
            }
            let r = row(ui, ROW).shrink2(vec2(4.0, 0.0));
            let resp = ui.interact(r, ui.id().with(&c.id), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, 4.0, theme.list_hover);
            }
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
            let color = colors[lane % colors.len()];
            let x = |n: usize| r.left() + 9.0 + 14.0 * n as f32;
            let mid = r.center().y;
            let p = ui.painter_at(r);
            if i > 0 {
                p.vline(x(lane), r.top()..=mid, (1.5_f32, color));
            }
            for (from, to) in edges {
                let start = if from == lane { mid } else { r.top() };
                p.line_segment(
                    [pos2(x(from), start), pos2(x(to), r.bottom())],
                    (1.5_f32, colors[to % colors.len()]),
                );
            }
            let dot = pos2(x(lane), mid);
            if i == 0 {
                p.circle(dot, 5.0, theme.sidebar, (2.0_f32, color));
            } else {
                p.circle_filled(dot, 4.0, color);
            }
            let mut text = r;
            text.min.x = x(lane.max(lanes.0.len().saturating_sub(1))) + 11.0;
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
            let font = if i == 0 {
                bold(12.5)
            } else {
                FontId::proportional(13.0)
            };
            let end = label(ui, text, &c.subject, font, theme.text);
            text.min.x = end + 6.0;
            if !view.hide_authors && text.width() > 14.0 {
                label(ui, text, &c.author, FontId::proportional(12.0), theme.dim);
            }
            if let Some(Some(act)) = egui::Popup::menu(&resp)
                .show(|ui| commit_menu(ui, c, theme, idle))
                .map(|r| r.inner)
            {
                pending = Some(act);
            }
            resp.on_hover_text(format!(
                "{}\n{} • {}\n{}",
                c.subject, c.author, c.date, c.id
            ));
        }
    });
    if let Some(act) = pending {
        crate::git_menu::apply_commit_act(app, act);
    }
}

fn commit_menu(
    ui: &mut Ui,
    c: &Commit,
    theme: &Theme,
    idle: bool,
) -> Option<crate::git_menu::CommitAct> {
    menu_style_accent(ui, theme);
    ui.set_width(240.0);
    ui.label(egui::RichText::new(&c.subject).strong());
    ui.label(format!("{} • {}", c.author, c.date));
    ui.monospace(c.id.chars().take(12).collect::<String>());
    ui.separator();
    if ui.button("Copy Commit ID").clicked() {
        ui.ctx().copy_text(c.id.clone());
    }
    if ui.button("Copy Commit Subject").clicked() {
        ui.ctx().copy_text(c.subject.clone());
    }
    ui.separator();
    crate::git_menu::commit_menu(ui, &c.id, idle)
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
