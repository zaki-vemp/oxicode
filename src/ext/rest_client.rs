//! REST / API Client built-in extension (Thunder Client / REST Client style):
//! - Visual HTTP request builder (GET/POST/PUT/PATCH/DELETE/HEAD/OPTIONS, query params,
//!   headers, Bearer/Basic/API-Key auth, JSON/raw/form body with JSON prettify).
//! - Async execution via `curl` through `process::capture` (argv-only, bounded output & timeout).
//! - Formatted response viewer (status badge, latency, payload size, Pretty JSON / Raw / Headers).
//! - Saved request collections (persisted), request history, `.http`/`.rest` file parser, and Copy as cURL.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32, FontId, Margin, Ui, Vec2};
use serde::{Deserialize, Serialize};

use crate::app::OxideApp;
use crate::ext::ui_shared::{
    badge_pill, card_border, card_fill, card_frame, empty_state, filter_chip, format_bytes,
    hairline, icon_btn, pill_button, rel_time, search_input, segmented_tabs, truncate_str,
    workbench_header,
};
use crate::icons::ci;
use crate::process::{self, Limits};
use crate::theme::Theme;

const CURL_LIMITS: Limits = Limits {
    timeout: Duration::from_secs(30),
    stdout: 4 * 1024 * 1024,
    stderr: 256 * 1024,
};

const META_SENTINEL: &str = "\n__OXIDE_CURL_META__";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum HttpMethod {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
}

