//! Built-in native Rust extensions architecture for OxideCode.
//!
//! Coordinates 7 first-class extensions — GitLens Supercharged, Docker & Containers,
//! Error Lens, REST API Client, TODO Tree & Bookmarks, Project Tasks & Local Ports,
//! and SQLite Explorer — with persisted settings, unified background polling,
//! Center Workbench views, and a redesigned Extensions Hub.

pub mod docker;
pub mod error_lens;
pub mod gitlens;
pub mod rest_client;
pub mod sqlite;
pub mod tasks_ports;
pub mod todo_bookmarks;
pub mod ui_hub;
pub mod ui_shared;

use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui::{self, Color32};
use serde::{Deserialize, Serialize};

use crate::app::{Activity, OxideApp};
use crate::icons::ci;
use crate::theme::Theme;

/// Lazily-spawned background worker thread for a built-in extension.
/// Spawns zero OS threads at startup; the worker starts on the first `send()`
/// and exits cleanly when this handle is dropped.
pub struct LazyWorker<Req: Send + 'static, Res: Send + 'static> {
    name: &'static str,
    ctx: egui::Context,
    tx: Option<std::sync::mpsc::Sender<Req>>,
    rx: Option<std::sync::mpsc::Receiver<Res>>,
    handler: fn(Req) -> Res,
}

impl<Req: Send + 'static, Res: Send + 'static> LazyWorker<Req, Res> {
    pub fn new(name: &'static str, ctx: egui::Context, handler: fn(Req) -> Res) -> Self {
        Self {
            name,
            ctx,
            tx: None,
            rx: None,
            handler,
        }
    }

    pub fn send(&mut self, req: Req) {
        if self.tx.is_none() {
            let (tx, wrx) = std::sync::mpsc::channel::<Req>();
            let (wtx, rx) = std::sync::mpsc::channel::<Res>();
            let wctx = self.ctx.clone();
            let handler = self.handler;
            let _ = std::thread::Builder::new()
                .name(self.name.to_owned())
                .spawn(move || {
                    while let Ok(item) = wrx.recv() {
                        let res = handler(item);
                        if wtx.send(res).is_err() {
                            return;
                        }
                        wctx.request_repaint();
                    }
                });
            self.tx = Some(tx);
            self.rx = Some(rx);
        }
        if let Some(tx) = &self.tx {
            let _ = tx.send(req);
        }
    }

    pub fn try_recv(&mut self) -> Option<Res> {
        self.rx.as_ref()?.try_recv().ok()
    }
}

/// Identifier for every built-in native Rust extension in OxideCode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExtensionId {
    GitLens,
    Docker,
    ErrorLens,
    RestClient,
    TodoBookmarks,
    TasksPorts,
    Sqlite,
}

impl ExtensionId {
    pub const ALL: [Self; 7] = [
        Self::GitLens,
        Self::Docker,
        Self::ErrorLens,
        Self::RestClient,
        Self::TodoBookmarks,
        Self::TasksPorts,
        Self::Sqlite,
    ];

