use crate::cli::Result;
use crate::session::workspace_storage;
use crate::win32::wide;
use std::ffi::OsString;
use std::fs;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows_sys::Win32::Foundation::LocalFree;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    Desktop,
    Web,
}

impl Target {
    pub fn name(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Web => "web",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunProfile {
    pub entry: Option<PathBuf>,
    pub working_dir: Option<PathBuf>,
    pub arguments: String,
    pub target: Target,
}

impl RunProfile {
    pub fn load(root: &Path) -> Result<Self> {
        let Some(file) = workspace_storage(root, "run", "txt") else {
            return Ok(Self::default());
        };
        let text = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default())
            }
            Err(error) => return Err(error.into()),
        };
        let mut profile = Self::default();
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "entry" => profile.entry = Some(root.join(value)),
                "working_directory" => profile.working_dir = Some(root.join(value)),
                "arguments" => profile.arguments = value.to_owned(),
                "target" if value == "web" => profile.target = Target::Web,
                _ => {}
            }
        }
        Ok(profile)
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        let path = workspace_storage(root, "run", "txt").ok_or(
            "Windows application data is unavailable. The run configuration could not be saved.",
        )?;
        let mut lines = vec![
            format!("target={}", self.target.name()),
            format!("arguments={}", self.arguments),
        ];
        for (name, value) in [
            ("entry", &self.entry),
            ("working_directory", &self.working_dir),
        ] {
            if let Some(value) = value {
                let relative = value.strip_prefix(root).unwrap_or(value);
                lines.push(format!(
                    "{name}={}",
                    if relative.as_os_str().is_empty() {
                        ".".to_owned()
                    } else {
                        relative.display().to_string()
                    }
                ));
            }
        }
        crate::session::write_atomic(&path, lines.join("\n").as_bytes())?;
        Ok(())
    }

    pub fn validate(&self, root: &Path) -> Result<()> {
        if let Some(entry) = &self.entry {
            if !entry.is_file() || !entry.extension().is_some_and(|ext| ext == "zen") {
                return Err(format!(
                    "Choose an existing .zen entry file. Current entry: {}",
                    entry.display()
                )
                .into());
            }
        }
        let cwd = self.working_dir.as_deref().unwrap_or(root);
        if self.target == Target::Desktop && !cwd.is_dir() {
            return Err(format!(
                "The run working directory does not exist: {}",
                cwd.display()
            )
            .into());
        }
        if self.target == Target::Web && !self.arguments.trim().is_empty() {
            return Err(
                "Program arguments apply to the desktop target. Clear them for web.".into(),
            );
        }
        self.argv()?;
        Ok(())
    }

    pub fn launch(&self, executable: &Path, root: &Path) -> Result<Command> {
        let mut command = Command::new(executable);
        command.current_dir(self.working_dir.as_deref().unwrap_or(root));
        command.args(self.argv()?);
        Ok(command)
    }

    fn argv(&self) -> Result<Vec<OsString>> {
        if self.arguments.contains(['\0', '\r', '\n']) {
            return Err("Program arguments must fit on a single line.".into());
        }
        let input = wide(format!("zenith-program {}", self.arguments));
        let mut count = 0;
        unsafe {
            let result = command_line_to_argv(input.as_ptr(), &mut count);
            if result.is_null() {
                return Err(std::io::Error::last_os_error().into());
            }
            let args = std::slice::from_raw_parts(result, count as usize)
                .iter()
                .skip(1)
                .map(|arg| {
                    let length = (0..).take_while(|&i| *arg.add(i) != 0).count();
                    OsString::from_wide(std::slice::from_raw_parts(*arg, length))
                })
                .collect();
            LocalFree(result.cast());
            Ok(args)
        }
    }
}

#[link(name = "shell32")]
extern "system" {
    #[link_name = "CommandLineToArgvW"]
    fn command_line_to_argv(command: *const u16, count: *mut i32) -> *mut *mut u16;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_keeps_argument_boundaries_and_working_directory() {
        let profile = RunProfile {
            working_dir: Some(PathBuf::from(r"C:\My Project\assets")),
            arguments: r#"--mode "two words" "" "हिन्दी""#.to_owned(),
            ..Default::default()
        };
        let run = profile
            .launch(Path::new("game.exe"), Path::new(r"C:\My Project"))
            .unwrap();
        assert_eq!(run.get_current_dir(), profile.working_dir.as_deref());
        assert_eq!(
            run.get_args().collect::<Vec<_>>(),
            ["--mode", "two words", "", "हिन्दी"]
        );
    }
}