impl HttpMethod {
    pub const ALL: [Self; 7] = [
        Self::Get,
        Self::Post,
        Self::Put,
        Self::Patch,
        Self::Delete,
        Self::Head,
        Self::Options,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
            Self::Options => "OPTIONS",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "GET" => Some(Self::Get),
            "POST" => Some(Self::Post),
            "PUT" => Some(Self::Put),
            "PATCH" => Some(Self::Patch),
            "DELETE" => Some(Self::Delete),
            "HEAD" => Some(Self::Head),
            "OPTIONS" => Some(Self::Options),
            _ => None,
        }
    }

    pub fn color(self, theme: &Theme) -> Color32 {
        match self {
            Self::Get => theme.git_added,
            Self::Post => Color32::from_rgb(0xea, 0xb3, 0x08),
            Self::Put => theme.accent,
            Self::Patch => Color32::from_rgb(0xa8, 0x55, 0xf7),
            Self::Delete => theme.error,
            Self::Head | Self::Options => theme.dim,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyVal {
    pub enabled: bool,
    pub key: String,
    pub value: String,
}

impl KeyVal {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            enabled: true,
            key: key.into(),
            value: value.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AuthKind {
    #[default]
    None,
    Bearer,
    Basic,
    ApiKey,
}

impl AuthKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Bearer => "Bearer",
            Self::Basic => "Basic",
            Self::ApiKey => "API Key",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BodyKind {
    #[default]
    None,
    Json,
    Raw,
    Form,
}

impl BodyKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Json => "JSON",
            Self::Raw => "Raw",
            Self::Form => "Form",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HttpRequest {
    pub id: String,
    pub name: String,
    pub method: HttpMethod,
    pub url: String,
    pub params: Vec<KeyVal>,
    pub headers: Vec<KeyVal>,
    pub auth_kind: AuthKind,
    pub auth_token: String,
    pub auth_user: String,
    pub auth_pass: String,
    pub auth_header: String,
    pub body_kind: BodyKind,
    pub body: String,
    pub follow_redirects: bool,
}

impl Default for HttpRequest {
    fn default() -> Self {
        Self {
            id: next_id(),
            name: "New Request".to_string(),
            method: HttpMethod::Get,
            url: "https://httpbin.org/get".to_string(),
            params: vec![KeyVal::new("", "")],
            headers: vec![
                KeyVal::new("Accept", "application/json"),
                KeyVal::new("", ""),
            ],
            auth_kind: AuthKind::None,
            auth_token: String::new(),
            auth_user: String::new(),
            auth_pass: String::new(),
            auth_header: "X-API-Key".to_string(),
            body_kind: BodyKind::None,
            body: String::new(),
            follow_redirects: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status_code: u16,
    pub status_line: String,
    pub elapsed_ms: u64,
    pub size_bytes: u64,
    pub headers: Vec<(String, String)>,
    pub body_raw: String,
    pub body_pretty: String,
    pub is_json: bool,
}

#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub request: HttpRequest,
    pub status_code: u16,
    pub elapsed_ms: u64,
    pub timestamp: i64,
}

#[derive(Clone, Debug)]
pub struct DotHttpItem {
    pub file: PathBuf,
    pub request: HttpRequest,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarTab {
    #[default]
    Saved,
    History,
    HttpFiles,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ReqTab {
    #[default]
    Params,
    Headers,
    Auth,
    Body,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum RespTab {
    #[default]
    Pretty,
    Raw,
    Headers,
}

fn next_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("req-{nanos}")
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub struct RestClientState {
    pub sidebar_tab: SidebarTab,
    pub sidebar_filter: String,
    pub req_tab: ReqTab,
    pub resp_tab: RespTab,

    pub active: HttpRequest,
    pub saved: Vec<HttpRequest>,
    pub history: Vec<HistoryEntry>,
    pub dot_http: Vec<DotHttpItem>,
    dot_http_scanned_for: Option<PathBuf>,

    pub response: Option<Result<HttpResponse, String>>,
    pub sending: bool,
    worker: crate::ext::LazyWorker<HttpRequest, (HttpRequest, Result<HttpResponse, String>)>,
}

fn handle_rest_req(req: HttpRequest) -> (HttpRequest, Result<HttpResponse, String>) {
    let res = execute_curl(&req);
    (req, res)
}

impl RestClientState {
    pub fn new(ctx: egui::Context) -> Self {
        let worker = crate::ext::LazyWorker::new("oxide-ext-rest", ctx, handle_rest_req);
        Self {
            sidebar_tab: SidebarTab::Saved,
            sidebar_filter: String::new(),
            req_tab: ReqTab::Params,
            resp_tab: RespTab::Pretty,
            active: HttpRequest::default(),
            saved: Vec::new(),
            history: Vec::new(),
            dot_http: Vec::new(),
            dot_http_scanned_for: None,
            response: None,
            sending: false,
            worker,
        }
    }

    pub fn poll(&mut self) {
        while let Some((req, res)) = self.worker.try_recv() {
            self.sending = false;
            if let Ok(ref resp) = res {
                self.history.insert(
                    0,
                    HistoryEntry {
                        request: req,
                        status_code: resp.status_code,
                        elapsed_ms: resp.elapsed_ms,
                        timestamp: now_unix(),
                    },
                );
                self.history.truncate(30);
            }
            self.response = Some(res);
        }
    }

    pub fn send_active(&mut self) {
        if self.sending || self.active.url.trim().is_empty() {
            return;
        }
        self.sending = true;
        self.response = None;
        self.worker.send(self.active.clone());
    }

    pub fn save_active(&mut self) {
        let mut copy = self.active.clone();
        if copy.name.trim().is_empty() || copy.name == "New Request" {
            copy.name = default_request_name(&copy);
            self.active.name = copy.name.clone();
        }
        if let Some(slot) = self.saved.iter_mut().find(|r| r.id == copy.id) {
            *slot = copy;
        } else {
            self.saved.insert(0, copy);
        }
    }

    pub fn scan_dot_http(&mut self, root: &Path, force: bool) {
        if !force && self.dot_http_scanned_for.as_deref() == Some(root) {
            return;
        }
        self.dot_http_scanned_for = Some(root.to_path_buf());
        self.dot_http = discover_dot_http_files(root);
    }
}

fn default_request_name(req: &HttpRequest) -> String {
    let trimmed = req
        .url
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    let short = truncate_str(trimmed, 28);
    if short.is_empty() {
        format!("{} Request", req.method.as_str())
    } else {
        short
    }
}

/// Build the effective request URL including enabled query parameters.
pub fn build_url(req: &HttpRequest) -> String {
    let base = req.url.trim();
    let pairs: Vec<String> = req
        .params
        .iter()
        .filter(|p| p.enabled && !p.key.trim().is_empty())
        .map(|p| {
            format!(
                "{}={}",
                url_encode_component(p.key.trim()),
                url_encode_component(p.value.trim())
            )
        })
        .collect();
    if pairs.is_empty() {
        base.to_string()
    } else if base.contains('?') {
        format!("{base}&{}", pairs.join("&"))
    } else {
        format!("{base}?{}", pairs.join("&"))
    }
}

fn url_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Build a copyable shell-safe `curl` command string for the request.
pub fn to_curl_command(req: &HttpRequest) -> String {
    let mut parts = vec![
        "curl".to_string(),
        "-X".to_string(),
        req.method.as_str().to_string(),
    ];
    if req.follow_redirects {
        parts.push("-L".into());
    }
    let url = build_url(req);
    parts.push(shell_quote(&url));
    for h in &req.headers {
        if h.enabled && !h.key.trim().is_empty() {
            parts.push("-H".into());
            parts.push(shell_quote(&format!(
                "{}: {}",
                h.key.trim(),
                h.value.trim()
            )));
        }
    }
    match req.auth_kind {
        AuthKind::None => {}
        AuthKind::Bearer if !req.auth_token.trim().is_empty() => {
            parts.push("-H".into());
            parts.push(shell_quote(&format!(
                "Authorization: Bearer {}",
                req.auth_token.trim()
            )));
        }
        AuthKind::Basic if !req.auth_user.is_empty() => {
            parts.push("-u".into());
            parts.push(shell_quote(&format!("{}:{}", req.auth_user, req.auth_pass)));
        }
        AuthKind::ApiKey if !req.auth_header.trim().is_empty() && !req.auth_token.is_empty() => {
            parts.push("-H".into());
            parts.push(shell_quote(&format!(
                "{}: {}",
                req.auth_header.trim(),
                req.auth_token
            )));
        }
        _ => {}
    }
    if req.body_kind != BodyKind::None && !req.body.is_empty() {
        if req.body_kind == BodyKind::Json
            && !req
                .headers
                .iter()
                .any(|h| h.enabled && h.key.eq_ignore_ascii_case("content-type"))
        {
            parts.push("-H".into());
            parts.push(shell_quote("Content-Type: application/json"));
        }
        parts.push("--data-raw".into());
        parts.push(shell_quote(&req.body));
    }
    parts.join(" ")
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn execute_curl(req: &HttpRequest) -> Result<HttpResponse, String> {
    let url = build_url(req);
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("URL must begin with http:// or https://".to_string());
    }
    let mut cmd = Command::new("curl");
    cmd.args(["-sS", "-i", "-X", req.method.as_str()]);
    if req.follow_redirects {
        cmd.arg("-L");
    }
    cmd.args(["--max-time", "28"]);
    let mut has_ct = false;
    for h in &req.headers {
        if h.enabled && !h.key.trim().is_empty() {
            if h.key.eq_ignore_ascii_case("content-type") {
                has_ct = true;
            }
            cmd.arg("-H")
                .arg(format!("{}: {}", h.key.trim(), h.value.trim()));
        }
    }
    match req.auth_kind {
        AuthKind::None => {}
        AuthKind::Bearer if !req.auth_token.trim().is_empty() => {
            cmd.arg("-H")
                .arg(format!("Authorization: Bearer {}", req.auth_token.trim()));
        }
        AuthKind::Basic if !req.auth_user.is_empty() => {
            cmd.arg("-u")
                .arg(format!("{}:{}", req.auth_user, req.auth_pass));
        }
        AuthKind::ApiKey if !req.auth_header.trim().is_empty() && !req.auth_token.is_empty() => {
            cmd.arg("-H")
                .arg(format!("{}: {}", req.auth_header.trim(), req.auth_token));
        }
        _ => {}
    }
    if req.body_kind != BodyKind::None && !req.body.is_empty() {
        if !has_ct {
            match req.body_kind {
                BodyKind::Json => {
                    cmd.args(["-H", "Content-Type: application/json"]);
                }
                BodyKind::Form => {
                    cmd.args(["-H", "Content-Type: application/x-www-form-urlencoded"]);
                }
                _ => {}
            }
        }
        cmd.arg("--data-raw").arg(&req.body);
    }
    cmd.arg("-w")
        .arg(format!(
            "{META_SENTINEL}%{{http_code}}\t%{{time_total}}\t%{{size_download}}"
        ))
        .arg("--")
        .arg(&url);

    let out = process::capture(&mut cmd, CURL_LIMITS)
        .map_err(|e| format!("Failed to invoke curl: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("curl exited with {}", out.status)
        } else {
            err
        });
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    parse_curl_output(&raw)
}

pub fn parse_curl_output(raw: &str) -> Result<HttpResponse, String> {
    let (payload, meta_str) = raw
        .rsplit_once(META_SENTINEL)
        .ok_or_else(|| "Unexpected curl response framing".to_string())?;
    let meta: Vec<&str> = meta_str.trim().split('\t').collect();
    let status_code: u16 = meta.first().and_then(|s| s.parse().ok()).unwrap_or(0);
    let elapsed_secs: f64 = meta.get(1).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let size_bytes: u64 = meta.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);

    // Strip intermediate redirect / 100-Continue header blocks so we show the final response.
    let mut rest = payload;
    let mut final_header_block = "";
    while let Some((hdr, after)) = split_header_body(rest) {
        if hdr.starts_with("HTTP/") {
            final_header_block = hdr;
            rest = after;
            // If `after` starts with another HTTP/ response (e.g. redirect), keep peeling.
            if !after.starts_with("HTTP/") {
                break;
            }
        } else {
            break;
        }
    }

    let mut status_line = format!("HTTP {status_code}");
    let mut headers = Vec::new();
    for (idx, line) in final_header_block.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if idx == 0 {
            if !line.is_empty() {
                status_line = line.to_string();
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }

    let body_raw = rest.to_string();
    let (body_pretty, is_json) = match serde_json::from_str::<serde_json::Value>(&body_raw) {
        Ok(val) => (
            serde_json::to_string_pretty(&val).unwrap_or_else(|_| body_raw.clone()),
            true,
        ),
        Err(_) => (body_raw.clone(), false),
    };

    Ok(HttpResponse {
        status_code,
        status_line,
        elapsed_ms: (elapsed_secs * 1000.0).round() as u64,
        size_bytes: if size_bytes > 0 {
            size_bytes
        } else {
            body_raw.len() as u64
        },
        headers,
        body_raw,
        body_pretty,
        is_json,
    })
}

fn split_header_body(s: &str) -> Option<(&str, &str)> {
    if let Some(i) = s.find("\r\n\r\n") {
        Some((&s[..i], &s[i + 4..]))
    } else if let Some(i) = s.find("\n\n") {
        Some((&s[..i], &s[i + 2..]))
    } else {
        None
    }
}

/// Parse standard VS Code REST Client `.http` / `.rest` files into `HttpRequest`s.
pub fn parse_dot_http(text: &str, file: &Path) -> Vec<DotHttpItem> {
    let mut out = Vec::new();
    for block in text.split("###") {
        let lines = block.lines();
        let mut title = String::new();
        let mut method_url: Option<(HttpMethod, String)> = None;
        let mut headers = Vec::new();
        let mut body_lines = Vec::new();
        let mut in_body = false;

        let mut first_line = true;
        for raw_line in lines {
            let trimmed = raw_line.trim();
            if first_line {
                first_line = false;
                if !trimmed.is_empty()
                    && !trimmed.starts_with("http://")
                    && !trimmed.starts_with("https://")
                    && trimmed
                        .split_whitespace()
                        .next()
                        .and_then(HttpMethod::parse)
                        .is_none()
                {
                    title = trimmed
                        .trim_start_matches('#')
                        .trim_start_matches("//")
                        .trim()
                        .to_string();
                    continue;
                }
            }
            if method_url.is_none() {
                if trimmed.is_empty() {
                    continue;
                }
                if let Some(comment) = trimmed
                    .strip_prefix('#')
                    .or_else(|| trimmed.strip_prefix("//"))
                {
                    if title.is_empty() {
                        title = comment.trim().to_string();
                    }
                    continue;
                }
                let mut parts = trimmed.split_whitespace();
                if let (Some(m), Some(u)) = (parts.next(), parts.next()) {
                    if let Some(method) = HttpMethod::parse(m) {
                        method_url = Some((method, u.to_string()));
                        continue;
                    }
                }
                // Bare URL defaults to GET
                if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                    method_url = Some((HttpMethod::Get, trimmed.to_string()));
                    continue;
                }
            } else if !in_body {
                if trimmed.is_empty() {
                    in_body = true;
                    continue;
                }
                if trimmed.starts_with('#') || trimmed.starts_with("//") {
                    continue;
                }
                if let Some((k, v)) = raw_line.split_once(':') {
                    headers.push(KeyVal::new(k.trim(), v.trim()));
                }
            } else {
                body_lines.push(raw_line);
            }
        }

        if let Some((method, url)) = method_url {
            let body = body_lines.join("\n").trim().to_string();
            let body_kind = if body.is_empty() {
                BodyKind::None
            } else if body.starts_with('{') || body.starts_with('[') {
                BodyKind::Json
            } else {
                BodyKind::Raw
            };
            headers.push(KeyVal::new("", ""));
            let mut req = HttpRequest {
                id: next_id(),
                name: if title.is_empty() {
                    format!("{} {}", method.as_str(), truncate_str(&url, 26))
                } else {
                    title
                },
                method,
                url,
                params: vec![KeyVal::new("", "")],
                headers,
                body_kind,
                body,
                ..Default::default()
            };
            if req.name.is_empty() {
                req.name = default_request_name(&req);
            }
            out.push(DotHttpItem {
                file: file.to_path_buf(),
                request: req,
            });
        }
    }
    out
}

fn discover_dot_http_files(root: &Path) -> Vec<DotHttpItem> {
    let mut items = Vec::new();
    let walker = ignore::WalkBuilder::new(root).max_depth(Some(5)).build();
    for entry in walker.flatten().take(400) {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if ext == "http" || ext == "rest" {
            if let Ok(text) = std::fs::read_to_string(p) {
                items.extend(parse_dot_http(&text, p));
            }
        }
    }
    items
}

fn status_color(code: u16, theme: &Theme) -> Color32 {
    match code {
        200..=299 => theme.git_added,
        300..=399 => theme.accent,
        400..=499 => theme.warning,
        _ => theme.error,
    }
}

// ---------- Sidebar UI ----------

pub fn show_sidebar(app: &mut OxideApp, ui: &mut Ui) {
    let theme = app.theme.clone();
    if let Some(root) = app.workspace.as_ref().map(|w| w.root.clone()) {
        app.ext.rest.scan_dot_http(&root, false);
    }

    egui::Frame::NONE
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 7.0);

            ui.horizontal(|ui| {
                crate::icons::codicon(
                    ui.painter(),
                    ui.cursor().left_top() + Vec2::new(8.0, 9.0),
                    ci::GLOBE,
                    15.0,
                    theme.accent,
                );
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new("REST CLIENT")
                        .strong()
                        .size(11.5)
                        .color(theme.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_btn(ui, &theme, ci::OPEN_PREVIEW, "Open API Workbench in center canvas", Some(theme.accent))
                        .clicked()
                    {
                        app.ext.active_workbench = Some(crate::ext::WorkbenchView::RestClient);
                    }
                    if icon_btn(ui, &theme, ci::ADD, "New HTTP Request", None).clicked() {
                        app.ext.rest.active = HttpRequest::default();
                        app.ext.rest.response = None;
                        app.ext.active_workbench = Some(crate::ext::WorkbenchView::RestClient);
                    }
                });
            });

            if pill_button(ui, &theme, "New Request", Some(ci::ROCKET), true, true)
                .on_hover_text("Create a fresh HTTP request in the API Workbench")
                .clicked()
            {
                app.ext.rest.active = HttpRequest::default();
                app.ext.rest.response = None;
                app.ext.active_workbench = Some(crate::ext::WorkbenchView::RestClient);
            }

            let w = ui.available_width();
            search_input(
                ui,
                &theme,
                "rest-sidebar-filter",
                &mut app.ext.rest.sidebar_filter,
                "Filter requests…",
                Some(ci::SEARCH),
                w,
            );

            let mut tab = app.ext.rest.sidebar_tab;
            let saved_n = app.ext.rest.saved.len();
            let hist_n = app.ext.rest.history.len();
            let http_n = app.ext.rest.dot_http.len();
            segmented_tabs(
                ui,
                &theme,
                "rest-sb-tabs",
                &[
                    (SidebarTab::Saved, "Saved", Some(saved_n)),
                    (SidebarTab::History, "History", Some(hist_n)),
                    (SidebarTab::HttpFiles, ".http", Some(http_n)),
                ],
                &mut tab,
            );
            app.ext.rest.sidebar_tab = tab;

            hairline(ui, &theme);

            let q = app.ext.rest.sidebar_filter.trim().to_lowercase();
            egui::ScrollArea::vertical()
                .id_salt("rest-sidebar-scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    match tab {
                        SidebarTab::Saved => {
                            let items = app.ext.rest.saved.clone();
                            let mut load: Option<HttpRequest> = None;
                            let mut delete_id: Option<String> = None;
                            for r in items.iter().filter(|r| {
                                q.is_empty()
                                    || r.name.to_lowercase().contains(&q)
                                    || r.url.to_lowercase().contains(&q)
                            }) {
                                egui::Frame::NONE
                                    .fill(card_fill(&theme))
                                    .stroke(egui::Stroke::new(1.0_f32, card_border(&theme)))
                                    .corner_radius(6.0)
                                    .inner_margin(Margin::symmetric(8, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            badge_pill(
                                                ui,
                                                r.method.as_str(),
                                                r.method.color(&theme),
                                                theme.dark,
                                            );
                                            if ui
                                                .selectable_label(
                                                    app.ext.rest.active.id == r.id,
                                                    egui::RichText::new(truncate_str(&r.name, 20))
                                                        .size(11.5),
                                                )
                                                .clicked()
                                            {
                                                load = Some(r.clone());
                                            }
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if icon_btn(
                                                        ui,
                                                        &theme,
                                                        ci::TRASH,
                                                        "Delete saved request",
                                                        Some(theme.error),
                                                    )
                                                    .clicked()
                                                    {
                                                        delete_id = Some(r.id.clone());
                                                    }
                                                },
                                            );
                                        });
                                        ui.label(
                                            egui::RichText::new(truncate_str(&r.url, 36))
                                                .size(10.0)
                                                .color(theme.dim),
                                        );
                                    });
                            }
                            if let Some(req) = load {
                                app.ext.rest.active = req;
                                app.ext.active_workbench =
                                    Some(crate::ext::WorkbenchView::RestClient);
                            }
                            if let Some(id) = delete_id {
                                app.ext.rest.saved.retain(|r| r.id != id);
                                app.save_config();
                            }
                            if app.ext.rest.saved.is_empty() {
                                empty_state(
                                    ui,
                                    &theme,
                                    ci::ROCKET,
                                    "No Saved Requests",
                                    "Click New Request, test any endpoint, and hit Save to build your collection.",
                                );
                            }
                        }
                        SidebarTab::History => {
                            let items = app.ext.rest.history.clone();
                            let mut load: Option<HttpRequest> = None;
                            for h in items.iter().filter(|h| {
                                q.is_empty() || h.request.url.to_lowercase().contains(&q)
                            }) {
                                egui::Frame::NONE
                                    .fill(card_fill(&theme))
                                    .corner_radius(6.0)
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            badge_pill(
                                                ui,
                                                h.request.method.as_str(),
                                                h.request.method.color(&theme),
                                                theme.dark,
                                            );
                                            badge_pill(
                                                ui,
                                                &h.status_code.to_string(),
                                                status_color(h.status_code, &theme),
                                                theme.dark,
                                            );
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{}ms · {}",
                                                    h.elapsed_ms,
                                                    rel_time(h.timestamp)
                                                ))
                                                .size(10.0)
                                                .color(theme.dim),
                                            );
                                        });
                                        if ui
                                            .selectable_label(
                                                false,
                                                egui::RichText::new(truncate_str(
                                                    &h.request.url,
                                                    34,
                                                ))
                                                .size(11.0),
                                            )
                                            .clicked()
                                        {
                                            load = Some(h.request.clone());
                                        }
                                    });
                            }
                            if let Some(req) = load {
                                app.ext.rest.active = req;
                                app.ext.active_workbench =
                                    Some(crate::ext::WorkbenchView::RestClient);
                            }
                            if app.ext.rest.history.is_empty() {
                                empty_state(
                                    ui,
                                    &theme,
                                    ci::HISTORY,
                                    "No Request History",
                                    "Requests you send appear here with status code and response latency.",
                                );
                            }
                        }
                        SidebarTab::HttpFiles => {
                            if let Some(root) = app.workspace.as_ref().map(|w| w.root.clone()) {
                                if pill_button(
                                    ui,
                                    &theme,
                                    "Rescan .http Files",
                                    Some(ci::REFRESH),
                                    false,
                                    true,
                                )
                                .clicked()
                                {
                                    app.ext.rest.scan_dot_http(&root, true);
                                }
                            }
                            let items = app.ext.rest.dot_http.clone();
                            let mut load: Option<HttpRequest> = None;
                            for item in items.iter().filter(|i| {
                                q.is_empty()
                                    || i.request.name.to_lowercase().contains(&q)
                                    || i.request.url.to_lowercase().contains(&q)
                            }) {
                                egui::Frame::NONE
                                    .fill(card_fill(&theme))
                                    .corner_radius(6.0)
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            badge_pill(
                                                ui,
                                                item.request.method.as_str(),
                                                item.request.method.color(&theme),
                                                theme.dark,
                                            );
                                            if ui
                                                .selectable_label(
                                                    false,
                                                    egui::RichText::new(truncate_str(
                                                        &item.request.name,
                                                        22,
                                                    ))
                                                    .size(11.5),
                                                )
                                                .clicked()
                                            {
                                                load = Some(item.request.clone());
                                            }
                                        });
                                        let fname = item
                                            .file
                                            .file_name()
                                            .map(|n| n.to_string_lossy().into_owned())
                                            .unwrap_or_default();
                                        ui.label(
                                            egui::RichText::new(fname)
                                                .size(10.0)
                                                .color(theme.dim),
                                        );
                                    });
                            }
                            if let Some(req) = load {
                                app.ext.rest.active = req;
                                app.ext.active_workbench =
                                    Some(crate::ext::WorkbenchView::RestClient);
                            }
                            if app.ext.rest.dot_http.is_empty() {
                                empty_state(
                                    ui,
                                    &theme,
                                    ci::FILE_CODE,
                                    "No .http / .rest Files Found",
                                    "Add a requests.http file to your project (VS Code REST Client syntax) and click Rescan.",
                                );
                            }
                        }
                    }
                });
        });
}

