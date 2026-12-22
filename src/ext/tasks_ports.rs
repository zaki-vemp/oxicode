//! Project Tasks & Local Ports Monitor built-in extension:
//! - Auto-discovers runnable project tasks from `Cargo.toml`, `package.json`
//!   (detecting pnpm/yarn/bun/npm), `Makefile`, `docker-compose.yml`, and `Justfile`.
//! - 1-click run inside OxideCode's integrated PTY terminal.
//! - Live Local Ports Monitor (`ss`/`lsof`/`netstat`) showing listening ports, bind address,
//!   process name, PID, Copy URL, Test in REST Client, and safe 2-click Kill Process.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, FontId, Margin, Ui, Vec2};
use serde_json::Value;

use crate::app::{BottomTab, OxideApp};
use crate::ext::ui_shared::{
    badge_pill, card_border, card_fill, empty_state, hairline, icon_btn, pill_button, search_input,
    section_header, segmented_tabs, truncate_str,
};
use crate::icons::{self, ci};
use crate::process::{self, Limits};
use crate::theme::Theme;

const PORT_LIMITS: Limits = Limits {
    timeout: Duration::from_secs(6),
    stdout: 1024 * 1024,
    stderr: 128 * 1024,
};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum TasksTab {
    #[default]
    Tasks,
    Ports,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectTask {
    pub source: String,
    pub name: String,
    pub command: String,
    pub cwd: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListeningPort {
    pub port: u16,
    pub addr: String,
    pub process: String,
    pub pid: Option<u32>,
}

pub struct TasksPortsState {
    pub tab: TasksTab,
    pub filter: String,

    pub tasks: Vec<ProjectTask>,
    tasks_root: Option<PathBuf>,
    pub collapsed_sources: std::collections::HashSet<String>,

    pub ports: Vec<ListeningPort>,
    pub ports_error: Option<String>,
    pub ports_loading: bool,
    pub last_ports_refresh: Option<Instant>,
    pub confirm_kill_pid: Option<u32>,

    worker: crate::ext::LazyWorker<(), Result<Vec<ListeningPort>, String>>,
}

fn handle_ports_scan(_: ()) -> Result<Vec<ListeningPort>, String> {
    scan_listening_ports()
}

impl TasksPortsState {
    pub fn new(ctx: egui::Context) -> Self {
        let worker = crate::ext::LazyWorker::new("oxide-ext-ports", ctx, handle_ports_scan);
        Self {
            tab: TasksTab::Tasks,
            filter: String::new(),
            tasks: Vec::new(),
            tasks_root: None,
            collapsed_sources: std::collections::HashSet::new(),
            ports: Vec::new(),
            ports_error: None,
            ports_loading: false,
            last_ports_refresh: None,
            confirm_kill_pid: None,
            worker,
        }
    }

    pub fn poll(&mut self) {
        while let Some(res) = self.worker.try_recv() {
            self.ports_loading = false;
            self.last_ports_refresh = Some(Instant::now());
            match res {
                Ok(p) => {
                    self.ports = p;
                    self.ports_error = None;
                }
                Err(e) => self.ports_error = Some(e),
            }
        }
    }

    pub fn scan_tasks(&mut self, root: &Path, force: bool) {
        if !force && self.tasks_root.as_deref() == Some(root) {
            return;
        }
        self.tasks_root = Some(root.to_path_buf());
        self.tasks = discover_tasks(root);
    }

    pub fn refresh_ports(&mut self, force: bool) {
        if self.ports_loading && !force {
            return;
        }
        self.ports_loading = true;
        self.worker.send(());
    }
}

// ---------- Task Discovery ----------

pub fn discover_tasks(root: &Path) -> Vec<ProjectTask> {
    let mut tasks = Vec::new();

    // 1. Cargo.toml
    let cargo_toml = root.join("Cargo.toml");
    if cargo_toml.is_file() {
        for (name, cmd) in [
            ("check", "cargo check"),
            ("build", "cargo build"),
            ("test", "cargo test"),
            ("run", "cargo run"),
            ("clippy", "cargo clippy --all-targets"),
            ("fmt", "cargo fmt"),
        ] {
            tasks.push(ProjectTask {
                source: "Cargo".into(),
                name: name.into(),
                command: cmd.into(),
                cwd: root.to_path_buf(),
            });
        }
        if let Ok(text) = std::fs::read_to_string(&cargo_toml) {
            for bin in parse_cargo_bins(&text) {
                tasks.push(ProjectTask {
                    source: "Cargo".into(),
                    name: format!("run --bin {bin}"),
                    command: format!("cargo run --bin {bin}"),
                    cwd: root.to_path_buf(),
                });
            }
        }
    }

    // 2. package.json
    let pkg_json = root.join("package.json");
    if pkg_json.is_file() {
        if let Ok(text) = std::fs::read_to_string(&pkg_json) {
            let pm = detect_node_pm(root);
            for (name, _script) in parse_package_json_scripts(&text) {
                let cmd = if pm == "npm" {
                    format!("npm run {name}")
                } else {
                    format!("{pm} {name}")
                };
                tasks.push(ProjectTask {
                    source: format!("Node ({pm})"),
                    name,
                    command: cmd,
                    cwd: root.to_path_buf(),
                });
            }
        }
    }

    // 3. Makefile
    for mf in ["Makefile", "makefile", "GNUmakefile"] {
        let p = root.join(mf);
        if p.is_file() {
            if let Ok(text) = std::fs::read_to_string(&p) {
                for target in parse_makefile_targets(&text) {
                    tasks.push(ProjectTask {
                        source: "Makefile".into(),
                        name: target.clone(),
                        command: format!("make {target}"),
                        cwd: root.to_path_buf(),
                    });
                }
            }
            break;
        }
    }

    // 4. Justfile
    for jf in ["Justfile", "justfile"] {
        let p = root.join(jf);
        if p.is_file() {
            if let Ok(text) = std::fs::read_to_string(&p) {
                for recipe in parse_justfile_recipes(&text) {
                    tasks.push(ProjectTask {
                        source: "Justfile".into(),
                        name: recipe.clone(),
                        command: format!("just {recipe}"),
                        cwd: root.to_path_buf(),
                    });
                }
            }
            break;
        }
    }

    // 5. Docker Compose
    for cf in [
        "docker-compose.yml",
        "docker-compose.yaml",
        "compose.yml",
        "compose.yaml",
    ] {
        if root.join(cf).is_file() {
            for (name, cmd) in [
                ("up -d", format!("docker compose -f {cf} up -d")),
                ("down", format!("docker compose -f {cf} down")),
                ("logs -f", format!("docker compose -f {cf} logs -f")),
                ("ps", format!("docker compose -f {cf} ps")),
            ] {
                tasks.push(ProjectTask {
                    source: "Compose".into(),
                    name: name.into(),
                    command: cmd,
                    cwd: root.to_path_buf(),
                });
            }
            break;
        }
    }

    tasks
}

fn detect_node_pm(root: &Path) -> &'static str {
    if root.join("pnpm-lock.yaml").is_file() {
        "pnpm"
    } else if root.join("yarn.lock").is_file() {
        "yarn"
    } else if root.join("bun.lockb").is_file() || root.join("bun.lock").is_file() {
        "bun"
    } else {
        "npm"
    }
}

pub fn parse_package_json_scripts(text: &str) -> Vec<(String, String)> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(obj) = v.get("scripts").and_then(Value::as_object) else {
        return Vec::new();
    };
    obj.iter()
        .filter_map(|(k, val)| Some((k.clone(), val.as_str()?.to_string())))
        .collect()
}

