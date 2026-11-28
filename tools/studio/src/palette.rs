use crate::document::{normalized, EDITOR_LIMIT};
use crate::theme::{accent, accent_soft, bg, edge, edge_bright, ink, muted, panel, surface_hover};
use crate::win32::{apply_dark_scrollbars, control, draw_round_box, enable_dark_title_bar, fill_rect, read_text, set_text, wide};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_SELECTED};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug)]
pub struct PickerEntry {
    pub label: String,
    pub detail: String,
    pub action: PickerAction,
}

#[derive(Clone, Debug)]
pub enum PickerAction {
    Command(usize),
    JumpLine(usize),
    OpenAt { path: PathBuf, line: usize },
    OpenProject { root: PathBuf, entry: PathBuf },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolEntry {
    pub kind: &'static str,
    pub name: String,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub path: PathBuf,
    pub relative: String,
    pub line: usize,
    pub preview: String,
}

/// Returns `"Class::method"` or the enclosing symbol name at 1-based `line`.
pub fn enclosing_symbol_at_line(text: &str, ext: &str, line: usize) -> Option<String> {
    let syms = extract_symbols(text, ext);
    let mut current_container: Option<&SymbolEntry> = None;
    let mut current_fn: Option<&SymbolEntry> = None;
    for sym in &syms {
        if sym.line > line {
            break;
        }
        if matches!(sym.kind, "class" | "struct" | "interface" | "orchestration" | "impl" | "ns") {
            current_container = Some(sym);
            current_fn = None;
        } else {
            current_fn = Some(sym);
        }
    }
    match (current_container, current_fn) {
        (Some(c), Some(f)) => Some(format!("{}::{}", c.name, f.name)),
        (Some(c), None) => Some(c.name.clone()),
        (None, Some(f)) => Some(f.name.clone()),
        (None, None) => None,
    }
}

/// Extracts top-level and member symbol definitions from `.zen`, `.cpp`/`.h`, or `.rs` source.
pub fn extract_symbols(text: &str, ext: &str) -> Vec<SymbolEntry> {
    let mut symbols = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with("//") || line.starts_with('#') {
            continue;
        }
        if ext == "zen" || ext.is_empty() {
            for (kw, kind) in [
                ("class ", "class"),
                ("struct ", "struct"),
                ("interface ", "interface"),
                ("orchestration ", "orchestration"),
            ] {
                if let Some(rest) = line.strip_prefix(kw) {
                    if let Some(name) = first_ident(rest) {
                        symbols.push(SymbolEntry {
                            kind,
                            name,
                            line: line_no,
                        });
                    }
                }
            }
            // Function/method header like "Void onLoad()" or "EntityId box(..."
            if line.contains('(') && (line.ends_with('{') || line.ends_with(')')) {
                let prefix = line.split('(').next().unwrap_or("").trim();
                let mut parts = prefix.split_whitespace();
                let first = parts.next();
                let second = parts.next();
                if let (Some(ret_or_mod), Some(fn_name)) = (first, second) {
                    if !matches!(
                        ret_or_mod,
                        "if" | "else" | "while" | "for" | "return" | "class" | "struct" | "import"
                    ) && !fn_name.contains('=')
                    {
                        let clean = fn_name.trim_start_matches('*');
                        if !clean.is_empty() && clean.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                            symbols.push(SymbolEntry {
                                kind: "fn",
                                name: clean.to_string(),
                                line: line_no,
                            });
                        }
                    }
                }
            }
        } else if ext == "rs" {
            let trimmed = line
                .strip_prefix("pub ")
                .or_else(|| line.strip_prefix("pub(crate) "))
                .unwrap_or(line);
            for (kw, kind) in [("fn ", "fn"), ("struct ", "struct"), ("enum ", "enum"), ("impl ", "impl")] {
                if let Some(rest) = trimmed.strip_prefix(kw) {
                    if let Some(name) = first_ident(rest) {
                        symbols.push(SymbolEntry {
                            kind,
                            name,
                            line: line_no,
                        });
                    }
                }
            }
        } else if matches!(ext, "cpp" | "cc" | "h" | "hpp") {
            for (kw, kind) in [("class ", "class"), ("struct ", "struct"), ("namespace ", "ns")] {
                if let Some(rest) = line.strip_prefix(kw) {
                    if let Some(name) = first_ident(rest) {
                        symbols.push(SymbolEntry {
                            kind,
                            name,
                            line: line_no,
                        });
                    }
                }
            }
        }
    }
    symbols
}