    /// Visual extensions that contribute a dedicated sidebar / rail view.
    pub const SIDEBAR: [Self; 6] = [
        Self::GitLens,
        Self::Docker,
        Self::RestClient,
        Self::TodoBookmarks,
        Self::TasksPorts,
        Self::Sqlite,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::GitLens => "oxide.gitlens",
            Self::Docker => "oxide.docker",
            Self::ErrorLens => "oxide.error-lens",
            Self::RestClient => "oxide.rest-client",
            Self::TodoBookmarks => "oxide.todo-bookmarks",
            Self::TasksPorts => "oxide.tasks-ports",
            Self::Sqlite => "oxide.sqlite",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::GitLens => "GitLens Supercharged",
            Self::Docker => "Docker & Containers",
            Self::ErrorLens => "Error Lens",
            Self::RestClient => "REST API Client",
            Self::TodoBookmarks => "TODO Tree & Bookmarks",
            Self::TasksPorts => "Tasks & Local Ports",
            Self::Sqlite => "SQLite Explorer",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::GitLens => "GitLens",
            Self::Docker => "Docker",
            Self::ErrorLens => "Error Lens",
            Self::RestClient => "REST",
            Self::TodoBookmarks => "TODOs",
            Self::TasksPorts => "Tasks",
            Self::Sqlite => "SQLite",
        }
    }

    pub fn category(self) -> &'static str {
        match self {
            Self::GitLens => "Git",
            Self::Docker => "Containers",
            Self::ErrorLens => "Diagnostics",
            Self::RestClient => "API",
            Self::TodoBookmarks => "Productivity",
            Self::TasksPorts => "DevOps",
            Self::Sqlite => "Database",
        }
    }

    pub fn tagline(self) -> &'static str {
        match self {
            Self::GitLens => {
                "Inline & gutter blame, age heatmap, line/file history, branches, stashes, contributors, commit search, and ref diffing."
            }
            Self::Docker => {
                "Manage Docker/Podman containers, live CPU/memory stats, logs, interactive shell attach, Compose stacks, images, volumes & networks."
            }
            Self::ErrorLens => {
                "Highlight LSP and compiler diagnostics inline right at the end of offending lines with soft row tints and one-click copy."
            }
            Self::RestClient => {
                "Visual Thunder Client-style HTTP request builder, auth, headers, formatted JSON response viewer, history, and .http file support."
            }
            Self::TodoBookmarks => {
                "Workspace-wide TODO/FIXME/BUG/HACK/NOTE scanner with tag filters plus persistent code bookmarks with gutter ribbons."
            }
            Self::TasksPorts => {
                "Auto-discover Cargo, Node, Makefile, Justfile & Compose tasks with 1-click terminal run plus a live local TCP ports monitor."
            }
            Self::Sqlite => {
                "Browse local SQLite databases, inspect table schemas and row counts, run SQL queries with tabular output, and export CSV."
            }
        }
    }

    pub fn highlights(self) -> &'static [&'static str] {
        match self {
            Self::GitLens => &["Gutter Blame", "Age Heatmap", "Line History", "Ref Compare"],
            Self::Docker => &["Containers", "PTY Shell", "Live Logs", "Compose"],
            Self::ErrorLens => &["Inline Errors", "Line Tint", "Severity Filter"],
            Self::RestClient => &["HTTP Builder", "Pretty JSON", "Copy cURL", ".http Files"],
            Self::TodoBookmarks => &["Tag Filters", "File/Tag Tree", "Gutter Bookmarks"],
            Self::TasksPorts => &["Auto Scripts", "PTY Runner", "Listening Ports"],
            Self::Sqlite => &["Schema Tree", "SQL Studio", "Data Grid", "CSV Export"],
        }
    }

    pub fn icon(self) -> char {
        match self {
            Self::GitLens => ci::GIT_COMPARE,
            Self::Docker => ci::PACKAGE,
            Self::ErrorLens => ci::BRACKET_ERROR,
            Self::RestClient => ci::GLOBE,
            Self::TodoBookmarks => ci::CHECKLIST,
            Self::TasksPorts => ci::RUN_ALL,
            Self::Sqlite => ci::DATABASE,
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            Self::GitLens => "GitLens Supercharged — Blame, History, Branches, Stashes & Compare",
            Self::Docker => "Docker & Containers — Containers, Compose, Images, Volumes & Networks",
            Self::ErrorLens => "Error Lens — Inline Diagnostics",
            Self::RestClient => "REST API Client — HTTP Request Builder & .http Collections",
            Self::TodoBookmarks => "TODO Tree & Code Bookmarks",
            Self::TasksPorts => "Project Tasks & Local Listening Ports",
            Self::Sqlite => "SQLite Database Explorer & SQL Workbench",
        }
    }

    pub fn tint(self, theme: &Theme) -> Color32 {
        match self {
            Self::GitLens => Color32::from_rgb(0xf9, 0x73, 0x16),
            Self::Docker => Color32::from_rgb(0x24, 0x96, 0xed),
            Self::ErrorLens => theme.error,
            Self::RestClient => Color32::from_rgb(0x10, 0xb9, 0x81),
            Self::TodoBookmarks => Color32::from_rgb(0xea, 0xb3, 0x08),
            Self::TasksPorts => Color32::from_rgb(0xa8, 0x55, 0xf7),
            Self::Sqlite => Color32::from_rgb(0x06, 0xb6, 0xd4),
        }
    }

    pub fn activity(self) -> Option<Activity> {
        match self {
            Self::GitLens => Some(Activity::GitLens),
            Self::Docker => Some(Activity::Docker),
            Self::ErrorLens => None,
            Self::RestClient => Some(Activity::RestClient),
            Self::TodoBookmarks => Some(Activity::Todos),
            Self::TasksPorts => Some(Activity::Tasks),
            Self::Sqlite => Some(Activity::Database),
        }
    }
}

/// Center-canvas spacious workbench view opened by an extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkbenchView {
    GitLensCompare,
    DockerLogs,
    DockerInspect,
    RestClient,
    Sqlite,
}

/// Persisted extension toggles, preferences, saved API requests, and bookmarks.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtensionsSettings {
    /// Keys of built-in extensions explicitly disabled by the user (all enabled by default).
    pub disabled: HashSet<String>,
    pub gitlens: gitlens::GitLensSettings,
    pub docker: docker::DockerSettings,
    pub error_lens: error_lens::ErrorLensSettings,
    pub rest_saved: Vec<rest_client::HttpRequest>,
    pub bookmarks: Vec<todo_bookmarks::Bookmark>,
    pub sqlite_pinned: Vec<PathBuf>,
}

/// Cached CLI tool availability (computed once at startup or on manual refresh).
#[derive(Clone, Debug, Default)]
pub struct ToolAvailability {
    pub git: bool,
    pub docker: bool,
    pub podman: bool,
    pub curl: bool,
    pub sqlite3: bool,
    pub python3: bool,
}

impl ToolAvailability {
    pub fn detect() -> Self {
        Self {
            git: docker::which_cli("git"),
            docker: docker::which_cli("docker"),
            podman: docker::which_cli("podman"),
            curl: docker::which_cli("curl"),
            sqlite3: docker::which_cli("sqlite3"),
            python3: docker::which_cli("python3"),
        }
    }

