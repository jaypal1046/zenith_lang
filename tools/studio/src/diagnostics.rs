use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub file: Option<PathBuf>,
    pub line: usize,
    pub col: Option<usize>,
    pub message: String,
}

/// Parses compiler/build output lines into structured diagnostics.
/// Supports Zenith and C++ (`path:line:col: error: ...`), legacy Zenith errors,
/// and Rust-style (`--> path:line:col`) diagnostic lines.
pub fn parse_diagnostic_line(line: &str, root: &Path, default_entry: &Path) -> Option<Diagnostic> {
    let trimmed = line.trim();
    let payload = trimmed
        .strip_prefix("[Build]")
        .or_else(|| trimmed.strip_prefix("[Test]"))
        .map(str::trim)
        .unwrap_or(trimmed);

    // 1. Zenith frontend format: "Parser Error: ... at line 12" or "... at line 12, column 4"
    if payload.starts_with("Parser Error:") {
        if let Some(idx) = payload.rfind(" at line ") {
            let after = &payload[idx + 9..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(line_no) = digits.parse::<usize>() {
                if line_no > 0 {
                    return Some(Diagnostic {
                        file: Some(default_entry.to_path_buf()),
                        line: line_no,
                        col: None,
                        message: payload.to_string(),
                    });
                }
            }
        }
    }

    // 2. Rust / GCC / Clang "file:line:col: error:" or "file:line:"
    // Handle Windows drive prefix like C:\path\file.cpp:42:10: error: ...
    let semantic_path = payload.strip_prefix("[Semantic Error] ").map(str::trim);
    let search_target = semantic_path.or_else(|| payload.strip_prefix("-->").map(str::trim)).unwrap_or(payload);
    if let Some((path_str, line_no, col_no, msg)) = split_path_line_col(search_target) {
        let lower = msg.to_ascii_lowercase();
        let is_diag = semantic_path.is_some()
            || payload.starts_with("-->")
            || lower.contains("error")
            || lower.contains("warning")
            || lower.contains("note:");
        if is_diag && line_no > 0 {
            let candidate = PathBuf::from(path_str);
            let resolved = if candidate.is_absolute() {
                candidate
            } else {
                root.join(candidate)
            };
            return Some(Diagnostic {
                file: Some(if msg.starts_with("Parser Error:") || resolved.exists() {
                    resolved
                } else {
                    default_entry.to_path_buf()
                }),
                line: line_no,
                col: col_no,
                message: payload.to_string(),
            });
        }
    }

    None
}

fn split_path_line_col(text: &str) -> Option<(&str, usize, Option<usize>, &str)> {
    let bytes = text.as_bytes();
    let start = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        2
    } else {
        0
    };
    let rel_colon1 = text[start..].find(':')?;
    let colon1 = start + rel_colon1;
    let file_part = text[..colon1].trim();
    if file_part.is_empty() {
        return None;
    }
    let rest1 = &text[colon1 + 1..];
    let digits1: String = rest1.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits1.is_empty() {
        return None;
    }
    let line_no = digits1.parse::<usize>().ok()?;
    let after1 = &rest1[digits1.len()..];
    if let Some(rest2) = after1.strip_prefix(':') {
        let digits2: String = rest2.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits2.is_empty() {
            if let Ok(col_no) = digits2.parse::<usize>() {
                let msg = rest2[digits2.len()..].trim_start_matches(':').trim();
                return Some((file_part, line_no, Some(col_no), msg));
            }
        }
    }
    let msg = after1.trim_start_matches(':').trim();
    Some((file_part, line_no, None, msg))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_zenith_parser_error() {
        let root = Path::new("C:/proj");
        let entry = Path::new("C:/proj/main.zen");
        let diag = parse_diagnostic_line(
            "[Build] Parser Error: Unexpected token at line 14",
            root,
            entry,
        )
        .unwrap();
        assert_eq!(diag.line, 14);
        assert_eq!(diag.file.as_deref(), Some(entry));
    }

    #[test]
    fn parses_windows_cpp_error() {
        let root = Path::new("C:/proj");
        let entry = Path::new("C:/proj/main.zen");
        let diag = parse_diagnostic_line(
            "C:\\proj\\main.cpp:42:9: error: expected ';' before '}' token",
            root,
            entry,
        )
        .unwrap();
        assert_eq!(diag.line, 42);
        assert_eq!(diag.col, Some(9));
    }

    #[test]
    fn parses_zenith_error_in_import_with_spaces() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let entry = root.join("main.zen");
        let imported = root.join("imported scene.zen");
        let diagnostic = format!(
            "{}:3:14: Parser Error: Unexpected token",
            imported.display()
        );
        // Keep the reported path even if the source is removed before the line is processed.
        let parsed = parse_diagnostic_line(&diagnostic, root, &entry).unwrap();
        assert_eq!(parsed.file, Some(imported));
        assert_eq!(parsed.line, 3);
        assert_eq!(parsed.col, Some(14));
    }
}