pub fn parse_makefile_targets(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with([' ', '\t', '#', '.']) || line.contains('=') {
            continue;
        }
        let Some((lhs, _)) = line.split_once(':') else {
            continue;
        };
        let target = lhs.trim();
        if target.is_empty()
            || target.contains(['%', '$', '/', ' '])
            || out.iter().any(|t| t == target)
        {
            continue;
        }
        out.push(target.to_string());
    }
    out
}

fn parse_justfile_recipes(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with([' ', '\t', '#', '@', '_']) || line.contains(":=") {
            continue;
        }
        let Some((lhs, _)) = line.split_once(':') else {
            continue;
        };
        let name = lhs.split_whitespace().next().unwrap_or_default();
        if !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            && !out.iter().any(|r| r == name)
        {
            out.push(name.to_string());
        }
    }
    out
}

fn parse_cargo_bins(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_bin = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_bin = t == "[[bin]]";
            continue;
        }
        if in_bin {
            if let Some(rest) = t.strip_prefix("name") {
                if let Some((_, val)) = rest.split_once('=') {
                    let name = val.trim().trim_matches(['"', '\'']);
                    if !name.is_empty() && !out.iter().any(|b| b == name) {
                        out.push(name.to_string());
                    }
                }
            }
        }
    }
    out
}