    pub fn badge_for(&self, id: ExtensionId) -> (&'static str, bool) {
        match id {
            ExtensionId::GitLens => {
                if self.git {
                    ("git ready", true)
                } else {
                    ("git missing", false)
                }
            }
            ExtensionId::Docker => {
                if self.docker {
                    ("docker ready", true)
                } else if self.podman {
                    ("podman ready", true)
                } else {
                    ("cli not found", false)
                }
            }
            ExtensionId::ErrorLens => ("native", true),
            ExtensionId::RestClient => {
                if self.curl {
                    ("curl ready", true)
                } else {
                    ("curl missing", false)
                }
            }
            ExtensionId::TodoBookmarks => ("native", true),
            ExtensionId::TasksPorts => ("native", true),
            ExtensionId::Sqlite => {
                if self.sqlite3 {
                    ("sqlite3 ready", true)
                } else if self.python3 {
                    ("python sqlite", true)
                } else {
                    ("sqlite3 missing", false)
                }
            }
        }
    }
}

/// Root state container for OxideCode's built-in extensions suite.
pub struct ExtensionHub {
    pub settings: ExtensionsSettings,
    pub tools: ToolAvailability,
    pub active_workbench: Option<WorkbenchView>,

    pub hub_filter: ui_hub::HubFilter,
    pub expanded_config: Option<ExtensionId>,

    pub gitlens: gitlens::GitLensState,
    pub docker: docker::DockerState,
    pub rest: rest_client::RestClientState,
    pub todos: todo_bookmarks::TodoBookmarksState,
    pub tasks: tasks_ports::TasksPortsState,
    pub sqlite: sqlite::SqliteState,
}

impl ExtensionHub {
    pub fn new(ctx: egui::Context) -> Self {
        Self {
            settings: ExtensionsSettings::default(),
            tools: ToolAvailability::detect(),
            active_workbench: None,
            hub_filter: ui_hub::HubFilter::All,
            expanded_config: None,
            gitlens: gitlens::GitLensState::new(ctx.clone()),
            docker: docker::DockerState::new(ctx.clone()),
            rest: rest_client::RestClientState::new(ctx.clone()),
            todos: todo_bookmarks::TodoBookmarksState::new(ctx.clone()),
            tasks: tasks_ports::TasksPortsState::new(ctx.clone()),
            sqlite: sqlite::SqliteState::new(ctx),
        }
    }

    pub fn is_enabled(&self, id: ExtensionId) -> bool {
        !self.settings.disabled.contains(id.key())
    }

    pub fn set_enabled(&mut self, id: ExtensionId, enabled: bool) {
        if enabled {
            self.settings.disabled.remove(id.key());
        } else {
            self.settings.disabled.insert(id.key().to_string());
            // Dismiss workbench if its owning extension was turned off.
            let dismiss = matches!(
                (id, self.active_workbench),
                (ExtensionId::GitLens, Some(WorkbenchView::GitLensCompare))
                    | (
                        ExtensionId::Docker,
                        Some(WorkbenchView::DockerLogs | WorkbenchView::DockerInspect),
                    )
                    | (ExtensionId::RestClient, Some(WorkbenchView::RestClient))
                    | (ExtensionId::Sqlite, Some(WorkbenchView::Sqlite))
            );
            if dismiss {
                self.active_workbench = None;
            }
        }
    }

    pub fn enabled_sidebar(&self) -> Vec<ExtensionId> {
        ExtensionId::SIDEBAR
            .into_iter()
            .filter(|id| self.is_enabled(*id))
            .collect()
    }

    pub fn badge_for(&self, id: ExtensionId) -> usize {
        match id {
            ExtensionId::Docker => self.docker.running_count(),
            ExtensionId::TodoBookmarks => self.todos.items.len(),
            ExtensionId::TasksPorts => self.tasks.ports.len(),
            ExtensionId::RestClient => self.rest.saved.len(),
            ExtensionId::Sqlite => self.sqlite.all_dbs().len(),
            ExtensionId::GitLens | ExtensionId::ErrorLens => 0,
        }
    }

    /// Poll all extension background workers. Returns an optional status toast.
    pub fn poll(&mut self) -> Option<String> {
        self.gitlens.poll();
        let toast = self.docker.poll();
        self.rest.poll();
        self.todos.poll();
        self.tasks.poll();
        self.sqlite.poll();
        toast
    }

    pub fn on_workspace_changed(&mut self) {
        self.gitlens.reset();
        self.docker.last_refresh = None;
        self.active_workbench = None;
    }

    pub fn apply_settings(&mut self, settings: ExtensionsSettings) {
        self.rest.saved = settings.rest_saved.clone();
        self.todos.bookmarks = settings.bookmarks.clone();
        self.sqlite.pinned_dbs = settings.sqlite_pinned.clone();
        self.settings = settings;
    }

    pub fn snapshot_settings(&self) -> ExtensionsSettings {
        let mut s = self.settings.clone();
        s.rest_saved = self.rest.saved.clone();
        s.bookmarks = self.todos.bookmarks.clone();
        s.sqlite_pinned = self.sqlite.pinned_dbs.clone();
        s
    }

