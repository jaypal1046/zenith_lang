use crate::diagnostics::Diagnostic;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

#[derive(Clone, Debug)]
pub struct CompletionItem {
    pub label: String,
    pub detail: String,
    pub insert_text: String,
}

#[derive(Clone, Debug)]
pub enum LspEvent {
    Diagnostics {
        path: PathBuf,
        items: Vec<Diagnostic>,
    },
    Hover {
        text: String,
    },
    Definition {
        path: PathBuf,
        line: usize,
        col: usize,
    },
    Completion {
        items: Vec<CompletionItem>,
    },
}

enum PendingKind {
    Hover,
    Definition,
    Completion,
}

pub struct LspClient {
    child: Child,
    job: HANDLE,
    stdin: ChildStdin,
    rx: Receiver<LspEvent>,
    next_id: u64,
    pending: std::sync::Arc<std::sync::Mutex<HashMap<u64, PendingKind>>>,
    opened_versions: HashMap<PathBuf, u64>,
}

impl LspClient {
    pub fn start(compiler: &Path, root: &Path) -> Option<Self> {
        let mut command = Command::new(compiler);
        command
            .arg("lsp")
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        let mut child = command.spawn().ok()?;
        let mut job = unsafe { CreateJobObjectW(null(), null()) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if !job.is_null()
            && unsafe {
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                ) == 0
                    || AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE) == 0
            }
        {
            unsafe {
                CloseHandle(job);
            }
            job = null_mut();
        }

        let stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        let (tx, rx) = mpsc::channel();
        let pending = std::sync::Arc::new(std::sync::Mutex::new(HashMap::new()));
        let pending_reader = pending.clone();

        thread::spawn(move || {
            read_lsp_loop(stdout, tx, pending_reader);
        });

        let mut client = Self {
            child,
            job,
            stdin,
            rx,
            next_id: 1,
            pending,
            opened_versions: HashMap::new(),
        };
        let root_uri = path_to_uri(root);
        let init_params = format!(
            "{{\"processId\":{},\"rootUri\":\"{}\",\"capabilities\":{{}}}}",
            std::process::id(),
            json_escape(&root_uri)
        );
        let _ = client.send_raw_request("initialize", &init_params, None);
        let _ = client.send_notification("initialized", "{}");
        Some(client)
    }

    pub fn poll_events(&self) -> Vec<LspEvent> {
        let mut events = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            events.push(ev);
        }
        events
    }

    pub fn sync_document(&mut self, path: &Path, text: &str) {
        if path.extension().and_then(|e| e.to_str()) != Some("zen") {
            return;
        }
        let uri = path_to_uri(path);
        if let Some(version) = self.opened_versions.get_mut(path) {
            *version += 1;
            let params = format!(
                "{{\"textDocument\":{{\"uri\":\"{}\",\"version\":{}}},\"contentChanges\":[{{\"text\":\"{}\"}}]}}",
                json_escape(&uri),
                *version,
                json_escape(text)
            );
            let _ = self.send_notification("textDocument/didChange", &params);
        } else {
            self.opened_versions.insert(path.to_path_buf(), 1);
            let params = format!(
                "{{\"textDocument\":{{\"uri\":\"{}\",\"languageId\":\"zenith\",\"version\":1,\"text\":\"{}\"}}}}",
                json_escape(&uri),
                json_escape(text)
            );
            let _ = self.send_notification("textDocument/didOpen", &params);
        }
    }

    pub fn did_save(&mut self, path: &Path, text: &str) {
        if path.extension().and_then(|e| e.to_str()) != Some("zen") {
            return;
        }
        let uri = path_to_uri(path);
        let params = format!(
            "{{\"textDocument\":{{\"uri\":\"{}\"}},\"text\":\"{}\"}}",
            json_escape(&uri),
            json_escape(text)
        );
        let _ = self.send_notification("textDocument/didSave", &params);
    }

    pub fn request_hover(&mut self, path: &Path, line_0: usize, col_0: usize) {
        if path.extension().and_then(|e| e.to_str()) != Some("zen") {
            return;
        }
        let params = pos_params(path, line_0, col_0);
        let _ = self.send_raw_request("textDocument/hover", &params, Some(PendingKind::Hover));
    }

    pub fn request_definition(&mut self, path: &Path, line_0: usize, col_0: usize) {
        if path.extension().and_then(|e| e.to_str()) != Some("zen") {
            return;
        }
        let params = pos_params(path, line_0, col_0);
        let _ = self.send_raw_request(
            "textDocument/definition",
            &params,
            Some(PendingKind::Definition),
        );
    }

    pub fn request_completion(&mut self, path: &Path, line_0: usize, col_0: usize) {
        if path.extension().and_then(|e| e.to_str()) != Some("zen") {
            return;
        }
        let params = pos_params(path, line_0, col_0);
        let _ = self.send_raw_request(
            "textDocument/completion",
            &params,
            Some(PendingKind::Completion),
        );
    }

    fn send_notification(&mut self, method: &str, params_json: &str) -> std::io::Result<()> {
        let body = format!(
            "{{\"jsonrpc\":\"2.0\",\"method\":\"{}\",\"params\":{}}}",
            json_escape(method),
            params_json
        );
        self.write_frame(&body)
    }

    fn send_raw_request(
        &mut self,
        method: &str,
        params_json: &str,
        kind: Option<PendingKind>,
    ) -> std::io::Result<()> {
        let id = self.next_id;
        self.next_id += 1;
        if let Some(kind) = kind {
            if let Ok(mut map) = self.pending.lock() {
                map.insert(id, kind);
            }
        }
        let body = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"{}\",\"params\":{}}}",
            id,
            json_escape(method),
            params_json
        );
        self.write_frame(&body)
    }

    fn write_frame(&mut self, body: &str) -> std::io::Result<()> {
        let header = format!("Content-Length: {}\r\n\r\n", body.len());
        self.stdin.write_all(header.as_bytes())?;
        self.stdin.write_all(body.as_bytes())?;
        self.stdin.flush()
    }
}