// ---------- Listening Ports Scanner ----------

fn scan_listening_ports() -> Result<Vec<ListeningPort>, String> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = run_capture("ss", &["-tlnp"]) {
            return Ok(parse_ss_output(&out));
        }
        if let Ok(out) = run_capture("lsof", &["-nP", "-iTCP", "-sTCP:LISTEN"]) {
            return Ok(parse_lsof_output(&out));
        }
        Err("Neither `ss` nor `lsof` was available to scan ports.".to_string())
    }
    #[cfg(target_os = "macos")]
    {
        let out = run_capture("lsof", &["-nP", "-iTCP", "-sTCP:LISTEN"])?;
        Ok(parse_lsof_output(&out))
    }
    #[cfg(target_os = "windows")]
    {
        let out = run_capture("netstat", &["-ano", "-p", "TCP"])?;
        Ok(parse_netstat_windows(&out))
    }
}

fn run_capture(bin: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(bin);
    cmd.args(args);
    let out = process::capture(&mut cmd, PORT_LIMITS)
        .map_err(|e| format!("Failed to run `{bin}`: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn parse_ss_output(text: &str) -> Vec<ListeningPort> {
    let mut ports = Vec::new();
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let local = cols[3];
        let Some((addr, port_s)) = local.rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_s.parse::<u16>() else {
            continue;
        };
        let users_col = cols.get(5..).map(|s| s.join(" ")).unwrap_or_default();
        let process = users_col.split('"').nth(1).unwrap_or("process").to_string();
        let pid = users_col.find("pid=").and_then(|idx| {
            users_col[idx + 4..]
                .split([',', ')', ' '])
                .next()
                .and_then(|n| n.parse::<u32>().ok())
        });
        if !ports
            .iter()
            .any(|p: &ListeningPort| p.port == port && p.pid == pid)
        {
            ports.push(ListeningPort {
                port,
                addr: addr.to_string(),
                process,
                pid,
            });
        }
    }
    ports.sort_by_key(|p| p.port);
    ports
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub fn parse_lsof_output(text: &str) -> Vec<ListeningPort> {
    let mut ports = Vec::new();
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 9 {
            continue;
        }
        let process = cols[0].to_string();
        let pid = cols[1].parse::<u32>().ok();
        let name_col = cols[8];
        let Some((addr, port_s)) = name_col.rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_s.parse::<u16>() else {
            continue;
        };
        if !ports
            .iter()
            .any(|p: &ListeningPort| p.port == port && p.pid == pid)
        {
            ports.push(ListeningPort {
                port,
                addr: addr.to_string(),
                process,
                pid,
            });
        }
    }
    ports.sort_by_key(|p| p.port);
    ports
}

#[cfg(target_os = "windows")]
fn parse_netstat_windows(text: &str) -> Vec<ListeningPort> {
    let mut ports = Vec::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 5 || !cols[3].eq_ignore_ascii_case("LISTENING") {
            continue;
        }
        let Some((addr, port_s)) = cols[1].rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_s.parse::<u16>() else {
            continue;
        };
        let pid = cols[4].parse::<u32>().ok();
        ports.push(ListeningPort {
            port,
            addr: addr.to_string(),
            process: format!("PID {}", cols[4]),
            pid,
        });
    }
    ports.sort_by_key(|p| p.port);
    ports
}