    /// Seed realistic showcase state for opt-in UI captures (`OXIDE_EXT_DEMO=1`).
    pub fn seed_demo(&mut self, root: &std::path::Path) {
        use std::time::{Instant, SystemTime, UNIX_EPOCH};

        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(1_766_000_000);

        // 1. Docker & Containers showcase stack
        self.settings.docker.refresh_secs = 60;
        self.docker.last_refresh = Some(Instant::now());
        self.docker.last_error = None;
        self.docker.loading = false;
        self.docker.snapshot = Some(docker::DockerSnapshot {
            runtime_used: "docker".into(),
            version: "27.4.1".into(),
            containers: vec![
                docker::ContainerInfo {
                    id: "a8f3d91c4e21b0c9f128".into(),
                    short_id: "a8f3d91c4e21".into(),
                    name: "oxide-api".into(),
                    image: "oxicode/api-gateway:1.4.2".into(),
                    state: "running".into(),
                    status: "Up 3 hours (healthy)".into(),
                    ports: "0.0.0.0:8080->8080/tcp".into(),
                    compose_project: "oxide".into(),
                    cpu: "2.4%".into(),
                    mem: "48.2MiB / 512MiB".into(),
                },
                docker::ContainerInfo {
                    id: "c41b770e9012f8a1d302".into(),
                    short_id: "c41b770e9012".into(),
                    name: "postgres-primary".into(),
                    image: "postgres:16-alpine".into(),
                    state: "running".into(),
                    status: "Up 3 hours (healthy)".into(),
                    ports: "0.0.0.0:5432->5432/tcp".into(),
                    compose_project: "oxide".into(),
                    cpu: "0.8%".into(),
                    mem: "112MiB / 1GiB".into(),
                },
                docker::ContainerInfo {
                    id: "9d02ea557819bc34210f".into(),
                    short_id: "9d02ea557819".into(),
                    name: "redis-cache".into(),
                    image: "redis:7.2-alpine".into(),
                    state: "running".into(),
                    status: "Up 3 hours".into(),
                    ports: "0.0.0.0:6379->6379/tcp".into(),
                    compose_project: "oxide".into(),
                    cpu: "0.3%".into(),
                    mem: "18.4MiB / 256MiB".into(),
                },
                docker::ContainerInfo {
                    id: "5e71cc44019a2234b7e8".into(),
                    short_id: "5e71cc44019a".into(),
                    name: "worker-jobs".into(),
                    image: "oxicode/worker:1.4.2".into(),
                    state: "exited".into(),
                    status: "Exited (0) 24 minutes ago".into(),
                    ports: String::new(),
                    compose_project: "oxide".into(),
                    cpu: String::new(),
                    mem: String::new(),
                },
            ],
            images: vec![
                docker::ImageInfo {
                    id: "sha256:9f2c8b14e001".into(),
                    repository: "oxicode/api-gateway".into(),
                    tag: "1.4.2".into(),
                    size: "42.8MB".into(),
                    created: "2 days ago".into(),
                },
                docker::ImageInfo {
                    id: "sha256:3a447d89c112".into(),
                    repository: "postgres".into(),
                    tag: "16-alpine".into(),
                    size: "244MB".into(),
                    created: "2 weeks ago".into(),
                },
                docker::ImageInfo {
                    id: "sha256:7b110fe2a405".into(),
                    repository: "redis".into(),
                    tag: "7.2-alpine".into(),
                    size: "41.2MB".into(),
                    created: "3 weeks ago".into(),
                },
            ],
            volumes: vec![
                docker::VolumeInfo {
                    name: "oxide_pgdata".into(),
                    driver: "local".into(),
                    mountpoint: "/var/lib/docker/volumes/oxide_pgdata/_data".into(),
                },
                docker::VolumeInfo {
                    name: "oxide_redis_data".into(),
                    driver: "local".into(),
                    mountpoint: "/var/lib/docker/volumes/oxide_redis_data/_data".into(),
                },
            ],
            networks: vec![
                docker::NetworkInfo {
                    id: "e1b89412a022".into(),
                    name: "oxide_default".into(),
                    driver: "bridge".into(),
                    scope: "local".into(),
                },
                docker::NetworkInfo {
                    id: "44cd1980f710".into(),
                    name: "bridge".into(),
                    driver: "bridge".into(),
                    scope: "local".into(),
                },
            ],
            compose_files: vec![docker::ComposeFile {
                name: "docker-compose.yml".into(),
                path: root.join("docker-compose.yml"),
            }],
        });

        self.docker.logs_container_id = "a8f3d91c4e21".into();
        self.docker.logs_container_name = "oxide-api".into();
        self.docker.logs_loading = false;
        self.docker.logs_text = Some(Ok([
            "2026-12-22T05:41:02.114Z  INFO oxide_api::boot: starting api-gateway v1.4.2 on 0.0.0.0:8080",
            "2026-12-22T05:41:02.189Z  INFO oxide_api::db: connected to postgres-primary:5432 (pool=16)",
            "2026-12-22T05:41:02.201Z  INFO oxide_api::cache: connected to redis-cache:6379",
            "2026-12-22T05:41:02.215Z  INFO oxide_api::health: readiness probe healthy (101ms)",
            "2026-12-22T05:43:18.402Z  INFO http: GET  /v1/extensions?enabled=true  200 OK   14ms  req_9a82f1b8",
            "2026-12-22T05:44:05.719Z  INFO http: POST /v1/stacks/oxide-stack/deploy 200 OK   42ms  req_9a82f1c0",
            "2026-12-22T05:46:11.084Z  WARN oxide_api::ratelimit: client 172.18.0.1 nearing burst window (84/100)",
            "2026-12-22T05:49:29.553Z  INFO http: GET  /v1/containers/stats         200 OK    9ms  req_9a82f201",
            "2026-12-22T05:51:44.918Z  INFO http: GET  /healthz                     200 OK    1ms  req_9a82f23a",
        ]
        .join("\n")));

        self.docker.inspect_target = "a8f3d91c4e21".into();
        self.docker.inspect_title = "oxide-api".into();
        self.docker.inspect_loading = false;
        let inspect_raw = serde_json::json!({
            "Id": "a8f3d91c4e21b0c9f128",
            "Name": "/oxide-api",
            "State": { "Status": "running", "Running": true, "Health": { "Status": "healthy" } },
            "Config": {
                "Image": "oxicode/api-gateway:1.4.2",
                "Cmd": ["oxide-api", "--bind", "0.0.0.0:8080", "--workers", "4"],
                "Env": [
                    "RUST_LOG=info,oxide_api=debug",
                    "DATABASE_URL=postgres://oxide@postgres-primary:5432/oxide_dev",
                    "REDIS_URL=redis://redis-cache:6379/0",
                    "OXIDE_ENV=development"
                ]
            },
            "NetworkSettings": {
                "IPAddress": "172.18.0.4",
                "Ports": { "8080/tcp": [{ "HostIp": "0.0.0.0", "HostPort": "8080" }] }
            }
        });
        self.docker.inspect_data = Some(Ok(docker::InspectSummary {
            title: "oxide-api".into(),
            raw_json: serde_json::to_string_pretty(&inspect_raw).unwrap_or_default(),
            state: "running".into(),
            image: "oxicode/api-gateway:1.4.2".into(),
            created: "2026-12-22T02:41:00Z".into(),
            command: "oxide-api --bind 0.0.0.0:8080 --workers 4".into(),
            ip_address: "172.18.0.4".into(),
            ports: vec![("8080/tcp".into(), "0.0.0.0:8080".into())],
            env: vec![
                ("RUST_LOG".into(), "info,oxide_api=debug".into()),
                (
                    "DATABASE_URL".into(),
                    "postgres://oxide@postgres-primary:5432/oxide_dev".into(),
                ),
                ("REDIS_URL".into(), "redis://redis-cache:6379/0".into()),
                ("OXIDE_ENV".into(), "development".into()),
            ],
            mounts: vec![
                (
                    "/var/lib/oxide/config".into(),
                    "/etc/oxide/config".into(),
                    "ro".into(),
                ),
                (
                    "oxide_pgdata".into(),
                    "/var/lib/oxide/cache".into(),
                    "rw".into(),
                ),
            ],
            labels: vec![
                ("com.docker.compose.project".into(), "oxide-stack".into()),
                ("com.docker.compose.service".into(), "api".into()),
                ("org.opencontainers.image.version".into(), "1.4.2".into()),
            ],
        }));

        // 2. REST API Client showcase collection + active POST request & 200 OK JSON response
        let req_deploy = rest_client::HttpRequest {
            id: "demo-deploy".into(),
            name: "Deploy Container Stack".into(),
            method: rest_client::HttpMethod::Post,
            url: "https://api.oxicode.dev/v1/stacks/oxide-stack/deploy".into(),
            params: vec![
                rest_client::KeyVal::new("dry_run", "false"),
                rest_client::KeyVal::new("", ""),
            ],
            headers: vec![
                rest_client::KeyVal::new("Accept", "application/json"),
                rest_client::KeyVal::new("Content-Type", "application/json"),
                rest_client::KeyVal::new("X-Workspace", "oxicode"),
                rest_client::KeyVal::new("", ""),
            ],
            auth_kind: rest_client::AuthKind::Bearer,
            auth_token: "ox_live_9f2a8c41e0d7b63a".into(),
            auth_user: String::new(),
            auth_pass: String::new(),
            auth_header: "X-API-Key".into(),
            body_kind: rest_client::BodyKind::Json,
            body: "{\n  \"stack\": \"oxide-stack\",\n  \"services\": [\"oxide-api\", \"postgres-primary\", \"redis-cache\"],\n  \"rolling_update\": true,\n  \"healthcheck_timeout_ms\": 5000\n}".into(),
            follow_redirects: true,
        };
        let req_list = rest_client::HttpRequest {
            id: "demo-ext-list".into(),
            name: "List Workspace Extensions".into(),
            method: rest_client::HttpMethod::Get,
            url: "https://api.oxicode.dev/v1/extensions?enabled=true".into(),
            ..Default::default()
        };
        let req_theme = rest_client::HttpRequest {
            id: "demo-theme".into(),
            name: "Update Theme Config".into(),
            method: rest_client::HttpMethod::Patch,
            url: "https://api.oxicode.dev/v1/settings/theme".into(),
            body_kind: rest_client::BodyKind::Json,
            body: "{\"layout\": \"horizon\", \"accent\": \"#f97316\"}".into(),
            ..Default::default()
        };
        let req_revoke = rest_client::HttpRequest {
            id: "demo-revoke".into(),
            name: "Revoke Preview Token".into(),
            method: rest_client::HttpMethod::Delete,
            url: "https://api.oxicode.dev/v1/tokens/tok_8f91a".into(),
            ..Default::default()
        };

        let resp_body = serde_json::json!({
            "deployment_id": "dep_01JF9X4K2M8N",
            "stack": "oxide-stack",
            "status": "healthy",
            "duration_ms": 42,
            "services": [
                { "name": "oxide-api", "image": "oxicode/api-gateway:1.4.2", "port": 8080, "ready": true },
                { "name": "postgres-primary", "image": "postgres:16-alpine", "port": 5432, "ready": true },
                { "name": "redis-cache", "image": "redis:7.2-alpine", "port": 6379, "ready": true }
            ],
            "native_runtime": "pure-rust"
        });
        let resp_pretty = serde_json::to_string_pretty(&resp_body).unwrap_or_default();
        let resp_raw = resp_body.to_string();
        let resp_len = resp_pretty.len() as u64;

        self.rest.saved = vec![
            req_deploy.clone(),
            req_list.clone(),
            req_theme.clone(),
            req_revoke,
        ];
        self.rest.active = req_deploy.clone();
        self.rest.req_tab = rest_client::ReqTab::Body;
        self.rest.resp_tab = rest_client::RespTab::Pretty;
        self.rest.history = vec![
            rest_client::HistoryEntry {
                request: req_deploy,
                status_code: 200,
                elapsed_ms: 42,
                timestamp: now_unix - 35,
            },
            rest_client::HistoryEntry {
                request: req_list,
                status_code: 200,
                elapsed_ms: 14,
                timestamp: now_unix - 180,
            },
            rest_client::HistoryEntry {
                request: req_theme,
                status_code: 204,
                elapsed_ms: 19,
                timestamp: now_unix - 620,
            },
        ];
        self.rest.response = Some(Ok(rest_client::HttpResponse {
            status_code: 200,
            status_line: "HTTP/2 200 OK".into(),
            elapsed_ms: 42,
            size_bytes: resp_len,
            headers: vec![
                (
                    "content-type".into(),
                    "application/json; charset=utf-8".into(),
                ),
                ("x-request-id".into(), "req_9a82f1c0".into()),
                ("x-ratelimit-remaining".into(), "4982".into()),
                ("cache-control".into(), "no-store".into()),
            ],
            body_raw: resp_raw,
            body_pretty: resp_pretty,
            is_json: true,
        }));

        // 3. SQLite Explorer showcase schema + executed query data grid
        let demo_db = root.join("data/oxicode_dev.sqlite3");
        self.sqlite.mark_demo_scanned(root.to_path_buf());
        self.sqlite.pinned_dbs = vec![demo_db.clone()];
        self.sqlite.active_db = Some(demo_db.clone());
        self.sqlite
            .expanded_tables
            .insert((demo_db.clone(), "deployments".into()));
        self.sqlite.schemas.insert(
            demo_db,
            Ok(sqlite::DbSchema {
                tables: vec![
                    sqlite::TableInfo {
                        name: "deployments".into(),
                        kind: "table".into(),
                        sql: "CREATE TABLE deployments (\n  id INTEGER PRIMARY KEY,\n  service TEXT NOT NULL,\n  image TEXT NOT NULL,\n  status TEXT NOT NULL,\n  cpu_pct REAL,\n  latency_ms INTEGER\n);".into(),
                        row_count: Some(128),
                        columns: vec![
                            sqlite::ColumnInfo { name: "id".into(), col_type: "INTEGER".into(), not_null: true, is_pk: true },
                            sqlite::ColumnInfo { name: "service".into(), col_type: "TEXT".into(), not_null: true, is_pk: false },
                            sqlite::ColumnInfo { name: "image".into(), col_type: "TEXT".into(), not_null: true, is_pk: false },
                            sqlite::ColumnInfo { name: "status".into(), col_type: "TEXT".into(), not_null: true, is_pk: false },
                            sqlite::ColumnInfo { name: "cpu_pct".into(), col_type: "REAL".into(), not_null: false, is_pk: false },
                            sqlite::ColumnInfo { name: "latency_ms".into(), col_type: "INTEGER".into(), not_null: false, is_pk: false },
                        ],
                    },
                    sqlite::TableInfo {
                        name: "extensions".into(),
                        kind: "table".into(),
                        sql: "CREATE TABLE extensions (id INTEGER PRIMARY KEY, slug TEXT NOT NULL, category TEXT NOT NULL, enabled INTEGER NOT NULL);".into(),
                        row_count: Some(7),
                        columns: vec![
                            sqlite::ColumnInfo { name: "id".into(), col_type: "INTEGER".into(), not_null: true, is_pk: true },
                            sqlite::ColumnInfo { name: "slug".into(), col_type: "TEXT".into(), not_null: true, is_pk: false },
                            sqlite::ColumnInfo { name: "category".into(), col_type: "TEXT".into(), not_null: true, is_pk: false },
                            sqlite::ColumnInfo { name: "enabled".into(), col_type: "INTEGER".into(), not_null: true, is_pk: false },
                        ],
                    },
                    sqlite::TableInfo {
                        name: "bookmarks".into(),
                        kind: "table".into(),
                        sql: "CREATE TABLE bookmarks (id INTEGER PRIMARY KEY, file_path TEXT NOT NULL, line_no INTEGER NOT NULL, label TEXT);".into(),
                        row_count: Some(14),
                        columns: vec![
                            sqlite::ColumnInfo { name: "id".into(), col_type: "INTEGER".into(), not_null: true, is_pk: true },
                            sqlite::ColumnInfo { name: "file_path".into(), col_type: "TEXT".into(), not_null: true, is_pk: false },
                            sqlite::ColumnInfo { name: "line_no".into(), col_type: "INTEGER".into(), not_null: true, is_pk: false },
                            sqlite::ColumnInfo { name: "label".into(), col_type: "TEXT".into(), not_null: false, is_pk: false },
                        ],
                    },
                    sqlite::TableInfo {
                        name: "v_active_services".into(),
                        kind: "view".into(),
                        sql: "CREATE VIEW v_active_services AS SELECT service, status, latency_ms FROM deployments WHERE status = 'healthy';".into(),
                        row_count: Some(5),
                        columns: vec![
                            sqlite::ColumnInfo { name: "service".into(), col_type: "TEXT".into(), not_null: false, is_pk: false },
                            sqlite::ColumnInfo { name: "status".into(), col_type: "TEXT".into(), not_null: false, is_pk: false },
                            sqlite::ColumnInfo { name: "latency_ms".into(), col_type: "INTEGER".into(), not_null: false, is_pk: false },
                        ],
                    },
                ],
                indexes: vec![
                    ("idx_deployments_service".into(), "deployments".into()),
                    ("idx_extensions_slug".into(), "extensions".into()),
                    ("idx_bookmarks_file".into(), "bookmarks".into()),
                ],
            }),
        );
        self.sqlite.sql_input = "SELECT id, service, image, status, cpu_pct, latency_ms\nFROM deployments\nWHERE status != 'archived'\nORDER BY latency_ms ASC\nLIMIT 25;".into();
        self.sqlite.query_history = vec![
            self.sqlite.sql_input.clone(),
            "SELECT slug, category, enabled FROM extensions ORDER BY id;".into(),
        ];
        self.sqlite.query_result = Some(Ok(sqlite::QueryResult {
            columns: vec![
                "id".into(),
                "service".into(),
                "image".into(),
                "status".into(),
                "cpu_pct".into(),
                "latency_ms".into(),
            ],
            rows: vec![
                vec![
                    Some("101".into()),
                    Some("redis-cache".into()),
                    Some("redis:7.2-alpine".into()),
                    Some("healthy".into()),
                    Some("0.3".into()),
                    Some("2".into()),
                ],
                vec![
                    Some("102".into()),
                    Some("postgres-primary".into()),
                    Some("postgres:16-alpine".into()),
                    Some("healthy".into()),
                    Some("0.8".into()),
                    Some("6".into()),
                ],
                vec![
                    Some("103".into()),
                    Some("oxide-api".into()),
                    Some("oxicode/api-gateway:1.4.2".into()),
                    Some("healthy".into()),
                    Some("2.4".into()),
                    Some("14".into()),
                ],
                vec![
                    Some("104".into()),
                    Some("search-indexer".into()),
                    Some("oxicode/indexer:0.9.1".into()),
                    Some("healthy".into()),
                    Some("1.9".into()),
                    Some("21".into()),
                ],
                vec![
                    Some("105".into()),
                    Some("edge-proxy".into()),
                    Some("nginx:1.27-alpine".into()),
                    Some("healthy".into()),
                    Some("0.4".into()),
                    Some("28".into()),
                ],
                vec![
                    Some("106".into()),
                    Some("worker-jobs".into()),
                    Some("oxicode/worker:1.4.2".into()),
                    Some("exited".into()),
                    None,
                    None,
                ],
            ],
            elapsed_ms: 3,
            message: None,
        }));

        // 4. Tasks (real Cargo discovery) & Local Listening Ports showcase
        self.tasks.scan_tasks(root, true);
        self.tasks.last_ports_refresh = Some(Instant::now());
        self.tasks.ports_error = None;
        self.tasks.ports = vec![
            tasks_ports::ListeningPort {
                port: 3000,
                addr: "127.0.0.1".into(),
                process: "vite-dev".into(),
                pid: Some(41820),
            },
            tasks_ports::ListeningPort {
                port: 5432,
                addr: "0.0.0.0".into(),
                process: "postgres".into(),
                pid: Some(12408),
            },
            tasks_ports::ListeningPort {
                port: 6379,
                addr: "127.0.0.1".into(),
                process: "redis-server".into(),
                pid: Some(12611),
            },
            tasks_ports::ListeningPort {
                port: 8080,
                addr: "0.0.0.0".into(),
                process: "oxide-api".into(),
                pid: Some(39204),
            },
            tasks_ports::ListeningPort {
                port: 9229,
                addr: "127.0.0.1".into(),
                process: "rust-analyzer".into(),
                pid: Some(40119),
            },
        ];

        // 5. TODO Tree & Bookmarks showcase
        self.todos.seed_demo_items(
            root.to_path_buf(),
            vec![
                todo_bookmarks::TodoItem {
                    path: root.join("src/ext/docker.rs"),
                    rel: "src/ext/docker.rs".into(),
                    line: 976,
                    col: 8,
                    tag: "TODO".into(),
                    text: "Support live streaming log follow toggle for high-volume containers"
                        .into(),
                },
                todo_bookmarks::TodoItem {
                    path: root.join("src/ext/gitlens.rs"),
                    rel: "src/ext/gitlens.rs".into(),
                    line: 394,
                    col: 8,
                    tag: "OPTIMIZE".into(),
                    text: "Cache parsed blame hunks across tab switches for large files".into(),
                },
                todo_bookmarks::TodoItem {
                    path: root.join("src/ext/rest_client.rs"),
                    rel: "src/ext/rest_client.rs".into(),
                    line: 412,
                    col: 8,
                    tag: "FIXME".into(),
                    text: "Preserve multipart boundary headers when exporting to cURL".into(),
                },
                todo_bookmarks::TodoItem {
                    path: root.join("src/ext/sqlite.rs"),
                    rel: "src/ext/sqlite.rs".into(),
                    line: 183,
                    col: 8,
                    tag: "NOTE".into(),
                    text: "Falls back automatically to python3 stdlib sqlite3 when CLI is absent"
                        .into(),
                },
                todo_bookmarks::TodoItem {
                    path: root.join("src/ui_editor.rs"),
                    rel: "src/ui_editor.rs".into(),
                    line: 540,
                    col: 8,
                    tag: "BUG".into(),
                    text: "Keep inline Error Lens pill clipped cleanly on soft-wrapped lines"
                        .into(),
                },
            ],
        );
        self.todos.bookmarks = vec![
            todo_bookmarks::Bookmark {
                path: root.join("src/main.rs"),
                line: 16,
                label: "Extensions entrypoint".into(),
                preview: "mod ext;".into(),
            },
            todo_bookmarks::Bookmark {
                path: root.join("src/main.rs"),
                line: 46,
                label: "CLI startup".into(),
                preview: "fn main() -> eframe::Result<()> {".into(),
            },
            todo_bookmarks::Bookmark {
                path: root.join("src/ext/mod.rs"),
                line: 30,
                label: "Extension registry".into(),
                preview: "pub enum ExtensionId {".into(),
            },
        ];
    }
}

