//! Language Server Protocol support: completion, hover, go to definition,
//! signature help, formatting and diagnostics from external servers
//! (rust-analyzer, typescript-language-server, gopls, intelephense, …).
//!
//! Servers start lazily when a matching file becomes active, one per
//! (server, project root). Everything is asynchronous: the UI sends
//! requests and picks up [`Event`]s from [`LspManager::poll`] each frame.

mod client;
pub mod servers;
pub mod text;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::{json, Value};

use client::{Client, Incoming};
use servers::ServerSpec;

/// Edits are batched: a didChange goes out at most this often while typing
/// (and always right before a request that depends on the text).
const SYNC_DELAY: Duration = Duration::from_millis(120);

/// Shut down any language server that has zero open documents for this long,
/// reclaiming heavy background processes (e.g. rust-analyzer, tsserver, gopls)
/// after tabs are closed.
const IDLE_SERVER_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq)]
pub struct LspDiagnostic {
    pub start: (u32, u32),
    pub end: (u32, u32),
    pub severity: u8,
    pub message: String,
    pub source: Option<String>,
    pub code: Option<String>,
}

#[derive(Clone, Debug)]
pub struct TextEdit {
    pub start: (u32, u32),
    pub end: (u32, u32),
    pub text: String,
}

/// Results delivered to the UI.
pub enum Event {
    Completion {
        path: PathBuf,
        seq: u64,
        items: Vec<Value>,
        incomplete: bool,
    },
    Resolved {
        seq: u64,
        index: usize,
        item: Value,
    },
    Hover {
        path: PathBuf,
        seq: u64,
        text: String,
    },
    Definition {
        seq: u64,
        targets: Vec<(PathBuf, u32, u32)>,
    },
    Signature {
        path: PathBuf,
        seq: u64,
        help: Option<Value>,
    },
    Formatting {
        path: PathBuf,
        revision: u64,
        edits: Vec<TextEdit>,
    },
}

enum Pending {
    Initialize,
    Completion { path: PathBuf, seq: u64 },
    Resolve { seq: u64, index: usize },
    Hover { path: PathBuf, seq: u64 },
    Definition { seq: u64 },
    Signature { path: PathBuf, seq: u64 },
    Formatting { path: PathBuf, revision: u64 },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Starting,
    Ready,
    Dead,
}

struct Server {
    spec: &'static ServerSpec,
    root: PathBuf,
    client: Client,
    state: State,
    capabilities: Value,
    /// Messages held until the `initialize` response arrives.
    queue: Vec<Value>,
    pending: HashMap<i64, Pending>,
    progress: HashMap<String, String>,
    error: Option<String>,
    idle_since: Option<Instant>,
}

struct Doc {
    server: usize,
    uri: String,
    version: i64,
    revision: u64,
    /// Revision changed but not yet sent.
    unsynced_since: Option<Instant>,
}

/// What the status bar shows for the active file.
pub struct Status {
    pub name: &'static str,
    pub state: State,
    pub detail: String,
}

pub struct LspManager {
    ctx: egui::Context,
    servers: Vec<Server>,
    docs: HashMap<PathBuf, Doc>,
    /// Specs that cannot run here, with what to tell the user.
    missing: HashMap<&'static str, String>,
    pub diagnostics: HashMap<PathBuf, Vec<LspDiagnostic>>,
    /// Bumped whenever `diagnostics` changes.
    pub diagnostics_version: u64,
    pub events: Vec<Event>,
    pub enabled: bool,
}

impl LspManager {
    pub fn new(ctx: egui::Context) -> Self {
        Self {
            ctx,
            servers: Vec::new(),
            docs: HashMap::new(),
            missing: HashMap::new(),
            diagnostics: HashMap::new(),
            diagnostics_version: 0,
            events: Vec::new(),
            enabled: std::env::var_os("OXIDE_NO_LSP").is_none(),
        }
    }

    /// Stop every server (workspace change or quit).
    pub fn shutdown_all(&mut self) {
        self.servers.clear();
        self.docs.clear();
        self.missing.clear();
        if !self.diagnostics.is_empty() {
            self.diagnostics.clear();
            self.diagnostics_version += 1;
        }
        self.events.clear();
    }

    pub fn restart(&mut self) {
        self.shutdown_all();
    }

