//! Docker & Containers built-in extension:
//! - Full container lifecycle management (Start, Stop, Restart, Pause/Unpause, Remove,
//!   Attach Shell in OxideCode's PTY terminal, Live Logs viewer, Structured Inspect viewer,
//!   CPU/Memory live stats, clickable port mappings).
//! - Images (Pull, Quick Run with port/env, Remove, Prune), Volumes, Networks,
//!   and Docker Compose stacks (detected from workspace files & running labels).
//! - Supports both `docker` and `podman` CLIs via strict argv-only `process::capture`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use eframe::egui::{self, FontId, Margin, Sense, Ui, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::{BottomTab, OxideApp};
use crate::ext::ui_shared::{
    badge_pill, card_border, card_fill, card_frame, empty_state, filter_chip, hairline, icon_btn,
    pill_button, search_input, section_header, segmented_tabs, truncate_str, with_alpha,
    workbench_header,
};
use crate::icons::{self, ci};
use crate::process::{self, Limits};
use crate::theme::Theme;

const DOCKER_FAST: Limits = Limits {
    timeout: Duration::from_secs(12),
    stdout: 4 * 1024 * 1024,
    stderr: 512 * 1024,
};

const DOCKER_LONG: Limits = Limits {
    timeout: Duration::from_secs(90),
    stdout: 4 * 1024 * 1024,
    stderr: 1024 * 1024,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DockerSettings {
    /// Preferred container runtime CLI (`"docker"` or `"podman"`).
    pub runtime: String,
    /// Auto-refresh interval in seconds while the Docker panel is open.
    pub refresh_secs: u64,
}

impl Default for DockerSettings {
    fn default() -> Self {
        Self {
            runtime: "docker".to_string(),
            refresh_secs: 10,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ContainerFilter {
    #[default]
    All,
    Running,
    Stopped,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectTab {
    #[default]
    Overview,
    RawJson,
}

#[derive(Clone, Debug)]
pub struct ContainerInfo {
    pub id: String,
    pub short_id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub ports: String,
    pub compose_project: String,
    pub cpu: String,
    pub mem: String,
}

impl ContainerInfo {
    pub fn is_running(&self) -> bool {
        self.state.eq_ignore_ascii_case("running")
    }
    pub fn is_paused(&self) -> bool {
        self.state.eq_ignore_ascii_case("paused")
    }
}

#[derive(Clone, Debug)]
pub struct ImageInfo {
    pub id: String,
    pub repository: String,
    pub tag: String,
    pub size: String,
    pub created: String,
}

impl ImageInfo {
    pub fn display_ref(&self) -> String {
        if self.tag.is_empty() || self.tag == "<none>" {
            self.repository.clone()
        } else {
            format!("{}:{}", self.repository, self.tag)
        }
    }
}

#[derive(Clone, Debug)]
pub struct VolumeInfo {
    pub name: String,
    pub driver: String,
    pub mountpoint: String,
}

#[derive(Clone, Debug)]
pub struct NetworkInfo {
    pub id: String,
    pub name: String,
    pub driver: String,
    pub scope: String,
}

#[derive(Clone, Debug)]
pub struct ComposeFile {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct DockerSnapshot {
    pub runtime_used: String,
    pub version: String,
    pub containers: Vec<ContainerInfo>,
    pub images: Vec<ImageInfo>,
    pub volumes: Vec<VolumeInfo>,
    pub networks: Vec<NetworkInfo>,
    pub compose_files: Vec<ComposeFile>,
}

#[derive(Clone, Debug)]
pub struct InspectSummary {
    pub title: String,
    pub raw_json: String,
    pub state: String,
    pub image: String,
    pub created: String,
    pub command: String,
    pub ip_address: String,
    pub ports: Vec<(String, String)>,
    pub env: Vec<(String, String)>,
    pub mounts: Vec<(String, String, String)>,
    pub labels: Vec<(String, String)>,
}

enum Req {
    Refresh {
        runtime: String,
        workspace: Option<PathBuf>,
    },
    Action {
        runtime: String,
        title: String,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        long: bool,
    },
    Logs {
        runtime: String,
        container_id: String,
        container_name: String,
        tail: usize,
        timestamps: bool,
    },
    Inspect {
        runtime: String,
        target: String,
        title: String,
    },
}

enum Res {
    Snapshot(Result<DockerSnapshot, String>),
    ActionDone {
        title: String,
        ok: bool,
        message: String,
    },
    Logs {
        container_id: String,
        container_name: String,
        text: Result<String, String>,
    },
    Inspect {
        title: String,
        data: Result<InspectSummary, String>,
    },
}

pub struct DockerState {
    pub snapshot: Option<DockerSnapshot>,
    pub last_error: Option<String>,
    pub loading: bool,
    pub action_busy: Option<String>,
    pub last_status_msg: Option<String>,
    pub last_refresh: Option<Instant>,

    pub filter_query: String,
    pub container_filter: ContainerFilter,

    pub sec_containers: bool,
    pub sec_compose: bool,
    pub sec_images: bool,
    pub sec_volumes: bool,
    pub sec_networks: bool,

    pub pull_open: bool,
    pub pull_image: String,

    pub run_image: Option<String>,
    pub run_name: String,
    pub run_port: String,
    pub run_env: String,

    // Logs workbench state
    pub logs_container_id: String,
    pub logs_container_name: String,
    pub logs_tail: usize,
    pub logs_timestamps: bool,
    pub logs_filter: String,
    pub logs_text: Option<Result<String, String>>,
    pub logs_loading: bool,

    // Inspect workbench state
    pub inspect_target: String,
    pub inspect_title: String,
    pub inspect_tab: InspectTab,
    pub inspect_filter: String,
    pub inspect_data: Option<Result<InspectSummary, String>>,
    pub inspect_loading: bool,

    worker: crate::ext::LazyWorker<Req, Res>,
}

fn handle_docker_req(req: Req) -> Res {
    match req {
        Req::Refresh { runtime, workspace } => {
            Res::Snapshot(fetch_snapshot(&runtime, workspace.as_deref()))
        }
        Req::Action {
            runtime,
            title,
            args,
            cwd,
            long,
        } => {
            let r = run_cli(
                &runtime,
                &args,
                cwd.as_deref(),
                if long { DOCKER_LONG } else { DOCKER_FAST },
            );
            match r {
                Ok(out) => Res::ActionDone {
                    title,
                    ok: true,
                    message: out.trim().to_string(),
                },
                Err(err) => Res::ActionDone {
                    title,
                    ok: false,
                    message: err,
                },
            }
        }
        Req::Logs {
            runtime,
            container_id,
            container_name,
            tail,
            timestamps,
        } => {
            let mut args = vec!["logs".to_string(), "--tail".to_string(), tail.to_string()];
            if timestamps {
                args.push("--timestamps".to_string());
            }
            args.push(container_id.clone());
            let text = run_cli_combined(&runtime, &args, None, DOCKER_FAST);
            Res::Logs {
                container_id,
                container_name,
                text,
            }
        }
        Req::Inspect {
            runtime,
            target,
            title,
        } => {
            let data = fetch_inspect(&runtime, &target, &title);
            Res::Inspect { title, data }
        }
    }
}

impl DockerState {
    pub fn new(ctx: egui::Context) -> Self {
        let worker = crate::ext::LazyWorker::new("oxide-ext-docker", ctx, handle_docker_req);
        Self {
            snapshot: None,
            last_error: None,
            loading: false,
            action_busy: None,
            last_status_msg: None,
            last_refresh: None,
            filter_query: String::new(),
            container_filter: ContainerFilter::All,
            sec_containers: true,
            sec_compose: true,
            sec_images: true,
            sec_volumes: false,
            sec_networks: false,
            pull_open: false,
            pull_image: String::new(),
            run_image: None,
            run_name: String::new(),
            run_port: String::new(),
            run_env: String::new(),
            logs_container_id: String::new(),
            logs_container_name: String::new(),
            logs_tail: 200,
            logs_timestamps: false,
            logs_filter: String::new(),
            logs_text: None,
            logs_loading: false,
            inspect_target: String::new(),
            inspect_title: String::new(),
            inspect_tab: InspectTab::Overview,
            inspect_filter: String::new(),
            inspect_data: None,
            inspect_loading: false,
            worker,
        }
    }

    pub fn running_count(&self) -> usize {
        self.snapshot
            .as_ref()
            .map(|s| s.containers.iter().filter(|c| c.is_running()).count())
            .unwrap_or(0)
    }

    pub fn poll(&mut self) -> Option<String> {
        let mut toast = None;
        while let Some(res) = self.worker.try_recv() {
            match res {
                Res::Snapshot(r) => {
                    self.loading = false;
                    self.last_refresh = Some(Instant::now());
                    match r {
                        Ok(snap) => {
                            self.snapshot = Some(snap);
                            self.last_error = None;
                        }
                        Err(e) => {
                            self.last_error = Some(e);
                        }
                    }
                }
                Res::ActionDone { title, ok, message } => {
                    self.action_busy = None;
                    let note = if ok {
                        format!("Docker: {title} succeeded")
                    } else {
                        format!(
                            "Docker: {title} failed — {}",
                            message.lines().next().unwrap_or("error")
                        )
                    };
                    self.last_status_msg = Some(note.clone());
                    toast = Some(note);
                    // Trigger an immediate refresh on next frame.
                    self.last_refresh = None;
                }
                Res::Logs {
                    container_id,
                    container_name,
                    text,
                } => {
                    if self.logs_container_id == container_id {
                        self.logs_container_name = container_name;
                        self.logs_loading = false;
                        self.logs_text = Some(text);
                    }
                }
                Res::Inspect { title, data } => {
                    if self.inspect_title == title {
                        self.inspect_loading = false;
                        self.inspect_data = Some(data);
                    }
                }
            }
        }
        toast
    }

    pub fn request_refresh(&mut self, runtime: &str, workspace: Option<PathBuf>, force: bool) {
        if self.loading && !force {
            return;
        }
        self.loading = true;
        self.worker.send(Req::Refresh {
            runtime: runtime.to_string(),
            workspace,
        });
    }

    pub fn run_action(
        &mut self,
        runtime: &str,
        title: impl Into<String>,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        long: bool,
    ) {
        let title = title.into();
        self.action_busy = Some(title.clone());
        self.worker.send(Req::Action {
            runtime: runtime.to_string(),
            title,
            args,
            cwd,
            long,
        });
    }

    pub fn request_logs(&mut self, runtime: &str, container_id: String, container_name: String) {
        self.logs_container_id = container_id.clone();
        self.logs_container_name = container_name.clone();
        self.logs_loading = true;
        self.worker.send(Req::Logs {
            runtime: runtime.to_string(),
            container_id,
            container_name,
            tail: self.logs_tail,
            timestamps: self.logs_timestamps,
        });
    }

    pub fn request_inspect(&mut self, runtime: &str, target: String, title: String) {
        self.inspect_target = target.clone();
        self.inspect_title = title.clone();
        self.inspect_loading = true;
        self.inspect_data = None;
        self.worker.send(Req::Inspect {
            runtime: runtime.to_string(),
            target,
            title,
        });
    }
}

// ---------- Docker / Podman CLI Backend ----------

fn resolve_runtime(preferred: &str) -> String {
    if which_cli(preferred) {
        return preferred.to_string();
    }
    let alt = if preferred == "podman" {
        "docker"
    } else {
        "podman"
    };
    if which_cli(alt) {
        alt.to_string()
    } else {
        preferred.to_string()
    }
}

pub fn which_cli(bin: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        let p = dir.join(bin);
        p.is_file() || (cfg!(windows) && dir.join(format!("{bin}.exe")).is_file())
    })
}

fn run_cli(
    runtime: &str,
    args: &[String],
    cwd: Option<&Path>,
    limits: Limits,
) -> Result<String, String> {
    let mut cmd = Command::new(runtime);
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let out = process::capture(&mut cmd, limits)
        .map_err(|e| format!("Could not run `{runtime}`: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("`{runtime}` exited with {}", out.status)
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn run_cli_combined(
    runtime: &str,
    args: &[String],
    cwd: Option<&Path>,
    limits: Limits,
) -> Result<String, String> {
    let mut cmd = Command::new(runtime);
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let out = process::capture(&mut cmd, limits)
        .map_err(|e| format!("Could not run `{runtime}`: {e}"))?;
    let mut combined = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !stderr.is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str(&stderr);
    }
    if !out.status.success() && combined.trim().is_empty() {
        return Err(format!("`{runtime}` exited with {}", out.status));
    }
    Ok(combined)
}

fn fetch_snapshot(preferred: &str, workspace: Option<&Path>) -> Result<DockerSnapshot, String> {
    let runtime = resolve_runtime(preferred);
    let compose_files = workspace.map(discover_compose_files).unwrap_or_default();

    let version = run_cli(
        &runtime,
        &[
            "version".into(),
            "--format".into(),
            "{{.Server.Version}}".into(),
        ],
        None,
        DOCKER_FAST,
    )
    .map(|s| s.trim().to_string())?;

    let mut snap = DockerSnapshot {
        runtime_used: runtime.clone(),
        version,
        compose_files,
        ..Default::default()
    };

    if let Ok(text) = run_cli(
        &runtime,
        &[
            "ps".into(),
            "-a".into(),
            "--no-trunc".into(),
            "--format".into(),
            "{{json .}}".into(),
        ],
        None,
        DOCKER_FAST,
    ) {
        snap.containers = parse_containers_ndjson(&text);
    }

    // Grab non-blocking CPU/Mem snapshot only if at least one container is running.
    if snap.containers.iter().any(ContainerInfo::is_running) {
        if let Ok(stats_txt) = run_cli(
            &runtime,
            &[
                "stats".into(),
                "--no-stream".into(),
                "--format".into(),
                "{{json .}}".into(),
            ],
            None,
            DOCKER_FAST,
        ) {
            let stats = parse_stats_ndjson(&stats_txt);
            for c in &mut snap.containers {
                if let Some((cpu, mem)) = stats
                    .get(&c.short_id)
                    .or_else(|| stats.get(&c.id))
                    .or_else(|| stats.get(&c.name))
                {
                    c.cpu = cpu.clone();
                    c.mem = mem.clone();
                }
            }
        }
    }

    if let Ok(text) = run_cli(
        &runtime,
        &["images".into(), "--format".into(), "{{json .}}".into()],
        None,
        DOCKER_FAST,
    ) {
        snap.images = parse_images_ndjson(&text);
    }

    if let Ok(text) = run_cli(
        &runtime,
        &[
            "volume".into(),
            "ls".into(),
            "--format".into(),
            "{{json .}}".into(),
        ],
        None,
        DOCKER_FAST,
    ) {
        snap.volumes = parse_volumes_ndjson(&text);
    }

    if let Ok(text) = run_cli(
        &runtime,
        &[
            "network".into(),
            "ls".into(),
            "--format".into(),
            "{{json .}}".into(),
        ],
        None,
        DOCKER_FAST,
    ) {
        snap.networks = parse_networks_ndjson(&text);
    }

    Ok(snap)
}

fn discover_compose_files(root: &Path) -> Vec<ComposeFile> {
    let candidates = [
        "docker-compose.yml",
        "docker-compose.yaml",
        "compose.yml",
        "compose.yaml",
    ];
    let mut found = Vec::new();
    for name in candidates {
        let p = root.join(name);
        if p.is_file() {
            found.push(ComposeFile {
                name: name.to_string(),
                path: p,
            });
        }
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten().take(40) {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let dir_name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if dir_name.starts_with('.') || dir_name == "node_modules" || dir_name == "target" {
                continue;
            }
            for name in candidates {
                let sub = p.join(name);
                if sub.is_file() {
                    found.push(ComposeFile {
                        name: format!("{dir_name}/{name}"),
                        path: sub,
                    });
                }
            }
        }
    }
    found
}

fn json_str(v: &Value, keys: &[&str]) -> String {
    for k in keys {
        if let Some(s) = v.get(*k).and_then(Value::as_str) {
            return s.to_string();
        }
    }
    String::new()
}

fn parse_containers_ndjson(text: &str) -> Vec<ContainerInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let id = json_str(&v, &["ID", "Id"]);
        let short_id = id.chars().take(12).collect();
        let name = json_str(&v, &["Names", "Name"])
            .trim_start_matches('/')
            .to_string();
        let labels = json_str(&v, &["Labels"]);
        let compose_project = labels
            .split(',')
            .find_map(|kv| kv.strip_prefix("com.docker.compose.project="))
            .unwrap_or("")
            .to_string();
        out.push(ContainerInfo {
            id,
            short_id,
            name,
            image: json_str(&v, &["Image"]),
            state: json_str(&v, &["State"]),
            status: json_str(&v, &["Status"]),
            ports: json_str(&v, &["Ports"]),
            compose_project,
            cpu: String::new(),
            mem: String::new(),
        });
    }
    out
}

fn parse_stats_ndjson(text: &str) -> HashMap<String, (String, String)> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        let cpu = json_str(&v, &["CPUPerc", "CPU"]);
        let mem = json_str(&v, &["MemUsage", "MemPerc"]);
        let id = json_str(&v, &["ID", "Container"]);
        let name = json_str(&v, &["Name"]);
        if !id.is_empty() {
            map.insert(id.chars().take(12).collect(), (cpu.clone(), mem.clone()));
        }
        if !name.is_empty() {
            map.insert(name, (cpu, mem));
        }
    }
    map
}

fn parse_images_ndjson(text: &str) -> Vec<ImageInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        out.push(ImageInfo {
            id: json_str(&v, &["ID", "Id"]).chars().take(12).collect(),
            repository: json_str(&v, &["Repository"]),
            tag: json_str(&v, &["Tag"]),
            size: json_str(&v, &["Size"]),
            created: json_str(&v, &["CreatedSince", "CreatedAt"]),
        });
    }
    out
}