fn kill_pid(pid: u32) -> Result<(), String> {
    #[cfg(unix)]
    {
        let mut cmd = Command::new("kill");
        cmd.args(["-TERM", &pid.to_string()]);
        let out = process::capture(&mut cmd, PORT_LIMITS).map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/PID", &pid.to_string(), "/F"]);
        let out = process::capture(&mut cmd, PORT_LIMITS).map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }
}

// ---------- Sidebar UI ----------

pub fn show_sidebar(app: &mut OxideApp, ui: &mut Ui) {
    let theme = app.theme.clone();
    if let Some(root) = app.workspace.as_ref().map(|w| w.root.clone()) {
        app.ext.tasks.scan_tasks(&root, false);
    }
    if app.ext.tasks.tab == TasksTab::Ports {
        let active_window = ui.ctx().input(|i| {
            i.viewport().focused.unwrap_or(true) && !i.viewport().minimized.unwrap_or(false)
        });
        let due = app
            .ext
            .tasks
            .last_ports_refresh
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(10));
        if active_window && due && !app.ext.tasks.ports_loading {
            app.ext.tasks.refresh_ports(false);
        }
    }

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 7.0);

            ui.horizontal(|ui| {
                icons::codicon(
                    ui.painter(),
                    ui.cursor().left_top() + Vec2::new(8.0, 9.0),
                    ci::RUN_ALL,
                    15.0,
                    theme.accent,
                );
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new("TASKS & PORTS")
                        .strong()
                        .size(11.5)
                        .color(theme.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_btn(
                        ui,
                        &theme,
                        ci::REFRESH,
                        "Refresh tasks & listening ports",
                        None,
                    )
                    .clicked()
                    {
                        if let Some(root) = app.workspace.as_ref().map(|w| w.root.clone()) {
                            app.ext.tasks.scan_tasks(&root, true);
                        }
                        app.ext.tasks.refresh_ports(true);
                    }
                    if app.ext.tasks.ports_loading {
                        ui.spinner();
                    }
                });
            });

            let mut tab = app.ext.tasks.tab;
            let tasks_n = app.ext.tasks.tasks.len();
            let ports_n = app.ext.tasks.ports.len();
            segmented_tabs(
                ui,
                &theme,
                "tasks-ports-tabs",
                &[
                    (TasksTab::Tasks, "Tasks", Some(tasks_n)),
                    (TasksTab::Ports, "Ports", Some(ports_n)),
                ],
                &mut tab,
            );
            app.ext.tasks.tab = tab;

            let w = ui.available_width();
            search_input(
                ui,
                &theme,
                "tp-filter",
                &mut app.ext.tasks.filter,
                if tab == TasksTab::Tasks {
                    "Filter scripts & targets…"
                } else {
                    "Filter port or process…"
                },
                Some(ci::FILTER),
                w,
            );

            hairline(ui, &theme);

            match tab {
                TasksTab::Tasks => show_tasks_tab(app, ui, &theme),
                TasksTab::Ports => show_ports_tab(app, ui, &theme),
            }
        });
}