// ---------- Center Workbench UI ----------

pub fn show_workbench(app: &mut OxideApp, ui: &mut Ui) {
    let theme = app.theme.clone();
    let title = format!(
        "REST API Client · {}",
        truncate_str(&app.ext.rest.active.name, 36)
    );
    let mut do_save = false;
    let mut do_curl = false;
    if workbench_header(
        ui,
        &theme,
        ci::GLOBE,
        &title,
        "Visual HTTP request builder & response inspector",
        |ui| {
            if pill_button(ui, &theme, "Copy cURL", Some(ci::COPY), false, true).clicked() {
                do_curl = true;
            }
            if pill_button(ui, &theme, "Save", Some(ci::SAVE), false, true).clicked() {
                do_save = true;
            }
        },
    ) {
        app.ext.active_workbench = None;
        return;
    }

    if do_save {
        app.ext.rest.save_active();
        app.save_config();
        app.status(format!("Saved request \"{}\"", app.ext.rest.active.name));
    }
    if do_curl {
        let cmd = to_curl_command(&app.ext.rest.active);
        ui.ctx().copy_text(cmd);
        app.status("Copied cURL command to clipboard".into());
    }

    egui::Frame::NONE
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 10.0);

            // Request name + Redirect toggle
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Name").size(11.5).color(theme.dim));
                search_input(
                    ui,
                    &theme,
                    "rest-req-name",
                    &mut app.ext.rest.active.name,
                    "Request title…",
                    None,
                    220.0,
                );
                ui.checkbox(
                    &mut app.ext.rest.active.follow_redirects,
                    egui::RichText::new("Follow Redirects").size(11.5),
                );
            });

            // Method + URL + Send bar
            let mut fire = false;
            ui.horizontal(|ui| {
                let cur_m = app.ext.rest.active.method;
                egui::ComboBox::from_id_salt("rest-method-combo")
                    .width(92.0)
                    .selected_text(
                        egui::RichText::new(cur_m.as_str())
                            .strong()
                            .color(cur_m.color(&theme)),
                    )
                    .show_ui(ui, |ui| {
                        for m in HttpMethod::ALL {
                            ui.selectable_value(
                                &mut app.ext.rest.active.method,
                                m,
                                egui::RichText::new(m.as_str())
                                    .strong()
                                    .color(m.color(&theme)),
                            );
                        }
                    });

                let url_w = (ui.available_width() - 96.0).max(120.0);
                let uresp = search_input(
                    ui,
                    &theme,
                    "rest-url",
                    &mut app.ext.rest.active.url,
                    "https://api.example.com/v1/resource",
                    Some(ci::LINK),
                    url_w,
                );
                if uresp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    fire = true;
                }
                if app.ext.rest.sending {
                    ui.spinner();
                } else if pill_button(
                    ui,
                    &theme,
                    "Send",
                    Some(ci::SEND),
                    true,
                    !app.ext.rest.active.url.trim().is_empty(),
                )
                .clicked()
                {
                    fire = true;
                }
            });
            if fire {
                app.ext.rest.send_active();
            }

            // Request config tabs (Params / Headers / Auth / Body)
            let p_cnt = app
                .ext
                .rest
                .active
                .params
                .iter()
                .filter(|p| p.enabled && !p.key.trim().is_empty())
                .count();
            let h_cnt = app
                .ext
                .rest
                .active
                .headers
                .iter()
                .filter(|h| h.enabled && !h.key.trim().is_empty())
                .count();
            ui.allocate_ui(Vec2::new(420.0_f32.min(ui.available_width()), 30.0), |ui| {
                let mut rtab = app.ext.rest.req_tab;
                segmented_tabs(
                    ui,
                    &theme,
                    "rest-req-tabs",
                    &[
                        (ReqTab::Params, "Params", Some(p_cnt)),
                        (ReqTab::Headers, "Headers", Some(h_cnt)),
                        (ReqTab::Auth, "Auth", None),
                        (ReqTab::Body, "Body", None),
                    ],
                    &mut rtab,
                );
                app.ext.rest.req_tab = rtab;
            });

            // Request editor box (bounded height so Response gets generous space)
            card_frame(&theme).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(110.0);
                egui::ScrollArea::vertical()
                    .id_salt("rest-req-body-scroll")
                    .max_height(170.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match app.ext.rest.req_tab {
                        ReqTab::Params => {
                            kv_table(ui, &theme, "param", &mut app.ext.rest.active.params);
                        }
                        ReqTab::Headers => {
                            kv_table(ui, &theme, "hdr", &mut app.ext.rest.active.headers);
                            ui.add_space(4.0);
                            if pill_button(
                                ui,
                                &theme,
                                "+ JSON Headers",
                                Some(ci::JSON),
                                false,
                                true,
                            )
                            .clicked()
                            {
                                app.ext
                                    .rest
                                    .active
                                    .headers
                                    .insert(0, KeyVal::new("Content-Type", "application/json"));
                            }
                        }
                        ReqTab::Auth => {
                            ui.horizontal(|ui| {
                                for kind in [
                                    AuthKind::None,
                                    AuthKind::Bearer,
                                    AuthKind::Basic,
                                    AuthKind::ApiKey,
                                ] {
                                    if filter_chip(
                                        ui,
                                        &theme,
                                        kind.label(),
                                        Some(theme.accent),
                                        app.ext.rest.active.auth_kind == kind,
                                    )
                                    .clicked()
                                    {
                                        app.ext.rest.active.auth_kind = kind;
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            let fw = ui.available_width().min(420.0);
                            match app.ext.rest.active.auth_kind {
                                AuthKind::None => {
                                    ui.label(
                                        egui::RichText::new("No authentication header added.")
                                            .size(11.5)
                                            .color(theme.dim),
                                    );
                                }
                                AuthKind::Bearer => {
                                    search_input(
                                        ui,
                                        &theme,
                                        "rest-auth-bearer",
                                        &mut app.ext.rest.active.auth_token,
                                        "Bearer token…",
                                        Some(ci::KEY),
                                        fw,
                                    );
                                }
                                AuthKind::Basic => {
                                    search_input(
                                        ui,
                                        &theme,
                                        "rest-auth-user",
                                        &mut app.ext.rest.active.auth_user,
                                        "Username",
                                        Some(ci::PERSON),
                                        fw,
                                    );
                                    search_input(
                                        ui,
                                        &theme,
                                        "rest-auth-pass",
                                        &mut app.ext.rest.active.auth_pass,
                                        "Password",
                                        Some(ci::LOCK),
                                        fw,
                                    );
                                }
                                AuthKind::ApiKey => {
                                    search_input(
                                        ui,
                                        &theme,
                                        "rest-auth-hk",
                                        &mut app.ext.rest.active.auth_header,
                                        "Header name (e.g. X-API-Key)",
                                        None,
                                        fw,
                                    );
                                    search_input(
                                        ui,
                                        &theme,
                                        "rest-auth-hv",
                                        &mut app.ext.rest.active.auth_token,
                                        "API Key value…",
                                        Some(ci::KEY),
                                        fw,
                                    );
                                }
                            }
                        }
                        ReqTab::Body => {
                            ui.horizontal(|ui| {
                                for kind in [
                                    BodyKind::None,
                                    BodyKind::Json,
                                    BodyKind::Raw,
                                    BodyKind::Form,
                                ] {
                                    if filter_chip(
                                        ui,
                                        &theme,
                                        kind.label(),
                                        Some(theme.accent),
                                        app.ext.rest.active.body_kind == kind,
                                    )
                                    .clicked()
                                    {
                                        app.ext.rest.active.body_kind = kind;
                                    }
                                }
                                if app.ext.rest.active.body_kind == BodyKind::Json
                                    && pill_button(
                                        ui,
                                        &theme,
                                        "Prettify JSON",
                                        Some(ci::JSON),
                                        false,
                                        !app.ext.rest.active.body.trim().is_empty(),
                                    )
                                    .clicked()
                                {
                                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(
                                        &app.ext.rest.active.body,
                                    ) {
                                        if let Ok(p) = serde_json::to_string_pretty(&v) {
                                            app.ext.rest.active.body = p;
                                        }
                                    }
                                }
                            });
                            if app.ext.rest.active.body_kind != BodyKind::None {
                                ui.add_space(4.0);
                                ui.add(
                                    egui::TextEdit::multiline(&mut app.ext.rest.active.body)
                                        .font(FontId::monospace(12.0))
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(5)
                                        .hint_text("{\"hello\": \"world\"}"),
                                );
                            }
                        }
                    });
            });

            hairline(ui, &theme);

            // Response Pane
            if app.ext.rest.sending {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Waiting for server response…");
                });
                return;
            }

            match app.ext.rest.response.clone() {
                None => empty_state(
                    ui,
                    &theme,
                    ci::SEND,
                    "Ready to Send",
                    "Enter an endpoint URL above and press Enter or click Send to inspect status, timing, headers, and formatted JSON.",
                ),
                Some(Err(err)) => {
                    card_frame(&theme).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.colored_label(theme.error, format!("Request failed: {err}"));
                    });
                }
                Some(Ok(resp)) => {
                    ui.horizontal(|ui| {
                        badge_pill(
                            ui,
                            &resp.status_line,
                            status_color(resp.status_code, &theme),
                            theme.dark,
                        );
                        badge_pill(
                            ui,
                            &format!("{} ms", resp.elapsed_ms),
                            theme.accent,
                            theme.dark,
                        );
                        badge_pill(
                            ui,
                            &format_bytes(resp.size_bytes),
                            theme.dim,
                            theme.dark,
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if pill_button(ui, &theme, "Copy Body", Some(ci::COPY), false, true)
                                .clicked()
                            {
                                ui.ctx().copy_text(resp.body_pretty.clone());
                                app.status("Copied response body".into());
                            }
                        });
                    });

                    ui.allocate_ui(Vec2::new(320.0_f32.min(ui.available_width()), 30.0), |ui| {
                        let mut rtab = app.ext.rest.resp_tab;
                        segmented_tabs(
                            ui,
                            &theme,
                            "rest-resp-tabs",
                            &[
                                (RespTab::Pretty, if resp.is_json { "Pretty JSON" } else { "Pretty" }, None),
                                (RespTab::Raw, "Raw", None),
                                (RespTab::Headers, "Headers", Some(resp.headers.len())),
                            ],
                            &mut rtab,
                        );
                        app.ext.rest.resp_tab = rtab;
                    });

                    egui::ScrollArea::both()
                        .id_salt("rest-resp-scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| match app.ext.rest.resp_tab {
                            RespTab::Pretty => {
                                let mut s = resp.body_pretty.clone();
                                ui.add(
                                    egui::TextEdit::multiline(&mut s)
                                        .font(FontId::monospace(12.0))
                                        .desired_width(f32::INFINITY),
                                );
                            }
                            RespTab::Raw => {
                                let mut s = resp.body_raw.clone();
                                ui.add(
                                    egui::TextEdit::multiline(&mut s)
                                        .font(FontId::monospace(12.0))
                                        .desired_width(f32::INFINITY),
                                );
                            }
                            RespTab::Headers => {
                                for (k, v) in &resp.headers {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("{k}:"))
                                                .font(FontId::monospace(11.5))
                                                .color(theme.accent),
                                        );
                                        ui.label(
                                            egui::RichText::new(v)
                                                .font(FontId::monospace(11.5))
                                                .color(theme.text),
                                        );
                                    });
                                }
                            }
                        });
                }
            }
        });
}

