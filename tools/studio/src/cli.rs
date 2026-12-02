use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct Options {
    pub root: PathBuf,
    pub entry: PathBuf,
    pub compiler: PathBuf,
    pub assets: Option<(PathBuf, Option<PathBuf>)>,
    pub initial_file: Option<PathBuf>,
}

impl Options {
    pub fn parse() -> Result<Self> {
        Self::parse_from(std::env::args_os().skip(1))
    }

    pub fn parse_from<I>(mut arguments: I) -> Result<Self>
    where
        I: Iterator<Item = std::ffi::OsString>,
    {
        let sdk = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .ok_or("Unable to locate Zenith SDK root")?;
        let demo = sdk.join("examples/game_sdk/character_controller_lab.zen");
        let mut compiler = sdk.join("zenith.exe");
        let (mut target, mut mesh, mut rig) = (None, None, None);

        while let Some(argument) = arguments.next() {
            match argument.to_str() {
                Some("--compiler") => {
                    compiler = arguments.next().ok_or("--compiler requires a path")?.into();
                }
                Some("--mesh") => {
                    mesh = Some(PathBuf::from(
                        arguments.next().ok_or("--mesh requires a path")?,
                    ));
                }
                Some("--rig") => {
                    rig = Some(PathBuf::from(
                        arguments.next().ok_or("--rig requires a path")?,
                    ));
                }
                Some(option) if option.starts_with('-') => {
                    return Err(format!("Unknown option: {option}").into());
                }
                _ if target.is_none() => target = Some(PathBuf::from(argument)),
                _ => return Err("Supply one project directory or .zen entry file".into()),
            }
        }

        let location = std::path::absolute(target.unwrap_or(std::env::current_dir()?))?;
        let (root, entry) = resolve_project_target(&location, sdk, &demo)?;
        let initial_file = location.is_file().then_some(location);
        let assets = match (mesh, rig) {
            (Some(mesh), Some(rig)) if mesh.is_file() && rig.is_file() => {
                Some((std::path::absolute(mesh)?, Some(std::path::absolute(rig)?)))
            }
            (Some(mesh), None) if mesh.is_file() && mesh.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zmodel")) =>
                Some((std::path::absolute(mesh)?, None)),
            (Some(_), Some(_)) => return Err("The supplied model and rig must exist".into()),
            (None, None) if entry == demo => Some((
                sdk.join("examples/assets/sdk/attendant.obj"),
                Some(sdk.join("examples/assets/sdk/attendant.zanim")),
            )),
            (None, None) => None,
            _ => return Err("Supply --mesh <model.zmodel> or --mesh <model.obj> --rig <animation.zanim>".into()),
        };
        if !compiler.is_file() {
            return Err("Build zenith.exe with build.bat first".into());
        }
        Ok(Self {
            root,
            entry,
            compiler: std::path::absolute(compiler)?,
            assets,
            initial_file,
        })
    }
}

/// Resolves a project folder or `.zen` file into `(project_root, entry_file)`.
pub fn resolve_project_target(
    location: &Path,
    sdk: &Path,
    demo: &Path,
) -> Result<(PathBuf, PathBuf)> {
    if location == sdk && demo.is_file() {
        return Ok((location.to_path_buf(), demo.to_path_buf()));
    }
    if location.is_file() && location.extension().is_some_and(|ext| ext == "zen") {
        let parent = location.parent().unwrap_or(location);
        let root = parent
            .ancestors()
            .find(|path| path.join("zenith.json").is_file() || path.join("zenith.yaml").is_file());
        return Ok((root.unwrap_or(parent).to_path_buf(), location.to_path_buf()));
    }
    let folder = if location.is_file() {
        location.parent().ok_or("The file has no project folder")?
    } else if location.is_dir() {
        location
    } else {
        return Err(format!("Workspace path does not exist: {}", location.display()).into());
    };
    Ok((folder.to_path_buf(), workspace_entry(folder)))
}

pub fn workspace_entry(folder: &Path) -> PathBuf {
    find_entry_in_dir(folder).unwrap_or_else(|| folder.join("main.zen"))
}

pub fn find_entry_in_dir(dir: &Path) -> Option<PathBuf> {
    ["lib/main.zen", "src/main.zen", "main.zen"]
        .into_iter()
        .map(|candidate| dir.join(candidate))
        .find(|path| path.is_file())
        .or_else(|| {
            let mut zen_files: Vec<PathBuf> = std::fs::read_dir(dir)
                .ok()?
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_file() && path.extension().is_some_and(|e| e == "zen"))
                .collect();
            zen_files.sort();
            zen_files.into_iter().next()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("zenith-studio-cli-{name}-{unique}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn resolves_src_main_entry() {
        let dir = temp_dir("src-main");
        fs::create_dir_all(dir.join("src")).unwrap();
        let entry = dir.join("src/main.zen");
        fs::write(&entry, "Void main() {}").unwrap();
        let (root, found) = resolve_project_target(
            &dir,
            Path::new("C:/nonexistent"),
            Path::new("C:/nonexistent/demo.zen"),
        )
        .unwrap();
        assert_eq!(root, dir);
        assert_eq!(found, entry);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_single_zen_file_to_manifest_root() {
        let dir = temp_dir("manifest-root");
        fs::write(dir.join("zenith.json"), "{}").unwrap();
        fs::create_dir_all(dir.join("scenes")).unwrap();
        let file = dir.join("scenes/level.zen");
        fs::write(&file, "Void main() {}").unwrap();
        let (root, found) = resolve_project_target(
            &file,
            Path::new("C:/nonexistent"),
            Path::new("C:/nonexistent/demo.zen"),
        )
        .unwrap();
        assert_eq!(root, dir);
        assert_eq!(found, file);
        let _ = fs::remove_dir_all(&dir);
    }
}