fn parse_volumes_ndjson(text: &str) -> Vec<VolumeInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        out.push(VolumeInfo {
            name: json_str(&v, &["Name"]),
            driver: json_str(&v, &["Driver"]),
            mountpoint: json_str(&v, &["Mountpoint"]),
        });
    }
    out
}

fn parse_networks_ndjson(text: &str) -> Vec<NetworkInfo> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        out.push(NetworkInfo {
            id: json_str(&v, &["ID", "Id"]).chars().take(12).collect(),
            name: json_str(&v, &["Name"]),
            driver: json_str(&v, &["Driver"]),
            scope: json_str(&v, &["Scope"]),
        });
    }
    out
}

/// Extract clean `(host_port, display)` mappings from Docker `Ports` column.
pub fn parse_port_mappings(ports: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for part in ports.split(',') {
        let p = part.trim();
        if let Some((host, container)) = p.split_once("->") {
            let host_port = host.rsplit(':').next().unwrap_or(host).trim().to_string();
            let cont_port = container.split('/').next().unwrap_or(container).trim();
            if !host_port.is_empty() && !out.iter().any(|(hp, _)| hp == &host_port) {
                out.push((host_port.clone(), format!("{host_port}→{cont_port}")));
            }
        }
    }
    out
}

fn fetch_inspect(runtime: &str, target: &str, title: &str) -> Result<InspectSummary, String> {
    let raw = run_cli(
        runtime,
        &["inspect".into(), target.to_string()],
        None,
        DOCKER_FAST,
    )?;
    Ok(parse_inspect_json(title, &raw))
}

