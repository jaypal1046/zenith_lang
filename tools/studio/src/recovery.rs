use crate::document::Document;
use crate::session::{workspace_storage, write_atomic};
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAGIC: &[u8] = b"ZENITH-STUDIO-DRAFTS-1\n";
const MAX_BACKUP_BYTES: u64 = 128 * 1024 * 1024;

pub struct Draft {
    pub path: PathBuf,
    pub baseline: Vec<u8>,
    pub text: String,
    pub selection: (u32, u32),
    pub first_line: i32,
}

pub struct Recovery {
    file: PathBuf,
    lock: Option<File>,
    last: Vec<u8>,
}

pub struct Recovered {
    pub drafts: Vec<Draft>,
    claimed: Vec<(PathBuf, File, bool)>,
}

fn lock(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(path.with_extension("lock"))
}

impl Recovery {
    pub fn open(root: &Path) -> io::Result<Option<Self>> {
        let Some(directory) = workspace_storage(root, "recovery", "drafts") else {
            return Ok(None);
        };
        fs::create_dir_all(&directory)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let file = directory.join(format!("{}-{stamp}.draft", std::process::id()));
        let lock = lock(&file)?;
        Ok(Some(Self {
            file,
            lock: Some(lock),
            last: Vec::new(),
        }))
    }

    pub fn recover(&self) -> io::Result<Recovered> {
        let mut files = Vec::new();
        for entry in fs::read_dir(self.file.parent().unwrap())? {
            let entry = entry?;
            let path = entry.path();
            if path == self.file || path.extension().is_none_or(|ext| ext != "draft") {
                continue;
            }
            files.push((entry.metadata()?.modified().unwrap_or(UNIX_EPOCH), path));
        }
        files.sort_unstable_by(|left, right| right.cmp(left));
        let mut drafts = BTreeMap::new();
        let mut claimed = Vec::new();
        for (_, path) in files {
            let Ok(token) = lock(&path) else {
                continue;
            };
            let mut bytes = Vec::new();
            let backup = match File::open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            backup
                .take(MAX_BACKUP_BYTES + 1)
                .read_to_end(&mut bytes)?;
            let Some(decoded) = decode(&bytes) else {
                continue;
            };
            let mut has_alternate = false;
            for draft in decoded {
                match drafts.entry(draft.path.clone()) {
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        entry.insert(draft);
                    }
                    std::collections::btree_map::Entry::Occupied(entry) => {
                        let earlier: &Draft = entry.get();
                        has_alternate |=
                            earlier.text != draft.text || earlier.baseline != draft.baseline;
                    }
                }
            }
            claimed.push((path, token, has_alternate));
        }
        Ok(Recovered {
            drafts: drafts.into_values().collect(),
            claimed,
        })
    }

    pub fn checkpoint(&mut self, documents: &[Document]) -> io::Result<()> {
        let mut data = Vec::new();
        for doc in documents.iter().filter(|doc| doc.dirty()) {
            if data.is_empty() {
                data.extend_from_slice(MAGIC);
            }
            let path: Vec<_> = doc
                .path
                .as_os_str()
                .encode_wide()
                .flat_map(|unit| unit.to_le_bytes())
                .collect();
            append(&mut data, &path);
            append(&mut data, doc.disk.as_deref().unwrap_or_default());
            append(&mut data, doc.text.as_bytes());
            for value in [
                doc.selection.0,
                doc.selection.1,
                doc.first_line.max(0) as u32,
            ] {
                data.extend_from_slice(&value.to_le_bytes());
            }
        }
        if data == self.last {
            return Ok(());
        }
        if data.is_empty() {
            remove(&self.file)?;
        } else if data.len() as u64 > MAX_BACKUP_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unsaved drafts exceed the recovery file limit",
            ));
        } else {
            write_atomic(&self.file, &data)?;
        }
        self.last = data;
        Ok(())
    }

    pub fn clear(&self) -> io::Result<()> {
        remove(&self.file)
    }
}

impl Drop for Recovery {
    fn drop(&mut self) {
        drop(self.lock.take());
        if !self.file.exists() {
            let _ = remove(&self.file.with_extension("lock"));
        }
    }
}

impl Recovered {
    pub fn finish(self) -> io::Result<Vec<PathBuf>> {
        let mut preserved = Vec::new();
        for (path, token, has_alternate) in self.claimed {
            if has_alternate {
                let archived = path.with_extension("previous");
                fs::rename(&path, &archived)?;
                preserved.push(archived);
                drop(token);
                remove(&path.with_extension("lock"))?;
                continue;
            }
            remove(&path)?;
            drop(token);
            remove(&path.with_extension("lock"))?;
        }
        Ok(preserved)
    }
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn append(data: &mut Vec<u8>, field: &[u8]) {
    data.extend_from_slice(&(field.len() as u32).to_le_bytes());
    data.extend_from_slice(field);
}

fn number(data: &mut &[u8]) -> Option<u32> {
    let (value, remaining) = data.split_at_checked(4)?;
    *data = remaining;
    Some(u32::from_le_bytes(value.try_into().ok()?))
}

fn field<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
    let size = number(data)? as usize;
    let (value, remaining) = data.split_at_checked(size)?;
    *data = remaining;
    Some(value)
}

fn decode(data: &[u8]) -> Option<Vec<Draft>> {
    if data.len() as u64 > MAX_BACKUP_BYTES {
        return None;
    }
    let mut data = data.strip_prefix(MAGIC)?;
    let mut drafts = Vec::new();
    let mut paths = HashSet::new();
    while !data.is_empty() {
        let path = field(&mut data)?;
        if path.is_empty() || path.len() % 2 != 0 {
            return None;
        }
        let units: Vec<_> = path
            .chunks_exact(2)
            .map(|unit| u16::from_le_bytes([unit[0], unit[1]]))
            .collect();
        let path = PathBuf::from(OsString::from_wide(&units));
        if !path.is_absolute() || !paths.insert(path.clone()) {
            return None;
        }
        let baseline = field(&mut data)?.to_vec();
        let text = std::str::from_utf8(field(&mut data)?).ok()?.to_owned();
        let selection = (number(&mut data)?, number(&mut data)?);
        let first_line = i32::try_from(number(&mut data)?).ok()?;
        drafts.push(Draft {
            path,
            baseline,
            text,
            selection,
            first_line,
        });
    }
    Some(drafts)
}