    /// Make sure `path` is open on its server; send pending edits once the
    /// typing pause is long enough (or `force`).
    pub fn sync(
        &mut self,
        path: &Path,
        workspace: &Path,
        revision: u64,
        text: &dyn Fn() -> String,
        force: bool,
    ) {
        if !self.enabled {
            return;
        }
        if let Some(doc) = self.docs.get_mut(path) {
            if self.servers[doc.server].state == State::Dead {
                return;
            }
            if doc.revision != revision {
                let since = *doc.unsynced_since.get_or_insert_with(Instant::now);
                if force || since.elapsed() >= SYNC_DELAY {
                    doc.revision = revision;
                    doc.version += 1;
                    doc.unsynced_since = None;
                    let params = json!({
                        "textDocument": {"uri": doc.uri, "version": doc.version},
                        "contentChanges": [{"text": text()}],
                    });
                    let server = doc.server;
                    self.send_notification(server, "textDocument/didChange", params);
                } else {
                    self.ctx.request_repaint_after(SYNC_DELAY);
                }
            }
            return;
        }
        let Some((spec, language_id)) = servers::for_path(path) else {
            return;
        };
        if self.missing.contains_key(spec.id) {
            return;
        }
        let root = servers::root_for(spec, path, workspace);
        let Some(server) = self.server_for(spec, &root) else {
            return;
        };
        self.servers[server].idle_since = None;
        let uri = text::path_to_uri(path);
        self.docs.insert(
            path.to_path_buf(),
            Doc {
                server,
                uri: uri.clone(),
                version: 1,
                revision,
                unsynced_since: None,
            },
        );
        let params = json!({
            "textDocument": {
                "uri": uri,
                "languageId": language_id,
                "version": 1,
                "text": text(),
            }
        });
        self.send_notification(server, "textDocument/didOpen", params);
    }

