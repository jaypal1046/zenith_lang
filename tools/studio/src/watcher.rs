use crate::win32::wide;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Foundation::{
    HANDLE, HWND, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Threading::WaitForSingleObject;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_PROJECT_FILES_CHANGED: u32 = 0x8000 /* WM_APP */ + 10;

const FILE_NOTIFY_CHANGE_FILE_NAME: u32 = 0x0000_0001;
const FILE_NOTIFY_CHANGE_DIR_NAME: u32 = 0x0000_0002;

#[link(name = "kernel32")]
extern "system" {
    fn FindFirstChangeNotificationW(
        lp_path_name: *const u16,
        b_watch_subtree: i32,
        dw_notify_filter: u32,
    ) -> HANDLE;
    fn FindNextChangeNotification(h_change_handle: HANDLE) -> i32;
    fn FindCloseChangeNotification(h_change_handle: HANDLE) -> i32;
}

pub struct DirectoryWatcher {
    stop: Arc<AtomicBool>,
}

impl DirectoryWatcher {
    pub fn start(root: &Path, window: HWND) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let path_w = wide(root);
        let hwnd_raw = window as usize;

        thread::spawn(move || unsafe {
            let handle = FindFirstChangeNotificationW(
                path_w.as_ptr(),
                1,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME,
            );
            if handle == INVALID_HANDLE_VALUE || handle.is_null() {
                return;
            }
            let interval = Duration::from_millis(350);
            let mut next_post = Instant::now();
            let mut pending = false;
            while !stop_flag.load(Ordering::Relaxed) {
                let timeout = if pending {
                    next_post
                        .saturating_duration_since(Instant::now())
                        .as_millis()
                        .max(1) as u32
                } else {
                    400
                };
                let wait = WaitForSingleObject(handle, timeout);
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                if wait == WAIT_OBJECT_0 {
                    pending = true;
                    if FindNextChangeNotification(handle) == 0 {
                        break;
                    }
                } else if wait != WAIT_TIMEOUT {
                    break;
                }
                if pending && Instant::now() >= next_post {
                    PostMessageW(hwnd_raw as HWND, WM_PROJECT_FILES_CHANGED, 0, 0);
                    next_post = Instant::now() + interval;
                    pending = false;
                }
            }
            FindCloseChangeNotification(handle);
        });

        Self { stop }
    }
}

impl Drop for DirectoryWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub struct SourceWatch {
    files: Vec<(PathBuf, Option<SystemTime>, u64)>,
    next_scan: Instant,
    pending: bool,
}

impl SourceWatch {
    pub fn new(root: &Path, entry: &Path) -> Self {
        Self {
            files: Self::snapshot(root, entry),
            next_scan: Instant::now() + Duration::from_millis(350),
            pending: false,
        }
    }

    pub fn poll(&mut self, root: &Path, entry: &Path) -> bool {
        let now = Instant::now();
        if now < self.next_scan {
            return false;
        }
        self.next_scan = now + Duration::from_millis(350);
        let files = Self::snapshot(root, entry);
        if files != self.files {
            self.files = files;
            self.pending = true;
            return false;
        }
        std::mem::take(&mut self.pending)
    }

    fn snapshot(root: &Path, entry: &Path) -> Vec<(PathBuf, Option<SystemTime>, u64)> {
        let mut paths = crate::project::project_files(root, false).files;
        let windows = root.join("windows");
        let web = root.join("web");
        paths.retain(|path| {
            path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zen"))
                || path.starts_with(&windows)
                || path.starts_with(&web)
        });
        if !paths.iter().any(|path| path == entry) {
            paths.push(entry.to_path_buf());
        }
        paths.into_iter()
            .filter_map(|path| {
                let metadata = fs::metadata(&path).ok()?;
                Some((path, metadata.modified().ok(), metadata.len()))
            })
            .collect()
    }
}
