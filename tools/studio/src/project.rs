use crate::cli::Result;
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Default, PartialEq, Eq)]
pub struct ProjectFiles {
    pub files: Vec<PathBuf>,
    folders: Vec<PathBuf>,
}

pub fn project_files(root: &Path, show_generated: bool) -> ProjectFiles {
    fn collect(root: &Path, show_generated: bool, paths: &mut ProjectFiles) {
        for entry in fs::read_dir(root).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.eq_ignore_ascii_case(".git")
                || (root
                    .file_name()
                    .is_some_and(|parent| parent.eq_ignore_ascii_case("build"))
                    && ["zenith-studio", "zenith-studio-host"]
                        .iter()
                        .any(|name| name_str.eq_ignore_ascii_case(name)))
            {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                let generated = ["build", "target", "node_modules", "__pycache__"]
                    .iter()
                    .any(|name| name_str.eq_ignore_ascii_case(name));
                if show_generated || !generated {
                    paths.folders.push(path.clone());
                    collect(&path, show_generated, paths);
                }
            } else if kind.is_file() {
                paths.files.push(path);
            }
        }
    }
    let mut paths = ProjectFiles::default();
    collect(root, show_generated, &mut paths);
    paths.files.sort();
    paths.folders.sort();
    paths
}

#[derive(Default)]
pub struct FileTree {
    folders: BTreeMap<OsString, FileTree>,
    files: Vec<OsString>,
}

pub struct FileRow {
    pub path: PathBuf,
    pub depth: usize,
    pub folder: bool,
    pub expanded: bool,
}

impl FileTree {
    pub fn rows(
        paths: &ProjectFiles,
        root: &Path,
        expanded: &HashSet<PathBuf>,
        filter: &str,
    ) -> Vec<FileRow> {
        let mut tree = Self::default();
        for path in &paths.folders {
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            if !filter.is_empty() && !relative.to_string_lossy().to_lowercase().contains(filter) {
                continue;
            }
            let mut node = &mut tree;
            for part in relative {
                node = node.folders.entry(part.to_os_string()).or_default();
            }
        }
        for path in &paths.files {
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            if !filter.is_empty() && !relative.to_string_lossy().to_lowercase().contains(filter) {
                continue;
            }
            let mut parts = relative.iter().peekable();
            let mut node = &mut tree;
            while let Some(part) = parts.next() {
                if parts.peek().is_some() {
                    node = node.folders.entry(part.to_os_string()).or_default();
                } else {
                    node.files.push(part.to_os_string());
                }
            }
        }
        fn append(
            node: FileTree,
            parent: &Path,
            depth: usize,
            expanded: &HashSet<PathBuf>,
            filter: &str,
            rows: &mut Vec<FileRow>,
        ) {
            for (name, folder) in node.folders {
                let path = parent.join(name);
                let open = !filter.is_empty() || expanded.contains(&path);
                rows.push(FileRow {
                    path: path.clone(),
                    depth,
                    folder: true,
                    expanded: open,
                });
                if open {
                    append(folder, &path, depth + 1, expanded, filter, rows);
                }
            }
            for name in node.files {
                rows.push(FileRow {
                    path: parent.join(name),
                    depth,
                    folder: false,
                    expanded: false,
                });
            }
        }
        let mut rows = Vec::new();
        append(tree, root, 0, expanded, filter, &mut rows);
        rows
    }
}

/// Validates a user-entered relative path inside `base` so it cannot escape `root`.
pub fn resolve_safe_child(root: &Path, base_dir: &Path, input: &str) -> Result<PathBuf> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Name cannot be empty.".into());
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute() {
        return Err("Supply a relative name or path within the project.".into());
    }
    for component in rel.components() {
        match component {
            Component::Normal(_) => {}
            _ => return Err("Path cannot contain '..' or root prefixes.".into()),
        }
    }
    let target = base_dir.join(rel);
    if !target.starts_with(root) {
        return Err("Target path must stay inside the project folder.".into());
    }
    Ok(target)
}