fn first_ident(text: &str) -> Option<String> {
    let ident: String = text
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    (!ident.is_empty()).then_some(ident)
}

/// Searches all UTF-8 project files up to `max_hits` case-insensitively.
fn search_in_files(
    paths: &[PathBuf],
    root: &Path,
    query: &str,
    max_hits: usize,
    cancelled: impl Fn() -> bool,
) -> Vec<SearchHit> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for path in paths {
        if cancelled() {
            break;
        }
        let Ok(file) = fs::File::open(path) else {
            continue;
        };
        let Ok(meta) = file.metadata() else {
            continue;
        };
        if meta.len() > EDITOR_LIMIT {
            continue;
        }
        let mut bytes = Vec::new();
        if file.take(EDITOR_LIMIT + 1).read_to_end(&mut bytes).is_err()
            || bytes.len() as u64 > EDITOR_LIMIT
            || bytes.contains(&0)
        {
            continue;
        }
        let content = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        let Ok(text) = std::str::from_utf8(content) else {
            continue;
        };
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned();
        for (idx, line) in normalized(text).lines().enumerate() {
            if line.to_lowercase().contains(&needle) {
                hits.push(SearchHit {
                    path: path.clone(),
                    relative: rel.clone(),
                    line: idx + 1,
                    preview: line.trim().chars().take(90).collect(),
                });
                if hits.len() >= max_hits {
                    return hits;
                }
            }
        }
    }
    hits
}

pub fn fuzzy_matches(haystack: &str, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let h = haystack.to_lowercase();
    if h.contains(&q) {
        return true;
    }
    let mut chars = q.chars().peekable();
    for hc in h.chars() {
        if chars.peek() == Some(&hc) {
            chars.next();
        }
    }
    chars.peek().is_none()
}

struct PickerState {
    edit: HWND,
    list: HWND,
    all_items: Vec<PickerEntry>,
    filtered_indices: Vec<usize>,
    chosen: Option<PickerAction>,
    done: bool,
    bg_brush: HBRUSH,
    font: HFONT,
    search: Option<ProjectSearch>,
}

struct ProjectSearch {
    paths: Arc<Vec<PathBuf>>,
    root: PathBuf,
    revision: Arc<AtomicU64>,
    pending: Option<(Instant, String)>,
    results: Option<Receiver<Vec<SearchHit>>>,
}

impl ProjectSearch {
    fn new(paths: Vec<PathBuf>, root: PathBuf) -> Self {
        Self {
            paths: Arc::new(paths),
            root,
            revision: Arc::new(AtomicU64::new(0)),
            pending: None,
            results: None,
        }
    }

    fn queue(&mut self, query: &str) {
        self.revision.fetch_add(1, Ordering::Relaxed);
        self.results = None;
        let query = query.trim();
        self.pending = (query.chars().take(2).count() == 2)
            .then(|| (Instant::now() + Duration::from_millis(160), query.to_owned()));
    }

    fn poll(&mut self) -> Option<Vec<SearchHit>> {
        if self.pending.as_ref().is_some_and(|(due, _)| Instant::now() >= *due) {
            let (_, query) = self.pending.take().unwrap();
            let (sender, receiver) = mpsc::channel();
            self.results = Some(receiver);
            let paths = self.paths.clone();
            let root = self.root.clone();
            let revision = self.revision.clone();
            let requested = revision.load(Ordering::Relaxed);
            std::thread::spawn(move || {
                let hits = search_in_files(&paths, &root, &query, 150, || {
                    revision.load(Ordering::Relaxed) != requested
                });
                let _ = sender.send(hits);
            });
        }
        let hits = match self.results.as_ref()?.try_recv() {
            Ok(hits) => hits,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Vec::new(),
        };
        self.results = None;
        Some(hits)
    }