fn show_tasks_tab(app: &mut OxideApp, ui: &mut Ui, theme: &Theme) {
    let q = app.ext.tasks.filter.trim().to_lowercase();
    let tasks: Vec<ProjectTask> = app
        .ext
        .tasks
        .tasks
        .iter()
        .filter(|t| {
            q.is_empty()
                || t.name.to_lowercase().contains(&q)
                || t.command.to_lowercase().contains(&q)
                || t.source.to_lowercase().contains(&q)
        })
        .cloned()
        .collect();

    if tasks.is_empty() {
        empty_state(
            ui,
            theme,
            ci::RUN_ALL,
            "No Project Tasks Detected",
            "Open a folder with Cargo.toml, package.json, Makefile, Justfile, or docker-compose.yml.",
        );
        return;
    }

    let mut grouped: BTreeMap<String, Vec<ProjectTask>> = BTreeMap::new();
    for t in tasks {
        grouped.entry(t.source.clone()).or_default().push(t);
    }

    let mut run_task: Option<ProjectTask> = None;
    egui::ScrollArea::vertical()
        .id_salt("tasks-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for (source, items) in grouped {
                let mut open = !app.ext.tasks.collapsed_sources.contains(&source);
                section_header(
                    ui,
                    theme,
                    &format!("task-src-{source}"),
                    Some(ci::TASKLIST),
                    &source.to_uppercase(),
                    Some(items.len()),
                    &mut open,
                    |_ui| {},
                );
                if open {
                    app.ext.tasks.collapsed_sources.remove(&source);
                    for t in items {
                        egui::Frame::NONE
                            .fill(card_fill(theme))
                            .stroke(egui::Stroke::new(1.0_f32, card_border(theme)))
                            .corner_radius(6.0)
                            .inner_margin(Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(truncate_str(&t.name, 22))
                                            .strong()
                                            .size(11.5)
                                            .color(theme.text),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icon_btn(
                                                ui,
                                                theme,
                                                ci::PLAY,
                                                "Run task in integrated terminal",
                                                Some(theme.git_added),
                                            )
                                            .clicked()
                                            {
                                                run_task = Some(t.clone());
                                            }
                                            if icon_btn(ui, theme, ci::COPY, "Copy command", None)
                                                .clicked()
                                            {
                                                ui.ctx().copy_text(t.command.clone());
                                                app.status(format!("Copied `{}`", t.command));
                                            }
                                        },
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(truncate_str(&t.command, 36))
                                        .font(FontId::monospace(10.5))
                                        .color(theme.dim),
                                );
                            });
                    }
                } else {
                    app.ext.tasks.collapsed_sources.insert(source);
                }
            }
        });

    if let Some(task) = run_task {
        app.pty.run_shell_command(
            format!("{}: {}", task.source, task.name),
            &task.command,
            Some(task.cwd),
        );
        app.show_panel(BottomTab::Terminal);
    }
}

