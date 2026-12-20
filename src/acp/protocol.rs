//! Agent Client Protocol (ACP) JSON-RPC 2.0 client over NDJSON stdio.
//!
//! Speaks the open ACP specification (https://agentclientprotocol.com):
//! newline-delimited JSON-RPC 2.0 over stdin/stdout with background reader,
//! writer, and stderr threads so the UI thread never blocks.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use eframe::egui;
use serde_json::{json, Value};

/// Maximum single NDJSON line accepted from an agent process (64 MiB).
const MAX_LINE_BYTES: usize = 64 * 1024 * 1024;

/// Raw messages coming from the ACP child process.
#[derive(Debug)]
pub enum AcpIncoming {
    Message(Value),
    StderrLine(String),
    Exited,
}

/// Structured diff payload embedded inside an ACP `tool_call` or `tool_call_update`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpDiffContent {
    pub path: String,
    pub old_text: Option<String>,
    pub new_text: String,
}

/// One option offered in an ACP `session/request_permission` request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpPermissionOption {
    pub option_id: String,
    pub name: String,
    pub kind: String,
}

/// One item in an ACP `plan` update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpPlanEntry {
    pub content: String,
    pub status: String,
}

/// Normalized ACP `session/update` payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AcpSessionUpdate {
    ThoughtChunk(String),
    MessageChunk(String),
    ToolCall {
        id: String,
        title: String,
        kind: String,
        status: String,
        target_path: Option<String>,
        diffs: Vec<AcpDiffContent>,
        detail: Option<String>,
    },
    ToolCallUpdate {
        id: String,
        title: Option<String>,
        kind: Option<String>,
        status: Option<String>,
        target_path: Option<String>,
        diffs: Vec<AcpDiffContent>,
        detail: Option<String>,
    },
    Plan(Vec<AcpPlanEntry>),
    ModeChanged(String),
    ConfigOptions(Value),
    Ignored,
}

/// Background-threaded ACP JSON-RPC 2.0 stdio transport.
pub struct AcpProcess {
    child: Child,
    out: Sender<Vec<u8>>,
    pub rx: Receiver<AcpIncoming>,
    next_id: i64,
    pub stderr_tail: Arc<Mutex<VecDeque<String>>>,
}

impl AcpProcess {
    pub fn spawn(
        program: &Path,
        args: &[String],
        cwd: &Path,
        path_env: Option<&OsStr>,
        ctx: egui::Context,
    ) -> std::io::Result<Self> {
        let mut command = Command::new(program);
        if let Some(path) = path_env {
            command.env("PATH", path);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        command
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = command.spawn()?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");

        let (out, out_rx) = mpsc::channel::<Vec<u8>>();
        std::thread::Builder::new()
            .name("acp-writer".into())
            .spawn(move || {
                for bytes in out_rx {
                    if stdin.write_all(&bytes).and_then(|_| stdin.flush()).is_err() {
                        break;
                    }
                }
            })?;

        let (tx, rx) = mpsc::channel();
        let reader_tx = tx.clone();
        let reader_ctx = ctx.clone();
        std::thread::Builder::new()
            .name("acp-reader".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut buf = Vec::with_capacity(4096);
                loop {
                    buf.clear();
                    match read_bounded_line(&mut reader, &mut buf, MAX_LINE_BYTES) {
                        Ok(0) => break,
                        Ok(_) => {
                            let line = String::from_utf8_lossy(&buf);
                            let trimmed = line.trim();
                            if trimmed.is_empty() || !trimmed.starts_with('{') {
                                continue;
                            }
                            if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
                                if reader_tx.send(AcpIncoming::Message(value)).is_err() {
                                    return;
                                }
                                reader_ctx.request_repaint();
                            }
                        }
                        Err(_) => break,
                    }
                }
                let _ = reader_tx.send(AcpIncoming::Exited);
                reader_ctx.request_repaint();
            })?;

        let stderr_tail = Arc::new(Mutex::new(VecDeque::new()));
        let tail = stderr_tail.clone();
        let stderr_ctx = ctx;
        std::thread::Builder::new()
            .name("acp-stderr".into())
            .spawn(move || {
                for line in BufReader::new(stderr).lines() {
                    let Ok(line) = line else { break };
                    let clean = strip_ansi(&line);
                    {
                        let mut guard = tail.lock().unwrap_or_else(|e| e.into_inner());
                        if guard.len() >= 80 {
                            guard.pop_front();
                        }
                        guard.push_back(clean.clone());
                    }
                    if !clean.trim().is_empty() {
                        let _ = tx.send(AcpIncoming::StderrLine(clean));
                        stderr_ctx.request_repaint();
                    }
                }
            })?;