impl Drop for LspClient {
    fn drop(&mut self) {
        let _ = self.send_notification("exit", "{}");
        if !self.job.is_null() {
            unsafe {
                TerminateJobObject(self.job, 0);
                CloseHandle(self.job);
            }
        } else {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

fn pos_params(path: &Path, line_0: usize, col_0: usize) -> String {
    format!(
        "{{\"textDocument\":{{\"uri\":\"{}\"}},\"position\":{{\"line\":{},\"character\":{}}}}}",
        json_escape(&path_to_uri(path)),
        line_0,
        col_0
    )
}

fn read_lsp_loop(
    stdout: std::process::ChildStdout,
    tx: Sender<LspEvent>,
    pending: std::sync::Arc<std::sync::Mutex<HashMap<u64, PendingKind>>>,
) {
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    loop {
        let mut content_length = 0usize;
        loop {
            line.clear();
            let Ok(read) = reader.read_line(&mut line) else {
                return;
            };
            if read == 0 {
                return;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                break;
            }
            if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
                content_length = rest.trim().parse().unwrap_or(0);
            }
        }
        if content_length == 0 {
            continue;
        }
        let mut body = vec![0u8; content_length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let text = String::from_utf8_lossy(&body);
        if let Some(Json::Object(msg)) = parse_json(&text) {
            if let Some(Json::String(method)) = msg.get("method") {
                if method == "textDocument/publishDiagnostics" {
                    if let Some(params) = msg.get("params").and_then(Json::as_obj) {
                        if let Some(uri) = params.get("uri").and_then(Json::as_str) {
                            let path = uri_to_path(uri);
                            let items = params
                                .get("diagnostics")
                                .and_then(Json::as_arr)
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|d| parse_lsp_diag(d, &path))
                                        .collect()
                                })
                                .unwrap_or_default();
                            let _ = tx.send(LspEvent::Diagnostics { path, items });
                        }
                    }
                }
            } else if let Some(id) = msg.get("id").and_then(Json::as_u64) {
                let kind = pending.lock().ok().and_then(|mut map| map.remove(&id));
                if let (Some(kind), Some(result)) = (kind, msg.get("result")) {
                    match kind {
                        PendingKind::Hover => {
                            if let Some(text) = result
                                .as_obj()
                                .and_then(|o| o.get("contents"))
                                .and_then(Json::as_obj)
                                .and_then(|c| c.get("value"))
                                .and_then(Json::as_str)
                            {
                                if !text.trim().is_empty() {
                                    let _ = tx.send(LspEvent::Hover {
                                        text: text.trim().to_string(),
                                    });
                                }
                            }
                        }
                        PendingKind::Definition => {
                            if let Some(loc) = result.as_obj() {
                                let uri = loc.get("uri").and_then(Json::as_str);
                                let start = loc
                                    .get("range")
                                    .and_then(Json::as_obj)
                                    .and_then(|r| r.get("start"))
                                    .and_then(Json::as_obj);
                                if let (Some(uri), Some(start)) = (uri, start) {
                                    let line = start.get("line").and_then(Json::as_u64).unwrap_or(0)
                                        as usize
                                        + 1;
                                    let col = start
                                        .get("character")
                                        .and_then(Json::as_u64)
                                        .unwrap_or(0)
                                        as usize
                                        + 1;
                                    let _ = tx.send(LspEvent::Definition {
                                        path: uri_to_path(uri),
                                        line,
                                        col,
                                    });
                                }
                            }
                        }
                        PendingKind::Completion => {
                            let items = result
                                .as_obj()
                                .and_then(|o| o.get("items"))
                                .and_then(Json::as_arr)
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|item| {
                                            let obj = item.as_obj()?;
                                            let label = obj.get("label").and_then(Json::as_str)?.to_string();
                                            let detail = obj
                                                .get("detail")
                                                .and_then(Json::as_str)
                                                .unwrap_or("")
                                                .to_string();
                                            let insert_text = obj
                                                .get("insertText")
                                                .and_then(Json::as_str)
                                                .unwrap_or(&label)
                                                .to_string();
                                            Some(CompletionItem {
                                                label,
                                                detail,
                                                insert_text,
                                            })
                                        })
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default();
                            if !items.is_empty() {
                                let _ = tx.send(LspEvent::Completion { items });
                            }
                        }
                    }
                }
            }
        }
    }
}