fn parse_inspect_json(title: &str, raw: &str) -> InspectSummary {
    let parsed: Option<Value> = serde_json::from_str(raw).ok();
    let pretty = parsed
        .as_ref()
        .and_then(|v| serde_json::to_string_pretty(v).ok())
        .unwrap_or_else(|| raw.to_string());
    let obj = parsed
        .as_ref()
        .and_then(|v| v.as_array().and_then(|a| a.first()).or(Some(v)));

    let mut summary = InspectSummary {
        title: title.to_string(),
        raw_json: pretty,
        state: String::new(),
        image: String::new(),
        created: String::new(),
        command: String::new(),
        ip_address: String::new(),
        ports: Vec::new(),
        env: Vec::new(),
        mounts: Vec::new(),
        labels: Vec::new(),
    };

    let Some(o) = obj else {
        return summary;
    };

    summary.state = o["State"]["Status"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    summary.image = o["Config"]["Image"]
        .as_str()
        .or_else(|| {
            o["RepoTags"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(Value::as_str)
        })
        .unwrap_or_default()
        .to_string();
    summary.created = o["Created"].as_str().unwrap_or_default().to_string();

    if let Some(cmd) = o["Config"]["Cmd"].as_array() {
        summary.command = cmd
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" ");
    }

    if let Some(ip) = o["NetworkSettings"]["IPAddress"].as_str() {
        if !ip.is_empty() {
            summary.ip_address = ip.to_string();
        }
    }
    if summary.ip_address.is_empty() {
        if let Some(nets) = o["NetworkSettings"]["Networks"].as_object() {
            for (_, net) in nets {
                if let Some(ip) = net["IPAddress"].as_str() {
                    if !ip.is_empty() {
                        summary.ip_address = ip.to_string();
                        break;
                    }
                }
            }
        }
    }

    if let Some(ports) = o["NetworkSettings"]["Ports"].as_object() {
        for (cport, bindings) in ports {
            if let Some(arr) = bindings.as_array() {
                for b in arr {
                    let hp = b["HostPort"].as_str().unwrap_or_default();
                    let hip = b["HostIp"].as_str().unwrap_or("0.0.0.0");
                    if !hp.is_empty() {
                        summary.ports.push((format!("{hip}:{hp}"), cport.clone()));
                    }
                }
            } else {
                summary.ports.push(("(unmapped)".into(), cport.clone()));
            }
        }
    }

    if let Some(envs) = o["Config"]["Env"].as_array() {
        for e in envs.iter().filter_map(Value::as_str) {
            if let Some((k, v)) = e.split_once('=') {
                summary.env.push((k.to_string(), v.to_string()));
            } else {
                summary.env.push((e.to_string(), String::new()));
            }
        }
    }

    if let Some(mounts) = o["Mounts"].as_array() {
        for m in mounts {
            summary.mounts.push((
                m["Type"].as_str().unwrap_or("mount").to_string(),
                m["Source"].as_str().unwrap_or_default().to_string(),
                m["Destination"].as_str().unwrap_or_default().to_string(),
            ));
        }
    }

    if let Some(labels) = o["Config"]["Labels"]
        .as_object()
        .or_else(|| o["Labels"].as_object())
    {
        for (k, v) in labels {
            summary
                .labels
                .push((k.clone(), v.as_str().unwrap_or_default().to_string()));
        }
    }

    summary
}

// ---------- Sidebar UI ----------

pub fn show_sidebar(app: &mut OxideApp, ui: &mut Ui) {
    let theme = app.theme.clone();
    let runtime = app.ext.settings.docker.runtime.clone();
    let ws_root = app.workspace.as_ref().map(|w| w.root.clone());

    // Auto-refresh on first open or every N seconds while viewing Docker panel in a focused window.
    let active_window = ui.ctx().input(|i| {
        i.viewport().focused.unwrap_or(true) && !i.viewport().minimized.unwrap_or(false)
    });
    let refresh_every = Duration::from_secs(app.ext.settings.docker.refresh_secs.clamp(5, 120));
    let due = match app.ext.docker.last_refresh {
        None => true,
        Some(t) => t.elapsed() >= refresh_every,
    };
    if active_window && due && !app.ext.docker.loading {
        app.ext
            .docker
            .request_refresh(&runtime, ws_root.clone(), false);
    }

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 7.0);

            // Header bar
            ui.horizontal(|ui| {
                icons::codicon(
                    ui.painter(),
                    ui.cursor().left_top() + Vec2::new(8.0, 9.0),
                    ci::PACKAGE,
                    15.0,
                    theme.accent,
                );
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new("CONTAINERS")
                        .strong()
                        .size(11.5)
                        .color(theme.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_btn(ui, &theme, ci::REFRESH, "Refresh containers & images", None)
                        .clicked()
                    {
                        app.ext
                            .docker
                            .request_refresh(&runtime, ws_root.clone(), true);
                    }
                    // Quick docker / podman toggle pill
                    let next_rt = if runtime == "podman" {
                        "docker"
                    } else {
                        "podman"
                    };
                    if filter_chip(ui, &theme, &runtime, Some(theme.accent), true)
                        .on_hover_text(format!("Active CLI: {runtime} (click to switch to {next_rt})"))
                        .clicked()
                    {
                        app.ext.settings.docker.runtime = next_rt.to_string();
                        app.save_config();
                        app.ext
                            .docker
                            .request_refresh(next_rt, ws_root.clone(), true);
                    }
                    if app.ext.docker.loading || app.ext.docker.action_busy.is_some() {
                        ui.spinner();
                    }
                });
            });

            if let Some(busy) = &app.ext.docker.action_busy {
                ui.horizontal(|ui| {
                    badge_pill(ui, "RUNNING", theme.accent, theme.dark);
                    ui.label(egui::RichText::new(busy).size(11.0).color(theme.dim));
                });
            }

            // Engine offline / not installed banner
            if let Some(err) = app.ext.docker.last_error.clone() {
                if app.ext.docker.snapshot.is_none() {
                    card_frame(&theme).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            icons::codicon(
                                ui.painter(),
                                ui.cursor().left_top() + Vec2::new(8.0, 8.0),
                                ci::WARNING,
                                15.0,
                                theme.warning,
                            );
                            ui.add_space(18.0);
                            ui.label(
                                egui::RichText::new("Container Engine Unavailable")
                                    .strong()
                                    .size(12.0)
                                    .color(theme.text),
                            );
                        });
                        ui.label(
                            egui::RichText::new(truncate_str(&err, 180))
                                .size(11.0)
                                .color(theme.dim),
                        );
                        ui.label(
                            egui::RichText::new(
                                "Make sure Docker Desktop / dockerd or Podman is running, then click Retry.",
                            )
                            .size(11.0)
                            .color(theme.dim),
                        );
                        ui.horizontal(|ui| {
                            if pill_button(ui, &theme, "Retry", Some(ci::REFRESH), true, true)
                                .clicked()
                            {
                                app.ext
                                    .docker
                                    .request_refresh(&runtime, ws_root.clone(), true);
                            }
                            let alt = if runtime == "podman" {
                                "docker"
                            } else {
                                "podman"
                            };
                            if pill_button(
                                ui,
                                &theme,
                                &format!("Try {alt}"),
                                Some(ci::SERVER),
                                false,
                                true,
                            )
                            .clicked()
                            {
                                app.ext.settings.docker.runtime = alt.to_string();
                                app.save_config();
                                app.ext.docker.request_refresh(alt, ws_root.clone(), true);
                            }
                        });
                    });
                    return;
                }
            }

            let Some(snap) = app.ext.docker.snapshot.clone() else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        egui::RichText::new("Connecting to container engine…")
                            .size(12.0)
                            .color(theme.dim),
                    );
                });
                return;
            };

            // Live engine summary strip
            let running = snap.containers.iter().filter(|c| c.is_running()).count();
            let total = snap.containers.len();
            ui.horizontal(|ui| {
                let dot_col = if running > 0 {
                    theme.git_added
                } else {
                    theme.dim
                };
                let (dr, _) = ui.allocate_exact_size(Vec2::new(8.0, 14.0), Sense::hover());
                ui.painter().circle_filled(dr.center(), 3.5, dot_col);
                ui.label(
                    egui::RichText::new(format!(
                        "{} {} · {running}/{total} running",
                        snap.runtime_used, snap.version
                    ))
                    .size(11.0)
                    .color(theme.dim),
                );
            });

            // Global filter bar
            let w = ui.available_width();
            search_input(
                ui,
                &theme,
                "docker-filter",
                &mut app.ext.docker.filter_query,
                "Filter containers, images, volumes…",
                Some(ci::FILTER),
                w,
            );
            let q = app.ext.docker.filter_query.trim().to_lowercase();
            let rt_used = snap.runtime_used.clone();

            hairline(ui, &theme);

            egui::ScrollArea::vertical()
                .id_salt("docker-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;

                    // 1. CONTAINERS
                    let containers: Vec<&ContainerInfo> = snap
                        .containers
                        .iter()
                        .filter(|c| match app.ext.docker.container_filter {
                            ContainerFilter::All => true,
                            ContainerFilter::Running => c.is_running(),
                            ContainerFilter::Stopped => !c.is_running(),
                        })
                        .filter(|c| {
                            q.is_empty()
                                || c.name.to_lowercase().contains(&q)
                                || c.image.to_lowercase().contains(&q)
                                || c.ports.to_lowercase().contains(&q)
                        })
                        .collect();

                    let mut sec_c = app.ext.docker.sec_containers;
                    section_header(
                        ui,
                        &theme,
                        "dk-sec-containers",
                        Some(ci::SERVER_PROCESS),
                        "CONTAINERS",
                        Some(containers.len()),
                        &mut sec_c,
                        |_ui| {},
                    );
                    app.ext.docker.sec_containers = sec_c;

                    if sec_c {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (f, label) in [
                                (ContainerFilter::All, "All"),
                                (ContainerFilter::Running, "Running"),
                                (ContainerFilter::Stopped, "Stopped"),
                            ] {
                                if filter_chip(
                                    ui,
                                    &theme,
                                    label,
                                    Some(theme.accent),
                                    app.ext.docker.container_filter == f,
                                )
                                .clicked()
                                {
                                    app.ext.docker.container_filter = f;
                                }
                            }
                        });

                        if containers.is_empty() {
                            ui.label(
                                egui::RichText::new("No matching containers.")
                                    .size(11.5)
                                    .color(theme.dim),
                            );
                        }

                        for c in containers {
                            container_card(app, ui, &theme, &rt_used, c);
                        }
                    }

                    hairline(ui, &theme);

                    // 2. COMPOSE STACKS
                    let mut sec_comp = app.ext.docker.sec_compose;
                    section_header(
                        ui,
                        &theme,
                        "dk-sec-compose",
                        Some(ci::LAYERS),
                        "COMPOSE",
                        Some(snap.compose_files.len()),
                        &mut sec_comp,
                        |_ui| {},
                    );
                    app.ext.docker.sec_compose = sec_comp;
                    if sec_comp {
                        if snap.compose_files.is_empty() {
                            ui.label(
                                egui::RichText::new(
                                    "No docker-compose.yml / compose.yaml found in workspace.",
                                )
                                .size(11.0)
                                .color(theme.dim),
                            );
                        } else {
                            for cf in &snap.compose_files {
                                egui::Frame::NONE
                                    .fill(card_fill(&theme))
                                    .stroke(egui::Stroke::new(1.0_f32, card_border(&theme)))
                                    .corner_radius(6.0)
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(&cf.name)
                                                    .strong()
                                                    .size(11.5)
                                                    .color(theme.text),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if icon_btn(
                                                        ui,
                                                        &theme,
                                                        ci::GO_TO_FILE,
                                                        "Open compose file in editor",
                                                        None,
                                                    )
                                                    .clicked()
                                                    {
                                                        app.open_file(&cf.path);
                                                    }
                                                },
                                            );
                                        });
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            let dir = cf.path.parent().map(Path::to_path_buf);
                                            let fstr = cf.path.to_string_lossy().into_owned();
                                            if pill_button(
                                                ui,
                                                &theme,
                                                "Up -d",
                                                Some(ci::PLAY),
                                                true,
                                                true,
                                            )
                                            .clicked()
                                            {
                                                app.ext.docker.run_action(
                                                    &rt_used,
                                                    format!("Compose Up ({})", cf.name),
                                                    vec![
                                                        "compose".into(),
                                                        "-f".into(),
                                                        fstr.clone(),
                                                        "up".into(),
                                                        "-d".into(),
                                                    ],
                                                    dir.clone(),
                                                    true,
                                                );
                                            }
                                            if pill_button(
                                                ui,
                                                &theme,
                                                "Down",
                                                Some(ci::DEBUG_STOP),
                                                false,
                                                true,
                                            )
                                            .clicked()
                                            {
                                                app.ext.docker.run_action(
                                                    &rt_used,
                                                    format!("Compose Down ({})", cf.name),
                                                    vec![
                                                        "compose".into(),
                                                        "-f".into(),
                                                        fstr.clone(),
                                                        "down".into(),
                                                    ],
                                                    dir.clone(),
                                                    true,
                                                );
                                            }
                                            if icon_btn(
                                                ui,
                                                &theme,
                                                ci::TERMINAL,
                                                "Stream Compose logs in terminal",
                                                None,
                                            )
                                            .clicked()
                                            {
                                                app.pty.spawn_command(
                                                    format!("compose: {}", cf.name),
                                                    rt_used.clone(),
                                                    vec![
                                                        "compose".into(),
                                                        "-f".into(),
                                                        fstr,
                                                        "logs".into(),
                                                        "-f".into(),
                                                    ],
                                                    dir,
                                                );
                                                app.show_panel(BottomTab::Terminal);
                                            }
                                        });
                                    });
                            }
                        }
                    }

                    hairline(ui, &theme);

                    // 3. IMAGES
                    let images: Vec<&ImageInfo> = snap
                        .images
                        .iter()
                        .filter(|img| {
                            q.is_empty()
                                || img.repository.to_lowercase().contains(&q)
                                || img.tag.to_lowercase().contains(&q)
                        })
                        .collect();
                    let mut sec_img = app.ext.docker.sec_images;
                    let mut toggle_pull = false;
                    let mut do_prune_img = false;
                    section_header(
                        ui,
                        &theme,
                        "dk-sec-images",
                        Some(ci::ARCHIVE),
                        "IMAGES",
                        Some(images.len()),
                        &mut sec_img,
                        |ui| {
                            if icon_btn(ui, &theme, ci::CLOUD_DOWNLOAD, "Pull image…", None)
                                .clicked()
                            {
                                toggle_pull = true;
                            }
                            if icon_btn(ui, &theme, ci::CLEAR_ALL, "Prune unused images", None)
                                .clicked()
                            {
                                do_prune_img = true;
                            }
                        },
                    );
                    app.ext.docker.sec_images = sec_img;
                    if toggle_pull {
                        app.ext.docker.pull_open = !app.ext.docker.pull_open;
                        app.ext.docker.sec_images = true;
                    }
                    if do_prune_img {
                        app.ext.docker.run_action(
                            &rt_used,
                            "Prune Unused Images",
                            vec!["image".into(), "prune".into(), "-f".into()],
                            None,
                            true,
                        );
                    }
                    if app.ext.docker.pull_open {
                        ui.horizontal(|ui| {
                            let iw = (ui.available_width() - 58.0).max(60.0);
                            let r = search_input(
                                ui,
                                &theme,
                                "dk-pull-input",
                                &mut app.ext.docker.pull_image,
                                "e.g. postgres:16-alpine",
                                Some(ci::CLOUD_DOWNLOAD),
                                iw,
                            );
                            let fire = (r.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                || pill_button(
                                    ui,
                                    &theme,
                                    "Pull",
                                    None,
                                    true,
                                    !app.ext.docker.pull_image.trim().is_empty(),
                                )
                                .clicked();
                            if fire {
                                let img = app.ext.docker.pull_image.trim().to_string();
                                if !img.is_empty() {
                                    app.ext.docker.run_action(
                                        &rt_used,
                                        format!("Pull {img}"),
                                        vec!["pull".into(), img],
                                        None,
                                        true,
                                    );
                                    app.ext.docker.pull_image.clear();
                                    app.ext.docker.pull_open = false;
                                }
                            }
                        });
                    }
                    if let Some(target_img) = app.ext.docker.run_image.clone() {
                        card_frame(&theme).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                egui::RichText::new(format!("Run {target_img}"))
                                    .strong()
                                    .size(11.5)
                                    .color(theme.accent),
                            );
                            let iw = ui.available_width();
                            search_input(
                                ui,
                                &theme,
                                "dk-run-name",
                                &mut app.ext.docker.run_name,
                                "Container name (optional)",
                                None,
                                iw,
                            );
                            search_input(
                                ui,
                                &theme,
                                "dk-run-port",
                                &mut app.ext.docker.run_port,
                                "Port map e.g. 8080:80 (optional)",
                                None,
                                iw,
                            );
                            search_input(
                                ui,
                                &theme,
                                "dk-run-env",
                                &mut app.ext.docker.run_env,
                                "Env e.g. KEY=VAL (optional)",
                                None,
                                iw,
                            );
                            ui.horizontal(|ui| {
                                if pill_button(ui, &theme, "Run -d", Some(ci::PLAY), true, true)
                                    .clicked()
                                {
                                    let mut args = vec!["run".into(), "-d".into()];
                                    let name = app.ext.docker.run_name.trim();
                                    if !name.is_empty() {
                                        args.push("--name".into());
                                        args.push(name.to_string());
                                    }
                                    let port = app.ext.docker.run_port.trim();
                                    if !port.is_empty() {
                                        args.push("-p".into());
                                        args.push(port.to_string());
                                    }
                                    let env = app.ext.docker.run_env.trim();
                                    if !env.is_empty() {
                                        args.push("-e".into());
                                        args.push(env.to_string());
                                    }
                                    args.push(target_img.clone());
                                    app.ext.docker.run_action(
                                        &rt_used,
                                        format!("Run {target_img}"),
                                        args,
                                        None,
                                        false,
                                    );
                                    app.ext.docker.run_image = None;
                                    app.ext.docker.run_name.clear();
                                    app.ext.docker.run_port.clear();
                                    app.ext.docker.run_env.clear();
                                }
                                if pill_button(ui, &theme, "Cancel", None, false, true).clicked() {
                                    app.ext.docker.run_image = None;
                                }
                            });
                        });
                    }
                    if sec_img {
                        for img in images {
                            let img_ref = img.display_ref();
                            egui::Frame::NONE
                                .fill(card_fill(&theme))
                                .corner_radius(6.0)
                                .inner_margin(Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(truncate_str(&img_ref, 24))
                                                .strong()
                                                .size(11.5)
                                                .color(theme.text),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if icon_btn(
                                                    ui,
                                                    &theme,
                                                    ci::TRASH,
                                                    "Remove image",
                                                    Some(theme.error),
                                                )
                                                .clicked()
                                                {
                                                    app.ext.docker.run_action(
                                                        &rt_used,
                                                        format!("Remove Image {img_ref}"),
                                                        vec!["rmi".into(), img.id.clone()],
                                                        None,
                                                        false,
                                                    );
                                                }
                                                if icon_btn(
                                                    ui,
                                                    &theme,
                                                    ci::INSPECT,
                                                    "Inspect image",
                                                    None,
                                                )
                                                .clicked()
                                                {
                                                    app.ext.docker.request_inspect(
                                                        &rt_used,
                                                        img.id.clone(),
                                                        format!("Image: {img_ref}"),
                                                    );
                                                    app.ext.active_workbench = Some(
                                                        crate::ext::WorkbenchView::DockerInspect,
                                                    );
                                                }
                                                if icon_btn(
                                                    ui,
                                                    &theme,
                                                    ci::PLAY,
                                                    "Run container from image…",
                                                    Some(theme.git_added),
                                                )
                                                .clicked()
                                                {
                                                    app.ext.docker.run_image =
                                                        Some(img_ref.clone());
                                                }
                                            },
                                        );
                                    });
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} · {} · {}",
                                            img.id, img.size, img.created
                                        ))
                                        .size(10.5)
                                        .color(theme.dim),
                                    );
                                });
                        }
                    }

                    hairline(ui, &theme);

                    // 4. VOLUMES
                    let volumes: Vec<&VolumeInfo> = snap
                        .volumes
                        .iter()
                        .filter(|v| q.is_empty() || v.name.to_lowercase().contains(&q))
                        .collect();
                    let mut sec_v = app.ext.docker.sec_volumes;
                    let mut prune_v = false;
                    section_header(
                        ui,
                        &theme,
                        "dk-sec-volumes",
                        Some(ci::DATABASE),
                        "VOLUMES",
                        Some(volumes.len()),
                        &mut sec_v,
                        |ui| {
                            if icon_btn(ui, &theme, ci::CLEAR_ALL, "Prune unused volumes", None)
                                .clicked()
                            {
                                prune_v = true;
                            }
                        },
                    );
                    app.ext.docker.sec_volumes = sec_v;
                    if prune_v {
                        app.ext.docker.run_action(
                            &rt_used,
                            "Prune Volumes",
                            vec!["volume".into(), "prune".into(), "-f".into()],
                            None,
                            false,
                        );
                    }
                    if sec_v {
                        for vol in volumes {
                            ui.horizontal(|ui| {
                                let vlbl = ui.label(
                                    egui::RichText::new(truncate_str(&vol.name, 22))
                                        .size(11.5)
                                        .color(theme.text),
                                );
                                if !vol.mountpoint.is_empty() {
                                    vlbl.on_hover_text(format!("Mountpoint: {}", vol.mountpoint));
                                }
                                badge_pill(ui, &vol.driver, theme.dim, theme.dark);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_btn(
                                            ui,
                                            &theme,
                                            ci::TRASH,
                                            "Remove volume",
                                            Some(theme.error),
                                        )
                                        .clicked()
                                        {
                                            app.ext.docker.run_action(
                                                &rt_used,
                                                format!("Remove Volume {}", vol.name),
                                                vec![
                                                    "volume".into(),
                                                    "rm".into(),
                                                    vol.name.clone(),
                                                ],
                                                None,
                                                false,
                                            );
                                        }
                                        if icon_btn(ui, &theme, ci::INSPECT, "Inspect volume", None)
                                            .clicked()
                                        {
                                            app.ext.docker.request_inspect(
                                                &rt_used,
                                                vol.name.clone(),
                                                format!("Volume: {}", vol.name),
                                            );
                                            app.ext.active_workbench =
                                                Some(crate::ext::WorkbenchView::DockerInspect);
                                        }
                                    },
                                );
                            });
                        }
                    }

                    hairline(ui, &theme);

                    // 5. NETWORKS
                    let networks: Vec<&NetworkInfo> = snap
                        .networks
                        .iter()
                        .filter(|n| q.is_empty() || n.name.to_lowercase().contains(&q))
                        .collect();
                    let mut sec_n = app.ext.docker.sec_networks;
                    section_header(
                        ui,
                        &theme,
                        "dk-sec-networks",
                        Some(ci::GLOBE),
                        "NETWORKS",
                        Some(networks.len()),
                        &mut sec_n,
                        |_ui| {},
                    );
                    app.ext.docker.sec_networks = sec_n;
                    if sec_n {
                        for net in networks {
                            let builtin = matches!(net.name.as_str(), "bridge" | "host" | "none");
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(truncate_str(&net.name, 20))
                                        .size(11.5)
                                        .color(theme.text),
                                )
                                .on_hover_text(format!(
                                    "Driver: {} · Scope: {}",
                                    net.driver, net.scope
                                ));
                                badge_pill(ui, &net.driver, theme.dim, theme.dark);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if !builtin
                                            && icon_btn(
                                                ui,
                                                &theme,
                                                ci::TRASH,
                                                "Remove network",
                                                Some(theme.error),
                                            )
                                            .clicked()
                                        {
                                            app.ext.docker.run_action(
                                                &rt_used,
                                                format!("Remove Network {}", net.name),
                                                vec![
                                                    "network".into(),
                                                    "rm".into(),
                                                    net.id.clone(),
                                                ],
                                                None,
                                                false,
                                            );
                                        }
                                        if icon_btn(
                                            ui,
                                            &theme,
                                            ci::INSPECT,
                                            "Inspect network",
                                            None,
                                        )
                                        .clicked()
                                        {
                                            app.ext.docker.request_inspect(
                                                &rt_used,
                                                net.id.clone(),
                                                format!("Network: {}", net.name),
                                            );
                                            app.ext.active_workbench =
                                                Some(crate::ext::WorkbenchView::DockerInspect);
                                        }
                                    },
                                );
                            });
                        }
                    }
                });
        });
}