        Ok(Self {
            child,
            out,
            rx,
            next_id: 1,
            stderr_tail,
        })
    }

    fn send_json(&self, value: &Value) {
        let mut bytes = value.to_string().into_bytes();
        bytes.push(b'\n');
        let _ = self.out.send(bytes);
    }

    pub fn request(&mut self, method: &str, params: Value) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }));
        id
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }));
    }

    pub fn respond(&self, id: Value, result: Value) {
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        }));
    }

    pub fn respond_error(&self, id: Value, code: i64, message: &str) {
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message },
        }));
    }

    pub fn last_stderr_line(&self) -> Option<String> {
        let guard = self.stderr_tail.lock().ok()?;
        guard
            .iter()
            .rev()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.chars().take(240).collect())
    }

    pub fn try_exit_code(&mut self) -> Option<i32> {
        self.child.try_wait().ok().flatten().and_then(|s| s.code())
    }
}

impl Drop for AcpProcess {
    fn drop(&mut self) {
        #[cfg(unix)]
        // SAFETY: spawn creates a dedicated process group for this child and
        // we only reap it in this Drop right below.
        unsafe {
            libc::kill(-(self.child.id() as libc::pid_t), libc::SIGTERM);
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(200);
        while std::time::Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        #[cfg(unix)]
        unsafe {
            libc::kill(-(self.child.id() as libc::pid_t), libc::SIGKILL);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Read one `\n`-terminated line up to `max_bytes`.
fn read_bounded_line(
    reader: &mut impl BufRead,
    out: &mut Vec<u8>,
    max_bytes: usize,
) -> std::io::Result<usize> {
    let mut total = 0;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(total);
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if out.len() + take <= max_bytes {
                out.extend_from_slice(&available[..take]);
            }
            reader.consume(take);
            total += take;
            return Ok(total);
        }
        let len = available.len();
        if out.len() + len <= max_bytes {
            out.extend_from_slice(available);
        }
        reader.consume(len);
        total += len;
    }
}

/// Strip basic ANSI escape codes from CLI stderr lines.
pub fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for ch in chars.by_ref() {
                    if ('@'..='~').contains(&ch) {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Build the standard ACP `initialize` params.
pub fn initialize_params() -> Value {
    json!({
        "protocolVersion": 1,
        "clientCapabilities": {
            "fs": {
                "readTextFile": true,
                "writeTextFile": true
            },
            "terminal": false
        },
        "clientInfo": {
            "name": "OxideCode",
            "title": "OxideCode",
            "version": env!("CARGO_PKG_VERSION")
        }
    })
}

/// Build the standard ACP `session/new` params.
pub fn session_new_params(cwd: &Path) -> Value {
    json!({
        "cwd": cwd.to_string_lossy(),
        "mcpServers": []
    })
}

/// Build the standard ACP `session/prompt` params.
pub fn session_prompt_params(session_id: &str, text: &str) -> Value {
    json!({
        "sessionId": session_id,
        "prompt": [
            {
                "type": "text",
                "text": text
            }
        ]
    })
}

/// Parse an ACP `session/update` notification's `params` object.
pub fn parse_session_update(params: &Value) -> AcpSessionUpdate {
    let update = params.get("update").unwrap_or(params);
    let kind = update
        .get("sessionUpdate")
        .or_else(|| update.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("");

    match kind {
        "agent_thought_chunk" | "agent_thought" => {
            if let Some(text) = extract_content_text(update.get("content")) {
                return AcpSessionUpdate::ThoughtChunk(text);
            }
            AcpSessionUpdate::Ignored
        }
        "agent_message_chunk" | "agent_message" => {
            if let Some(text) = extract_content_text(update.get("content")) {
                return AcpSessionUpdate::MessageChunk(text);
            }
            AcpSessionUpdate::Ignored
        }
        "tool_call" => {
            let id = update
                .get("toolCallId")
                .or_else(|| update.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_string();
            let title = update
                .get("title")
                .or_else(|| update.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("Tool call")
                .to_string();
            let tool_kind = update
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("other")
                .to_string();
            let status = update
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("in_progress")
                .to_string();
            let target_path = extract_tool_path(update);
            let diffs = extract_diffs(update.get("content"));
            let detail = extract_tool_detail(update);
            AcpSessionUpdate::ToolCall {
                id,
                title,
                kind: tool_kind,
                status,
                target_path,
                diffs,
                detail,
            }
        }
        "tool_call_update" => {
            let id = update
                .get("toolCallId")
                .or_else(|| update.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_string();
            let title = update
                .get("title")
                .and_then(Value::as_str)
                .map(str::to_string);
            let tool_kind = update
                .get("kind")
                .and_then(Value::as_str)
                .map(str::to_string);
            let status = update
                .get("status")
                .and_then(Value::as_str)
                .map(str::to_string);
            let target_path = extract_tool_path(update);
            let diffs = extract_diffs(update.get("content"));
            let detail = extract_tool_detail(update);
            AcpSessionUpdate::ToolCallUpdate {
                id,
                title,
                kind: tool_kind,
                status,
                target_path,
                diffs,
                detail,
            }
        }
        "plan" => {
            let entries = update
                .get("entries")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| {
                            let content = item.get("content").and_then(Value::as_str)?.to_string();
                            let status = item
                                .get("status")
                                .and_then(Value::as_str)
                                .unwrap_or("pending")
                                .to_string();
                            Some(AcpPlanEntry { content, status })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if entries.is_empty() {
                AcpSessionUpdate::Ignored
            } else {
                AcpSessionUpdate::Plan(entries)
            }
        }
        "current_mode_update" => {
            if let Some(mode) = update
                .get("currentModeId")
                .or_else(|| update.get("modeId"))
                .and_then(Value::as_str)
            {
                AcpSessionUpdate::ModeChanged(mode.to_string())
            } else {
                AcpSessionUpdate::Ignored
            }
        }
        "config_option_update" => {
            if update.get("configOptions").is_some() {
                AcpSessionUpdate::ConfigOptions(update.clone())
            } else if params.get("configOptions").is_some() {
                AcpSessionUpdate::ConfigOptions(params.clone())
            } else {
                AcpSessionUpdate::Ignored
            }
        }
        _ => AcpSessionUpdate::Ignored,
    }
}

/// Parse an ACP `session/request_permission` request's `params`.
pub fn parse_permission_request(
    params: &Value,
) -> (String, Option<String>, Vec<AcpPermissionOption>) {
    let tool_call = params.get("toolCall").unwrap_or(params);
    let title = tool_call
        .get("title")
        .or_else(|| params.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("Permission requested")
        .to_string();
    let detail = extract_tool_path(tool_call).or_else(|| extract_tool_detail(tool_call));
    let mut options = Vec::new();
    if let Some(arr) = params.get("options").and_then(Value::as_array) {
        for item in arr {
            let Some(option_id) = item
                .get("optionId")
                .or_else(|| item.get("id"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            let name = item
                .get("name")
                .or_else(|| item.get("label"))
                .and_then(Value::as_str)
                .unwrap_or(option_id)
                .to_string();
            let kind = item
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("allow_once")
                .to_string();
            options.push(AcpPermissionOption {
                option_id: option_id.to_string(),
                name,
                kind,
            });
        }
    }
    if options.is_empty() {
        options.push(AcpPermissionOption {
            option_id: "allow_once".into(),
            name: "Allow Once".into(),
            kind: "allow_once".into(),
        });
        options.push(AcpPermissionOption {
            option_id: "reject_once".into(),
            name: "Reject".into(),
            kind: "reject_once".into(),
        });
    }
    (title, detail, options)
}

fn extract_content_text(content: Option<&Value>) -> Option<String> {
    let value = content?;
    if let Some(s) = value.as_str() {
        return Some(s.to_string());
    }
    if let Some(text) = value.get("text").and_then(Value::as_str) {
        return Some(text.to_string());
    }
    if let Some(arr) = value.as_array() {
        let mut combined = String::new();
        for item in arr {
            if let Some(t) = item.get("text").and_then(Value::as_str) {
                combined.push_str(t);
            } else if let Some(inner) = item
                .get("content")
                .and_then(|c| c.get("text"))
                .and_then(Value::as_str)
            {
                combined.push_str(inner);
            }
        }
        if !combined.is_empty() {
            return Some(combined);
        }
    }
    None
}

fn extract_diffs(content: Option<&Value>) -> Vec<AcpDiffContent> {
    let mut diffs = Vec::new();
    let Some(items) = content.and_then(Value::as_array) else {
        return diffs;
    };
    for item in items {
        let typ = item.get("type").and_then(Value::as_str).unwrap_or("");
        if typ == "diff" {
            let Some(path) = item.get("path").and_then(Value::as_str) else {
                continue;
            };
            let old_text = item
                .get("oldText")
                .or_else(|| item.get("old_text"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let new_text = item
                .get("newText")
                .or_else(|| item.get("new_text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            diffs.push(AcpDiffContent {
                path: path.to_string(),
                old_text,
                new_text,
            });
        }
    }
    diffs
}

fn extract_tool_path(update: &Value) -> Option<String> {
    if let Some(locs) = update.get("locations").and_then(Value::as_array) {
        for loc in locs {
            if let Some(path) = loc.get("path").and_then(Value::as_str) {
                return Some(path.to_string());
            }
        }
    }
    if let Some(raw) = update.get("rawInput") {
        for key in ["path", "file_path", "filePath", "target_file", "TargetFile"] {
            if let Some(p) = raw.get(key).and_then(Value::as_str) {
                return Some(p.to_string());
            }
        }
    }
    if let Some(items) = update.get("content").and_then(Value::as_array) {
        for item in items {
            if let Some(p) = item.get("path").and_then(Value::as_str) {
                return Some(p.to_string());
            }
        }
    }
    None
}

fn extract_tool_detail(update: &Value) -> Option<String> {
    if let Some(items) = update.get("content").and_then(Value::as_array) {
        let mut chunks = Vec::new();
        for item in items {
            if item.get("type").and_then(Value::as_str) == Some("content") {
                if let Some(t) = extract_content_text(item.get("content")) {
                    chunks.push(t);
                }
            } else if let Some(t) = item.get("text").and_then(Value::as_str) {
                chunks.push(t.to_string());
            }
        }
        if !chunks.is_empty() {
            return Some(chunks.join("\n"));
        }
    }
    if let Some(raw) = update.get("rawInput") {
        if let Some(cmd) = raw.get("command").and_then(Value::as_str) {
            return Some(cmd.to_string());
        }
        if raw.is_object() && !raw.as_object().is_none_or(|m| m.is_empty()) {
            let s = raw.to_string();
            return Some(s.chars().take(400).collect());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_thought_and_message_chunks() {
        let thought = json!({
            "sessionId": "s1",
            "update": {
                "sessionUpdate": "agent_thought_chunk",
                "content": { "type": "text", "text": "Checking diff logic..." }
            }
        });
        assert_eq!(
            parse_session_update(&thought),
            AcpSessionUpdate::ThoughtChunk("Checking diff logic...".into())
        );

        let msg = json!({
            "sessionId": "s1",
            "update": {
                "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": "Done!" }
            }
        });
        assert_eq!(
            parse_session_update(&msg),
            AcpSessionUpdate::MessageChunk("Done!".into())
        );
    }

    #[test]
    fn parses_tool_call_with_embedded_diff() {
        let payload = json!({
            "sessionId": "s1",
            "update": {
                "sessionUpdate": "tool_call_update",
                "toolCallId": "tc_1",
                "title": "Edit src/main.rs",
                "kind": "edit",
                "status": "completed",
                "content": [
                    {
                        "type": "diff",
                        "path": "/repo/src/main.rs",
                        "oldText": "fn main() {}\n",
                        "newText": "fn main() { println!(\"hi\"); }\n"
                    }
                ]
            }
        });
        match parse_session_update(&payload) {
            AcpSessionUpdate::ToolCallUpdate {
                id,
                status,
                diffs,
                target_path,
                ..
            } => {
                assert_eq!(id, "tc_1");
                assert_eq!(status.as_deref(), Some("completed"));
                assert_eq!(target_path.as_deref(), Some("/repo/src/main.rs"));
                assert_eq!(diffs.len(), 1);
                assert_eq!(diffs[0].old_text.as_deref(), Some("fn main() {}\n"));
                assert!(diffs[0].new_text.contains("println!"));
            }
            other => panic!("unexpected update: {other:?}"),
        }
    }

    #[test]
    fn parses_permission_options() {
        let params = json!({
            "sessionId": "s1",
            "toolCall": { "title": "Run cargo test", "rawInput": { "command": "cargo test" } },
            "options": [
                { "optionId": "allow_once", "name": "Allow Once", "kind": "allow_once" },
                { "optionId": "reject_once", "name": "Reject", "kind": "reject_once" }
            ]
        });
        let (title, detail, opts) = parse_permission_request(&params);
        assert_eq!(title, "Run cargo test");
        assert_eq!(detail.as_deref(), Some("cargo test"));
        assert_eq!(opts.len(), 2);
        assert_eq!(opts[0].option_id, "allow_once");
    }

    #[test]
    fn strips_ansi_sequences() {
        assert_eq!(strip_ansi("\x1b[31merror:\x1b[0m failed"), "error: failed");
    }
}
