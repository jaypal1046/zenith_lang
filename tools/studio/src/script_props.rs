use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptPropType {
    Float,
    Int,
    Bool,
    String,
    Vec3,
    Color,
}

impl ScriptPropType {
    pub fn parse(ty: &str) -> Option<Self> {
        match ty {
            "Float" | "float" | "Double" | "double" => Some(Self::Float),
            "Int" | "int" => Some(Self::Int),
            "Bool" | "bool" => Some(Self::Bool),
            "String" | "string" => Some(Self::String),
            "Vec3" | "vec3" => Some(Self::Vec3),
            "Color" | "color" => Some(Self::Color),
            _ => None,
        }
    }

    pub fn is_vector(self) -> bool {
        matches!(self, Self::Vec3)
    }

    pub fn is_toggle(self) -> bool {
        matches!(self, Self::Bool)
    }

    pub fn type_name(self) -> &'static str {
        match self {
            Self::Float => "Float",
            Self::Int => "Int",
            Self::Bool => "Bool",
            Self::String => "String",
            Self::Vec3 => "Vec3",
            Self::Color => "Color",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScriptProperty {
    pub file: PathBuf,
    pub line: usize, // 1-based line number
    pub name: String,
    pub ty: ScriptPropType,
    pub value: String,
}

pub fn scan_project_script_properties(root: &Path) -> Vec<ScriptProperty> {
    let mut out = Vec::new();
    let mut files = Vec::new();
    collect_zen_files(root, &mut files);
    files.sort();
    for file in files {
        let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.starts_with("zenith.") || name.ends_with(".zscene.zen") {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&file) {
            out.extend(parse_script_properties(&text, &file));
        }
    }
    out
}

fn collect_zen_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return; };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if matches!(name.as_ref(), "build" | "target" | ".git" | ".zenith") {
                continue;
            }
            collect_zen_files(&path, out);
        } else if name.ends_with(".zen") {
            out.push(path);
        }
    }
}

/// Parses Zenith script properties marked with `@export` / `@inspect` (comment or attribute)
/// or `export <Type> <name> = <value>;`.
pub fn parse_script_properties(source: &str, file: &Path) -> Vec<ScriptProperty> {
    let mut props = Vec::new();
    let mut marked_next = false;

    for (idx, raw) in source.lines().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "@export"
            || trimmed == "@inspect"
            || trimmed.starts_with("// @export")
            || trimmed.starts_with("// @inspect")
        {
            marked_next = true;
            continue;
        }

        let has_inline_mark = trimmed.contains("// @export") || trimmed.contains("// @inspect");
        let code_part = trimmed.split("//").next().unwrap_or("").trim();

        let (explicit_export, decl) = if let Some(rest) = code_part.strip_prefix("export ") {
            (true, rest.trim())
        } else if let Some(rest) = code_part.strip_prefix("@export ") {
            (true, rest.trim())
        } else if let Some(rest) = code_part.strip_prefix("@inspect ") {
            (true, rest.trim())
        } else {
            (false, code_part)
        };

        let is_exposed = marked_next || has_inline_mark || explicit_export;
        marked_next = false;
        if !is_exposed {
            continue;
        }

        let Some(stmt) = decl.strip_suffix(';') else { continue; };
        let Some((lhs, rhs)) = stmt.split_once('=') else { continue; };
        let mut parts = lhs.split_whitespace();
        let Some(ty_str) = parts.next() else { continue; };
        let Some(name_str) = parts.next() else { continue; };
        let Some(ty) = ScriptPropType::parse(ty_str) else { continue; };
        let rhs = rhs.trim();

        let value = match ty {
            ScriptPropType::String => rhs
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .map(|s| s.replace("\\\"", "\"").replace("\\\\", "\\"))
                .unwrap_or_else(|| rhs.to_owned()),
            ScriptPropType::Color => rhs
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(rhs)
                .to_owned(),
            _ => rhs.to_owned(),
        };

        props.push(ScriptProperty {
            file: file.to_path_buf(),
            line: idx + 1,
            name: name_str.to_owned(),
            ty,
            value,
        });
    }
    props
}

pub fn parse_vec3_components(value: &str) -> [String; 3] {
    let inner = value
        .trim()
        .strip_prefix("Vec3(")
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(value);
    let mut parts = inner.split(',').map(|s| s.trim().to_owned());
    [
        parts.next().unwrap_or_else(|| "0".into()),
        parts.next().unwrap_or_else(|| "0".into()),
        parts.next().unwrap_or_else(|| "0".into()),
    ]
}