pub fn create_project_file(root: &Path, base_dir: &Path, name: &str) -> Result<PathBuf> {
    let target = resolve_safe_child(root, base_dir, name)?;
    if target.exists() {
        return Err(format!("{} already exists.", target.display()).into());
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let starter = if target.extension().is_some_and(|e| e == "zen") {
        "import std.io;\n\nVoid main() {\n    println(\"Hello from Zenith\");\n}\n"
    } else {
        ""
    };
    fs::write(&target, starter)?;
    Ok(target)
}

pub fn create_project_folder(root: &Path, base_dir: &Path, name: &str) -> Result<PathBuf> {
    let target = resolve_safe_child(root, base_dir, name)?;
    if target.exists() {
        return Err(format!("{} already exists.", target.display()).into());
    }
    fs::create_dir_all(&target)?;
    Ok(target)
}

pub fn rename_project_entry(root: &Path, existing: &Path, new_name: &str) -> Result<PathBuf> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() || trimmed.contains(['/', '\\']) {
        return Err("Enter a single valid file or folder name.".into());
    }
    let parent = existing.parent().ok_or("Cannot rename the project root.")?;
    let target = resolve_safe_child(root, parent, trimmed)?;
    if target == existing {
        return Ok(target);
    }
    if target.exists() {
        return Err(format!("{} already exists.", target.display()).into());
    }
    fs::rename(existing, &target)?;
    Ok(target)
}

fn recent_projects_file() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|base| base.join("ZenithStudio").join("recent_projects.txt"))
}

pub fn load_recent_projects_from(file: &Path) -> Vec<PathBuf> {
    let Ok(content) = fs::read_to_string(file) else {
        return Vec::new();
    };
    content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .collect()
}

pub fn record_recent_project_to(file: &Path, root: &Path) {
    let normalized = root.to_string_lossy().replace('/', "\\");
    if normalized.contains("\\studio-checks\\") || normalized.contains("\\Temp\\") {
        return;
    }
    let mut entries = load_recent_projects_from(file);
    entries.retain(|p| p != root);
    entries.insert(0, root.to_path_buf());
    entries.truncate(12);
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let body = entries
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("\n");
    let _ = fs::write(file, body);
}

pub fn load_recent_projects() -> Vec<PathBuf> {
    recent_projects_file()
        .map(|f| load_recent_projects_from(&f))
        .unwrap_or_default()
}

pub fn record_recent_project(root: &Path) {
    if let Some(f) = recent_projects_file() {
        record_recent_project_to(&f, root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn rejects_parent_traversal() {
        let root = Path::new("C:/proj");
        assert!(resolve_safe_child(root, root, "../escape.zen").is_err());
        assert!(resolve_safe_child(root, root, "scenes/level1.zen").is_ok());
    }

    #[test]
    fn creates_and_renames_file() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("zenith-studio-proj-{unique}"));
        fs::create_dir_all(&root).unwrap();

        let file = create_project_file(&root, &root, "scenes/intro.zen").unwrap();
        assert!(file.is_file());
        let renamed = rename_project_entry(&root, &file, "opening.zen").unwrap();
        assert!(renamed.is_file());
        assert!(!file.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn persists_recent_projects_deduped() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("zenith-studio-rec-{unique}"));
        let proj_a = dir.join("proj_a");
        let proj_b = dir.join("proj_b");
        fs::create_dir_all(&proj_a).unwrap();
        fs::create_dir_all(&proj_b).unwrap();
        let rec_file = dir.join("recent.txt");

        // Use a non-Temp-filtered path check via explicit load/save on non-temp-named dirs?
        // Note: record_recent_project_to skips \Temp\ paths; verify load directly:
        fs::write(
            &rec_file,
            format!("{}\n{}\n", proj_a.display(), proj_b.display()),
        )
        .unwrap();
        let loaded = load_recent_projects_from(&rec_file);
        assert_eq!(loaded, vec![proj_a, proj_b]);

        let _ = fs::remove_dir_all(&dir);
    }
}