fn container_card(
    app: &mut OxideApp,
    ui: &mut Ui,
    theme: &Theme,
    runtime: &str,
    c: &ContainerInfo,
) {
    let running = c.is_running();
    let dot_col = if running {
        theme.git_added
    } else if c.is_paused() {
        theme.warning
    } else {
        theme.dim
    };

    egui::Frame::NONE
        .fill(card_fill(theme))
        .stroke(egui::Stroke::new(
            1.0_f32,
            if running {
                with_alpha(theme.git_added, 0.30)
            } else {
                card_border(theme)
            },
        ))
        .corner_radius(7.0)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;

            // Row 1: status dot + container name + compose badge
            ui.horizontal(|ui| {
                let (dr, _) = ui.allocate_exact_size(Vec2::new(10.0, 14.0), Sense::hover());
                ui.painter().circle_filled(dr.center(), 3.8, dot_col);
                ui.label(
                    egui::RichText::new(truncate_str(&c.name, 22))
                        .strong()
                        .size(12.0)
                        .color(theme.text),
                );
                if !c.compose_project.is_empty() {
                    badge_pill(
                        ui,
                        &truncate_str(&c.compose_project, 10),
                        theme.typ,
                        theme.dark,
                    );
                }
            });

            // Row 2: image + uptime status
            ui.label(
                egui::RichText::new(format!(
                    "{} · {}",
                    truncate_str(&c.image, 26),
                    truncate_str(&c.status, 24)
                ))
                .size(10.5)
                .color(theme.dim),
            );

            // Row 3: live CPU / Mem + clickable port chips
            let ports = parse_port_mappings(&c.ports);
            if !c.cpu.is_empty() || !ports.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                    if !c.cpu.is_empty() {
                        let mem_short = c.mem.split('/').next().unwrap_or(&c.mem).trim();
                        badge_pill(
                            ui,
                            &format!("CPU {} · {}", c.cpu, mem_short),
                            theme.accent,
                            theme.dark,
                        );
                    }
                    for (host_port, label) in ports.iter().take(3) {
                        if filter_chip(ui, theme, label, Some(theme.git_added), true)
                            .on_hover_text(format!("Click to copy http://localhost:{host_port}"))
                            .clicked()
                        {
                            let url = format!("http://localhost:{host_port}");
                            ui.ctx().copy_text(url.clone());
                            app.status(format!("Copied {url}"));
                        }
                    }
                });
            }

            // Row 4: clear quick-action toolbar
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if running {
                    if icon_btn(
                        ui,
                        theme,
                        ci::DEBUG_STOP,
                        "Stop container",
                        Some(theme.warning),
                    )
                    .clicked()
                    {
                        app.ext.docker.run_action(
                            runtime,
                            format!("Stop {}", c.name),
                            vec!["stop".into(), c.id.clone()],
                            None,
                            false,
                        );
                    }
                    if icon_btn(ui, theme, ci::DEBUG_RESTART, "Restart container", None).clicked() {
                        app.ext.docker.run_action(
                            runtime,
                            format!("Restart {}", c.name),
                            vec!["restart".into(), c.id.clone()],
                            None,
                            false,
                        );
                    }
                    if icon_btn(
                        ui,
                        theme,
                        ci::TERMINAL,
                        "Attach interactive shell in OxideCode terminal",
                        Some(theme.accent),
                    )
                    .clicked()
                    {
                        app.pty.spawn_command(
                            format!("sh: {}", c.name),
                            runtime.to_string(),
                            vec!["exec".into(), "-it".into(), c.id.clone(), "/bin/sh".into()],
                            None,
                        );
                        app.show_panel(BottomTab::Terminal);
                    }
                } else if icon_btn(
                    ui,
                    theme,
                    ci::PLAY,
                    "Start container",
                    Some(theme.git_added),
                )
                .clicked()
                {
                    app.ext.docker.run_action(
                        runtime,
                        format!("Start {}", c.name),
                        vec!["start".into(), c.id.clone()],
                        None,
                        false,
                    );
                }

                if icon_btn(ui, theme, ci::OUTPUT, "View container logs", None).clicked() {
                    app.ext
                        .docker
                        .request_logs(runtime, c.id.clone(), c.name.clone());
                    app.ext.active_workbench = Some(crate::ext::WorkbenchView::DockerLogs);
                }
                if icon_btn(
                    ui,
                    theme,
                    ci::INSPECT,
                    "Inspect container details & JSON",
                    None,
                )
                .clicked()
                {
                    app.ext.docker.request_inspect(
                        runtime,
                        c.id.clone(),
                        format!("Container: {}", c.name),
                    );
                    app.ext.active_workbench = Some(crate::ext::WorkbenchView::DockerInspect);
                }
                if icon_btn(
                    ui,
                    theme,
                    ci::TRASH,
                    if running {
                        "Force remove running container"
                    } else {
                        "Remove container"
                    },
                    Some(theme.error),
                )
                .clicked()
                {
                    let mut args = vec!["rm".into()];
                    if running {
                        args.push("-f".into());
                    }
                    args.push(c.id.clone());
                    app.ext.docker.run_action(
                        runtime,
                        format!("Remove {}", c.name),
                        args,
                        None,
                        false,
                    );
                }
            });
        });
}