    fn busy(&self) -> bool {
        self.pending.is_some() || self.results.is_some()
    }
}

impl Drop for ProjectSearch {
    fn drop(&mut self) {
        self.revision.fetch_add(1, Ordering::Relaxed);
    }
}

impl PickerState {
    fn refresh(&mut self) {
        let query = read_text(self.edit);
        if let Some(search) = self.search.as_mut() {
            search.queue(&query);
            self.all_items.clear();
            self.filtered_indices.clear();
        } else {
            self.filtered_indices = self
                .all_items
                .iter()
                .enumerate()
                .filter(|(_, item)| {
                    fuzzy_matches(&item.label, &query) || fuzzy_matches(&item.detail, &query)
                })
                .map(|(i, _)| i)
                .collect();
        }
        self.render_results();
    }

    fn poll_search(&mut self) {
        let Some(hits) = self.search.as_mut().and_then(ProjectSearch::poll) else {
            return;
        };
        self.all_items = hits.into_iter().map(|hit| {
            PickerAction::OpenAt { path: hit.path, line: hit.line }
                .into_entry(format!("{}:{}", hit.relative, hit.line), hit.preview)
        }).collect();
        self.filtered_indices = (0..self.all_items.len()).collect();
        self.render_results();
    }

    fn render_results(&self) {
        unsafe {
            SendMessageW(self.list, WM_SETREDRAW, 0, 0);
            SendMessageW(self.list, LB_RESETCONTENT, 0, 0);
            for &idx in &self.filtered_indices {
                let item = &self.all_items[idx];
                SendMessageW(self.list, LB_ADDSTRING, 0, wide(&item.label).as_ptr() as isize);
            }
            if !self.filtered_indices.is_empty() {
                SendMessageW(self.list, LB_SETCURSEL, 0, 0);
            }
            SendMessageW(self.list, WM_SETREDRAW, 1, 0);
            InvalidateRect(self.list, null(), 1);
            if let Some(parent) = Some(GetParent(self.list)).filter(|p| !p.is_null()) {
                let mut prc = RECT::default();
                GetClientRect(parent, &mut prc);
                let foot = RECT {
                    left: 12,
                    top: prc.bottom - 32,
                    right: prc.right - 12,
                    bottom: prc.bottom - 4,
                };
                InvalidateRect(parent, &foot, 1);
            }
        }
    }

    fn accept_selected(&mut self, dialog: HWND) {
        let sel = unsafe { SendMessageW(self.list, LB_GETCURSEL, 0, 0) };
        let Some(&index) = self.filtered_indices.get(sel as usize) else {
            return;
        };
        self.chosen = Some(self.all_items[index].action.clone());
        self.done = true;
        unsafe {
            DestroyWindow(dialog);
        }
    }
}

impl PickerAction {
    fn into_entry(self, label: String, detail: String) -> PickerEntry {
        PickerEntry {
            label,
            detail,
            action: self,
        }
    }
}

