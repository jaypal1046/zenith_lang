use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitFileState {
    Modified,
    Added,
    Untracked,
    Deleted,
}

#[derive(Clone, Debug, Default)]
pub struct GitSnapshot {
    pub branch: Option<String>,
    pub files: HashMap<PathBuf, GitFileState>,
}

pub struct GitPoller {
    rx: Option<Receiver<GitSnapshot>>,
}

impl GitPoller {
    pub fn new() -> Self {
        Self { rx: None }
    }

    pub fn refresh(&mut self, root: &Path) {
        if self.rx.is_some() {
            return;
        }
        let root = root.to_path_buf();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        thread::spawn(move || {
            let snapshot = collect_git_snapshot(&root);
            let _ = tx.send(snapshot);
        });
    }

    pub fn try_take(&mut self) -> Option<GitSnapshot> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Ok(snap) => {
                self.rx = None;
                Some(snap)
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.rx = None;
                None
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    }
}

fn collect_git_snapshot(root: &Path) -> GitSnapshot {
    let mut snap = GitSnapshot::default();
    let Ok(branch_out) = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(root)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return snap;
    };
    if !branch_out.status.success() {
        return snap;
    }
    let branch = String::from_utf8_lossy(&branch_out.stdout).trim().to_string();
    if !branch.is_empty() {
        snap.branch = Some(branch);
    }
    if let Ok(status_out) = Command::new("git")
        .args(["status", "--porcelain", "-uall"])
        .current_dir(root)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if status_out.status.success() {
            let text = String::from_utf8_lossy(&status_out.stdout);
            snap.files = parse_git_status(&text, root);
        }
    }
    snap
}

pub fn parse_git_status(porcelain: &str, root: &Path) -> HashMap<PathBuf, GitFileState> {
    let mut map = HashMap::new();
    for line in porcelain.lines() {
        if line.len() < 4 {
            continue;
        }
        let xy = &line[..2];
        let raw_path = line[3..].trim();
        let path_part = raw_path
            .rsplit_once(" -> ")
            .map(|(_, new)| new)
            .unwrap_or(raw_path)
            .trim_matches('"');
        let state = if xy == "??" {
            GitFileState::Untracked
        } else if xy.contains('D') {
            GitFileState::Deleted
        } else if xy.contains('A') {
            GitFileState::Added
        } else {
            GitFileState::Modified
        };
        let normalized = path_part.replace('/', "\\");
        map.insert(root.join(normalized), state);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_git_porcelain_statuses() {
        let root = Path::new("C:\\repo");
        let sample = " M src/main.zen\n?? notes.txt\nA  assets/hero.obj\nR  old.zen -> new.zen\n";
        let map = parse_git_status(sample, root);
        assert_eq!(map.get(&root.join("src\\main.zen")), Some(&GitFileState::Modified));
        assert_eq!(map.get(&root.join("notes.txt")), Some(&GitFileState::Untracked));
        assert_eq!(map.get(&root.join("assets\\hero.obj")), Some(&GitFileState::Added));
        assert_eq!(map.get(&root.join("new.zen")), Some(&GitFileState::Modified));
    }
}
