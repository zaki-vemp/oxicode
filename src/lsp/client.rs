//! One language server process speaking JSON-RPC 2.0 over stdio.
//!
//! Reading and writing happen on background threads so a slow or stuck
//! server can never block the UI thread; the UI polls `rx` once per frame.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use eframe::egui;
use serde_json::{json, Value};

/// Largest message accepted from a server (guards against a broken stream).
const MAX_MESSAGE: usize = 256 * 1024 * 1024;

pub enum Incoming {
    Message(Value),
    Exited,
}

pub struct Client {
    child: Child,
    out: Sender<Vec<u8>>,
    pub rx: Receiver<Incoming>,
    next_id: i64,
    pub stderr_tail: Arc<Mutex<VecDeque<String>>>,
}

impl Client {
    pub fn spawn(
        program: &Path,
        args: &[String],
        cwd: &Path,
        path_env: Option<&std::ffi::OsStr>,
        ctx: egui::Context,
    ) -> std::io::Result<Self> {
        let mut command = Command::new(program);
        if let Some(path) = path_env {
            command.env("PATH", path);
        }
        command
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = command.spawn()?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");

        let (out, out_rx) = mpsc::channel::<Vec<u8>>();
        std::thread::Builder::new()
            .name("lsp-writer".into())
            .spawn(move || {
                for bytes in out_rx {
                    if stdin.write_all(&bytes).and_then(|_| stdin.flush()).is_err() {
                        break;
                    }
                }
            })?;

        let (tx, rx) = mpsc::channel();
        let reader_ctx = ctx.clone();
        std::thread::Builder::new()
            .name("lsp-reader".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                while let Some(message) = read_message(&mut reader) {
                    if tx.send(Incoming::Message(message)).is_err() {
                        return;
                    }
                    reader_ctx.request_repaint();
                }
                let _ = tx.send(Incoming::Exited);
                reader_ctx.request_repaint();
            })?;

        let stderr_tail = Arc::new(Mutex::new(VecDeque::new()));
        let tail = stderr_tail.clone();
        std::thread::Builder::new()
            .name("lsp-stderr".into())
            .spawn(move || {
                for line in BufReader::new(stderr).lines() {
                    let Ok(line) = line else { break };
                    let mut tail = tail.lock().unwrap_or_else(|e| e.into_inner());
                    if tail.len() >= 40 {
                        tail.pop_front();
                    }
                    tail.push_back(line);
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

    fn send(&self, value: &Value) {
        let body = value.to_string();
        let mut bytes = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
        bytes.extend_from_slice(body.as_bytes());
        let _ = self.out.send(bytes);
    }

    pub fn request(&mut self, method: &str, params: Value) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    pub fn respond(&self, id: Value, result: Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    pub fn respond_error(&self, id: Value, code: i64, message: &str) {
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {"code": code, "message": message},
        }));
    }

    /// Last stderr line, for status messages when a server dies.
    pub fn last_error_line(&self) -> Option<String> {
        let tail = self.stderr_tail.lock().ok()?;
        tail.iter()
            .rev()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.chars().take(200).collect())
    }

    /// Ask politely, then make sure the process is gone.
    pub fn shutdown(&mut self) {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": "shutdown", "params": null}));
        self.notify("exit", Value::Null);
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.shutdown();
        // Give the server a moment to exit on its own, then kill it.
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(300);
        while std::time::Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Read one `Content-Length` framed message. `None` on EOF or a broken stream.
fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    loop {
        let mut length = None;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).ok()? == 0 {
                return None;
            }
            let header = header.trim_end();
            if header.is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse::<usize>().ok();
                }
            }
        }
        let Some(length) = length.filter(|&l| l <= MAX_MESSAGE) else {
            // No length (or a garbage header block): resynchronize.
            continue;
        };
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body).ok()?;
        if let Ok(value) = serde_json::from_slice(&body) {
            return Some(value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_framed_messages_and_skips_bad_bodies() {
        let a = r#"{"jsonrpc":"2.0","id":1,"result":null}"#;
        let b = r#"{"jsonrpc":"2.0","method":"x"}"#;
        let stream = format!(
            "Content-Length: {}\r\nContent-Type: application/vscode-jsonrpc\r\n\r\n{a}Content-Length: 3\r\n\r\nbadContent-Length: {}\r\n\r\n{b}",
            a.len(),
            b.len()
        );
        let mut reader = std::io::Cursor::new(stream.into_bytes());
        assert_eq!(read_message(&mut reader).unwrap()["id"], 1);
        assert_eq!(read_message(&mut reader).unwrap()["method"], "x");
        assert!(read_message(&mut reader).is_none());
    }
}
