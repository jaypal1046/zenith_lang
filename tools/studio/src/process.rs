use crate::win32::{send_game_window, send_view};
use std::io::{self, BufRead, BufReader, Read};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_CLOSE;

pub const DEV_PARENT: &str = "ZENITH_STUDIO_PARENT";

pub struct ProcessJob(HANDLE);

impl ProcessJob {
    pub fn attach(child: &Child) -> Self {
        let mut job = Self(unsafe { CreateJobObjectW(null(), null()) });
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if !job.0.is_null()
            && unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                ) == 0
                    || AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) == 0
            }
        {
            job.close();
        }
        job
    }

    fn close(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
            self.0 = null_mut();
        }
    }

    pub fn stop(&mut self, child: &mut Child) {
        if matches!(child.try_wait(), Ok(None)) {
            if !self.0.is_null() {
                self.close();
            } else if let Some(root) = std::env::var_os("SystemRoot") {
                let _ = Command::new(PathBuf::from(root).join("System32/taskkill.exe"))
                    .args(["/T", "/F", "/PID", &child.id().to_string()])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output();
            }
            let _ = child.kill();
        }
        let _ = child.wait();
    }
}

impl Drop for ProcessJob {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct Process {
    child: Child,
    job: ProcessJob,
    window: ProcessWindow,
    output: Receiver<String>,
    exit_observed: Option<Instant>,
}

enum ProcessWindow {
    None,
    Embedded(HWND),
    Game,
}

impl Process {
    pub fn start(command: &mut Command) -> io::Result<Self> {
        Self::spawn(command, ProcessWindow::None)
    }

    pub fn start_embedded(command: &mut Command, view: HWND) -> io::Result<Self> {
        Self::spawn(command, ProcessWindow::Embedded(view))
    }

    pub fn start_game(command: &mut Command) -> io::Result<Self> {
        Self::spawn(command, ProcessWindow::Game)
    }

    fn spawn(command: &mut Command, window: ProcessWindow) -> io::Result<Self> {
        command
            .env_remove(DEV_PARENT)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let ProcessWindow::Embedded(view) = window {
            command.env(DEV_PARENT, (view as usize).to_string());
        }
        let streaming = matches!(window, ProcessWindow::Game);
        let mut child = command.creation_flags(CREATE_NO_WINDOW).spawn()?;
        let job = ProcessJob::attach(&child);
        fn pump(mut reader: impl Read + Send + 'static, logs: Sender<String>, streaming: bool) {
            thread::spawn(move || {
                if streaming {
                    let mut buffer = [0; 4096];
                    let mut pending = Vec::new();
                    while let Ok(count) = reader.read(&mut buffer) {
                        if count == 0 { break; }
                        pending.extend_from_slice(&buffer[..count]);
                        let incomplete = match std::str::from_utf8(&pending) {
                            Err(error) if error.error_len().is_none() => pending.len() - error.valid_up_to(),
                            _ => 0,
                        };
                        let complete = pending.len() - incomplete;
                        if complete != 0 {
                            let chunk = String::from_utf8_lossy(&pending[..complete]).into_owned();
                            if logs.send(chunk).is_err() { return; }
                            pending.drain(..complete);
                        }
                    }
                    if !pending.is_empty() {
                        let _ = logs.send(String::from_utf8_lossy(&pending).into_owned());
                    }
                    return;
                }
                for line in BufReader::new(reader)
                    .split(b'\n')
                    .map_while(std::result::Result::ok)
                {
                    if logs
                        .send(String::from_utf8_lossy(&line).trim_end().to_owned())
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
        let (logs, output) = mpsc::channel();
        if let Some(stdout) = child.stdout.take() {
            pump(stdout, logs.clone(), streaming);
        }
        if let Some(stderr) = child.stderr.take() {
            pump(stderr, logs, streaming);
        }
        Ok(Self {
            child,
            job,
            window,
            output,
            exit_observed: None,
        })
    }

    pub fn poll(
        slot: &mut Option<Self>,
        mut emit: impl FnMut(String),
    ) -> io::Result<Option<ExitStatus>> {
        let Some(process) = slot else {
            return Ok(None);
        };
        let status = process.child.try_wait()?;
        if status.is_some() && process.exit_observed.is_none() {
            process.exit_observed = Some(Instant::now());
            process.job.close();
        }
        for _ in 0..500 {
            match process.output.try_recv() {
                Ok(line) => emit(line),
                Err(TryRecvError::Disconnected) => {
                    if status.is_some() {
                        *slot = None;
                    }
                    return Ok(status);
                }
                Err(TryRecvError::Empty) => {
                    // An untracked descendant can keep a pipe open after the child exits.
                    if process
                        .exit_observed
                        .is_some_and(|time| time.elapsed() >= Duration::from_millis(500))
                    {
                        *slot = None;
                        return Ok(status);
                    }
                    break;
                }
            }
        }
        Ok(None)
    }

    pub fn send_window_message(&self, message: u32, value: usize) -> bool {
        match self.window {
            ProcessWindow::None => false,
            ProcessWindow::Embedded(view) => send_view(view, message, value),
            ProcessWindow::Game => send_game_window(self.child.id(), message, value),
        }
    }

    pub fn stop(&mut self) {
        if self.send_window_message(WM_CLOSE, 0) {
            self.wait_for_exit(Duration::from_millis(250));
        }
        self.job.stop(&mut self.child);
    }

    pub fn wait_for_exit(&mut self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline && matches!(self.child.try_wait(), Ok(None)) {
            thread::sleep(Duration::from_millis(15));
        }
    }
}
