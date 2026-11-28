use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Code,
    Game,
    Rig,
    Split,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceSession {
    pub sidebar_width: Option<i32>,
    pub split_width: Option<i32>,
    pub game_height: Option<i32>,
    pub output_height: Option<i32>,
    pub output_visible: Option<bool>,
    pub layout: Option<Layout>,
    pub explorer_visible: Option<bool>,
    pub scene_visible: Option<bool>,
    pub open_tabs: Vec<PathBuf>,
    pub active_tab: Option<PathBuf>,
}

fn should_persist_root(root: &Path) -> bool {
    let normalized = root.to_string_lossy().replace('/', "\\");
    !normalized.contains("\\studio-checks\\") && !normalized.contains("\\Temp\\")
}

fn session_file_for(root: &Path) -> Option<PathBuf> {
    if !should_persist_root(root) {
        return None;
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let key = stable_hash(&root.to_string_lossy().to_lowercase());
    Some(
        base.join("ZenithStudio/sessions")
            .join(format!("{key:016x}.txt")),
    )
}

pub fn workspace_storage(root: &Path, directory: &str, extension: &str) -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let path = root.to_string_lossy().replace('/', "\\").to_lowercase();
    let key = stable_hash(&path);
    Some(
        base.join("ZenithStudio")
            .join(directory)
            .join(format!("{key:016x}.{extension}")),
    )
}

pub fn write_atomic(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = fs::write(&temporary, content).and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn stable_hash(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub fn load_workspace_session(root: &Path) -> WorkspaceSession {
    let Some(file) = session_file_for(root) else {
        return WorkspaceSession::default();
    };
    load_session_from_file(&file)
}

pub fn save_workspace_session(root: &Path, session: &WorkspaceSession) {
    let Some(file) = session_file_for(root) else {
        return;
    };
    save_session_to_file(&file, session);
}

pub fn load_session_from_file(file: &Path) -> WorkspaceSession {
    let Ok(text) = fs::read_to_string(file) else {
        return WorkspaceSession::default();
    };
    let mut session = WorkspaceSession::default();
    for line in text.lines() {
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "sidebar_width" => session.sidebar_width = val.trim().parse().ok(),
            "split_width" => session.split_width = val.trim().parse().ok(),
            "game_height" => session.game_height = val.trim().parse().ok(),
            "output_height" => session.output_height = val.trim().parse().ok(),
            "output_visible" => session.output_visible = val.trim().parse().ok(),
            "explorer_visible" => session.explorer_visible = val.trim().parse().ok(),
            "scene_visible" => session.scene_visible = val.trim().parse().ok(),
            "layout" => {
                session.layout = match val.trim() {
                    "code" => Some(Layout::Code),
                    "game" => Some(Layout::Game),
                    "rig" => Some(Layout::Rig),
                    "split" => Some(Layout::Split),
                    _ => None,
                }
            }
            "active_tab" => {
                let p = PathBuf::from(val.trim());
                if p.is_file() {
                    session.active_tab = Some(p);
                }
            }
            "tab" => {
                let p = PathBuf::from(val.trim());
                if p.is_file() && !session.open_tabs.contains(&p) {
                    session.open_tabs.push(p);
                }
            }
            _ => {}
        }
    }
    session
}

pub fn save_session_to_file(file: &Path, session: &WorkspaceSession) {
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut lines = Vec::new();
    if let Some(v) = session.sidebar_width {
        lines.push(format!("sidebar_width={v}"));
    }
    if let Some(v) = session.split_width {
        lines.push(format!("split_width={v}"));
    }
    if let Some(v) = session.game_height {
        lines.push(format!("game_height={v}"));
    }
    if let Some(v) = session.output_height {
        lines.push(format!("output_height={v}"));
    }
    if let Some(v) = session.output_visible {
        lines.push(format!("output_visible={v}"));
    }
    if let Some(v) = session.explorer_visible {
        lines.push(format!("explorer_visible={v}"));
    }
    if let Some(v) = session.scene_visible {
        lines.push(format!("scene_visible={v}"));
    }
    if let Some(layout) = session.layout {
        let value = match layout {
            Layout::Code => "code",
            Layout::Game => "game",
            Layout::Rig => "rig",
            Layout::Split => "split",
        };
        lines.push(format!("layout={value}"));
    }
    if let Some(ref p) = session.active_tab {
        lines.push(format!("active_tab={}", p.display()));
    }
    for tab in &session.open_tabs {
        lines.push(format!("tab={}", tab.display()));
    }
    let _ = fs::write(file, lines.join("\n"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn round_trips_workspace_session() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("zenith-studio-sess-{unique}"));
        fs::create_dir_all(&dir).unwrap();
        let tab = dir.join("main.zen");
        fs::write(&tab, "Void main() {}").unwrap();
        let file = dir.join("session.txt");

        let original = WorkspaceSession {
            sidebar_width: Some(240),
            split_width: Some(520),
            game_height: Some(300),
            output_height: Some(180),
            output_visible: Some(true),
            layout: Some(Layout::Split),
            explorer_visible: Some(false),
            scene_visible: Some(true),
            open_tabs: vec![tab.clone()],
            active_tab: Some(tab),
        };
        save_session_to_file(&file, &original);
        let loaded = load_session_from_file(&file);
        assert_eq!(loaded, original);

        let _ = fs::remove_dir_all(&dir);
    }
}