fn show_ports_tab(app: &mut OxideApp, ui: &mut Ui, theme: &Theme) {
    if let Some(err) = &app.ext.tasks.ports_error {
        ui.colored_label(theme.error, err);
    }
    let q = app.ext.tasks.filter.trim().to_lowercase();
    let ports: Vec<ListeningPort> = app
        .ext
        .tasks
        .ports
        .iter()
        .filter(|p| {
            q.is_empty()
                || p.port.to_string().contains(&q)
                || p.process.to_lowercase().contains(&q)
                || p.addr.to_lowercase().contains(&q)
        })
        .cloned()
        .collect();

    if ports.is_empty() && !app.ext.tasks.ports_loading {
        empty_state(
            ui,
            theme,
            ci::RADIO_TOWER,
            "No Listening TCP Ports",
            "Local dev servers and listening services will appear here automatically.",
        );
        return;
    }

    egui::ScrollArea::vertical()
        .id_salt("ports-scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            for p in ports {
                let url = format!("http://localhost:{}", p.port);
                let confirming = p.pid.is_some() && app.ext.tasks.confirm_kill_pid == p.pid;
                egui::Frame::NONE
                    .fill(card_fill(theme))
                    .stroke(egui::Stroke::new(1.0_f32, card_border(theme)))
                    .corner_radius(6.5)
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            badge_pill(ui, &format!(":{}", p.port), theme.git_added, theme.dark);
                            ui.label(
                                egui::RichText::new(truncate_str(&p.process, 9))
                                    .strong()
                                    .size(11.5)
                                    .color(theme.text),
                            )
                            .on_hover_text(&p.process);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if let Some(pid) = p.pid {
                                        if confirming {
                                            if pill_button(
                                                ui,
                                                theme,
                                                "Confirm Kill",
                                                Some(ci::DEBUG_STOP),
                                                true,
                                                true,
                                            )
                                            .clicked()
                                            {
                                                match kill_pid(pid) {
                                                    Ok(()) => {
                                                        app.status(format!(
                                                            "Sent SIGTERM to PID {pid}"
                                                        ));
                                                        app.ext.tasks.refresh_ports(true);
                                                    }
                                                    Err(e) => {
                                                        app.status(format!(
                                                            "Failed to kill PID {pid}: {e}"
                                                        ));
                                                    }
                                                }
                                                app.ext.tasks.confirm_kill_pid = None;
                                            }
                                        } else if icon_btn(
                                            ui,
                                            theme,
                                            ci::STOP_CIRCLE,
                                            &format!("Stop process (PID {pid})"),
                                            Some(theme.error),
                                        )
                                        .clicked()
                                        {
                                            app.ext.tasks.confirm_kill_pid = Some(pid);
                                        }
                                    }
                                    if icon_btn(
                                        ui,
                                        theme,
                                        ci::GLOBE,
                                        "Test endpoint in REST Client",
                                        Some(theme.accent),
                                    )
                                    .clicked()
                                    {
                                        app.ext.rest.active.url = url.clone();
                                        app.ext.rest.active.name = format!("localhost:{}", p.port);
                                        app.ext.active_workbench =
                                            Some(crate::ext::WorkbenchView::RestClient);
                                    }
                                    if icon_btn(
                                        ui,
                                        theme,
                                        ci::LINK_EXTERNAL,
                                        &format!("Open {url} in browser"),
                                        None,
                                    )
                                    .clicked()
                                    {
                                        crate::git_menu::open_url(&url);
                                    }
                                    if icon_btn(ui, theme, ci::COPY, &format!("Copy {url}"), None)
                                        .clicked()
                                    {
                                        ui.ctx().copy_text(url.clone());
                                        app.status(format!("Copied {url}"));
                                    }
                                },
                            );
                        });
                        let pid_str = p
                            .pid
                            .map(|id| format!("PID {id}"))
                            .unwrap_or_else(|| "PID hidden".into());
                        ui.label(
                            egui::RichText::new(format!("{}  ·  {pid_str}", p.addr))
                                .font(FontId::monospace(10.5))
                                .color(Color32::from_rgba_unmultiplied(
                                    theme.dim.r(),
                                    theme.dim.g(),
                                    theme.dim.b(),
                                    220,
                                )),
                        );
                    });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_package_json_makefile_and_ss_ports() {
        let pkg = r#"{"scripts":{"dev":"vite","build":"vite build"}}"#;
        let scripts = parse_package_json_scripts(pkg);
        assert_eq!(scripts.len(), 2);

        let mf = ".PHONY: build\nbuild:\n\tcargo build\ntest: build\n\tcargo test\n";
        let targets = parse_makefile_targets(mf);
        assert_eq!(targets, vec!["build", "test"]);

        let ss = "State  Recv-Q Send-Q Local Address:Port Peer Address:Port Process\nLISTEN 0      511    127.0.0.1:3000     0.0.0.0:*         users:((\"node\",pid=12345,fd=21))\n";
        let ports = parse_ss_output(ss);
        assert_eq!(ports.len(), 1);
        assert_eq!(ports[0].port, 3000);
        assert_eq!(ports[0].process, "node");
        assert_eq!(ports[0].pid, Some(12345));
    }

    #[test]
    fn parses_lsof_ports() {
        let lsof = "COMMAND PID USER FD TYPE DEVICE SIZE/OFF NODE NAME\npostgres 4412 zaki 7u IPv4 0x123 0t0 TCP 127.0.0.1:5432 (LISTEN)\n";
        let ports = parse_lsof_output(lsof);
        assert_eq!(ports.len(), 1);
        assert_eq!(ports[0].port, 5432);
        assert_eq!(ports[0].process, "postgres");
        assert_eq!(ports[0].pid, Some(4412));
    }
}
