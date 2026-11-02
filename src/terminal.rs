//! Integrated terminal: runs real OS processes (cargo, rustc, git, shells)
//! in a background thread and also supports instant builtins (`bench`, `help`,
//! `clear`) matching the `.aistudio` showcase.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;

/// One printed line in the terminal panel.
#[derive(Clone, Debug)]
pub struct TermLine {
    pub kind: TermKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum TermKind {
    Input,
    Output,
    Error,
    Success,
    Info,
}

/// Background command runner feeding the terminal panel.
pub struct Terminal {
    lines: VecDeque<TermLine>,
    rx: Option<Receiver<TermLine>>,
    busy: bool,
    cwd: PathBuf,
}

impl Terminal {
    pub fn new(cwd: PathBuf) -> Self {
        let mut t = Self {
            lines: VecDeque::new(),
            rx: None,
            busy: false,
            cwd,
        };
        t.reset_banner();
        t
    }

    pub fn reset_banner(&mut self) {
        self.lines.clear();
    }

    pub fn set_cwd(&mut self, cwd: PathBuf) {
        self.cwd = cwd;
    }

    #[allow(dead_code)]
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub fn lines(&self) -> &VecDeque<TermLine> {
        &self.lines
    }

    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.lines.clear();
    }

    pub fn push(&mut self, kind: TermKind, text: impl Into<String>) {
        let text = text.into();
        while self.lines.len() > 5000 {
            self.lines.pop_front();
        }
        self.lines.push_back(TermLine { kind, text });
    }

    /// Run a program directly (no shell): best for `cargo`, `rustc`, `git`.
    pub fn run_program(&mut self, program: &str, args: &[&str], cwd: &Path) {
        if self.busy {
            self.push(TermKind::Error, "a command is already running");
            return;
        }
        let echo = format!("{} $ {} {}", cwd.display(), program, args.join(" "));
        self.push(TermKind::Input, echo);
        self.cwd = cwd.to_path_buf();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.busy = true;
        let program = program.to_string();
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let cwd = cwd.to_path_buf();
        thread::spawn(move || {
            let send = |kind, text: String| {
                let _ = tx.send(TermLine { kind, text });
            };
            match Command::new(&program)
                .args(&args)
                .current_dir(&cwd)
                .output()
            {
                Err(e) => send(TermKind::Error, format!("failed to start `{program}`: {e}")),
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    for line in stdout.lines() {
                        send(TermKind::Output, line.to_string());
                    }
                    for line in stderr.lines() {
                        send(TermKind::Error, line.to_string());
                    }
                    if out.status.success() {
                        send(
                            TermKind::Success,
                            format!("✓ Finished `{program}` ({})", out.status),
                        );
                    } else {
                        send(
                            TermKind::Error,
                            format!("process exited with {}", out.status),
                        );
                    }
                }
            }
        });
    }

    /// Run free-form input through builtins (`clear`, `help`, `bench`) or the platform shell.
    #[allow(dead_code)]
    pub fn poll(&mut self) {
        if let Some(rx) = self.rx.take() {
            let mut done = false;
            for line in rx.try_iter() {
                self.push(line.kind, line.text);
            }
            match rx.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Disconnected) => done = true,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Ok(line) => self.push(line.kind, line.text),
            }
            if !done {
                self.rx = Some(rx);
            } else {
                self.busy = false;
            }
        }
    }

    /// Blocking helper used by non-interactive callers (diagnostics refresh).
    pub fn run_blocking(program: &str, args: &[&str], cwd: &Path) -> (bool, String) {
        match Command::new(program).args(args).current_dir(cwd).output() {
            Err(e) => (false, format!("failed to start `{program}`: {e}")),
            Ok(out) => {
                let mut text = String::new();
                text.push_str(&String::from_utf8_lossy(&out.stdout));
                text.push_str(&String::from_utf8_lossy(&out.stderr));
                (out.status.success(), text)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocking_cargo_version() {
        let (ok, text) = Terminal::run_blocking("cargo", &["--version"], Path::new("."));
        assert!(ok, "cargo should run: {text}");
        assert!(text.contains("cargo"));
    }

    #[test]
    fn busy_flag_round_trip() {
        let mut t = Terminal::new(PathBuf::from("."));
        t.run_program("cargo", &["--version"], Path::new("."));
        for _ in 0..200 {
            t.poll();
            if !t.is_busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!t.is_busy());
        assert!(t
            .lines()
            .iter()
            .any(|l| matches!(l.kind, TermKind::Success)));
    }
    #[test]
    #[ignore = "manual memory baseline; run with --ignored --nocapture --test-threads=1"]
    fn hardening_measure_output_retention() {
        let mut terminal = Terminal::new(PathBuf::from("."));
        let sample = |phase: &str, terminal: &Terminal| {
            let rss_kib = std::fs::read_to_string("/proc/self/status")
                .ok()
                .and_then(|status| {
                    status
                        .lines()
                        .find(|line| line.starts_with("VmRSS:"))
                        .and_then(|line| line.split_whitespace().nth(1))
                        .and_then(|value| value.parse::<u64>().ok())
                });
            let bytes: usize = terminal.lines.iter().map(|line| line.text.len()).sum();
            println!(
                "HARDENING_METRIC {}",
                serde_json::json!({"case":"output_retention","phase":phase,"rss_kib":rss_kib,"retained_bytes":bytes,"lines":terminal.lines.len()})
            );
        };
        for _ in 0..32 {
            terminal.push(TermKind::Output, "w".repeat(65_536));
        }
        sample("warmup", &terminal);
        for phase in ["N=200", "2N=400", "3N=600"] {
            for _ in 0..200 {
                terminal.push(TermKind::Output, "x".repeat(65_536));
            }
            sample(phase, &terminal);
        }
        terminal.clear();
        sample("cleared", &terminal);
    }
}
