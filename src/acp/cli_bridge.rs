//! Streaming CLI bridge for coding agent CLIs when running without an ACP
//! adapter binary (Claude Code `stream-json`, Codex `exec --json`, Devin `-p`).
//!
//! Normalizes each CLI's native JSONL / text stream into the same structured
//! thinking, tool-activity, file-change, and markdown events as ACP.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};

use eframe::egui;
use serde_json::Value;

use super::protocol::strip_ansi;

/// Which CLI streaming dialect to speak.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliDialect {
    ClaudeStreamJson,
    CodexExecJson,
    DevinCli,
}

/// Normalized events produced by a running CLI turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BridgeEvent {
    SessionId(String),
    ThoughtDelta(String),
    TextDelta(String),
    ToolStart {
        id: String,
        title: String,
        kind: String,
        target_path: Option<String>,
        detail: Option<String>,
    },
    ToolFinish {
        id: String,
        status: String,
        target_path: Option<String>,
        detail: Option<String>,
    },
    FileTouched(String),
    Stderr(String),
    Done {
        error: Option<String>,
    },
}

/// One active non-interactive CLI turn running in a background process group.
pub struct CliTurn {
    child: Child,
    pub rx: Receiver<BridgeEvent>,
}

/// Per-turn model, reasoning effort, and mode flags for direct CLI bridges.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CliRunOptions {
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mode: Option<String>,
}

impl CliRunOptions {
    fn clean(opt: &Option<String>) -> Option<&str> {
        opt.as_deref().map(str::trim).filter(|s| !s.is_empty())
    }
}

/// Build CLI arguments for Claude Code `stream-json` mode.
pub fn claude_args(
    run: &CliRunOptions,
    resume_session: Option<&str>,
    extra_args: &[String],
) -> Vec<String> {
    let mut args = vec![
        "-p".to_string(),
        "--output-format".into(),
        "stream-json".into(),
        "--verbose".into(),
        "--include-partial-messages".into(),
    ];
    let mode = CliRunOptions::clean(&run.mode).unwrap_or("acceptEdits");
    args.push("--permission-mode".into());
    args.push(mode.to_string());
    if let Some(model) = CliRunOptions::clean(&run.model) {
        args.push("--model".into());
        args.push(model.to_string());
    }
    if let Some(effort) = CliRunOptions::clean(&run.effort) {
        args.push("--effort".into());
        args.push(effort.to_string());
    }
    if let Some(session_id) = resume_session.filter(|s| !s.is_empty()) {
        args.push("--resume".into());
        args.push(session_id.to_string());
    }
    args.extend(extra_args.iter().cloned());
    args
}

/// Build CLI arguments for Codex `exec --json` / `exec resume` mode.
pub fn codex_args(
    run: &CliRunOptions,
    resume_session: Option<&str>,
    cwd: &Path,
    extra_args: &[String],
) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(thread_id) = resume_session.filter(|s| !s.is_empty()) {
        args.extend(["exec", "resume", thread_id, "--json"].map(String::from));
    } else {
        args.extend(["exec", "--json", "-C"].map(String::from));
        args.push(cwd.to_string_lossy().into_owned());
    }
    match CliRunOptions::clean(&run.mode) {
        Some("read-only") => {
            args.push("-c".into());
            args.push("sandbox_mode=\"read-only\"".into());
        }
        Some("full-access") => {
            args.push("--dangerously-bypass-approvals-and-sandbox".into());
        }
        _ => {
            args.push("-c".into());
            args.push("sandbox_mode=\"workspace-write\"".into());
        }
    }
    if let Some(model) = CliRunOptions::clean(&run.model) {
        args.push("-m".into());
        args.push(model.to_string());
    }
    if let Some(effort) = CliRunOptions::clean(&run.effort) {
        args.push("-c".into());
        args.push(format!("model_reasoning_effort=\"{effort}\""));
    }
    args.extend(extra_args.iter().cloned());
    args.push("-".into());
    args
}