fn kv_table(ui: &mut Ui, theme: &Theme, salt: &str, rows: &mut Vec<KeyVal>) {
    let mut remove_idx = None;
    let total_w = ui.available_width();
    let col_w = ((total_w - 66.0) / 2.0).max(80.0);
    for (idx, row) in rows.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.checkbox(&mut row.enabled, "");
            search_input(
                ui,
                theme,
                &format!("{salt}-k-{idx}"),
                &mut row.key,
                "Key",
                None,
                col_w,
            );
            search_input(
                ui,
                theme,
                &format!("{salt}-v-{idx}"),
                &mut row.value,
                "Value",
                None,
                col_w,
            );
            if icon_btn(ui, theme, ci::CLOSE, "Remove row", None).clicked() {
                remove_idx = Some(idx);
            }
        });
    }
    if let Some(i) = remove_idx {
        rows.remove(i);
    }
    if rows
        .last()
        .is_none_or(|r| !r.key.is_empty() || !r.value.is_empty())
    {
        rows.push(KeyVal::new("", ""));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_query_url_and_curl_cmd() {
        let req = HttpRequest {
            method: HttpMethod::Post,
            url: "https://api.example.com/items".into(),
            params: vec![
                KeyVal::new("q", "hello world"),
                KeyVal {
                    enabled: false,
                    key: "skip".into(),
                    value: "1".into(),
                },
            ],
            auth_kind: AuthKind::Bearer,
            auth_token: "tok123".into(),
            body_kind: BodyKind::Json,
            body: r#"{"a":1}"#.into(),
            ..Default::default()
        };

        assert_eq!(
            build_url(&req),
            "https://api.example.com/items?q=hello%20world"
        );
        let curl = to_curl_command(&req);
        assert!(curl.contains("-X POST"));
        assert!(curl.contains("Bearer tok123"));
        assert!(curl.contains("--data-raw"));
    }

    #[test]
    fn parses_redirected_curl_response_and_pretty_json() {
        let raw = format!(
            "HTTP/1.1 301 Moved Permanently\r\nLocation: https://example.com/v2\r\n\r\nHTTP/2 200 \r\ncontent-type: application/json\r\n\r\n{{\"ok\":true}}{META_SENTINEL}200\t0.142\t11"
        );
        let resp = parse_curl_output(&raw).unwrap();
        assert_eq!(resp.status_code, 200);
        assert_eq!(resp.elapsed_ms, 142);
        assert!(resp.is_json);
        assert!(resp.body_pretty.contains("\"ok\": true"));
        assert_eq!(resp.headers[0].0, "content-type");
    }

    #[test]
    fn parses_dot_http_requests() {
        let doc = "### List Users\nGET https://example.com/users\nAccept: application/json\n\n### Create User\nPOST https://example.com/users\nContent-Type: application/json\n\n{\"name\":\"Ada\"}\n";
        let items = parse_dot_http(doc, Path::new("api.http"));
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].request.name, "List Users");
        assert_eq!(items[0].request.method, HttpMethod::Get);
        assert_eq!(items[1].request.method, HttpMethod::Post);
        assert_eq!(items[1].request.body_kind, BodyKind::Json);
    }
}
