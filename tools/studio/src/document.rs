use crate::cli::Result;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const EDITOR_LIMIT: u64 = 1024 * 1024;

pub struct Document {
    pub path: PathBuf,
    pub disk: Option<Vec<u8>>,
    pub original: String,
    pub text: String,
    pub selection: (u32, u32),
    pub first_line: i32,
    stamp: Option<(u64, SystemTime)>,
    pub changed_on_disk: bool,
}

pub fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

impl Document {
    pub fn restore_draft(draft: crate::recovery::Draft, root: &Path) -> Option<Self> {
        let (actual, stamp) = match Self::load(draft.path.clone(), root) {
            Ok(document) if document.disk.is_some() => (document.disk, document.stamp),
            _ => (None, None),
        };
        let source = |bytes: &[u8]| {
            let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
            std::str::from_utf8(bytes).ok().map(normalized)
        };
        if actual.as_deref().and_then(source).as_deref() == Some(&draft.text) {
            return None;
        }
        let original = source(&draft.baseline)?;
        let changed_on_disk = actual.as_deref() != Some(draft.baseline.as_slice());
        Some(Self {
            path: draft.path,
            disk: Some(draft.baseline),
            original,
            text: draft.text,
            selection: draft.selection,
            first_line: draft.first_line,
            stamp,
            changed_on_disk,
        })
    }

    pub fn load(path: PathBuf, root: &Path) -> Result<Self> {
        let file = fs::File::open(&path)?;
        let metadata = file.metadata()?;
        let size = metadata.len();
        let stamp = metadata.modified().ok().map(|modified| (size, modified));
        let mut bytes = Vec::new();
        if size <= EDITOR_LIMIT {
            file.take(EDITOR_LIMIT + 1).read_to_end(&mut bytes)?;
        }
        let oversized = size > EDITOR_LIMIT || bytes.len() as u64 > EDITOR_LIMIT;
        let content = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        let editable = !oversized && !content.contains(&0);
        let text = editable
            .then(|| std::str::from_utf8(content).ok())
            .flatten();
        let (text, disk) = if let Some(text) = text {
            (normalized(text), Some(bytes))
        } else {
            let detail = if oversized {
                "This file exceeds the Studio text editor's 1 MiB limit."
            } else {
                "This file is available as read-only details. The editor supports UTF-8 text."
            };
            (
                format!(
                    "{}\n{} bytes\n\n{detail}",
                    path.strip_prefix(root).unwrap_or(&path).display(),
                    size
                ),
                None,
            )
        };
        Ok(Self {
            path,
            disk,
            original: text.clone(),
            text,
            selection: (0, 0),
            first_line: 0,
            stamp,
            changed_on_disk: false,
        })
    }

    pub fn dirty(&self) -> bool {
        self.disk.is_some() && self.text != self.original
    }

    pub fn reload(&mut self, root: &Path) -> Result<()> {
        let selection = self.selection;
        let first_line = self.first_line;
        *self = Self::load(self.path.clone(), root)?;
        self.selection = selection;
        self.first_line = first_line;
        Ok(())
    }

    fn disk_stamp(&self) -> Option<(u64, SystemTime)> {
        let metadata = fs::metadata(&self.path).ok()?;
        Some((metadata.len(), metadata.modified().ok()?))
    }

    pub fn refresh_from_disk(&mut self, root: &Path) -> Result<bool> {
        let stamp = self.disk_stamp();
        if stamp == self.stamp && (!self.changed_on_disk || self.dirty() || stamp.is_none()) {
            return Ok(false);
        }
        if stamp.is_none() {
            self.stamp = None;
            self.changed_on_disk = true;
            return Ok(false);
        }
        let latest = Self::load(self.path.clone(), root)?;
        self.stamp = latest.stamp;
        if self.dirty() {
            self.changed_on_disk = latest.disk != self.disk;
            return Ok(false);
        }
        let changed = latest.disk != self.disk || latest.text != self.text;
        self.changed_on_disk = false;
        if changed {
            self.disk = latest.disk;
            self.original = latest.original;
            self.text = latest.text;
        }
        Ok(changed)
    }

    pub fn save(&mut self) -> Result<bool> {
        if !self.dirty() {
            return Ok(false);
        }
        let disk = self.disk.as_ref().unwrap();
        let file = fs::File::open(&self.path);
        let mut current = Vec::new();
        if file
            .and_then(|file| file.take(disk.len() as u64 + 1).read_to_end(&mut current))
            .is_err()
            || current != *disk
        {
            self.changed_on_disk = true;
            return Err(format!(
                "{} changed on disk or is unavailable. Use File > Compare with Disk or save your edits with Save As.",
                self.path.display()
            )
            .into());
        }
        let bytes = self.encoded_text(disk);
        write_document(&self.path, &bytes)?;
        self.disk = Some(bytes);
        self.original.clone_from(&self.text);
        self.stamp = self.disk_stamp();
        self.changed_on_disk = false;
        Ok(true)
    }

    pub fn save_as(&self, path: PathBuf, root: &Path) -> Result<Self> {
        let disk = self
            .disk
            .as_deref()
            .ok_or("This tab has no editable text.")?;
        write_document(&path, &self.encoded_text(disk))?;
        let mut document = Self::load(path, root)?;
        document.selection = self.selection;
        document.first_line = self.first_line;
        Ok(document)
    }

    fn encoded_text(&self, disk: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        if disk.starts_with(b"\xef\xbb\xbf") {
            bytes.extend(b"\xef\xbb\xbf");
        }
        if disk.windows(2).any(|pair| pair == b"\r\n") {
            bytes.extend(self.text.replace('\n', "\r\n").as_bytes());
        } else {
            bytes.extend(self.text.as_bytes());
        }
        bytes
    }

    pub fn language_label(&self) -> &'static str {
        if self.disk.is_none() {
            return "BIN";
        }
        match self.path.extension().and_then(|e| e.to_str()) {
            Some("zen") => "ZEN",
            Some("cpp" | "cc" | "cxx" | "h" | "hpp") => "C++",
            Some("rs") => "RUST",
            Some("py") => "PY",
            Some("json") => "JSON",
            Some("yaml" | "yml") => "YAML",
            Some("md") => "MD",
            Some("bat" | "cmd") => "BAT",
            Some("sh") => "SH",
            _ => "TXT",
        }
    }
}

fn write_document(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension(format!("zenith-studio-{}.tmp", std::process::id()));
    let result = fs::write(&temporary, bytes).and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn preserves_crlf_and_bom_on_save() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("zenith-studio-doc-{unique}"));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.zen");
        fs::write(&path, b"\xef\xbb\xbfline1\r\nline2\r\n").unwrap();

        let mut doc = Document::load(path.clone(), &dir).unwrap();
        assert_eq!(doc.text, "line1\nline2\n");
        assert!(!doc.dirty());
        doc.text = "line1\nchanged\n".into();
        assert!(doc.dirty());
        let copy_path = dir.join("copy.zen");
        let copy = doc.save_as(copy_path.clone(), &dir).unwrap();
        assert!(!copy.dirty());
        assert_eq!(
            fs::read(&copy_path).unwrap(),
            b"\xef\xbb\xbfline1\r\nchanged\r\n"
        );
        assert_eq!(fs::read(&path).unwrap(), b"\xef\xbb\xbfline1\r\nline2\r\n");
        assert!(doc.save().unwrap());
        assert!(!doc.dirty());
        assert_eq!(
            fs::read(&path).unwrap(),
            b"\xef\xbb\xbfline1\r\nchanged\r\n"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
