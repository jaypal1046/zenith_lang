use crate::process::ProcessJob;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

pub struct TerminalSession {
    child: Option<(Child, ProcessJob)>,
    stdin: Option<ChildStdin>,
    rx: Receiver<String>,
    tx: Sender<String>,
    cwd: PathBuf,
    compiler: PathBuf,
}

impl TerminalSession {
    pub fn start(cwd: &Path, compiler: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut session = Self {
            child: None,
            stdin: None,
            rx,
            tx,
            cwd: cwd.to_path_buf(),
            compiler: compiler.to_path_buf(),
        };
        session.spawn_shell();
        session
    }

    pub fn restart(&mut self) {
        self.stop();
        (self.tx, self.rx) = mpsc::channel();
        self.spawn_shell();
    }

    fn spawn_shell(&mut self) {
        let mut cmd = Command::new("cmd.exe");
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let paths = self
            .compiler
            .parent()
            .into_iter()
            .map(Path::to_path_buf)
            .chain(std::env::split_paths(&inherited));
        let path = std::env::join_paths(paths).unwrap_or(inherited);
        cmd.args(["/D", "/Q"])
            .current_dir(&self.cwd)
            .env("PATH", path)
            .env("ZENITH_EXE", self.compiler.as_os_str())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);
        let Ok(mut child) = cmd.spawn() else {
            let _ = self
                .tx
                .send("[Terminal] Failed to start cmd.exe\r\n".to_string());
            return;
        };
        let job = ProcessJob::attach(&child);
        self.stdin = child.stdin.take();
        if let Some(stdout) = child.stdout.take() {
            pump(stdout, self.tx.clone());
        }
        if let Some(stderr) = child.stderr.take() {
            pump(stderr, self.tx.clone());
        }
        self.child = Some((child, job));
        let _ = self
            .tx
            .send(format!("Zenith Terminal ({})\r\n", self.cwd.display()));
    }

    pub fn send_command(&mut self, line: &str) {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if self
            .child
            .as_mut()
            .and_then(|(child, _)| child.try_wait().ok().flatten())
            .is_some()
            || self.stdin.is_none()
        {
            self.restart();
        }
        let _ = self.tx.send(format!("> {trimmed}\r\n"));
        if let Some(stdin) = self.stdin.as_mut() {
            if write!(stdin, "{trimmed}\r\n").is_err() || stdin.flush().is_err() {
                self.restart();
                let _ = self.tx.send(
                    "[Terminal] Previous command could not be sent. Run it again.\r\n".to_owned(),
                );
            }
        }
    }

    pub fn drain_output(&self, max_chunks: usize) -> Option<String> {
        let mut out = String::new();
        for _ in 0..max_chunks {
            match self.rx.try_recv() {
                Ok(chunk) => out.push_str(&chunk),
                Err(_) => break,
            }
        }
        (!out.is_empty()).then_some(out)
    }

    pub fn stop(&mut self) {
        self.stdin = None;
        if let Some((mut child, mut job)) = self.child.take() {
            job.stop(&mut child);
        }
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        self.stop();
    }
}

fn pump(reader: impl Read + Send + 'static, tx: Sender<String>) {
    thread::spawn(move || {
        for line in BufReader::new(reader)
            .split(b'\n')
            .map_while(std::result::Result::ok)
        {
            let text = String::from_utf8_lossy(&line);
            let clean = text.trim_end_matches('\r');
            if tx.send(format!("{clean}\r\n")).is_err() {
                break;
            }
        }
    });
}
