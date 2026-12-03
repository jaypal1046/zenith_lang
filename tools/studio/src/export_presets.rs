use std::fs;
use std::path::Path;

pub const EXPORT_FILE: &str = "zenith.export.zen";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportTarget {
    WindowsDesktop,
    Web,
}

impl ExportTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WindowsDesktop => "windows",
            Self::Web => "web",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "windows" => Some(Self::WindowsDesktop),
            "web" => Some(Self::Web),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportPreset {
    pub name: String,
    pub target: ExportTarget,
    pub entry: String,
    pub output_dir: String,
    pub executable_name: String,
    pub release_mode: bool,
    pub include_assets: bool,
    pub bundle_scene_data: bool,
}

impl ExportPreset {
    pub fn windows_default(entry: &str) -> Self {
        Self {
            name: "Windows Desktop".into(),
            target: ExportTarget::WindowsDesktop,
            entry: entry.to_owned(),
            output_dir: "exports/windows".into(),
            executable_name: "game.exe".into(),
            release_mode: true,
            include_assets: true,
            bundle_scene_data: true,
        }
    }
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn save_export_presets(path: &Path, presets: &[ExportPreset]) -> std::io::Result<()> {
    let mut out = String::from("// ZENITH_EXPORT_PRESETS_V1\n");
    for (i, p) in presets.iter().enumerate() {
        out.push_str(&format!("Void exportPreset{}() {{\n", i + 1));
        out.push_str(&format!("    String name = {};\n", quote(&p.name)));
        out.push_str(&format!("    String target = {};\n", quote(p.target.as_str())));
        out.push_str(&format!("    String entry = {};\n", quote(&p.entry)));
        out.push_str(&format!("    String outputDir = {};\n", quote(&p.output_dir)));
        out.push_str(&format!("    String executableName = {};\n", quote(&p.executable_name)));
        out.push_str(&format!("    Bool releaseMode = {};\n", if p.release_mode { "true" } else { "false" }));
        out.push_str(&format!("    Bool includeAssets = {};\n", if p.include_assets { "true" } else { "false" }));
        out.push_str(&format!("    Bool bundleSceneData = {};\n", if p.bundle_scene_data { "true" } else { "false" }));
        out.push_str("}\n");
    }
    crate::session::write_atomic(path, out.as_bytes())
}

pub fn load_export_presets(path: &Path) -> crate::cli::Result<Vec<ExportPreset>> {
    let text = fs::read_to_string(path)?;
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("// ZENITH_EXPORT_PRESETS_V1") {
        return Err("Unsupported export preset file header.".into());
    }
    let unquote = |s: &str| -> Option<String> {
        let s = s.strip_prefix('"')?.strip_suffix('"')?;
        Some(s.replace("\\\"", "\"").replace("\\\\", "\\"))
    };
    let mut presets = Vec::new();
    let mut cur: Option<ExportPreset> = None;
    for raw in lines {
        let t = raw.trim();
        if t.is_empty() || t.starts_with("//") { continue; }
        if cur.is_none() {
            if t.starts_with("Void ") && t.ends_with('{') {
                cur = Some(ExportPreset::windows_default("src/main.zen"));
            }
            continue;
        }
        if t == "}" {
            presets.push(cur.take().unwrap());
            continue;
        }
        let Some(stmt) = t.strip_suffix(';') else { continue; };
        let Some((lhs, rhs)) = stmt.split_once('=') else { continue; };
        let field = lhs.split_whitespace().nth(1).unwrap_or("");
        let rhs = rhs.trim();
        let p = cur.as_mut().unwrap();
        match field {
            "name" => if let Some(v) = unquote(rhs) { p.name = v; },
            "target" => if let Some(t) = unquote(rhs).and_then(|v| ExportTarget::parse(&v)) { p.target = t; },
            "entry" => if let Some(v) = unquote(rhs) { p.entry = v; },
            "outputDir" => if let Some(v) = unquote(rhs) { p.output_dir = v; },
            "executableName" => if let Some(v) = unquote(rhs) { p.executable_name = v; },
            "releaseMode" => p.release_mode = rhs == "true",
            "includeAssets" => p.include_assets = rhs == "true",
            "bundleSceneData" => p.bundle_scene_data = rhs == "true",
            _ => {}
        }
    }
    Ok(presets)
}

pub fn load_or_create_windows_preset(root: &Path, entry: &Path) -> crate::cli::Result<ExportPreset> {
    let file = root.join(EXPORT_FILE);
    if file.is_file() {
        let presets = load_export_presets(&file)?;
        if let Some(win) = presets.into_iter().find(|p| p.target == ExportTarget::WindowsDesktop) {
            return Ok(win);
        }
    }
    let rel_entry = entry
        .strip_prefix(root)
        .unwrap_or(entry)
        .to_string_lossy()
        .replace('\\', "/");
    let preset = ExportPreset::windows_default(&rel_entry);
    save_export_presets(&file, std::slice::from_ref(&preset))?;
    Ok(preset)
}

pub fn package_export_dir(root: &Path, release_dir: &Path, preset: &ExportPreset) -> std::io::Result<std::path::PathBuf> {
    let dest = root.join(&preset.output_dir);
    fs::create_dir_all(&dest)?;
    if release_dir.is_dir() {
        for entry in fs::read_dir(release_dir)?.flatten() {
            let src = entry.path();
            if src.is_file() {
                let name = entry.file_name();
                let target_name = if preset.target == ExportTarget::WindowsDesktop
                    && src.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                    && !preset.executable_name.is_empty()
                {
                    preset.executable_name.clone()
                } else {
                    name.to_string_lossy().into_owned()
                };
                fs::copy(&src, dest.join(target_name))?;
            }
        }
    }
    if preset.bundle_scene_data {
        for name in [
            "zenith.scene-edits.zen",
            "zenith.ui.zen",
            "zenith.animations.zen",
            "zenith.input.zen",
        ] {
            let src = root.join(name);
            if src.is_file() {
                fs::copy(&src, dest.join(name))?;
            }
        }
        let scenes_src = root.join("scenes");
        if scenes_src.is_dir() {
            copy_dir_recursive(&scenes_src, &dest.join("scenes"))?;
        }
    }
    if preset.include_assets {
        let assets_src = root.join("assets");
        if assets_src.is_dir() {
            copy_dir_recursive(&assets_src, &dest.join("assets"))?;
        }
    }
    Ok(dest)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)?.flatten() {
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_dir_recursive(&p, &target)?;
        } else if p.is_file() {
            fs::copy(&p, &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_loads_and_packages_windows_export_preset() {
        let dir = std::env::temp_dir().join(format!("zenith_export_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("build").join("release")).unwrap();
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::write(dir.join("build").join("release").join("zenith_app.exe"), b"MZ").unwrap();
        fs::write(dir.join("zenith.scene-edits.zen"), "// ZENITH_SCENE_EDITS_V3\n").unwrap();
        fs::write(dir.join("assets").join("hero.obj"), "v 0 0 0\n").unwrap();

        let mut preset = ExportPreset::windows_default("src/custom_entry.zen");
        preset.executable_name = "my_game.exe".into();
        preset.release_mode = false;
        let file = dir.join(EXPORT_FILE);
        save_export_presets(&file, std::slice::from_ref(&preset)).unwrap();
        let loaded = load_export_presets(&file).unwrap();
        assert_eq!(loaded, vec![preset.clone()]);
        assert_eq!(loaded[0].entry, "src/custom_entry.zen");
        assert!(!loaded[0].release_mode);

        let exported = package_export_dir(&dir, &dir.join("build").join("release"), &loaded[0]).unwrap();
        assert!(exported.join("my_game.exe").is_file());
        assert!(exported.join("zenith.scene-edits.zen").is_file());
        assert!(exported.join("assets").join("hero.obj").is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