// ---------- Center Workbench: Container Logs ----------

pub fn show_logs_workbench(app: &mut OxideApp, ui: &mut Ui) {
    let theme = app.theme.clone();
    let runtime = app
        .ext
        .docker
        .snapshot
        .as_ref()
        .map(|s| s.runtime_used.clone())
        .unwrap_or_else(|| app.ext.settings.docker.runtime.clone());
    let cid = app.ext.docker.logs_container_id.clone();
    let cname = app.ext.docker.logs_container_name.clone();

    let mut refresh = false;
    let mut stream_term = false;
    let mut copy_all = false;
    if workbench_header(
        ui,
        &theme,
        ci::OUTPUT,
        &format!("Container Logs · {cname}"),
        &format!(
            "ID {} · Last {} lines",
            &cid[..cid.len().min(12)],
            app.ext.docker.logs_tail
        ),
        |ui| {
            if pill_button(
                ui,
                &theme,
                "Follow in Terminal",
                Some(ci::TERMINAL),
                true,
                !cid.is_empty(),
            )
            .clicked()
            {
                stream_term = true;
            }
            if pill_button(ui, &theme, "Copy", Some(ci::COPY), false, true).clicked() {
                copy_all = true;
            }
            if pill_button(
                ui,
                &theme,
                "Refresh",
                Some(ci::REFRESH),
                false,
                !cid.is_empty(),
            )
            .clicked()
            {
                refresh = true;
            }
        },
    ) {
        app.ext.active_workbench = None;
        return;
    }

    if stream_term {
        app.pty.spawn_command(
            format!("logs: {cname}"),
            runtime.clone(),
            vec![
                "logs".into(),
                "-f".into(),
                "--tail".into(),
                app.ext.docker.logs_tail.to_string(),
                cid.clone(),
            ],
            None,
        );
        app.show_panel(BottomTab::Terminal);
    }
    if copy_all {
        if let Some(Ok(txt)) = &app.ext.docker.logs_text {
            ui.ctx().copy_text(txt.clone());
            app.status("Copied container logs to clipboard".into());
        }
    }

    egui::Frame::NONE
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            ui.horizontal(|ui| {
                search_input(
                    ui,
                    &theme,
                    "dk-logs-filter",
                    &mut app.ext.docker.logs_filter,
                    "Filter log lines…",
                    Some(ci::FILTER),
                    240.0,
                );
                for tail in [100usize, 500, 2000] {
                    if filter_chip(
                        ui,
                        &theme,
                        &format!("Tail {tail}"),
                        Some(theme.accent),
                        app.ext.docker.logs_tail == tail,
                    )
                    .clicked()
                    {
                        app.ext.docker.logs_tail = tail;
                        refresh = true;
                    }
                }
                if filter_chip(
                    ui,
                    &theme,
                    "Timestamps",
                    Some(theme.typ),
                    app.ext.docker.logs_timestamps,
                )
                .clicked()
                {
                    app.ext.docker.logs_timestamps = !app.ext.docker.logs_timestamps;
                    refresh = true;
                }
            });

            if refresh {
                app.ext.docker.request_logs(&runtime, cid, cname);
            }

            hairline(ui, &theme);

            if app.ext.docker.logs_loading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Fetching container logs…");
                });
                return;
            }

            let filter = app.ext.docker.logs_filter.trim().to_lowercase();
            match &app.ext.docker.logs_text {
                None => empty_state(
                    ui,
                    &theme,
                    ci::OUTPUT,
                    "No Logs Loaded",
                    "Select a container from the Containers panel to inspect its output.",
                ),
                Some(Err(e)) => {
                    ui.colored_label(theme.error, e);
                }
                Some(Ok(text)) if text.trim().is_empty() => empty_state(
                    ui,
                    &theme,
                    ci::OUTPUT,
                    "Container Produced No Output",
                    "Stdout and stderr are currently empty.",
                ),
                Some(Ok(text)) => {
                    egui::ScrollArea::both()
                        .id_salt("dk-logs-scroll")
                        .auto_shrink([false, false])
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in text.lines() {
                                if !filter.is_empty() && !line.to_lowercase().contains(&filter) {
                                    continue;
                                }
                                let lower = line.to_lowercase();
                                let col = if lower.contains("error")
                                    || lower.contains("fatal")
                                    || lower.contains("panic")
                                {
                                    theme.error
                                } else if lower.contains("warn") {
                                    theme.warning
                                } else {
                                    theme.text
                                };
                                ui.label(
                                    egui::RichText::new(line)
                                        .font(FontId::monospace(12.0))
                                        .color(col),
                                );
                            }
                        });
                }
            }
        });
}