pub fn format_script_rhs(ty: ScriptPropType, inputs: &[String]) -> Option<String> {
    match ty {
        ScriptPropType::Float => {
            let v: f32 = inputs.first()?.trim().parse().ok()?;
            if !v.is_finite() { return None; }
            Some(if v.fract() == 0.0 { format!("{v:.1}") } else { format!("{v}") })
        }
        ScriptPropType::Int => {
            let v: i64 = inputs.first()?.trim().parse().ok()?;
            Some(v.to_string())
        }
        ScriptPropType::Bool => {
            let s = inputs.first()?.trim().to_ascii_lowercase();
            match s.as_str() {
                "true" | "1" | "on" | "yes" => Some("true".into()),
                "false" | "0" | "off" | "no" => Some("false".into()),
                _ => None,
            }
        }
        ScriptPropType::String | ScriptPropType::Color => {
            let s = inputs.first()?;
            Some(format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
        }
        ScriptPropType::Vec3 => {
            if inputs.len() < 3 { return None; }
            let x: f32 = inputs[0].trim().parse().ok()?;
            let y: f32 = inputs[1].trim().parse().ok()?;
            let z: f32 = inputs[2].trim().parse().ok()?;
            if !x.is_finite() || !y.is_finite() || !z.is_finite() { return None; }
            Some(format!("Vec3({x}, {y}, {z})"))
        }
    }
}

pub fn update_script_property_in_file(prop: &ScriptProperty, inputs: &[String]) -> std::io::Result<bool> {
    let Some(new_rhs) = format_script_rhs(prop.ty, inputs) else {
        return Ok(false);
    };
    let text = std::fs::read_to_string(&prop.file)?;
    let mut lines: Vec<String> = text.lines().map(|l| l.to_owned()).collect();
    let idx = prop.line.saturating_sub(1);
    if idx >= lines.len() {
        return Ok(false);
    }
    let line = &lines[idx];
    let Some(eq_pos) = line.find('=') else { return Ok(false); };
    let Some(semi_rel) = line[eq_pos + 1..].find(';') else { return Ok(false); };
    let semi_pos = eq_pos + 1 + semi_rel;
    let updated = format!("{} = {}{}", line[..eq_pos].trim_end(), new_rhs, &line[semi_pos..]);
    lines[idx] = updated;
    let mut out = lines.join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }
    crate::session::write_atomic(&prop.file, out.as_bytes())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_updates_typed_zenith_script_properties() {
        let dir = std::env::temp_dir().join(format!("zenith_script_props_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("player.zen");
        let src = "\
// @inspect
Float moveSpeed = 5.0;
export Int maxJumps = 2;
@export Bool canDash = true;
String heroName = \"Zenith\"; // @inspect
// @export
Vec3 spawnOffset = Vec3(0, 1.5, 0);
Float internalHelper = 99.0;
";
        std::fs::write(&file, src).unwrap();

        let props = scan_project_script_properties(&dir);
        assert_eq!(props.len(), 5);
        assert_eq!(props[0].name, "moveSpeed");
        assert_eq!(props[0].ty, ScriptPropType::Float);
        assert_eq!(props[0].value, "5.0");
        assert_eq!(props[1].name, "maxJumps");
        assert_eq!(props[1].ty, ScriptPropType::Int);
        assert_eq!(props[2].name, "canDash");
        assert_eq!(props[2].ty, ScriptPropType::Bool);
        assert_eq!(props[3].name, "heroName");
        assert_eq!(props[3].ty, ScriptPropType::String);
        assert_eq!(props[3].value, "Zenith");
        assert_eq!(props[4].name, "spawnOffset");
        assert_eq!(props[4].ty, ScriptPropType::Vec3);
        assert_eq!(parse_vec3_components(&props[4].value), ["0", "1.5", "0"]);

        // Update moveSpeed from Studio inspector
        assert!(update_script_property_in_file(&props[0], &["8.5".into()]).unwrap());
        assert!(update_script_property_in_file(&props[2], &["false".into()]).unwrap());
        let reloaded = scan_project_script_properties(&dir);
        assert_eq!(reloaded[0].value, "8.5");
        assert_eq!(reloaded[2].value, "false");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
