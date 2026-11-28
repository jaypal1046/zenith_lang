use crate::theme::Theme;
use std::fs;
use std::path::PathBuf;

pub struct Settings {
    pub theme: Theme,
    pub word_wrap: bool,
    pub line_numbers: bool,
    pub zoom: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            word_wrap: false,
            line_numbers: true,
            zoom: 100,
        }
    }
}

impl Settings {
    fn path() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("ZenithStudio/settings.txt"))
    }

    pub fn load() -> Self {
        let mut settings = Self::default();
        let Some(text) = Self::path().and_then(|path| fs::read_to_string(path).ok()) else {
            return settings;
        };
        for (setting, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match setting {
                "theme" if value == "light" => settings.theme = Theme::Light,
                "word_wrap" => settings.word_wrap = value.parse().unwrap_or(settings.word_wrap),
                "line_numbers" => {
                    settings.line_numbers = value.parse().unwrap_or(settings.line_numbers)
                }
                "zoom" => settings.zoom = value.parse::<i32>().unwrap_or(100).clamp(70, 200),
                _ => {}
            }
        }
        settings
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = Self::path() else {
            return Ok(());
        };
        fs::create_dir_all(path.parent().unwrap())?;
        let theme = if self.theme == Theme::Light {
            "light"
        } else {
            "dark"
        };
        let data = format!(
            "theme={theme}\nword_wrap={}\nline_numbers={}\nzoom={}\n",
            self.word_wrap, self.line_numbers, self.zoom
        );
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temporary, data).and_then(|()| fs::rename(&temporary, &path))
    }
}