// ---------- Center Workbench: Structured Container/Resource Inspect ----------

pub fn show_inspect_workbench(app: &mut OxideApp, ui: &mut Ui) {
    let theme = app.theme.clone();
    let title = app
        .ext
        .docker
        .inspect_data
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .map(|d| d.title.clone())
        .unwrap_or_else(|| app.ext.docker.inspect_title.clone());
    let runtime = app
        .ext
        .docker
        .snapshot
        .as_ref()
        .map(|s| s.runtime_used.clone())
        .unwrap_or_else(|| app.ext.settings.docker.runtime.clone());
    let target = app.ext.docker.inspect_target.clone();

    let mut refresh = false;
    let mut copy_json = false;
    if workbench_header(
        ui,
        &theme,
        ci::INSPECT,
        &title,
        "Structured resource inspector & raw JSON",
        |ui| {
            if pill_button(ui, &theme, "Copy JSON", Some(ci::COPY), false, true).clicked() {
                copy_json = true;
            }
            if pill_button(
                ui,
                &theme,
                "Refresh",
                Some(ci::REFRESH),
                false,
                !target.is_empty(),
            )
            .clicked()
            {
                refresh = true;
            }
        },
    ) {
        app.ext.active_workbench = None;
        return;
    }

    if refresh {
        app.ext.docker.request_inspect(&runtime, target, title);
    }
    if copy_json {
        if let Some(Ok(data)) = &app.ext.docker.inspect_data {
            ui.ctx().copy_text(data.raw_json.clone());
            app.status("Copied inspect JSON to clipboard".into());
        }
    }

    egui::Frame::NONE
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);
            ui.horizontal(|ui| {
                ui.allocate_ui(Vec2::new(220.0, 30.0), |ui| {
                    let mut tab = app.ext.docker.inspect_tab;
                    segmented_tabs(
                        ui,
                        &theme,
                        "dk-inspect-tabs",
                        &[
                            (InspectTab::Overview, "Structured", None),
                            (InspectTab::RawJson, "Raw JSON", None),
                        ],
                        &mut tab,
                    );
                    app.ext.docker.inspect_tab = tab;
                });
                let fw = ui.available_width().clamp(120.0, 280.0);
                search_input(
                    ui,
                    &theme,
                    "dk-inspect-filter",
                    &mut app.ext.docker.inspect_filter,
                    "Filter env vars, mounts, labels…",
                    Some(ci::FILTER),
                    fw,
                );
            });

            hairline(ui, &theme);

            if app.ext.docker.inspect_loading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Inspecting resource…");
                });
                return;
            }

            let filter = app.ext.docker.inspect_filter.trim().to_lowercase();
            match app.ext.docker.inspect_data.clone() {
                None => empty_state(
                    ui,
                    &theme,
                    ci::INSPECT,
                    "Nothing Inspected Yet",
                    "Click the Inspect icon on any container, image, volume, or network.",
                ),
                Some(Err(e)) => {
                    ui.colored_label(theme.error, e);
                }
                Some(Ok(data)) => match app.ext.docker.inspect_tab {
                    InspectTab::RawJson => {
                        egui::ScrollArea::both()
                            .id_salt("dk-inspect-json")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let mut txt = data.raw_json.clone();
                                ui.add(
                                    egui::TextEdit::multiline(&mut txt)
                                        .font(FontId::monospace(12.0))
                                        .desired_width(f32::INFINITY)
                                        .interactive(true),
                                );
                            });
                    }
                    InspectTab::Overview => {
                        egui::ScrollArea::vertical()
                            .id_salt("dk-inspect-cards")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 10.0;
                                // Overview Summary Card
                                card_frame(&theme).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(
                                        egui::RichText::new("SUMMARY")
                                            .strong()
                                            .size(11.0)
                                            .color(theme.dim),
                                    );
                                    for (k, v) in [
                                        ("State", data.state.as_str()),
                                        ("Image", data.image.as_str()),
                                        ("Command", data.command.as_str()),
                                        ("IP Address", data.ip_address.as_str()),
                                        ("Created", data.created.as_str()),
                                    ] {
                                        if v.is_empty() {
                                            continue;
                                        }
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(format!("{k}:"))
                                                    .strong()
                                                    .size(12.0)
                                                    .color(theme.dim),
                                            );
                                            ui.label(
                                                egui::RichText::new(v)
                                                    .font(FontId::monospace(12.0))
                                                    .color(theme.text),
                                            );
                                        });
                                    }
                                });

                                // Port Bindings
                                if !data.ports.is_empty() {
                                    card_frame(&theme).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "PORT BINDINGS ({})",
                                                data.ports.len()
                                            ))
                                            .strong()
                                            .size(11.0)
                                            .color(theme.dim),
                                        );
                                        for (host, cont) in &data.ports {
                                            ui.horizontal(|ui| {
                                                badge_pill(ui, host, theme.git_added, theme.dark);
                                                ui.label("→");
                                                badge_pill(ui, cont, theme.accent, theme.dark);
                                            });
                                        }
                                    });
                                }

                                // Environment Variables
                                let envs: Vec<_> = data
                                    .env
                                    .iter()
                                    .filter(|(k, v)| {
                                        filter.is_empty()
                                            || k.to_lowercase().contains(&filter)
                                            || v.to_lowercase().contains(&filter)
                                    })
                                    .collect();
                                if !envs.is_empty() {
                                    card_frame(&theme).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "ENVIRONMENT VARIABLES ({})",
                                                envs.len()
                                            ))
                                            .strong()
                                            .size(11.0)
                                            .color(theme.dim),
                                        );
                                        for (k, v) in envs {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    egui::RichText::new(k)
                                                        .font(FontId::monospace(11.5))
                                                        .color(theme.accent),
                                                );
                                                ui.label("=");
                                                ui.label(
                                                    egui::RichText::new(v)
                                                        .font(FontId::monospace(11.5))
                                                        .color(theme.text),
                                                );
                                            });
                                        }
                                    });
                                }

                                // Mounts
                                if !data.mounts.is_empty() {
                                    card_frame(&theme).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "MOUNTS & VOLUMES ({})",
                                                data.mounts.len()
                                            ))
                                            .strong()
                                            .size(11.0)
                                            .color(theme.dim),
                                        );
                                        for (ty, src, dst) in &data.mounts {
                                            ui.horizontal_wrapped(|ui| {
                                                badge_pill(ui, ty, theme.typ, theme.dark);
                                                ui.label(
                                                    egui::RichText::new(format!("{src}  →  {dst}"))
                                                        .font(FontId::monospace(11.5))
                                                        .color(theme.text),
                                                );
                                            });
                                        }
                                    });
                                }

                                // Labels
                                let labels: Vec<_> = data
                                    .labels
                                    .iter()
                                    .filter(|(k, v)| {
                                        filter.is_empty()
                                            || k.to_lowercase().contains(&filter)
                                            || v.to_lowercase().contains(&filter)
                                    })
                                    .collect();
                                if !labels.is_empty() {
                                    card_frame(&theme).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "LABELS ({})",
                                                labels.len()
                                            ))
                                            .strong()
                                            .size(11.0)
                                            .color(theme.dim),
                                        );
                                        for (k, v) in labels {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    egui::RichText::new(k)
                                                        .font(FontId::monospace(11.0))
                                                        .color(theme.dim),
                                                );
                                                ui.label(
                                                    egui::RichText::new(v)
                                                        .font(FontId::monospace(11.0))
                                                        .color(theme.text),
                                                );
                                            });
                                        }
                                    });
                                }
                            });
                    }
                },
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_docker_ndjson_and_ports() {
        let ps = r#"{"ID":"abc123456789ffff","Names":"/web-api","Image":"nginx:alpine","State":"running","Status":"Up 2 hours","Ports":"0.0.0.0:8080->80/tcp, :::8080->80/tcp","Labels":"com.docker.compose.project=myapp"}"#;
        let containers = parse_containers_ndjson(ps);
        assert_eq!(containers.len(), 1);
        assert_eq!(containers[0].name, "web-api");
        assert!(containers[0].is_running());
        assert_eq!(containers[0].compose_project, "myapp");

        let ports = parse_port_mappings(&containers[0].ports);
        assert_eq!(ports, vec![("8080".into(), "8080→80".into())]);
    }

    #[test]
    fn parses_inspect_json_summary() {
        let raw = r#"[{"State":{"Status":"running"},"Created":"2026-01-01T00:00:00Z","Config":{"Image":"redis:7","Cmd":["redis-server"],"Env":["REDIS_PORT=6379"],"Labels":{"app":"cache"}},"NetworkSettings":{"IPAddress":"172.17.0.2","Ports":{"6379/tcp":[{"HostIp":"0.0.0.0","HostPort":"6379"}]}},"Mounts":[{"Type":"volume","Source":"data","Destination":"/data"}]}]"#;
        let s = parse_inspect_json("Container: cache", raw);
        assert_eq!(s.state, "running");
        assert_eq!(s.image, "redis:7");
        assert_eq!(s.ip_address, "172.17.0.2");
        assert_eq!(s.env, vec![("REDIS_PORT".into(), "6379".into())]);
        assert_eq!(s.mounts.len(), 1);
        assert_eq!(s.ports.len(), 1);
    }
}