    fn server_for(&mut self, spec: &'static ServerSpec, root: &Path) -> Option<usize> {
        if let Some(i) = self
            .servers
            .iter()
            .position(|s| s.spec.id == spec.id && s.root == root && s.state != State::Dead)
        {
            self.servers[i].idle_since = None;
            return Some(i);
        }
        let Some((program, args)) = servers::resolve(spec, root) else {
            self.missing.insert(
                spec.id,
                format!("{} language server not found. {}", spec.name, spec.install),
            );
            return None;
        };
        let client = match Client::spawn(
            &program,
            &args,
            root,
            servers::child_path(&program, root).as_deref(),
            self.ctx.clone(),
        ) {
            Ok(client) => client,
            Err(error) => {
                self.missing.insert(
                    spec.id,
                    format!("{} failed to start ({error}). {}", spec.name, spec.install),
                );
                return None;
            }
        };
        let root_uri = text::path_to_uri(root);
        let name = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "workspace".into());
        let mut server = Server {
            spec,
            root: root.to_path_buf(),
            client,
            state: State::Starting,
            capabilities: Value::Null,
            queue: Vec::new(),
            pending: HashMap::new(),
            progress: HashMap::new(),
            error: None,
            idle_since: None,
        };
        let params = json!({
            "processId": std::process::id(),
            "clientInfo": {"name": "OxideCode", "version": env!("CARGO_PKG_VERSION")},
            "rootPath": root,
            "rootUri": root_uri,
            "workspaceFolders": [{"uri": root_uri, "name": name}],
            "initializationOptions": servers::initialization_options(spec, root),
            "capabilities": client_capabilities(),
        });
        let id = server.client.request("initialize", params);
        server.pending.insert(id, Pending::Initialize);
        self.servers.push(server);
        Some(self.servers.len() - 1)
    }

    fn send_notification(&mut self, server: usize, method: &str, params: Value) {
        let s = &mut self.servers[server];
        match s.state {
            State::Ready => s.client.notify(method, params),
            State::Starting => s.queue.push(json!({"method": method, "params": params})),
            State::Dead => {}
        }
    }

    /// Send a request for an open document; `None` if it has no live server.
    fn send_request(&mut self, path: &Path, method: &str, params: Value, kind: Pending) -> bool {
        let Some(doc) = self.docs.get(path) else {
            return false;
        };
        let s = &mut self.servers[doc.server];
        match s.state {
            State::Ready => {
                let id = s.client.request(method, params);
                s.pending.insert(id, kind);
                true
            }
            // Requests issued during startup are dropped; the UI re-asks.
            _ => false,
        }
    }

    fn doc_params(&self, path: &Path, pos: (u32, u32)) -> Option<Value> {
        let doc = self.docs.get(path)?;
        Some(json!({
            "textDocument": {"uri": doc.uri},
            "position": {"line": pos.0, "character": pos.1},
        }))
    }

    pub fn completion(
        &mut self,
        path: &Path,
        pos: (u32, u32),
        trigger: Option<char>,
        seq: u64,
    ) -> bool {
        let Some(mut params) = self.doc_params(path, pos) else {
            return false;
        };
        params["context"] = match trigger {
            Some(c) => json!({"triggerKind": 2, "triggerCharacter": c.to_string()}),
            None => json!({"triggerKind": 1}),
        };
        let kind = Pending::Completion {
            path: path.to_path_buf(),
            seq,
        };
        self.send_request(path, "textDocument/completion", params, kind)
    }

    pub fn resolve(&mut self, path: &Path, item: Value, seq: u64, index: usize) -> bool {
        let supported = self.capability(path, &["completionProvider", "resolveProvider"]);
        supported
            && self.send_request(
                path,
                "completionItem/resolve",
                item,
                Pending::Resolve { seq, index },
            )
    }

    pub fn hover(&mut self, path: &Path, pos: (u32, u32), seq: u64) -> bool {
        let Some(params) = self.doc_params(path, pos) else {
            return false;
        };
        let kind = Pending::Hover {
            path: path.to_path_buf(),
            seq,
        };
        self.send_request(path, "textDocument/hover", params, kind)
    }

    pub fn definition(&mut self, path: &Path, pos: (u32, u32), seq: u64) -> bool {
        let Some(params) = self.doc_params(path, pos) else {
            return false;
        };
        self.send_request(
            path,
            "textDocument/definition",
            params,
            Pending::Definition { seq },
        )
    }

    pub fn signature_help(&mut self, path: &Path, pos: (u32, u32), seq: u64) -> bool {
        if !self.capability(path, &["signatureHelpProvider"]) {
            return false;
        }
        let Some(params) = self.doc_params(path, pos) else {
            return false;
        };
        let kind = Pending::Signature {
            path: path.to_path_buf(),
            seq,
        };
        self.send_request(path, "textDocument/signatureHelp", params, kind)
    }

    pub fn can_format(&self, path: &Path) -> bool {
        self.capability(path, &["documentFormattingProvider"])
    }

    pub fn format(&mut self, path: &Path, tab_size: usize, revision: u64) -> bool {
        let Some(doc) = self.docs.get(path) else {
            return false;
        };
        let params = json!({
            "textDocument": {"uri": doc.uri},
            "options": {"tabSize": tab_size, "insertSpaces": true, "trimTrailingWhitespace": true, "insertFinalNewline": true},
        });
        let kind = Pending::Formatting {
            path: path.to_path_buf(),
            revision,
        };
        self.send_request(path, "textDocument/formatting", params, kind)
    }

    pub fn did_save(&mut self, path: &Path, text: &str) {
        let Some(doc) = self.docs.get(path) else {
            return;
        };
        let (server, uri) = (doc.server, doc.uri.clone());
        let include_text = self.servers[server]
            .capabilities
            .pointer("/textDocumentSync/save/includeText")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut params = json!({"textDocument": {"uri": uri}});
        if include_text {
            params["text"] = json!(text);
        }
        self.send_notification(server, "textDocument/didSave", params);
    }

    pub fn has_open_docs(&self) -> bool {
        !self.docs.is_empty()
    }

    /// Close documents whose tabs are gone and mark servers with zero open
    /// documents as idle so heavy servers are reaped after `IDLE_SERVER_TIMEOUT`.
    pub fn retain_open(&mut self, open: &HashSet<&Path>) {
        if self.docs.is_empty() {
            return;
        }
        let closed: Vec<PathBuf> = self
            .docs
            .keys()
            .filter(|p| !open.contains(p.as_path()))
            .cloned()
            .collect();
        if closed.is_empty() {
            return;
        }
        for path in closed {
            if let Some(doc) = self.docs.remove(&path) {
                let params = json!({"textDocument": {"uri": doc.uri}});
                self.send_notification(doc.server, "textDocument/didClose", params);
            }
        }
        let now = Instant::now();
        for (idx, server) in self.servers.iter_mut().enumerate() {
            if server.state == State::Dead {
                continue;
            }
            let has_docs = self.docs.values().any(|d| d.server == idx);
            if !has_docs {
                server.idle_since.get_or_insert(now);
            } else {
                server.idle_since = None;
            }
        }
    }

    /// Characters that should open completion for this document.
    pub fn trigger_characters(&self, path: &Path, key: &str) -> Vec<String> {
        self.docs
            .get(path)
            .and_then(|d| {
                self.servers[d.server]
                    .capabilities
                    .get(key)?
                    .get("triggerCharacters")?
                    .as_array()
                    .cloned()
            })
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect()
    }

    fn capability(&self, path: &Path, keys: &[&str]) -> bool {
        let Some(doc) = self.docs.get(path) else {
            return false;
        };
        let s = &self.servers[doc.server];
        if s.state != State::Ready {
            return false;
        }
        let mut v = &s.capabilities;
        for key in keys {
            match v.get(key) {
                Some(next) => v = next,
                None => return false,
            }
        }
        !matches!(v, Value::Null | Value::Bool(false))
    }

    /// Whether the document has a live (ready) server.
    pub fn is_ready(&self, path: &Path) -> bool {
        self.docs
            .get(path)
            .is_some_and(|d| self.servers[d.server].state == State::Ready)
    }

    pub fn status(&self, path: &Path) -> Option<Status> {
        let (spec, _) = servers::for_path(path)?;
        if !self.enabled {
            return None;
        }
        if let Some(detail) = self.missing.get(spec.id) {
            return Some(Status {
                name: spec.name,
                state: State::Dead,
                detail: detail.clone(),
            });
        }
        let doc = self.docs.get(path)?;
        let s = &self.servers[doc.server];
        let detail = match s.state {
            State::Starting => format!("{} is starting in {}", spec.name, s.root.display()),
            State::Ready => match s.progress.values().next() {
                Some(p) => format!("{}: {p}", spec.name),
                None => format!("{} is running for {}", spec.name, s.root.display()),
            },
            State::Dead => format!(
                "{} stopped{}. Click to restart.",
                spec.name,
                s.error
                    .as_deref()
                    .map(|e| format!(": {e}"))
                    .unwrap_or_default()
            ),
        };
        Some(Status {
            name: spec.name,
            state: s.state,
            detail,
        })
    }

    pub fn busy(&self, path: &Path) -> bool {
        self.docs.get(path).is_some_and(|d| {
            let s = &self.servers[d.server];
            s.state == State::Starting || !s.progress.is_empty()
        })
    }

    /// Process everything the servers sent and shut down any idle server that
    /// has had zero open documents for `IDLE_SERVER_TIMEOUT`.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        for index in 0..self.servers.len() {
            if self.servers[index].state == State::Dead {
                continue;
            }
            loop {
                let incoming = match self.servers[index].client.rx.try_recv() {
                    Ok(incoming) => incoming,
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => Incoming::Exited,
                };
                changed = true;
                match incoming {
                    Incoming::Exited => {
                        self.server_died(index);
                        break;
                    }
                    Incoming::Message(message) => self.handle(index, message),
                }
            }
        }
        self.reap_idle_servers();
        changed
    }

    fn reap_idle_servers(&mut self) {
        let mut idx = self.servers.len();
        while idx > 0 {
            idx -= 1;
            let reap = {
                let s = &self.servers[idx];
                s.idle_since
                    .is_some_and(|since| since.elapsed() >= IDLE_SERVER_TIMEOUT)
                    && s.pending.is_empty()
                    && !self.docs.values().any(|d| d.server == idx)
            };
            if reap {
                self.servers.remove(idx);
                for doc in self.docs.values_mut() {
                    if doc.server > idx {
                        doc.server -= 1;
                    }
                }
            }
        }
    }

    fn server_died(&mut self, index: usize) {
        let s = &mut self.servers[index];
        if s.state == State::Dead {
            return;
        }
        let during_startup = s.state == State::Starting;
        s.state = State::Dead;
        s.error = s.client.last_error_line();
        s.pending.clear();
        s.progress.clear();
        if during_startup {
            // A server that cannot even initialize (e.g. a rustup proxy
            // without the component) is effectively not installed.
            let reason = s.error.clone().unwrap_or_else(|| "exited".into());
            let detail = format!(
                "{} could not start: {reason}. {}",
                s.spec.name, s.spec.install
            );
            self.missing.insert(s.spec.id, detail);
        }
        let uris: Vec<PathBuf> = self
            .docs
            .iter()
            .filter(|(_, d)| d.server == index)
            .map(|(p, _)| p.clone())
            .collect();
        for path in uris {
            if self.diagnostics.remove(&path).is_some() {
                self.diagnostics_version += 1;
            }
        }
    }

    /// Restart the server behind `path` (after a crash).
    pub fn restart_for(&mut self, path: &Path) {
        if let Some((spec, _)) = servers::for_path(path) {
            self.missing.remove(spec.id);
        }
        let Some(doc) = self.docs.get(path) else {
            return;
        };
        // Dead entries stay in place (indices are stable) and are never
        // reused; the next sync spawns a fresh server for these documents.
        let index = doc.server;
        if self.servers[index].state != State::Dead {
            self.servers[index].client.shutdown();
        }
        self.servers[index].state = State::Dead;
        self.docs.retain(|_, d| d.server != index);
    }

    fn handle(&mut self, index: usize, message: Value) {
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_string);
        let id = message.get("id").cloned();
        match (method, id) {
            // Server -> client request.
            (Some(method), Some(id)) => self.answer(index, &method, id, &message["params"]),
            // Notification.
            (Some(method), None) => self.notification(index, &method, &message["params"]),
            // Response to one of our requests.
            (None, Some(id)) => {
                let Some(id) = id.as_i64() else { return };
                let Some(kind) = self.servers[index].pending.remove(&id) else {
                    return;
                };
                let result = message.get("result").cloned().unwrap_or(Value::Null);
                if let Some(error) = message.get("error") {
                    if matches!(kind, Pending::Initialize) {
                        let s = &mut self.servers[index];
                        s.state = State::Dead;
                        s.error = error
                            .get("message")
                            .and_then(Value::as_str)
                            .map(str::to_string);
                    }
                    return;
                }
                self.response(index, kind, result);
            }
            (None, None) => {}
        }
    }

    fn answer(&mut self, index: usize, method: &str, id: Value, params: &Value) {
        let s = &mut self.servers[index];
        match method {
            "workspace/configuration" => {
                let items = params
                    .get("items")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let result: Vec<Value> = items
                    .iter()
                    .map(|item| {
                        servers::configuration(s.spec, item.get("section").and_then(Value::as_str))
                    })
                    .collect();
                s.client.respond(id, Value::Array(result));
            }
            "workspace/workspaceFolders" => {
                let uri = text::path_to_uri(&s.root);
                s.client
                    .respond(id, json!([{"uri": uri, "name": "workspace"}]));
            }
            "client/registerCapability"
            | "client/unregisterCapability"
            | "window/workDoneProgress/create"
            | "window/showMessageRequest"
            | "window/showDocument" => s.client.respond(id, Value::Null),
            "workspace/applyEdit" => s.client.respond(id, json!({"applied": false})),
            _ => s
                .client
                .respond_error(id, -32601, "method not supported by OxideCode"),
        }
    }

    fn notification(&mut self, index: usize, method: &str, params: &Value) {
        match method {
            "textDocument/publishDiagnostics" => {
                let Some(path) = params
                    .get("uri")
                    .and_then(Value::as_str)
                    .and_then(text::uri_to_path)
                else {
                    return;
                };
                let diagnostics: Vec<LspDiagnostic> = params
                    .get("diagnostics")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(parse_diagnostic).collect())
                    .unwrap_or_default();
                let old = self.diagnostics.get(&path);
                if old.map(Vec::as_slice).unwrap_or_default() != diagnostics.as_slice() {
                    if diagnostics.is_empty() {
                        self.diagnostics.remove(&path);
                    } else {
                        self.diagnostics.insert(path, diagnostics);
                    }
                    self.diagnostics_version += 1;
                }
            }
            "$/progress" => {
                let s = &mut self.servers[index];
                let token = params
                    .get("token")
                    .map(|t| t.to_string())
                    .unwrap_or_default();
                let value = &params["value"];
                match value.get("kind").and_then(Value::as_str) {
                    Some("begin") | Some("report") => {
                        let title = value
                            .get("title")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .or_else(|| {
                                s.progress
                                    .get(&token)
                                    .map(|t| t.split(" — ").next().unwrap_or(t).to_string())
                            })
                            .unwrap_or_default();
                        let message = value.get("message").and_then(Value::as_str).unwrap_or("");
                        let pct = value
                            .get("percentage")
                            .and_then(Value::as_u64)
                            .map(|p| format!(" {p}%"))
                            .unwrap_or_default();
                        let text = if message.is_empty() {
                            format!("{title}{pct}")
                        } else {
                            format!("{title} — {message}{pct}")
                        };
                        s.progress.insert(token, text);
                    }
                    Some("end") => {
                        s.progress.remove(&token);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn response(&mut self, index: usize, kind: Pending, result: Value) {
        match kind {
            Pending::Initialize => {
                let s = &mut self.servers[index];
                s.capabilities = result.get("capabilities").cloned().unwrap_or(Value::Null);
                s.state = State::Ready;
                s.client.notify("initialized", json!({}));
                if s.spec.id == "yaml" {
                    let settings = servers::configuration(s.spec, None);
                    s.client.notify(
                        "workspace/didChangeConfiguration",
                        json!({"settings": settings}),
                    );
                }
                for message in std::mem::take(&mut s.queue) {
                    let method = message["method"].as_str().unwrap_or_default().to_string();
                    s.client.notify(&method, message["params"].clone());
                }
            }
            Pending::Completion { path, seq } => {
                let (items, incomplete) = match result {
                    Value::Array(items) => (items, false),
                    Value::Object(mut list) => (
                        match list.remove("items") {
                            Some(Value::Array(items)) => items,
                            _ => Vec::new(),
                        },
                        list.get("isIncomplete")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    ),
                    _ => (Vec::new(), false),
                };
                self.events.push(Event::Completion {
                    path,
                    seq,
                    items,
                    incomplete,
                });
            }
            Pending::Resolve { seq, index } => {
                self.events.push(Event::Resolved {
                    seq,
                    index,
                    item: result,
                });
            }
            Pending::Hover { path, seq } => {
                let text = result
                    .get("contents")
                    .map(text::markup_to_text)
                    .unwrap_or_default();
                self.events.push(Event::Hover { path, seq, text });
            }
            Pending::Definition { seq } => {
                let items = match result {
                    Value::Array(items) => items,
                    Value::Null => Vec::new(),
                    other => vec![other],
                };
                let targets = items
                    .iter()
                    .filter_map(|item| {
                        let uri = item
                            .get("targetUri")
                            .or_else(|| item.get("uri"))
                            .and_then(Value::as_str)?;
                        let range = item
                            .get("targetSelectionRange")
                            .or_else(|| item.get("range"))?;
                        let (line, col) = position(&range["start"])?;
                        Some((text::uri_to_path(uri)?, line, col))
                    })
                    .collect();
                self.events.push(Event::Definition { seq, targets });
            }
            Pending::Signature { path, seq } => {
                let help = (!result.is_null()).then_some(result);
                self.events.push(Event::Signature { path, seq, help });
            }
            Pending::Formatting { path, revision } => {
                let edits = result
                    .as_array()
                    .map(|items| items.iter().filter_map(parse_edit).collect())
                    .unwrap_or_default();
                self.events.push(Event::Formatting {
                    path,
                    revision,
                    edits,
                });
            }
        }
    }
}

fn position(v: &Value) -> Option<(u32, u32)> {
    Some((
        v.get("line")?.as_u64()? as u32,
        v.get("character")?.as_u64()? as u32,
    ))
}

pub fn parse_edit(v: &Value) -> Option<TextEdit> {
    let range = v.get("range").or_else(|| v.get("insert"))?;
    Some(TextEdit {
        start: position(&range["start"])?,
        end: position(&range["end"])?,
        text: v.get("newText")?.as_str()?.to_string(),
    })
}

fn parse_diagnostic(v: &Value) -> Option<LspDiagnostic> {
    let range = v.get("range")?;
    Some(LspDiagnostic {
        start: position(&range["start"])?,
        end: position(&range["end"])?,
        severity: v.get("severity").and_then(Value::as_u64).unwrap_or(1) as u8,
        message: v.get("message")?.as_str()?.to_string(),
        source: v.get("source").and_then(Value::as_str).map(str::to_string),
        code: v.get("code").and_then(|c| match c {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }),
    })
}

fn client_capabilities() -> Value {
    json!({
        "general": {"positionEncodings": ["utf-16"]},
        "workspace": {
            "configuration": true,
            "workspaceFolders": true,
            "didChangeConfiguration": {"dynamicRegistration": false},
        },
        "window": {"workDoneProgress": true},
        "textDocument": {
            "synchronization": {"didSave": true, "willSave": false, "dynamicRegistration": false},
            "completion": {
                "contextSupport": true,
                "completionItem": {
                    "snippetSupport": true,
                    "documentationFormat": ["markdown", "plaintext"],
                    "deprecatedSupport": true,
                    "labelDetailsSupport": true,
                    "insertReplaceSupport": false,
                    "resolveSupport": {"properties": ["documentation", "detail", "additionalTextEdits"]},
                },
                "completionItemKind": {"valueSet": (1..=25).collect::<Vec<u8>>()},
            },
            "hover": {"contentFormat": ["markdown", "plaintext"]},
            "signatureHelp": {
                "signatureInformation": {
                    "documentationFormat": ["markdown", "plaintext"],
                    "parameterInformation": {"labelOffsetSupport": true},
                    "activeParameterSupport": true,
                },
                "contextSupport": true,
            },
            "definition": {"linkSupport": true},
            "formatting": {"dynamicRegistration": false},
            "publishDiagnostics": {"relatedInformation": false, "versionSupport": false},
        },
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const MOCK_SERVER: &str = r#"
import sys, json
def read():
    headers = {}
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            sys.exit(0)
        line = line.decode().strip()
        if not line:
            break
        k, v = line.split(':', 1)
        headers[k.lower()] = v.strip()
    return json.loads(sys.stdin.buffer.read(int(headers['content-length'])))
def send(obj):
    body = json.dumps(obj).encode()
    sys.stdout.buffer.write(b'Content-Length: %d\r\n\r\n' % len(body) + body)
    sys.stdout.buffer.flush()
def reply(m, result):
    send({'jsonrpc': '2.0', 'id': m['id'], 'result': result})
text, uri = '', None
while True:
    m = read()
    method = m.get('method')
    if method == 'initialize':
        reply(m, {'capabilities': {'completionProvider': {'triggerCharacters': ['.']},
                                   'hoverProvider': True, 'definitionProvider': True,
                                   'documentFormattingProvider': True, 'textDocumentSync': 1}})
    elif method == 'initialized':
        send({'jsonrpc': '2.0', 'id': 'cfg', 'method': 'workspace/configuration',
              'params': {'items': [{'section': 'nothing'}]}})
    elif method == 'textDocument/didOpen':
        uri, text = m['params']['textDocument']['uri'], m['params']['textDocument']['text']
    elif method == 'textDocument/didChange':
        text = m['params']['contentChanges'][-1]['text']
    elif method == 'textDocument/completion':
        reply(m, {'isIncomplete': True, 'items': [{'label': 'install', 'kind': 3, 'sortText': 'b'},
                                                  {'label': 'build', 'kind': 3, 'sortText': 'a'}]})
    elif method == 'textDocument/hover':
        reply(m, {'contents': {'kind': 'markdown', 'value': '```\nlen=%d\n```' % len(text)}})
    elif method == 'textDocument/definition':
        reply(m, [{'uri': uri, 'range': {'start': {'line': 3, 'character': 2}, 'end': {'line': 3, 'character': 5}}}])
    elif method == 'textDocument/formatting':
        reply(m, [{'range': {'start': {'line': 0, 'character': 0}, 'end': {'line': 0, 'character': 0}}, 'newText': '# fmt\n'}])
    elif method == 'shutdown':
        reply(m, None)
    elif method == 'exit':
        sys.exit(0)
    elif method is None and m.get('id') == 'cfg':
        send({'jsonrpc': '2.0', 'method': 'textDocument/publishDiagnostics',
              'params': {'uri': uri, 'diagnostics': [{'range': {'start': {'line': 1, 'character': 0}, 'end': {'line': 1, 'character': 4}},
                         'severity': 2, 'source': 'mock', 'message': 'cfg=' + json.dumps(m.get('result'))}]}})
"#;

    fn wait_for<T>(lsp: &mut LspManager, mut f: impl FnMut(&mut LspManager) -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            lsp.poll();
            if let Some(v) = f(lsp) {
                return v;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for the server"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn talks_json_rpc_with_a_stdio_server() {
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("python3 not found; skipping");
            return;
        }
        let dir = std::env::temp_dir().join(format!("oxide-lsp-mock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("server.py");
        std::fs::write(&script, MOCK_SERVER).unwrap();
        std::env::set_var("OXIDE_LSP_MAKE", format!("python3 -I {}", script.display()));
        let file = dir.join("Makefile");
        let text = "all: build\n\tcc main.c\n\nbuild:\n";
        let mut lsp = LspManager::new(egui::Context::default());
        lsp.sync(&file, &dir, 0, &|| text.to_string(), true);
        wait_for(&mut lsp, |l| l.is_ready(&file).then_some(()));
        assert_eq!(lsp.trigger_characters(&file, "completionProvider"), ["."]);
        assert!(lsp.can_format(&file));

        // Server -> client configuration request, answered with null.
        let message = wait_for(&mut lsp, |l| {
            l.diagnostics.get(&file).map(|d| d[0].message.clone())
        });
        assert_eq!(message, "cfg=[null]");

        assert!(lsp.completion(&file, (3, 2), None, 7));
        let (labels, incomplete) = wait_for(&mut lsp, |l| {
            l.events.drain(..).find_map(|e| match e {
                Event::Completion {
                    seq: 7,
                    items,
                    incomplete,
                    ..
                } => Some((
                    items
                        .iter()
                        .map(|i| i["label"].as_str().unwrap().to_string())
                        .collect::<Vec<_>>(),
                    incomplete,
                )),
                _ => None,
            })
        });
        assert_eq!(labels, ["install", "build"]);
        assert!(incomplete);

        // Edits reach the server before the next request.
        lsp.sync(&file, &dir, 1, &|| "x".repeat(42), true);
        assert!(lsp.hover(&file, (0, 1), 8));
        let hover = wait_for(&mut lsp, |l| {
            l.events.drain(..).find_map(|e| match e {
                Event::Hover { seq: 8, text, .. } => Some(text),
                _ => None,
            })
        });
        assert_eq!(hover, "len=42");

        assert!(lsp.definition(&file, (0, 0), 9));
        let targets = wait_for(&mut lsp, |l| {
            l.events.drain(..).find_map(|e| match e {
                Event::Definition { seq: 9, targets } => Some(targets),
                _ => None,
            })
        });
        assert_eq!(targets, [(file.clone(), 3, 2)]);

        assert!(lsp.format(&file, 4, 1));
        let edits = wait_for(&mut lsp, |l| {
            l.events.drain(..).find_map(|e| match e {
                Event::Formatting {
                    edits, revision: 1, ..
                } => Some(edits),
                _ => None,
            })
        });
        assert_eq!(edits[0].text, "# fmt\n");

        // Closing the tab closes the document; shutdown stops the server.
        lsp.retain_open(&HashSet::new());
        assert!(!lsp.is_ready(&file));
        lsp.shutdown_all();
        std::env::remove_var("OXIDE_LSP_MAKE");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_servers_report_how_to_install() {
        std::env::set_var("OXIDE_LSP_DOCKERFILE", "/nonexistent/oxide-test-server");
        let dir = std::env::temp_dir();
        let file = dir.join("Dockerfile");
        let mut lsp = LspManager::new(egui::Context::default());
        lsp.sync(&file, &dir, 0, &|| "FROM x".into(), true);
        let status = lsp.status(&file).unwrap();
        assert_eq!(status.state, State::Dead);
        assert!(
            status.detail.contains("dockerfile-language-server-nodejs"),
            "{}",
            status.detail
        );
        std::env::remove_var("OXIDE_LSP_DOCKERFILE");
    }

    /// Drives a real `rust-analyzer` when one is installed; skipped otherwise.
    #[test]
    #[ignore = "needs rust-analyzer; run with --ignored"]
    fn rust_analyzer_completes_and_hovers() {
        let dir = std::env::temp_dir().join(format!("oxide-lsp-ra-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"t\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        let text = "fn main() {\n    let v: Vec<u8> = Vec::new();\n    v.\n}\n";
        let file = dir.join("src/main.rs");
        std::fs::write(&file, text).unwrap();
        let mut lsp = LspManager::new(egui::Context::default());
        lsp.sync(&file, &dir, 0, &|| text.to_string(), true);
        let deadline = Instant::now() + Duration::from_secs(120);
        let mut seq = 0;
        let mut labels = Vec::new();
        while Instant::now() < deadline && labels.is_empty() {
            lsp.poll();
            if lsp.is_ready(&file) {
                seq += 1;
                lsp.completion(&file, (2, 6), Some('.'), seq);
            }
            std::thread::sleep(Duration::from_millis(500));
            lsp.poll();
            for event in lsp.events.drain(..) {
                if let Event::Completion { items, .. } = event {
                    labels = items
                        .iter()
                        .filter_map(|i| i["label"].as_str().map(str::to_string))
                        .collect();
                }
            }
        }
        assert!(labels.iter().any(|l| l.starts_with("push")), "{labels:?}");
        lsp.shutdown_all();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Drives a real `gopls`. gopls runs `go` itself, so this also checks
    /// that servers get the well-known tool folders on their PATH.
    #[test]
    #[ignore = "needs gopls and Go; run with --ignored"]
    fn gopls_completes_package_members() {
        let dir = std::env::temp_dir().join(format!("oxide-lsp-go-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("go.mod"), "module example.com/t\n\ngo 1.21\n").unwrap();
        let text = "package main\n\nimport \"strings\"\n\nfunc main() {\n\tstrings.\n}\n";
        let file = dir.join("main.go");
        std::fs::write(&file, text).unwrap();
        let mut lsp = LspManager::new(egui::Context::default());
        lsp.sync(&file, &dir, 0, &|| text.to_string(), true);
        let deadline = Instant::now() + Duration::from_secs(120);
        let mut seq = 0;
        let mut labels = Vec::new();
        while Instant::now() < deadline && labels.is_empty() {
            lsp.poll();
            if lsp.is_ready(&file) {
                seq += 1;
                lsp.completion(&file, (5, 9), Some('.'), seq);
            }
            std::thread::sleep(Duration::from_millis(500));
            lsp.poll();
            for event in lsp.events.drain(..) {
                if let Event::Completion { items, .. } = event {
                    labels = items
                        .iter()
                        .filter_map(|i| i["label"].as_str().map(str::to_string))
                        .collect();
                }
            }
        }
        assert!(
            labels.iter().any(|l| l == "ToUpper"),
            "{labels:?} {:?}",
            lsp.missing
        );
        lsp.shutdown_all();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