/// Dispatch the center-canvas workbench view when `app.ext.active_workbench` is `Some`.
pub fn show_active_workbench(app: &mut OxideApp, ui: &mut egui::Ui) {
    let Some(view) = app.ext.active_workbench else {
        return;
    };
    match view {
        WorkbenchView::GitLensCompare => gitlens::show_compare_workbench(app, ui),
        WorkbenchView::DockerLogs => docker::show_logs_workbench(app, ui),
        WorkbenchView::DockerInspect => docker::show_inspect_workbench(app, ui),
        WorkbenchView::RestClient => rest_client::show_workbench(app, ui),
        WorkbenchView::Sqlite => sqlite::show_workbench(app, ui),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_toggles_and_persists_settings() {
        let mut hub = ExtensionHub::new(egui::Context::default());
        assert!(hub.is_enabled(ExtensionId::GitLens));
        assert!(hub.is_enabled(ExtensionId::Docker));
        assert_eq!(hub.enabled_sidebar().len(), 6);

        hub.active_workbench = Some(WorkbenchView::DockerLogs);
        hub.set_enabled(ExtensionId::Docker, false);
        assert!(!hub.is_enabled(ExtensionId::Docker));
        assert!(hub.active_workbench.is_none());
        assert_eq!(hub.enabled_sidebar().len(), 5);

        let snap = hub.snapshot_settings();
        let json = serde_json::to_string(&snap).unwrap();
        let back: ExtensionsSettings = serde_json::from_str(&json).unwrap();
        let mut hub2 = ExtensionHub::new(egui::Context::default());
        hub2.apply_settings(back);
        assert!(!hub2.is_enabled(ExtensionId::Docker));
        assert!(hub2.is_enabled(ExtensionId::GitLens));
    }

    #[test]
    fn all_extension_views_and_workbenches_render_across_layouts() {
        let ctx = egui::Context::default();
        let mut app = OxideApp::empty(&ctx);
        app.ext.seed_demo(&std::path::PathBuf::from("."));
        app.bottom_tab = crate::app::BottomTab::Problems;
        crate::theme::apply(&ctx, &app.theme, app.font_size, false);

        let activities = [
            Activity::Extensions,
            Activity::GitLens,
            Activity::Docker,
            Activity::RestClient,
            Activity::Todos,
            Activity::Tasks,
            Activity::Database,
        ];
        let layouts = [
            crate::studio::UiLayout::Horizon,
            crate::studio::UiLayout::Studio,
            crate::studio::UiLayout::Classic,
        ];

        for layout in layouts {
            app.layout = layout;
            app.sidebar_open = true;
            for act in activities {
                app.activity = act;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1360.0, 840.0),
                    )),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    crate::ui_sidebar::show(&mut app, ctx);
                    crate::ui_editor::show(&mut app, ctx);
                });
            }
        }

        for wb in [
            WorkbenchView::GitLensCompare,
            WorkbenchView::DockerLogs,
            WorkbenchView::DockerInspect,
            WorkbenchView::RestClient,
            WorkbenchView::Sqlite,
        ] {
            app.layout = crate::studio::UiLayout::Horizon;
            app.ext.active_workbench = Some(wb);
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1360.0, 840.0),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                crate::ui_editor::show(&mut app, ctx);
            });
        }
    }

    #[test]
    fn lazy_worker_spawns_only_on_first_send() {
        let ctx = egui::Context::default();
        let mut worker: LazyWorker<u32, u32> = LazyWorker::new("test-lazy", ctx, |n| n * 2);
        assert!(worker.tx.is_none());
        assert!(worker.rx.is_none());
        assert!(worker.try_recv().is_none());

        worker.send(21);
        assert!(worker.tx.is_some());
        assert!(worker.rx.is_some());

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut got = None;
        while std::time::Instant::now() < deadline {
            if let Some(v) = worker.try_recv() {
                got = Some(v);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(got, Some(42));
    }
}