impl CliTurn {
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        dialect: CliDialect,
        program: &Path,
        extra_args: &[String],
        cwd: &Path,
        path_env: Option<&OsStr>,
        prompt: &str,
        resume_session: Option<&str>,
        run: &CliRunOptions,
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

        let mut pipe_prompt_stdin = true;
        match dialect {
            CliDialect::ClaudeStreamJson => {
                command.args(claude_args(run, resume_session, extra_args));
            }
            CliDialect::CodexExecJson => {
                command.args(codex_args(run, resume_session, cwd, extra_args));
            }
            CliDialect::DevinCli => {
                pipe_prompt_stdin = false;
                command.args(extra_args);
                command.args(["-p", prompt]);
            }
        }

        command
            .current_dir(cwd)
            .stdin(if pipe_prompt_stdin {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = command.spawn()?;
        if pipe_prompt_stdin {
            if let Some(mut stdin) = child.stdin.take() {
                let text = prompt.to_string();
                let _ = std::thread::Builder::new()
                    .name("cli-prompt-stdin".into())
                    .spawn(move || {
                        let _ = stdin.write_all(text.as_bytes());
                        let _ = stdin.flush();
                    });
            }
        }

        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let (tx, rx) = mpsc::channel();

        let err_tx = tx.clone();
        let err_ctx = ctx.clone();
        std::thread::Builder::new()
            .name("cli-stderr".into())
            .spawn(move || {
                for line in BufReader::new(stderr).lines() {
                    let Ok(line) = line else { break };
                    let clean = strip_ansi(&line);
                    if !clean.trim().is_empty() {
                        let _ = err_tx.send(BridgeEvent::Stderr(clean));
                        err_ctx.request_repaint();
                    }
                }
            })?;

        std::thread::Builder::new()
            .name("cli-stdout".into())
            .spawn(move || {
                let mut parser = StreamParser::new(dialect);
                let mut last_error: Option<String> = None;
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    for event in parser.feed_line(&line) {
                        if let BridgeEvent::Done { error: Some(ref e) } = event {
                            last_error = Some(e.clone());
                        }
                        if tx.send(event).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
                let _ = tx.send(BridgeEvent::Done { error: last_error });
                ctx.request_repaint();
            })?;

        Ok(Self { child, rx })
    }

    pub fn try_exit_code(&mut self) -> Option<i32> {
        self.child.try_wait().ok().flatten().and_then(|s| s.code())
    }
}

impl Drop for CliTurn {
    fn drop(&mut self) {
        #[cfg(unix)]
        // SAFETY: spawn placed this child in its own process group and we reap
        // it right here before the pid/pgid can be reused.
        unsafe {
            libc::kill(-(self.child.id() as libc::pid_t), libc::SIGTERM);
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(120);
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

/// Stateful per-turn line parser for Claude, Codex, and Devin CLI output.
pub struct StreamParser {
    dialect: CliDialect,
    saw_stream_text: bool,
    saw_stream_thought: bool,
    codex_reasoning_len: HashMap<String, usize>,
    codex_message_len: HashMap<String, usize>,
}

impl StreamParser {
    pub fn new(dialect: CliDialect) -> Self {
        Self {
            dialect,
            saw_stream_text: false,
            saw_stream_thought: false,
            codex_reasoning_len: HashMap::new(),
            codex_message_len: HashMap::new(),
        }
    }

    pub fn feed_line(&mut self, line: &str) -> Vec<BridgeEvent> {
        match self.dialect {
            CliDialect::ClaudeStreamJson => self.feed_claude(line),
            CliDialect::CodexExecJson => self.feed_codex(line),
            CliDialect::DevinCli => self.feed_devin(line),
        }
    }

    fn feed_claude(&mut self, line: &str) -> Vec<BridgeEvent> {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            return Vec::new();
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(sid) = v.get("session_id").and_then(Value::as_str) {
            if !sid.is_empty() {
                out.push(BridgeEvent::SessionId(sid.to_string()));
            }
        }
        match v.get("type").and_then(Value::as_str).unwrap_or("") {
            "stream_event" => {
                let Some(ev) = v.get("event") else {
                    return out;
                };
                match ev.get("type").and_then(Value::as_str).unwrap_or("") {
                    "content_block_start" => {
                        if let Some(block) = ev.get("content_block") {
                            if block.get("type").and_then(Value::as_str) == Some("tool_use") {
                                let id = block
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("tool")
                                    .to_string();
                                let name = block
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("Tool")
                                    .to_string();
                                out.push(BridgeEvent::ToolStart {
                                    id,
                                    kind: classify_tool_kind(&name),
                                    title: name,
                                    target_path: None,
                                    detail: None,
                                });
                            }
                        }
                    }
                    "content_block_delta" => {
                        if let Some(delta) = ev.get("delta") {
                            match delta.get("type").and_then(Value::as_str).unwrap_or("") {
                                "thinking_delta" => {
                                    if let Some(t) = delta.get("thinking").and_then(Value::as_str) {
                                        if !t.is_empty() {
                                            self.saw_stream_thought = true;
                                            out.push(BridgeEvent::ThoughtDelta(t.to_string()));
                                        }
                                    }
                                }
                                "text_delta" => {
                                    if let Some(t) = delta.get("text").and_then(Value::as_str) {
                                        if !t.is_empty() {
                                            self.saw_stream_text = true;
                                            out.push(BridgeEvent::TextDelta(t.to_string()));
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    "message_stop" => {
                        self.saw_stream_text = false;
                        self.saw_stream_thought = false;
                    }
                    _ => {}
                }
            }
            "assistant" => {
                if let Some(content) = v
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                {
                    for block in content {
                        match block.get("type").and_then(Value::as_str).unwrap_or("") {
                            "thinking" if !self.saw_stream_thought => {
                                if let Some(t) = block.get("thinking").and_then(Value::as_str) {
                                    if !t.is_empty() {
                                        out.push(BridgeEvent::ThoughtDelta(t.to_string()));
                                    }
                                }
                            }
                            "text" if !self.saw_stream_text => {
                                if let Some(t) = block.get("text").and_then(Value::as_str) {
                                    if !t.is_empty() {
                                        out.push(BridgeEvent::TextDelta(t.to_string()));
                                    }
                                }
                            }
                            "tool_use" => {
                                let id = block
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("tool")
                                    .to_string();
                                let name = block
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("Tool")
                                    .to_string();
                                let input = block.get("input");
                                let target_path = input.and_then(extract_input_path);
                                let detail = input.and_then(extract_input_summary);
                                let title = match &target_path {
                                    Some(p) => format!("{name} {}", short_path(p)),
                                    None => name.clone(),
                                };
                                out.push(BridgeEvent::ToolStart {
                                    id,
                                    title,
                                    kind: classify_tool_kind(&name),
                                    target_path: target_path.clone(),
                                    detail,
                                });
                                if let Some(path) = target_path {
                                    if is_edit_tool(&name) {
                                        out.push(BridgeEvent::FileTouched(path));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                self.saw_stream_text = false;
                self.saw_stream_thought = false;
            }
            "user" => {
                if let Some(content) = v
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(Value::as_array)
                {
                    for block in content {
                        if block.get("type").and_then(Value::as_str) == Some("tool_result") {
                            let id = block
                                .get("tool_use_id")
                                .and_then(Value::as_str)
                                .unwrap_or("tool")
                                .to_string();
                            let is_err = block
                                .get("is_error")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            let detail = block
                                .get("content")
                                .and_then(Value::as_str)
                                .map(|s| s.chars().take(400).collect());
                            out.push(BridgeEvent::ToolFinish {
                                id,
                                status: if is_err { "failed" } else { "completed" }.into(),
                                target_path: None,
                                detail,
                            });
                        }
                    }
                }
            }
            "result" if v.get("is_error").and_then(Value::as_bool).unwrap_or(false) => {
                let msg = v
                    .get("result")
                    .and_then(Value::as_str)
                    .unwrap_or("Claude CLI returned an error")
                    .to_string();
                out.push(BridgeEvent::Done { error: Some(msg) });
            }
            _ => {}
        }
        out
    }

    fn feed_codex(&mut self, line: &str) -> Vec<BridgeEvent> {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('{') {
            return Vec::new();
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        match v.get("type").and_then(Value::as_str).unwrap_or("") {
            "thread.started" => {
                if let Some(id) = v.get("thread_id").and_then(Value::as_str) {
                    out.push(BridgeEvent::SessionId(id.to_string()));
                }
            }
            "item.started" | "item.updated" | "item.completed" => {
                let completed = v.get("type").and_then(Value::as_str) == Some("item.completed");
                let Some(item) = v.get("item") else {
                    return out;
                };
                let id = item
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("item")
                    .to_string();
                let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                match item_type {
                    "reasoning" => {
                        if let Some(text) = item.get("text").and_then(Value::as_str) {
                            let sent = *self.codex_reasoning_len.get(&id).unwrap_or(&0);
                            if text.len() > sent && text.is_char_boundary(sent) {
                                out.push(BridgeEvent::ThoughtDelta(text[sent..].to_string()));
                                self.codex_reasoning_len.insert(id, text.len());
                            }
                        }
                    }
                    "agent_message" => {
                        if let Some(text) = item.get("text").and_then(Value::as_str) {
                            let sent = *self.codex_message_len.get(&id).unwrap_or(&0);
                            if text.len() > sent && text.is_char_boundary(sent) {
                                out.push(BridgeEvent::TextDelta(text[sent..].to_string()));
                                self.codex_message_len.insert(id, text.len());
                            }
                        }
                    }
                    "command_execution" => {
                        let cmd = item
                            .get("command")
                            .and_then(Value::as_str)
                            .unwrap_or("shell command")
                            .to_string();
                        if completed {
                            let exit = item.get("exit_code").and_then(Value::as_i64).unwrap_or(0);
                            let detail = item
                                .get("aggregated_output")
                                .and_then(Value::as_str)
                                .map(|s| s.chars().take(400).collect());
                            out.push(BridgeEvent::ToolFinish {
                                id,
                                status: if exit == 0 { "completed" } else { "failed" }.into(),
                                target_path: None,
                                detail,
                            });
                        } else {
                            out.push(BridgeEvent::ToolStart {
                                id,
                                title: format!("Run {}", cmd.chars().take(60).collect::<String>()),
                                kind: "execute".into(),
                                target_path: None,
                                detail: Some(cmd),
                            });
                        }
                    }
                    "file_change" => {
                        let paths: Vec<String> = item
                            .get("changes")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|c| c.get("path").and_then(Value::as_str))
                                    .map(str::to_string)
                                    .collect()
                            })
                            .unwrap_or_default();
                        let first = paths.first().cloned();
                        let title = match &first {
                            Some(p) if paths.len() == 1 => format!("Edit {}", short_path(p)),
                            Some(_) => format!("Edit {} files", paths.len()),
                            None => "File change".into(),
                        };
                        if completed {
                            let status = item
                                .get("status")
                                .and_then(Value::as_str)
                                .unwrap_or("completed")
                                .to_string();
                            out.push(BridgeEvent::ToolFinish {
                                id,
                                status,
                                target_path: first,
                                detail: None,
                            });
                        } else {
                            out.push(BridgeEvent::ToolStart {
                                id,
                                title,
                                kind: "edit".into(),
                                target_path: first,
                                detail: None,
                            });
                        }
                        for p in paths {
                            out.push(BridgeEvent::FileTouched(p));
                        }
                    }
                    "mcp_tool_call" | "web_search" => {
                        let name = item
                            .get("tool")
                            .or_else(|| item.get("name"))
                            .and_then(Value::as_str)
                            .unwrap_or(item_type)
                            .to_string();
                        if completed {
                            out.push(BridgeEvent::ToolFinish {
                                id,
                                status: "completed".into(),
                                target_path: None,
                                detail: None,
                            });
                        } else {
                            out.push(BridgeEvent::ToolStart {
                                id,
                                title: name,
                                kind: "other".into(),
                                target_path: None,
                                detail: None,
                            });
                        }
                    }
                    _ => {}
                }
            }
            "error" => {
                if let Some(msg) = v.get("message").and_then(Value::as_str) {
                    out.push(BridgeEvent::Done {
                        error: Some(msg.to_string()),
                    });
                }
            }
            "turn.failed" => {
                let msg = v
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("Codex turn failed")
                    .to_string();
                out.push(BridgeEvent::Done { error: Some(msg) });
            }
            _ => {}
        }
        out
    }

    fn feed_devin(&mut self, line: &str) -> Vec<BridgeEvent> {
        let clean = strip_ansi(line);
        let trimmed = clean.trim();
        if trimmed.starts_with('{') {
            if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                if let Some(t) = v.get("thinking").and_then(Value::as_str) {
                    return vec![BridgeEvent::ThoughtDelta(t.to_string())];
                }
                if let Some(t) = v.get("text").and_then(Value::as_str) {
                    return vec![BridgeEvent::TextDelta(t.to_string())];
                }
            }
        }
        let mut text = clean;
        text.push('\n');
        vec![BridgeEvent::TextDelta(text)]
    }
}

fn classify_tool_kind(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("edit")
        || lower.contains("write")
        || lower.contains("patch")
        || lower.contains("create")
        || lower.contains("delete")
    {
        "edit".into()
    } else if lower.contains("read") || lower.contains("view") || lower.contains("open") {
        "read".into()
    } else if lower.contains("bash")
        || lower.contains("shell")
        || lower.contains("command")
        || lower.contains("exec")
        || lower.contains("terminal")
    {
        "execute".into()
    } else if lower.contains("grep")
        || lower.contains("glob")
        || lower.contains("search")
        || lower.contains("find")
    {
        "search".into()
    } else {
        "other".into()
    }
}

fn is_edit_tool(name: &str) -> bool {
    classify_tool_kind(name) == "edit"
}

fn extract_input_path(input: &Value) -> Option<String> {
    for key in ["file_path", "path", "filePath", "target_file", "filename"] {
        if let Some(p) = input.get(key).and_then(Value::as_str) {
            return Some(p.to_string());
        }
    }
    None
}

fn extract_input_summary(input: &Value) -> Option<String> {
    if let Some(cmd) = input.get("command").and_then(Value::as_str) {
        return Some(cmd.to_string());
    }
    if let Some(pat) = input.get("pattern").and_then(Value::as_str) {
        return Some(pat.to_string());
    }
    if let Some(path) = extract_input_path(input) {
        return Some(path);
    }
    None
}

fn short_path(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_thinking_text_and_tools() {
        let mut p = StreamParser::new(CliDialect::ClaudeStreamJson);
        let e1 = p.feed_line(r#"{"type":"system","subtype":"init","session_id":"sess_42"}"#);
        assert!(e1.contains(&BridgeEvent::SessionId("sess_42".into())));

        let e2 = p.feed_line(
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"Inspecting code"}}}"#,
        );
        assert_eq!(
            e2,
            vec![BridgeEvent::ThoughtDelta("Inspecting code".into())]
        );

        let e3 = p.feed_line(
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Fixed it."}}}"#,
        );
        assert_eq!(e3, vec![BridgeEvent::TextDelta("Fixed it.".into())]);

        // Assistant summary should not duplicate streamed text, but should emit full tool input.
        let e4 = p.feed_line(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Fixed it."},{"type":"tool_use","id":"tu_1","name":"Edit","input":{"file_path":"src/lib.rs"}}]}}"#,
        );
        assert!(e4
            .iter()
            .any(|e| matches!(e, BridgeEvent::ToolStart { id, .. } if id == "tu_1")));
        assert!(e4.contains(&BridgeEvent::FileTouched("src/lib.rs".into())));
        assert!(!e4.iter().any(|e| matches!(e, BridgeEvent::TextDelta(_))));
    }

    #[test]
    fn parses_codex_reasoning_file_change_and_message() {
        let mut p = StreamParser::new(CliDialect::CodexExecJson);
        let e1 = p.feed_line(r#"{"type":"thread.started","thread_id":"thr_9"}"#);
        assert_eq!(e1, vec![BridgeEvent::SessionId("thr_9".into())]);

        let e2 = p.feed_line(
            r#"{"type":"item.updated","item":{"id":"r1","type":"reasoning","text":"Checking "}}"#,
        );
        let e3 = p.feed_line(
            r#"{"type":"item.completed","item":{"id":"r1","type":"reasoning","text":"Checking tests"}}"#,
        );
        assert_eq!(e2, vec![BridgeEvent::ThoughtDelta("Checking ".into())]);
        assert_eq!(e3, vec![BridgeEvent::ThoughtDelta("tests".into())]);

        let e4 = p.feed_line(
            r#"{"type":"item.completed","item":{"id":"fc1","type":"file_change","status":"completed","changes":[{"path":"src/app.rs","kind":"modified"}]}}"#,
        );
        assert!(e4.contains(&BridgeEvent::FileTouched("src/app.rs".into())));
    }

    #[test]
    fn builds_claude_and_codex_cli_flags() {
        let run = CliRunOptions {
            model: Some("opus".into()),
            effort: Some("high".into()),
            mode: Some("plan".into()),
        };
        let c_args = claude_args(&run, Some("sess_1"), &["--debug".into()]);
        assert_eq!(
            c_args,
            vec![
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--permission-mode",
                "plan",
                "--model",
                "opus",
                "--effort",
                "high",
                "--resume",
                "sess_1",
                "--debug",
            ]
        );

        let empty_run = CliRunOptions {
            model: Some(String::new()),
            effort: None,
            mode: None,
        };
        let default_claude = claude_args(&empty_run, None, &[]);
        assert!(default_claude
            .windows(2)
            .any(|w| w == ["--permission-mode", "acceptEdits"]));
        assert!(!default_claude.iter().any(|a| a == "--model"));
        assert!(!default_claude.iter().any(|a| a == "--effort"));

        let x_run = CliRunOptions {
            model: Some("gpt-6-luna".into()),
            effort: Some("xhigh".into()),
            mode: Some("full-access".into()),
        };
        let new_codex = codex_args(&x_run, None, Path::new("/repo"), &[]);
        assert_eq!(
            new_codex,
            vec![
                "exec",
                "--json",
                "-C",
                "/repo",
                "--dangerously-bypass-approvals-and-sandbox",
                "-m",
                "gpt-6-luna",
                "-c",
                "model_reasoning_effort=\"xhigh\"",
                "-",
            ]
        );

        let ro_run = CliRunOptions {
            model: None,
            effort: None,
            mode: Some("read-only".into()),
        };
        let resume_codex = codex_args(&ro_run, Some("thr_7"), Path::new("/repo"), &[]);
        assert_eq!(
            resume_codex,
            vec![
                "exec",
                "resume",
                "thr_7",
                "--json",
                "-c",
                "sandbox_mode=\"read-only\"",
                "-",
            ]
        );
    }
}