unsafe extern "system" fn picker_proc(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut PickerState;
    match message {
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let dc = w as HDC;
            SetTextColor(dc, ink());
            SetBkColor(dc, bg());
            SetDCBrushColor(dc, bg());
            return GetStockObject(DC_BRUSH) as LRESULT;
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut paint);
            let mut rect = RECT::default();
            GetClientRect(window, &mut rect);
            fill_rect(dc, &rect, panel());
            draw_round_box(
                dc,
                &RECT {
                    left: 11,
                    top: 11,
                    right: rect.right - 11,
                    bottom: 43,
                },
                bg(),
                edge_bright(),
                6,
            );
            draw_round_box(
                dc,
                &RECT {
                    left: 11,
                    top: 50,
                    right: rect.right - 11,
                    bottom: rect.bottom - 34,
                },
                bg(),
                edge(),
                4,
            );
            if !ptr.is_null() {
                let state = &*ptr;
                let prev = SelectObject(dc, state.font);
                SetBkMode(dc, TRANSPARENT as i32);
                SetTextColor(dc, muted());
                let mut foot = RECT {
                    left: 14,
                    top: rect.bottom - 30,
                    right: rect.right - 14,
                    bottom: rect.bottom - 6,
                };
                let count = if state.search.as_ref().is_some_and(ProjectSearch::busy) {
                    "Searching project…".to_owned()
                } else {
                    format!("{} matches", state.filtered_indices.len())
                };
                let summary = format!("{count}   ·   ↑/↓ Navigate   ·   Enter Open   ·   Esc Close");
                DrawTextW(
                    dc,
                    wide(summary).as_ptr(),
                    -1,
                    &mut foot,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );
                SelectObject(dc, prev);
            }
            EndPaint(window, &paint);
            return 0;
        }
        WM_DRAWITEM if !ptr.is_null() => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            let state = &*ptr;
            let selected = item.itemState & ODS_SELECTED != 0;
            fill_rect(item.hDC, &item.rcItem, if selected { surface_hover() } else { bg() });
            if selected {
                fill_rect(
                    item.hDC,
                    &RECT {
                        left: item.rcItem.left,
                        top: item.rcItem.top + 3,
                        right: item.rcItem.left + 3,
                        bottom: item.rcItem.bottom - 3,
                    },
                    accent(),
                );
            }
            if let Some(&orig_idx) = state.filtered_indices.get(item.itemID as usize) {
                let entry = &state.all_items[orig_idx];
                let prev = SelectObject(item.hDC, state.font);
                SetBkMode(item.hDC, TRANSPARENT as i32);
                let mut left_rc = item.rcItem;
                left_rc.left += 14;
                left_rc.right -= if entry.detail.is_empty() { 14 } else { 210 };
                SetTextColor(item.hDC, if selected { accent() } else { ink() });
                DrawTextW(
                    item.hDC,
                    wide(&entry.label).as_ptr(),
                    -1,
                    &mut left_rc,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
                if !entry.detail.is_empty() {
                    let pill_w = (entry.detail.len() as i32 * 7 + 16).clamp(52, 196);
                    let badge_rc = RECT {
                        left: (item.rcItem.right - pill_w - 10).max(item.rcItem.left + 120),
                        top: item.rcItem.top + 4,
                        right: item.rcItem.right - 10,
                        bottom: item.rcItem.bottom - 4,
                    };
                    draw_round_box(
                        item.hDC,
                        &badge_rc,
                        if selected { accent_soft() } else { panel() },
                        if selected { edge_bright() } else { edge() },
                        6,
                    );
                    let mut text_rc = badge_rc;
                    text_rc.left += 6;
                    text_rc.right -= 6;
                    SetTextColor(item.hDC, if selected { accent() } else { muted() });
                    DrawTextW(
                        item.hDC,
                        wide(&entry.detail).as_ptr(),
                        -1,
                        &mut text_rc,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );
                }
                SelectObject(item.hDC, prev);
            }
            return 1;
        }
        WM_COMMAND if !ptr.is_null() => {
            let state = &mut *ptr;
            let id = w & 0xffff;
            let notif = w >> 16;
            if id == 11 && notif == EN_CHANGE as usize {
                state.refresh();
                return 0;
            }
            if id == 12 && notif == LBN_DBLCLK as usize {
                state.accept_selected(window);
                return 0;
            }
            if id == 1 {
                state.accept_selected(window);
                return 0;
            }
            if id == 2 {
                state.done = true;
                DestroyWindow(window);
                return 0;
            }
        }
        WM_TIMER if !ptr.is_null() => {
            (*ptr).poll_search();
            return 0;
        }
        WM_CLOSE => {
            if !ptr.is_null() {
                (*ptr).done = true;
            }
            DestroyWindow(window);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(window, message, w, l)
}