fn parse_lsp_diag(val: &Json, path: &Path) -> Option<Diagnostic> {
    let obj = val.as_obj()?;
    let start = obj
        .get("range")
        .and_then(Json::as_obj)
        .and_then(|r| r.get("start"))
        .and_then(Json::as_obj)?;
    let line = start.get("line").and_then(Json::as_u64).unwrap_or(0) as usize + 1;
    let col = start
        .get("character")
        .and_then(Json::as_u64)
        .map(|c| c as usize + 1);
    let message = obj.get("message").and_then(Json::as_str)?.to_string();
    Some(Diagnostic {
        file: Some(path.to_path_buf()),
        line,
        col,
        message,
    })
}

pub fn path_to_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    if raw.starts_with('/') {
        format!("file://{raw}")
    } else {
        format!("file:///{raw}")
    }
}

pub fn uri_to_path(uri: &str) -> PathBuf {
    let stripped = uri
        .strip_prefix("file:///")
        .or_else(|| uri.strip_prefix("file://"))
        .unwrap_or(uri);
    let decoded = stripped.replace("%3A", ":").replace("%20", " ");
    PathBuf::from(decoded.replace('/', "\\"))
}

fn json_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[derive(Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(HashMap<String, Json>),
}

impl Json {
    fn as_obj(&self) -> Option<&HashMap<String, Json>> {
        match self {
            Json::Object(o) => Some(o),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Array(a) => Some(a),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(s) => Some(s),
            _ => None,
        }
    }
    fn as_u64(&self) -> Option<u64> {
        match self {
            Json::Number(n) if *n >= 0.0 => Some(*n as u64),
            _ => None,
        }
    }
}

fn parse_json(src: &str) -> Option<Json> {
    let bytes = src.as_bytes();
    let mut pos = 0;
    parse_value(bytes, &mut pos)
}

fn skip_ws(b: &[u8], pos: &mut usize) {
    while *pos < b.len() && matches!(b[*pos], b' ' | b'\t' | b'\r' | b'\n') {
        *pos += 1;
    }
}

fn parse_value(b: &[u8], pos: &mut usize) -> Option<Json> {
    skip_ws(b, pos);
    let ch = *b.get(*pos)?;
    match ch {
        b'"' => parse_str(b, pos).map(Json::String),
        b'{' => parse_obj(b, pos),
        b'[' => parse_arr(b, pos),
        b't' if b[*pos..].starts_with(b"true") => {
            *pos += 4;
            Some(Json::Bool(true))
        }
        b'f' if b[*pos..].starts_with(b"false") => {
            *pos += 5;
            Some(Json::Bool(false))
        }
        b'n' if b[*pos..].starts_with(b"null") => {
            *pos += 4;
            Some(Json::Null)
        }
        b'-' | b'0'..=b'9' => parse_num(b, pos),
        _ => None,
    }
}

fn parse_str(b: &[u8], pos: &mut usize) -> Option<String> {
    *pos += 1; // '"'
    let mut out = String::new();
    while *pos < b.len() {
        let byte = b[*pos];
        if byte == b'"' {
            *pos += 1;
            return Some(out);
        }
        if byte == b'\\' {
            *pos += 1;
            let esc = *b.get(*pos)?;
            *pos += 1;
            match esc {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'/' => out.push('/'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'u' if *pos + 4 <= b.len() => {
                    let hex = std::str::from_utf8(&b[*pos..*pos + 4]).ok()?;
                    if let Ok(code) = u32::from_str_radix(hex, 16) {
                        if let Some(c) = char::from_u32(code) {
                            out.push(c);
                        }
                    }
                    *pos += 4;
                }
                other => out.push(other as char),
            }
        } else {
            let s = std::str::from_utf8(&b[*pos..]).ok()?;
            let ch = s.chars().next()?;
            out.push(ch);
            *pos += ch.len_utf8();
        }
    }
    None
}

fn parse_num(b: &[u8], pos: &mut usize) -> Option<Json> {
    let start = *pos;
    if b.get(*pos) == Some(&b'-') {
        *pos += 1;
    }
    while *pos < b.len() && (b[*pos].is_ascii_digit() || matches!(b[*pos], b'.' | b'e' | b'E' | b'+' | b'-')) {
        *pos += 1;
    }
    let s = std::str::from_utf8(&b[start..*pos]).ok()?;
    s.parse::<f64>().ok().map(Json::Number)
}

fn parse_arr(b: &[u8], pos: &mut usize) -> Option<Json> {
    *pos += 1;
    let mut items = Vec::new();
    loop {
        skip_ws(b, pos);
        if *b.get(*pos)? == b']' {
            *pos += 1;
            return Some(Json::Array(items));
        }
        items.push(parse_value(b, pos)?);
        skip_ws(b, pos);
        if *b.get(*pos)? == b',' {
            *pos += 1;
        }
    }
}

fn parse_obj(b: &[u8], pos: &mut usize) -> Option<Json> {
    *pos += 1;
    let mut map = HashMap::new();
    loop {
        skip_ws(b, pos);
        if *b.get(*pos)? == b'}' {
            *pos += 1;
            return Some(Json::Object(map));
        }
        let key = parse_str(b, pos)?;
        skip_ws(b, pos);
        if *b.get(*pos)? != b':' {
            return None;
        }
        *pos += 1;
        let val = parse_value(b, pos)?;
        map.insert(key, val);
        skip_ws(b, pos);
        if *b.get(*pos)? == b',' {
            *pos += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_windows_uris() {
        let p = Path::new("C:\\Users\\test\\main.zen");
        let uri = path_to_uri(p);
        assert_eq!(uri, "file:///C:/Users/test/main.zen");
        assert_eq!(uri_to_path(&uri), p);
    }

    #[test]
    fn parses_lsp_diagnostics_json() {
        let raw = r#"{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{"uri":"file:///C:/proj/main.zen","diagnostics":[{"range":{"start":{"line":4,"character":2}},"severity":1,"message":"Undefined symbol"}]}}"#;
        let msg = parse_json(raw).unwrap();
        let params = msg.as_obj().unwrap().get("params").unwrap().as_obj().unwrap();
        let diag = &params.get("diagnostics").unwrap().as_arr().unwrap()[0];
        let parsed = parse_lsp_diag(diag, Path::new("C:\\proj\\main.zen")).unwrap();
        assert_eq!(parsed.line, 5);
        assert_eq!(parsed.col, Some(3));
        assert_eq!(parsed.message, "Undefined symbol");
    }
}