pub fn show_picker(
    owner: HWND,
    title: &str,
    placeholder: &str,
    items: Vec<PickerEntry>,
    live_search_root: Option<(Vec<PathBuf>, PathBuf)>,
    font: HFONT,
) -> Option<PickerAction> {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class_name = wide("ZenithStudioPicker");
        let brush = CreateSolidBrush(panel());
        let wc = WNDCLASSW {
            hInstance: instance,
            lpszClassName: class_name.as_ptr(),
            lpfnWndProc: Some(picker_proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: brush,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let mut parent_rect = RECT::default();
        GetWindowRect(owner, &mut parent_rect);
        let width = 660;
        let height = 430;
        let x = parent_rect.left + ((parent_rect.right - parent_rect.left) - width) / 2;
        let y = parent_rect.top + 84;

        let dialog = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            class_name.as_ptr(),
            wide(title).as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            x,
            y,
            width,
            height,
            owner,
            null_mut(),
            instance,
            null(),
        );
        if dialog.is_null() {
            DeleteObject(brush);
            UnregisterClassW(class_name.as_ptr(), instance);
            return None;
        }

        let edit = control(
            dialog,
            "EDIT",
            "",
            WS_TABSTOP | ES_AUTOHSCROLL as u32,
            11,
        );
        MoveWindow(edit, 16, 15, width - 50, 22, 0);
        SendMessageW(edit, 0x1501, 0, wide(placeholder).as_ptr() as isize);

        let list = control(
            dialog,
            "LISTBOX",
            "",
            WS_VSCROLL
                | WS_TABSTOP
                | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32,
            12,
        );
        MoveWindow(list, 13, 52, width - 42, height - 126, 0);
        SendMessageW(list, LB_SETITEMHEIGHT, 0, 28);
        apply_dark_scrollbars(list);

        for child in [edit, list] {
            SendMessageW(child, WM_SETFONT, font as usize, 0);
        }
        set_text(dialog, title);

        let mut state = PickerState {
            edit,
            list,
            all_items: items,
            filtered_indices: Vec::new(),
            chosen: None,
            done: false,
            bg_brush: brush,
            font,
            search: live_search_root.map(|(paths, root)| ProjectSearch::new(paths, root)),
        };
        SetWindowLongPtrW(dialog, GWLP_USERDATA, (&mut state as *mut PickerState) as isize);
        state.refresh();
        if state.search.is_some() {
            SetTimer(dialog, 1, 55, None);
        }
        EnableWindow(owner, 0);
        enable_dark_title_bar(dialog);
        SetFocus(edit);

        let mut msg = MSG::default();
        while !state.done && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN {
                let key = msg.wParam as u16;
                if key == 0x0d {
                    SendMessageW(dialog, WM_COMMAND, 1, 0);
                    continue;
                }
                if key == 0x1b {
                    SendMessageW(dialog, WM_COMMAND, 2, 0);
                    continue;
                }
                if key == 0x28 || key == 0x26 {
                    // Down / Up arrows navigate listbox even while edit has focus
                    let count = state.filtered_indices.len() as i32;
                    if count > 0 {
                        let cur = SendMessageW(list, LB_GETCURSEL, 0, 0) as i32;
                        let next = if key == 0x28 {
                            (cur + 1).min(count - 1)
                        } else {
                            (cur - 1).max(0)
                        };
                        SendMessageW(list, LB_SETCURSEL, next as usize, 0);
                    }
                    continue;
                }
            }
            if IsDialogMessageW(dialog, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        EnableWindow(owner, 1);
        SetForegroundWindow(owner);
        DeleteObject(state.bg_brush);
        UnregisterClassW(class_name.as_ptr(), instance);
        state.chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_zenith_classes_and_methods() {
        let src = r#"
class Player() implements Scene {
    Void onLoad() {
        println("hi");
    }
    Int score(x: Int) {
        return x;
    }
}
"#;
        let syms = extract_symbols(src, "zen");
        assert_eq!(syms.len(), 3);
        assert_eq!(syms[0].name, "Player");
        assert_eq!(syms[1].name, "onLoad");
        assert_eq!(syms[2].name, "score");
        assert_eq!(
            enclosing_symbol_at_line(src, "zen", 7).as_deref(),
            Some("Player::score")
        );
    }

    #[test]
    fn fuzzy_matches_subsequences() {
        assert!(fuzzy_matches("Format Document", "fdoc"));
        assert!(!fuzzy_matches("Format Document", "xyz"));
    }
}
