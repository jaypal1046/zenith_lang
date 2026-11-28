use crate::document::normalized;
use crate::theme::{self, editor_bg, ink};
use crate::win32::{read_text, wide};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{GetDC, GetTextMetricsW, InvalidateRect, ReleaseDC, SelectObject, HFONT, TEXTMETRICW};
use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
use windows_sys::Win32::UI::Controls::{
    EM_GETFIRSTVISIBLELINE, EM_GETMODIFY, EM_GETSEL, EM_LIMITTEXT, EM_LINEFROMCHAR, EM_LINESCROLL,
    EM_SCROLLCARET, EM_SETMODIFY, EM_SETSEL,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TrackMouseEvent, TME_HOVER, TRACKMOUSEEVENT, VK_CONTROL, VK_MENU, VK_RETURN,
    VK_SHIFT, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const WM_EDITOR_DOT_COMPLETE: u32 = WM_APP + 11;
pub const WM_EDITOR_MOUSE_HOVER: u32 = WM_APP + 12;
pub const WM_EDITOR_CONTEXTMENU: u32 = WM_APP + 13;

// RichEdit messages & flags (standard Win32 SDK values)
const WM_USER_BASE: u32 = 0x0400;
const EM_REPLACESEL_MSG: u32 = 0x00C2;
const EM_LINEINDEX_MSG: u32 = 0x00BB;
const EM_POSFROMCHAR_MSG: u32 = 0x00D6;
const EM_CHARFROMPOS_MSG: u32 = 0x00D7;
const EM_EXGETSEL: u32 = WM_USER_BASE + 52;
const EM_EXSETSEL: u32 = WM_USER_BASE + 55;
const EM_GETOLEINTERFACE: u32 = WM_USER_BASE + 60;
const EM_HIDESELECTION: u32 = WM_USER_BASE + 63;
const EM_SETBKGNDCOLOR: u32 = WM_USER_BASE + 67;
const EM_SETCHARFORMAT: u32 = WM_USER_BASE + 68;
const EM_SETEVENTMASK: u32 = WM_USER_BASE + 69;
const EM_GETSCROLLPOS: u32 = WM_USER_BASE + 221;
const EM_SETSCROLLPOS: u32 = WM_USER_BASE + 222;
const EM_SETZOOM: u32 = WM_USER_BASE + 225;
const EM_SETTARGETDEVICE: u32 = WM_USER_BASE + 72;
const EM_GETTEXTEX: u32 = WM_USER_BASE + 94;
const EM_GETTEXTLENGTHEX: u32 = WM_USER_BASE + 95;
const CFM_HIDDEN: u32 = 0x0000_0100;

#[repr(C)]
struct GetTextLength {
    flags: u32,
    codepage: u32,
}

#[repr(C)]
struct GetText {
    cb: u32,
    flags: u32,
    codepage: u32,
    default_char: *const u8,
    used_default: *mut i32,
}

const ENM_CHANGE: usize = 0x0000_0001;
const ENM_SCROLL: usize = 0x0000_0004;
const ENM_SELCHANGE: usize = 0x0008_0000;
const SCF_SELECTION: usize = 0x0001;
const SCF_ALL: usize = 0x0004;
const CFM_BOLD: u32 = 0x0000_0001;
const CFM_UNDERLINE: u32 = 0x0000_0004;
const CFM_UNDERLINETYPE: u32 = 0x0080_0000;
const CFM_COLOR: u32 = 0x4000_0000;
const CFE_BOLD: u32 = 0x0000_0001;
const CFE_UNDERLINE: u32 = 0x0000_0004;
const CFU_UNDERLINEWAVE_RED: u8 = 0x58; // RichEdit wave underline with red color index 5
const TOM_SUSPEND: i32 = -9_999_995;
const TOM_RESUME: i32 = -9_999_994;

// Colors in Win32 COLORREF (0x00BBGGRR)
const SYN_KEYWORD: u32 = 0xeb9e78; // soft sky/cornflower blue
const SYN_TYPE: u32 = 0xcbb66d; // teal-mint
const SYN_STRING: u32 = 0x7ed4a6; // warm sage green
const SYN_COMMENT: u32 = 0x80746a; // muted warm gray
const SYN_NUMBER: u32 = 0x85b4e8; // warm amber/gold
const SYN_ANNOTATION: u32 = 0xb88be6; // soft orchid
const SYN_FUNCTION: u32 = 0x7fdcf0; // soft gold for function calls/decls

fn syntax_color(color: u32) -> u32 {
    if !theme::is_light() { return color; }
    match color {
        SYN_KEYWORD => 0x9e441d,
        SYN_TYPE => 0x686013,
        SYN_STRING => 0x386322,
        SYN_COMMENT => 0x715f54,
        SYN_NUMBER => 0x22659a,
        SYN_ANNOTATION => 0x8f417a,
        SYN_FUNCTION => 0x3e577c,
        _ => ink(),
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CharRange {
    cp_min: i32,
    cp_max: i32,
}

#[repr(C)]
struct CharFormat2W {
    cb_size: u32,
    dw_mask: u32,
    dw_effects: u32,
    y_height: i32,
    y_offset: i32,
    cr_text_color: u32,
    b_char_set: u8,
    b_pitch_and_family: u8,
    sz_face_name: [u16; 32],
    w_weight: u16,
    s_spacing: i16,
    cr_back_color: u32,
    lcid: u32,
    dw_reserved: u32,
    s_style: i16,
    w_kerning: u16,
    b_underline_type: u8,
    b_animation: u8,
    b_rev_author: u8,
    b_underline_color: u8,
}

impl Default for CharFormat2W {
    fn default() -> Self {
        Self {
            cb_size: size_of::<Self>() as u32,
            dw_mask: 0,
            dw_effects: 0,
            y_height: 0,
            y_offset: 0,
            cr_text_color: ink(),
            b_char_set: 0,
            b_pitch_and_family: 0,
            sz_face_name: [0; 32],
            w_weight: 0,
            s_spacing: 0,
            cr_back_color: 0,
            lcid: 0,
            dw_reserved: 0,
            s_style: 0,
            w_kerning: 0,
            b_underline_type: 0,
            b_animation: 0,
            b_rev_author: 0,
            b_underline_color: 0,
        }
    }
}

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const IID_ITEXTDOCUMENT: Guid = Guid {
    data1: 0x8CC497C0,
    data2: 0xA1DF,
    data3: 0x11CE,
    data4: [0x80, 0x98, 0x00, 0xAA, 0x00, 0x47, 0xBE, 0x5D],
};

/// Minimal COM wrapper for `ITextDocument` to suspend RichEdit Undo and redraw
/// while applying syntax highlighting.
struct RichUndoGuard {
    doc: *mut *const usize,
}

impl RichUndoGuard {
    unsafe fn enter(editor: HWND) -> Option<Self> {
        let mut ole: *mut *const usize = null_mut();
        SendMessageW(editor, EM_GETOLEINTERFACE, 0, (&mut ole as *mut _) as isize);
        if ole.is_null() {
            return None;
        }
        let vtable = *ole;
        let query_interface: unsafe extern "system" fn(
            *mut *const usize,
            *const Guid,
            *mut *mut *const usize,
        ) -> i32 = std::mem::transmute(*vtable.add(0));
        let release_ole: unsafe extern "system" fn(*mut *const usize) -> u32 =
            std::mem::transmute(*vtable.add(2));

        let mut doc: *mut *const usize = null_mut();
        let hr = query_interface(ole, &IID_ITEXTDOCUMENT, &mut doc);
        release_ole(ole);
        if hr != 0 || doc.is_null() {
            return None;
        }
        let doc_vt = *doc;
        let freeze: unsafe extern "system" fn(*mut *const usize, *mut i32) -> i32 =
            std::mem::transmute(*doc_vt.add(18));
        let undo: unsafe extern "system" fn(*mut *const usize, i32, *mut i32) -> i32 =
            std::mem::transmute(*doc_vt.add(22));
        let mut count = 0;
        let _ = freeze(doc, &mut count);
        let _ = undo(doc, TOM_SUSPEND, &mut count);
        Some(Self { doc })
    }
}

impl Drop for RichUndoGuard {
    fn drop(&mut self) {
        unsafe {
            let doc_vt = *self.doc;
            let unfreeze: unsafe extern "system" fn(*mut *const usize, *mut i32) -> i32 =
                std::mem::transmute(*doc_vt.add(19));
            let undo: unsafe extern "system" fn(*mut *const usize, i32, *mut i32) -> i32 =
                std::mem::transmute(*doc_vt.add(22));
            let release: unsafe extern "system" fn(*mut *const usize) -> u32 =
                std::mem::transmute(*doc_vt.add(2));
            let mut count = 0;
            let _ = undo(self.doc, TOM_RESUME, &mut count);
            let _ = unfreeze(self.doc, &mut count);
            release(self.doc);
        }
    }
}

pub struct EditorView {
    pub hwnd: HWND,
    pub rich_edit: bool,
    pub line_height: i32,
    pub zoom_percent: i32,
    pub word_wrap: bool,
    extension: RefCell<String>,
    index: RefCell<Option<SourceIndex>>,
    folded: RefCell<Vec<Fold>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fold {
    header: usize,
    close: usize,
    start: u32,
    end: u32,
}

struct SourceIndex {
    starts: Vec<u32>,
    folds: Vec<Fold>,
    length: u32,
}

impl SourceIndex {
    fn new(text: &str, ext: &str) -> Self {
        let mut starts = vec![0];
        for (offset, unit) in text.encode_utf16().enumerate() {
            if unit == b'\n' as u16 { starts.push(offset as u32 + 1); }
        }
        let length = text.encode_utf16().count() as u32;
        let mut folds = Vec::new();
        if matches!(ext, "zen" | "rs" | "c" | "cpp" | "cc" | "cxx" | "h" | "hpp" | "js" | "ts" | "json" | "css") {
            let ignored = tokenize_syntax(text, ext);
            let mut ignored = ignored.iter().filter(|span| matches!(span.color, SYN_COMMENT | SYN_STRING)).peekable();
            let mut stack = Vec::new();
            for (offset, unit) in text.encode_utf16().enumerate() {
                if unit != b'{' as u16 && unit != b'}' as u16 { continue; }
                while ignored.peek().is_some_and(|span| span.end_u16 <= offset as i32) { ignored.next(); }
                if ignored.peek().is_some_and(|span| span.start_u16 <= offset as i32) { continue; }
                let line = starts.partition_point(|&start| start <= offset as u32);
                if unit == b'{' as u16 {
                    stack.push(line);
                } else if let Some(header) = stack.pop() {
                    if line > header + 1 {
                        folds.push(Fold { header, close: line, start: starts[header], end: starts[line - 1] });
                    }
                }
            }
            folds.sort_by_key(|fold| (fold.header, std::cmp::Reverse(fold.close)));
            folds.dedup_by_key(|fold| fold.header);
        }
        Self { starts, folds, length }
    }

    fn line_at(&self, offset: u32) -> usize {
        self.starts.partition_point(|&start| start <= offset).max(1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HighlightSpan {
    pub start_u16: i32,
    pub end_u16: i32,
    pub color: u32,
    pub bold: bool,
}

const EDITOR_ORIGINAL_PROC: *const u16 = windows_sys::w!("ZenithStudio.OriginalEditorProc");

pub fn load_editor_class() -> (&'static str, bool) {
    let module = unsafe { LoadLibraryW(wide("msftedit.dll").as_ptr()) };
    if !module.is_null() {
        ("RICHEDIT50W", true)
    } else {
        ("EDIT", false)
    }
}

pub unsafe fn create_editor(parent: HWND, mono: HFONT) -> EditorView {
    let (class_name, rich_edit) = load_editor_class();
    let style = WS_CHILD
        | WS_VISIBLE
        | WS_VSCROLL
        | WS_HSCROLL
        | ES_MULTILINE as u32
        | ES_AUTOVSCROLL as u32
        | ES_AUTOHSCROLL as u32
        | ES_WANTRETURN as u32
        | ES_NOHIDESEL as u32;
    let hwnd = crate::win32::control(parent, class_name, "", style, theme::ids::EDITOR);
    SendMessageW(hwnd, WM_SETFONT, mono as usize, 0);
    SendMessageW(hwnd, EM_LIMITTEXT, 4 * 1024 * 1024, 0);
    crate::win32::apply_dark_scrollbars(hwnd);
    if rich_edit {
        SendMessageW(hwnd, EM_SETBKGNDCOLOR, 0, editor_bg() as isize);
        SendMessageW(
            hwnd,
            EM_SETEVENTMASK,
            0,
            (ENM_CHANGE | ENM_SCROLL | ENM_SELCHANGE) as isize,
        );
        let mut cf = CharFormat2W {
            dw_mask: CFM_COLOR,
            cr_text_color: ink(),
            ..Default::default()
        };
        SendMessageW(hwnd, EM_SETCHARFORMAT, SCF_ALL, (&mut cf as *mut _) as isize);
    } else {
        SendMessageW(hwnd, 0x00d3, 3, 10 | (10 << 16));
    }
    let line_height = measure_line_height(hwnd, mono);
    let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, editor_subclass_proc as *const () as isize);
    if SetPropW(hwnd, EDITOR_ORIGINAL_PROC, prev as _) == 0 {
        SetWindowLongPtrW(hwnd, GWLP_WNDPROC, prev);
    }

    EditorView {
        hwnd,
        rich_edit,
        line_height,
        zoom_percent: 100,
        word_wrap: false,
        extension: RefCell::new(String::new()),
        index: RefCell::new(None),
        folded: RefCell::new(Vec::new()),
    }
}

impl Drop for EditorView {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.hwnd); }
    }
}

unsafe fn measure_line_height(hwnd: HWND, font: HFONT) -> i32 {
    let dc = GetDC(hwnd);
    let prev = SelectObject(dc, font);
    let mut tm = TEXTMETRICW::default();
    GetTextMetricsW(dc, &mut tm);
    SelectObject(dc, prev);
    ReleaseDC(hwnd, dc);
    (tm.tmHeight + tm.tmExternalLeading).max(16)
}

impl EditorView {
    pub fn source_text(&self) -> String {
        self.rich_text(0)
    }

    fn rich_text(&self, flags: u32) -> String {
        if !self.rich_edit { return normalized(&read_text(self.hwnd)); }
        unsafe {
            let options = GetTextLength { flags: 2 | 8, codepage: 1200 };
            let length = SendMessageW(self.hwnd, EM_GETTEXTLENGTHEX, &options as *const _ as usize, 0);
            if length < 0 { return normalized(&read_text(self.hwnd)); }
            let mut buffer = vec![0u16; length as usize + 1];
            let request = GetText {
                cb: (buffer.len() * 2) as u32, flags, codepage: 1200,
                default_char: null(), used_default: null_mut(),
            };
            let copied = SendMessageW(self.hwnd, EM_GETTEXTEX, &request as *const _ as usize, buffer.as_mut_ptr() as isize);
            normalized(&String::from_utf16_lossy(&buffer[..(copied.max(0) as usize).min(buffer.len())]))
        }
    }

    fn source_index(&self) -> std::cell::Ref<'_, SourceIndex> {
        if self.index.borrow().is_none() {
            let index = SourceIndex::new(&self.source_text(), &self.extension.borrow());
            self.index.replace(Some(index));
        }
        std::cell::Ref::map(self.index.borrow(), |index| index.as_ref().unwrap())
    }

    pub fn source_changed(&self) {
        self.unfold_all();
        self.index.replace(None);
    }

    pub fn fold_marker(&self, line: usize) -> Option<bool> {
        if !self.rich_edit { return None; }
        let has_fold = self.source_index().folds.binary_search_by_key(&line, |fold| fold.header).is_ok();
        has_fold.then(|| self.folded.borrow().iter().any(|fold| fold.header == line))
    }

    pub fn toggle_line_fold(&self, line: usize) -> bool {
        let index = self.source_index();
        let Some(fold) = index.folds.iter().find(|fold| fold.header == line).copied() else { return false; };
        drop(index);
        let folded = self.folded.borrow().contains(&fold);
        self.set_fold(fold, !folded);
        true
    }

    pub fn fold_at_cursor(&self, collapse: bool) {
        let line = self.cursor_line_col().0 as usize;
        let folded = self.folded.borrow();
        let index = self.source_index();
        let candidate = index.folds.iter().rev().find(|fold| {
            fold.header <= line && line <= fold.close && folded.contains(fold) != collapse
        }).copied();
        drop(index);
        drop(folded);
        if let Some(fold) = candidate { self.set_fold(fold, collapse); }
    }

    fn set_fold(&self, fold: Fold, collapse: bool) {
        if !self.rich_edit { return; }
        let mut folds = self.folded.borrow_mut();
        if collapse { folds.push(fold); } else { folds.retain(|current| *current != fold); }
        drop(folds);
        self.apply_folds();
    }

    pub fn fold_all(&self) {
        if !self.rich_edit { return; }
        self.folded.replace(self.source_index().folds.clone());
        self.apply_folds();
    }

    pub fn unfold_all(&self) {
        if self.folded.borrow().is_empty() { return; }
        self.folded.borrow_mut().clear();
        self.apply_folds();
    }

    fn apply_folds(&self) {
        unsafe {
            let _undo_guard = RichUndoGuard::enter(self.hwnd);
            let dirty = SendMessageW(self.hwnd, EM_GETMODIFY, 0, 0);
            let (start, end) = self.selection();
            let mut format = CharFormat2W { dw_mask: CFM_HIDDEN, ..Default::default() };
            SendMessageW(self.hwnd, WM_SETREDRAW, 0, 0);
            SendMessageW(self.hwnd, EM_SETCHARFORMAT, SCF_ALL, &mut format as *mut _ as isize);
            format.dw_effects = CFM_HIDDEN;
            let mut caret = (start, end);
            for fold in self.folded.borrow().iter() {
                self.set_selection(fold.start, fold.end);
                SendMessageW(self.hwnd, EM_SETCHARFORMAT, SCF_SELECTION, &mut format as *mut _ as isize);
                if start < fold.end && end >= fold.start {
                    let safe = fold.start.saturating_sub(1).min(caret.0);
                    caret = (safe, safe);
                }
            }
            self.set_selection(caret.0, caret.1);
            SendMessageW(self.hwnd, EM_SETMODIFY, dirty as usize, 0);
            SendMessageW(self.hwnd, WM_SETREDRAW, 1, 0);
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    pub fn gutter_step(&self) -> i32 {
        (self.line_height * self.zoom_percent / 100).max(12)
    }

    pub fn source_line_at_row(&self, row: i32) -> Option<usize> {
        unsafe {
            let visual = self.first_visible_line() + row;
            let pos = SendMessageW(self.hwnd, EM_LINEINDEX_MSG, visual as usize, 0);
            (pos >= 0).then(|| self.source_index().line_at(pos as u32))
        }
    }

    pub fn selection(&self) -> (u32, u32) {
        unsafe {
            if self.rich_edit {
                let mut cr = CharRange::default();
                SendMessageW(self.hwnd, EM_EXGETSEL, 0, (&mut cr as *mut _) as isize);
                (cr.cp_min.max(0) as u32, cr.cp_max.max(0) as u32)
            } else {
                let (mut s, mut e) = (0u32, 0u32);
                SendMessageW(
                    self.hwnd,
                    EM_GETSEL,
                    (&mut s as *mut u32) as usize,
                    (&mut e as *mut u32) as isize,
                );
                (s, e)
            }
        }
    }

    pub fn set_selection(&self, start: u32, end: u32) {
        unsafe {
            if self.rich_edit {
                let cr = CharRange {
                    cp_min: start as i32,
                    cp_max: end as i32,
                };
                SendMessageW(self.hwnd, EM_EXSETSEL, 0, (&cr as *const _) as isize);
            } else {
                SendMessageW(self.hwnd, EM_SETSEL, start as usize, end as isize);
            }
        }
    }

    pub fn line_count(&self) -> i32 {
        self.source_index().starts.len() as i32
    }

    pub fn first_visible_line(&self) -> i32 {
        unsafe { SendMessageW(self.hwnd, EM_GETFIRSTVISIBLELINE, 0, 0) as i32 }
    }

    pub fn cursor_line_col(&self) -> (i32, i32) {
        let (start, _) = self.selection();
        let index = self.source_index();
        let line = index.line_at(start);
        (line as i32, start.saturating_sub(index.starts[line - 1]) as i32 + 1)
    }

    pub fn goto_line(&self, line_one_based: usize, col_one_based: Option<usize>) {
        let index = self.source_index();
        let line = line_one_based.clamp(1, index.starts.len());
        let start = index.starts[line - 1] as usize;
        let end = index.starts.get(line).map(|start| start - 1).unwrap_or(index.length) as usize;
        let pos = start.saturating_add(col_one_based.unwrap_or(1).saturating_sub(1)).min(end) as u32;
        drop(index);
        let hidden = self.folded.borrow().iter().any(|fold| fold.header < line && line < fold.close);
        if hidden { self.unfold_all(); }
        self.set_selection(pos, pos);
        unsafe { SendMessageW(self.hwnd, EM_SCROLLCARET, 0, 0); }
    }

    pub fn apply_zoom(&mut self, delta: i32) {
        self.set_zoom(if delta == 0 { 100 } else { self.zoom_percent + delta });
    }

    pub fn set_zoom(&mut self, size: i32) {
        if !self.rich_edit {
            return;
        }
        self.zoom_percent = size.clamp(70, 200);
        unsafe {
            SendMessageW(self.hwnd, EM_SETZOOM, self.zoom_percent as usize, 100);
        }
    }

    pub fn set_text_and_highlight_with_errors(
        &self,
        text: &str,
        ext: &str,
        selection: (u32, u32),
        first_line: i32,
        dirty: bool,
        error_lines: &[i32],
    ) {
        self.folded.borrow_mut().clear();
        self.extension.replace(ext.to_owned());
        self.index.replace(None);
        unsafe {
            SendMessageW(self.hwnd, WM_SETREDRAW, 0, 0);
            let win_text = text.replace('\n', "\r\n");
            crate::win32::set_text(self.hwnd, win_text);
            if self.rich_edit {
                self.highlight_text(text, ext, error_lines, true);
            }
            self.set_selection(selection.0, selection.1);
            let current_top = self.first_visible_line();
            SendMessageW(
                self.hwnd,
                EM_LINESCROLL,
                0,
                (first_line - current_top) as isize,
            );
            SendMessageW(self.hwnd, EM_SETMODIFY, usize::from(dirty), 0);
            SendMessageW(self.hwnd, WM_SETREDRAW, 1, 0);
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    pub fn rehighlight(&self, ext: &str, error_lines: &[i32]) {
        if !self.rich_edit {
            return;
        }
        let text = self.source_text();
        self.highlight_text(&text, ext, error_lines, false);
    }

    pub fn refresh_theme(&self, ext: &str, error_lines: &[i32]) {
        if self.rich_edit {
            unsafe { SendMessageW(self.hwnd, EM_SETBKGNDCOLOR, 0, editor_bg() as isize); }
            self.highlight_text(&self.source_text(), ext, error_lines, true);
        }
    }

    fn highlight_text(&self, text: &str, ext: &str, error_lines: &[i32], refresh_colors: bool) {
        if !self.rich_edit {
            return;
        }
        let highlight_syntax = text.len() <= 24_576;
        if !highlight_syntax && !refresh_colors { return; }
        let spans = if highlight_syntax { tokenize_syntax(text, ext) } else { Vec::new() };
        let error_lines = if highlight_syntax { error_lines } else { &[] };
        unsafe {
            let _undo_guard = RichUndoGuard::enter(self.hwnd);
            let was_dirty = SendMessageW(self.hwnd, EM_GETMODIFY, 0, 0) != 0;
            let prev_sel = self.selection();
            let mut scroll_pt = POINT::default();
            SendMessageW(self.hwnd, EM_GETSCROLLPOS, 0, (&mut scroll_pt as *mut _) as isize);
            SendMessageW(self.hwnd, WM_SETREDRAW, 0, 0);
            SendMessageW(self.hwnd, EM_HIDESELECTION, 1, 0);

            // Reset base formatting (including clearing any prior diagnostic underlines)
            let mut base = CharFormat2W {
                dw_mask: CFM_COLOR | CFM_BOLD | CFM_UNDERLINE | CFM_UNDERLINETYPE,
                dw_effects: 0,
                cr_text_color: ink(),
                b_underline_type: 0,
                ..Default::default()
            };
            SendMessageW(self.hwnd, EM_SETCHARFORMAT, SCF_ALL, (&mut base as *mut _) as isize);

            for span in spans {
                let cr = CharRange {
                    cp_min: span.start_u16,
                    cp_max: span.end_u16,
                };
                SendMessageW(self.hwnd, EM_EXSETSEL, 0, (&cr as *const _) as isize);
                let mut cf = CharFormat2W {
                    dw_mask: CFM_COLOR | CFM_BOLD,
                    dw_effects: if span.bold { CFE_BOLD } else { 0 },
                    cr_text_color: syntax_color(span.color),
                    ..Default::default()
                };
                SendMessageW(
                    self.hwnd,
                    EM_SETCHARFORMAT,
                    SCF_SELECTION,
                    (&mut cf as *mut _) as isize,
                );
            }

            // Apply wavy diagnostic underlines on lines with active errors
            for &err_line in error_lines {
                if let Some((start_u16, end_u16)) = line_trim_range_u16(text, err_line) {
                    let cr = CharRange {
                        cp_min: start_u16,
                        cp_max: end_u16,
                    };
                    SendMessageW(self.hwnd, EM_EXSETSEL, 0, (&cr as *const _) as isize);
                    let mut cf = CharFormat2W {
                        dw_mask: CFM_UNDERLINE | CFM_UNDERLINETYPE,
                        dw_effects: CFE_UNDERLINE,
                        b_underline_type: CFU_UNDERLINEWAVE_RED,
                        ..Default::default()
                    };
                    SendMessageW(
                        self.hwnd,
                        EM_SETCHARFORMAT,
                        SCF_SELECTION,
                        (&mut cf as *mut _) as isize,
                    );
                }
            }

            self.set_selection(prev_sel.0, prev_sel.1);
            SendMessageW(self.hwnd, EM_HIDESELECTION, 0, 0);
            SendMessageW(self.hwnd, EM_SETSCROLLPOS, 0, (&scroll_pt as *const _) as isize);
            SendMessageW(self.hwnd, EM_SETMODIFY, usize::from(was_dirty), 0);
            SendMessageW(self.hwnd, WM_SETREDRAW, 1, 0);
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    pub fn replace_all_preserving_cursor(&self, new_text: &str, ext: &str) {
        self.unfold_all();
        let (old_start, _) = self.selection();
        let old_first = self.first_visible_line();
        let old_text = self.source_text();
        let line = old_text
            .encode_utf16()
            .take(old_start as usize)
            .filter(|&c| c == b'\n' as u16)
            .count();
        let new_pos = offset_of_line_utf16(new_text, line);
        self.replace_range_undoable(0, old_text.encode_utf16().count() as u32, new_text);
        self.source_changed();
        self.set_selection(new_pos, new_pos);
        self.rehighlight(ext, &[]);
        let scroll = old_first - self.first_visible_line();
        unsafe { SendMessageW(self.hwnd, EM_LINESCROLL, 0, scroll as isize); }
    }

    pub fn find_next(&self, query: &str, backwards: bool) -> Option<(usize, usize)> {
        if query.is_empty() {
            return None;
        }
        self.unfold_all();
        let text = normalized(&read_text(self.hwnd));
        let lower_text = text.to_lowercase();
        let lower_query = query.to_lowercase();
        let matches: Vec<(usize, usize)> = lower_text
            .match_indices(&lower_query)
            .map(|(byte_idx, m)| {
                let start = text[..byte_idx].encode_utf16().count();
                let len = text[byte_idx..byte_idx + m.len()].encode_utf16().count();
                (start, start + len)
            })
            .collect();
        if matches.is_empty() {
            return None;
        }
        let (sel_start, sel_end) = self.selection();
        let picked = if backwards {
            matches
                .iter()
                .rposition(|&(s, _)| (s as u32) < sel_start)
                .unwrap_or(matches.len() - 1)
        } else {
            matches
                .iter()
                .position(|&(s, _)| (s as u32) >= sel_end)
                .unwrap_or(0)
        };
        let (s, e) = matches[picked];
        self.set_selection(s as u32, e as u32);
        unsafe {
            SendMessageW(self.hwnd, EM_SCROLLCARET, 0, 0);
        }
        Some((picked + 1, matches.len()))
    }

    pub fn count_matches(&self, query: &str) -> usize {
        if query.is_empty() {
            return 0;
        }
        let text = normalized(&read_text(self.hwnd)).to_lowercase();
        text.matches(&query.to_lowercase()).count()
    }

    pub fn replace_current(&self, query: &str, replacement: &str) -> Option<(usize, usize)> {
        if query.is_empty() {
            return None;
        }
        let (sel_start, sel_end) = self.selection();
        let text = normalized(&read_text(self.hwnd));
        let u16_units: Vec<u16> = text.encode_utf16().collect();
        let s = (sel_start as usize).min(u16_units.len());
        let e = (sel_end as usize).min(u16_units.len());
        let selected = String::from_utf16_lossy(&u16_units[s..e]);
        if selected.eq_ignore_ascii_case(query) {
            unsafe {
                SendMessageW(
                    self.hwnd,
                    EM_REPLACESEL_MSG,
                    1,
                    wide(replacement.replace('\n', "\r\n")).as_ptr() as isize,
                );
            }
        }
        self.find_next(query, false)
    }

    pub fn replace_all(&self, query: &str, replacement: &str) -> usize {
        if query.is_empty() {
            return 0;
        }
        let text = normalized(&read_text(self.hwnd));
        let lower = text.to_lowercase();
        let needle = query.to_lowercase();
        let mut out = String::with_capacity(text.len());
        let mut last = 0usize;
        let mut count = 0usize;
        for (idx, m) in lower.match_indices(&needle) {
            out.push_str(&text[last..idx]);
            out.push_str(replacement);
            last = idx + m.len();
            count += 1;
        }
        if count == 0 {
            return 0;
        }
        out.push_str(&text[last..]);
        let total_u16 = text.encode_utf16().count() as u32;
        self.set_selection(0, total_u16);
        unsafe {
            SendMessageW(
                self.hwnd,
                EM_REPLACESEL_MSG,
                1,
                wide(out.replace('\n', "\r\n")).as_ptr() as isize,
            );
        }
        count
    }

    pub fn word_prefix_at_caret(&self) -> (u32, u32, String) {
        let (sel_start, _) = self.selection();
        let text = normalized(&read_text(self.hwnd));
        let u16_units: Vec<u16> = text.encode_utf16().collect();
        let caret = (sel_start as usize).min(u16_units.len());
        let mut start = caret;
        while start > 0 {
            let ch = u16_units[start - 1];
            if (ch < 128) && ((ch as u8).is_ascii_alphanumeric() || ch == b'_' as u16) {
                start -= 1;
            } else {
                break;
            }
        }
        let prefix = String::from_utf16_lossy(&u16_units[start..caret]);
        (start as u32, caret as u32, prefix)
    }

    pub fn replace_range_undoable(&self, start: u32, end: u32, insert: &str) {
        self.set_selection(start, end);
        unsafe {
            SendMessageW(
                self.hwnd,
                EM_REPLACESEL_MSG,
                1,
                wide(insert.replace('\n', "\r\n")).as_ptr() as isize,
            );
        }
    }

    pub fn caret_screen_point(&self) -> POINT {
        let (start, _) = self.selection();
        let mut pt = POINT::default();
        unsafe {
            if self.rich_edit {
                SendMessageW(
                    self.hwnd,
                    EM_POSFROMCHAR_MSG,
                    (&mut pt as *mut POINT) as usize,
                    start as isize,
                );
            } else {
                let packed = SendMessageW(self.hwnd, EM_POSFROMCHAR_MSG, start as usize, 0);
                pt.x = (packed & 0xffff) as i16 as i32;
                pt.y = ((packed >> 16) & 0xffff) as i16 as i32;
            }
            pt.y += self.line_height;
            windows_sys::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
        }
        pt
    }

    pub fn jump_matching_bracket(&self) -> bool {
        unsafe { jump_to_matching_bracket(self.hwnd) }
    }

    pub fn toggle_word_wrap(&mut self) -> bool {
        self.set_word_wrap(!self.word_wrap);
        self.word_wrap
    }

    pub fn set_word_wrap(&mut self, enabled: bool) {
        self.word_wrap = enabled;
        if self.rich_edit {
            unsafe {
                // lParam = 0 enables wrap to window, 1 disables word wrap
                SendMessageW(
                    self.hwnd,
                    EM_SETTARGETDEVICE,
                    0,
                    if self.word_wrap { 0 } else { 1 },
                );
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
    }

    pub fn undo(&self, redo: bool) {
        self.unfold_all();
        unsafe { SendMessageW(self.hwnd, if redo { WM_USER_BASE + 84 } else { 0x00c7 /* EM_UNDO */ }, 0, 0); }
        self.source_changed();
    }

    pub fn select_all(&self) {
        self.unfold_all();
        let length = self.source_index().length;
        self.set_selection(0, length);
    }

    pub fn toggle_comment(&self) {
        unsafe {
            toggle_line_comment(self.hwnd);
        }
    }

    pub fn cut(&self) {
        unsafe {
            SendMessageW(self.hwnd, 0x0300 /* WM_CUT */, 0, 0);
        }
    }

    pub fn copy(&self) {
        unsafe {
            SendMessageW(self.hwnd, 0x0301 /* WM_COPY */, 0, 0);
        }
    }

    pub fn paste(&self) {
        unsafe {
            if !paste_plain_text(self.hwnd) {
                SendMessageW(self.hwnd, 0x0302 /* WM_PASTE */, 0, 0);
            }
        }
    }
}

unsafe fn apply_line_transform<F>(hwnd: HWND, f: F)
where
    F: FnOnce(&str, usize, usize) -> (String, usize, usize),
{
    let (sel_start, sel_end) = get_selection_u16(hwnd);
    let text = normalized(&read_text(hwnd));
    let (new_text, new_start, new_end) = f(&text, sel_start, sel_end);
    if new_text != text {
        let total_u16 = text.encode_utf16().count();
        set_selection_u16(hwnd, 0, total_u16);
        SendMessageW(
            hwnd,
            EM_REPLACESEL_MSG,
            1,
            wide(new_text.replace('\n', "\r\n")).as_ptr() as isize,
        );
    }
    set_selection_u16(hwnd, new_start, new_end);
    SendMessageW(hwnd, EM_SCROLLCARET, 0, 0);
}

unsafe fn select_word_or_next(hwnd: HWND) {
    let (sel_start, sel_end) = get_selection_u16(hwnd);
    let text = normalized(&read_text(hwnd));
    if sel_start == sel_end {
        if let Some((ws, we)) = word_bounds_at(&text, sel_start) {
            set_selection_u16(hwnd, ws, we);
        }
        return;
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let s = sel_start.min(units.len());
    let e = sel_end.min(units.len());
    let needle = String::from_utf16_lossy(&units[s..e]);
    if needle.is_empty() || needle.contains('\n') {
        return;
    }
    if let Some((ns, ne)) = find_next_occurrence(&text, &needle, e) {
        set_selection_u16(hwnd, ns, ne);
        SendMessageW(hwnd, EM_SCROLLCARET, 0, 0);
    }
}

unsafe fn jump_to_matching_bracket(hwnd: HWND) -> bool {
    let (sel_start, _) = get_selection_u16(hwnd);
    let text = normalized(&read_text(hwnd));
    if let Some(target) = find_matching_bracket(&text, sel_start) {
        set_selection_u16(hwnd, target, target);
        SendMessageW(hwnd, EM_SCROLLCARET, 0, 0);
        true
    } else {
        false
    }
}

pub fn word_bounds_at(text: &str, pos_u16: usize) -> Option<(usize, usize)> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let is_word = |u: u16| u < 128 && ((u as u8).is_ascii_alphanumeric() || u == b'_' as u16);
    let mut anchor = pos_u16.min(units.len());
    if anchor == units.len() || !is_word(units[anchor]) {
        if anchor > 0 && is_word(units[anchor - 1]) {
            anchor -= 1;
        } else {
            return None;
        }
    }
    let mut start = anchor;
    while start > 0 && is_word(units[start - 1]) {
        start -= 1;
    }
    let mut end = anchor + 1;
    while end < units.len() && is_word(units[end]) {
        end += 1;
    }
    Some((start, end))
}

fn find_next_occurrence(text: &str, needle: &str, from_u16: usize) -> Option<(usize, usize)> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let prefix = String::from_utf16_lossy(&units[..from_u16.min(units.len())]);
    let byte_from = prefix.len();
    let byte_idx = text[byte_from..]
        .find(needle)
        .map(|off| byte_from + off)
        .or_else(|| text.find(needle))?;
    let start_u16 = text[..byte_idx].encode_utf16().count();
    let len_u16 = needle.encode_utf16().count();
    Some((start_u16, start_u16 + len_u16))
}

pub fn delete_lines_in_text(text: &str, sel_start_u16: usize, sel_end_u16: usize) -> (String, usize, usize) {
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.is_empty() {
        return (text.to_string(), 0, 0);
    }
    let (first_line, last_line) = selected_line_range(text, sel_start_u16, sel_end_u16);
    if lines.len() == 1 {
        return (String::new(), 0, 0);
    }
    lines.drain(first_line..=last_line);
    let new_text = lines.join("\n");
    let target_line = first_line.min(lines.len().saturating_sub(1));
    let pos = offset_of_line_utf16(&new_text, target_line) as usize;
    (new_text, pos, pos)
}

pub fn move_lines_in_text(
    text: &str,
    sel_start_u16: usize,
    sel_end_u16: usize,
    down: bool,
) -> (String, usize, usize) {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let (first_line, last_line) = selected_line_range(text, sel_start_u16, sel_end_u16);
    if !down {
        if first_line == 0 {
            return (text.to_string(), sel_start_u16, sel_end_u16);
        }
        let above = lines.remove(first_line - 1);
        let delta = above.encode_utf16().count() + 1;
        lines.insert(last_line, above);
        return (
            lines.join("\n"),
            sel_start_u16.saturating_sub(delta),
            sel_end_u16.saturating_sub(delta),
        );
    }
    if last_line + 1 >= lines.len() {
        return (text.to_string(), sel_start_u16, sel_end_u16);
    }
    let below = lines.remove(last_line + 1);
    let delta = below.encode_utf16().count() + 1;
    lines.insert(first_line, below);
    (lines.join("\n"), sel_start_u16 + delta, sel_end_u16 + delta)
}

pub fn duplicate_lines_in_text(
    text: &str,
    sel_start_u16: usize,
    sel_end_u16: usize,
    down: bool,
) -> (String, usize, usize) {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let (first_line, last_line) = selected_line_range(text, sel_start_u16, sel_end_u16);
    let block: Vec<String> = lines[first_line..=last_line].to_vec();
    let block_u16: usize = block.iter().map(|l| l.encode_utf16().count() + 1).sum();
    lines.splice(last_line + 1..last_line + 1, block);
    let new_text = lines.join("\n");
    if down {
        (new_text, sel_start_u16 + block_u16, sel_end_u16 + block_u16)
    } else {
        (new_text, sel_start_u16, sel_end_u16)
    }
}

pub fn insert_line_below_in_text(text: &str, caret_u16: usize) -> (String, usize, usize) {
    let units: Vec<u16> = text.encode_utf16().collect();
    let pos = caret_u16.min(units.len());
    let mut line_start = pos;
    while line_start > 0 && units[line_start - 1] != b'\n' as u16 {
        line_start -= 1;
    }
    let mut line_end = pos;
    while line_end < units.len() && units[line_end] != b'\n' as u16 {
        line_end += 1;
    }
    let line_str = String::from_utf16_lossy(&units[line_start..line_end]);
    let indent: String = line_str
        .chars()
        .take_while(|&c| c == ' ' || c == '\t')
        .collect();
    let extra = if line_str.trim_end().ends_with('{') {
        "    "
    } else {
        ""
    };
    let insert = format!("\n{indent}{extra}");
    let prefix = String::from_utf16_lossy(&units[..line_end]);
    let suffix = String::from_utf16_lossy(&units[line_end..]);
    let new_caret = line_end + insert.encode_utf16().count();
    (format!("{prefix}{insert}{suffix}"), new_caret, new_caret)
}

pub fn find_matching_bracket(text: &str, caret_u16: usize) -> Option<usize> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let check_at = |idx: usize| -> Option<usize> {
        let ch = *units.get(idx)?;
        let (open, close, forward) = match ch as u8 as char {
            '(' => (b'(' as u16, b')' as u16, true),
            '[' => (b'[' as u16, b']' as u16, true),
            '{' => (b'{' as u16, b'}' as u16, true),
            ')' => (b'(' as u16, b')' as u16, false),
            ']' => (b'[' as u16, b']' as u16, false),
            '}' => (b'{' as u16, b'}' as u16, false),
            _ => return None,
        };
        let mut depth = 0i32;
        if forward {
            for i in idx..units.len() {
                if units[i] == open {
                    depth += 1;
                } else if units[i] == close {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
            }
        } else {
            for i in (0..=idx).rev() {
                if units[i] == close {
                    depth += 1;
                } else if units[i] == open {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
            }
        }
        None
    };
    check_at(caret_u16).or_else(|| caret_u16.checked_sub(1).and_then(check_at))
}

fn selected_line_range(text: &str, sel_start_u16: usize, sel_end_u16: usize) -> (usize, usize) {
    let units: Vec<u16> = text.encode_utf16().collect();
    let s = sel_start_u16.min(units.len());
    let mut e = sel_end_u16.min(units.len());
    if e > s && e > 0 && units[e - 1] == b'\n' as u16 {
        e -= 1;
    }
    let first = units[..s].iter().filter(|&&u| u == b'\n' as u16).count();
    let last = units[..e].iter().filter(|&&u| u == b'\n' as u16).count();
    (first, last)
}

fn line_trim_range_u16(text: &str, one_based_line: i32) -> Option<(i32, i32)> {
    if one_based_line <= 0 {
        return None;
    }
    let target = (one_based_line - 1) as usize;
    let mut u16_pos = 0i32;
    for (idx, line) in text.split('\n').enumerate() {
        let len_u16 = line.encode_utf16().count() as i32;
        if idx == target {
            let lead = line.len() - line.trim_start().len();
            let trail = line.len() - line.trim_end().len();
            if lead + trail >= line.len() {
                return None;
            }
            let start_u16 = u16_pos + line[..lead].encode_utf16().count() as i32;
            let end_u16 = u16_pos + line[..line.len() - trail].encode_utf16().count() as i32;
            return (end_u16 > start_u16).then_some((start_u16, end_u16));
        }
        u16_pos += len_u16 + 1;
    }
    None
}

fn offset_of_line_utf16(text: &str, target_line: usize) -> u32 {
    let mut line = 0usize;
    let mut u16_pos = 0u32;
    for ch in text.chars() {
        if line >= target_line {
            break;
        }
        u16_pos += ch.len_utf16() as u32;
        if ch == '\n' {
            line += 1;
        }
    }
    u16_pos
}

unsafe extern "system" fn editor_subclass_proc(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    let readonly = (GetWindowLongW(hwnd, GWL_STYLE) & ES_READONLY as i32) != 0;
    if message == WM_KEYDOWN {
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        let shift = GetKeyState(VK_SHIFT as i32) < 0;
        let alt = GetKeyState(VK_MENU as i32) < 0;
        let key = w as u16;

        if ctrl && !alt && key == b'A' as u16 {
            let len = GetWindowTextLengthW(hwnd);
            if len >= 0 {
                let cr = CharRange {
                    cp_min: 0,
                    cp_max: -1,
                };
                SendMessageW(hwnd, EM_EXSETSEL, 0, (&cr as *const _) as isize);
                SendMessageW(hwnd, EM_SETSEL, 0, -1);
            }
            return 0;
        }
        if !readonly && !ctrl && !alt && key == VK_TAB {
            handle_tab_key(hwnd, shift);
            return 0;
        }
        if !readonly && !ctrl && !alt && !shift && key == VK_RETURN {
            if handle_auto_indent_enter(hwnd) {
                return 0;
            }
        }
        if !readonly && ctrl && !alt && !shift && key == 0xBF {
            // Ctrl+/
            toggle_line_comment(hwnd);
            return 0;
        }
        if !readonly && ctrl && !alt && !shift && key == b'V' as u16 {
            if paste_plain_text(hwnd) {
                return 0;
            }
        }
        if !readonly && ctrl && !alt && shift && key == b'K' as u16 {
            apply_line_transform(hwnd, |text, s, e| delete_lines_in_text(text, s, e));
            return 0;
        }
        if !readonly && !ctrl && alt && !shift && (key == 0x26 /* VK_UP */ || key == 0x28 /* VK_DOWN */) {
            let down = key == 0x28;
            apply_line_transform(hwnd, |text, s, e| move_lines_in_text(text, s, e, down));
            return 0;
        }
        if !readonly && !ctrl && alt && shift && (key == 0x26 || key == 0x28) {
            let down = key == 0x28;
            apply_line_transform(hwnd, |text, s, e| duplicate_lines_in_text(text, s, e, down));
            return 0;
        }
        if !readonly && ctrl && !alt && !shift && key == VK_RETURN {
            apply_line_transform(hwnd, |text, s, _e| insert_line_below_in_text(text, s));
            return 0;
        }
        if ctrl && !alt && !shift && key == b'D' as u16 {
            select_word_or_next(hwnd);
            return 0;
        }
        if ctrl && !alt && shift && key == 0xDC /* VK_OEM_5 (\) */ {
            jump_to_matching_bracket(hwnd);
            return 0;
        }
        if !readonly && !ctrl && !alt && !shift && key == 0x08 /* VK_BACK */ {
            if handle_backspace_pair(hwnd) {
                return 0;
            }
        }
    } else if message == WM_MOUSEMOVE {
        let mut tme = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_HOVER,
            hwndTrack: hwnd,
            dwHoverTime: 480,
        };
        TrackMouseEvent(&mut tme);
    } else if message == 0x02A1 /* WM_MOUSEHOVER */ {
        let pt = POINT {
            x: l as i16 as i32,
            y: (l >> 16) as i16 as i32,
        };
        let char_idx = SendMessageW(hwnd, EM_CHARFROMPOS_MSG, 0, (&pt as *const POINT) as isize);
        if char_idx >= 0 {
            let line_0 = SendMessageW(hwnd, EM_LINEFROMCHAR, char_idx as usize, 0) as i32;
            let line_start = SendMessageW(hwnd, EM_LINEINDEX_MSG, line_0 as usize, 0) as i32;
            let col_0 = (char_idx as i32 - line_start).max(0);
            let mut screen_pt = pt;
            windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut screen_pt);
            let parent = GetParent(hwnd);
            if !parent.is_null() {
                let pos_pack = ((col_0 as u16 as usize) << 16) | (line_0 as u16 as usize);
                let scr_pack = (((screen_pt.y as i16 as u16) as usize) << 16)
                    | ((screen_pt.x as i16 as u16) as usize);
                PostMessageW(parent, WM_EDITOR_MOUSE_HOVER, pos_pack, scr_pack as isize);
            }
        }
    } else if message == WM_CONTEXTMENU {
        let parent = GetParent(hwnd);
        if !parent.is_null() {
            PostMessageW(parent, WM_EDITOR_CONTEXTMENU, w, l);
            return 0;
        }
    } else if message == WM_CHAR && !readonly {
        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
        let alt = GetKeyState(VK_MENU as i32) < 0;
        if !ctrl && !alt {
            if let Some(ch) = char::from_u32(w as u32) {
                if handle_auto_pair_char(hwnd, ch) {
                    return 0;
                }
            }
        }
    }

    let original = if message == WM_NCDESTROY {
        RemovePropW(hwnd, EDITOR_ORIGINAL_PROC)
    } else {
        GetPropW(hwnd, EDITOR_ORIGINAL_PROC)
    };
    let res = if original.is_null() {
        DefWindowProcW(hwnd, message, w, l)
    } else {
        CallWindowProcW(std::mem::transmute(original), hwnd, message, w, l)
    };

    if message == WM_CHAR && !readonly && w as u32 == b'.' as u32 {
        let parent = GetParent(hwnd);
        if !parent.is_null() {
            PostMessageW(parent, WM_EDITOR_DOT_COMPLETE, 0, 0);
        }
    }

    if matches!(
        message,
        WM_VSCROLL | WM_MOUSEWHEEL | WM_KEYUP | WM_LBUTTONUP | WM_SIZE
    ) {
        if let Some(parent) = Some(GetParent(hwnd)).filter(|p| !p.is_null()) {
            let gutter = GetDlgItem(parent, theme::ids::GUTTER as i32);
            if !gutter.is_null() {
                InvalidateRect(gutter, null(), 0);
            }
        }
    }
    res
}

unsafe fn paste_plain_text(hwnd: HWND) -> bool {
    if OpenClipboard(hwnd) == 0 {
        return false;
    }
    let handle = GetClipboardData(13 /* CF_UNICODETEXT */);
    let mut pasted = false;
    if !handle.is_null() {
        let ptr = GlobalLock(handle) as *const u16;
        if !ptr.is_null() {
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            let raw = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            let clean = normalized(&raw).replace('\n', "\r\n");
            SendMessageW(hwnd, EM_REPLACESEL_MSG, 1, wide(clean).as_ptr() as isize);
            GlobalUnlock(handle);
            pasted = true;
        }
    }
    CloseClipboard();
    pasted
}

unsafe fn get_selection_u16(hwnd: HWND) -> (usize, usize) {
    let mut cr = CharRange::default();
    SendMessageW(hwnd, EM_EXGETSEL, 0, (&mut cr as *mut _) as isize);
    if cr.cp_min != 0 || cr.cp_max != 0 {
        return (cr.cp_min.max(0) as usize, cr.cp_max.max(0) as usize);
    }
    let (mut s, mut e) = (0u32, 0u32);
    SendMessageW(
        hwnd,
        EM_GETSEL,
        (&mut s as *mut u32) as usize,
        (&mut e as *mut u32) as isize,
    );
    (s as usize, e as usize)
}

unsafe fn set_selection_u16(hwnd: HWND, s: usize, e: usize) {
    let cr = CharRange {
        cp_min: s as i32,
        cp_max: e as i32,
    };
    SendMessageW(hwnd, EM_EXSETSEL, 0, (&cr as *const _) as isize);
    SendMessageW(hwnd, EM_SETSEL, s, e as isize);
}

unsafe fn handle_tab_key(hwnd: HWND, unindent: bool) {
    let (sel_start, sel_end) = get_selection_u16(hwnd);
    if sel_start == sel_end && !unindent {
        SendMessageW(hwnd, EM_REPLACESEL_MSG, 1, wide("    ").as_ptr() as isize);
        return;
    }
    let text = normalized(&read_text(hwnd));
    let (new_text, new_start, new_end) = indent_lines(&text, sel_start, sel_end, unindent);
    if new_text != text {
        let win = new_text.replace('\n', "\r\n");
        let total_u16 = text.encode_utf16().count();
        set_selection_u16(hwnd, 0, total_u16);
        SendMessageW(hwnd, EM_REPLACESEL_MSG, 1, wide(win).as_ptr() as isize);
        set_selection_u16(hwnd, new_start, new_end);
    }
}

unsafe fn handle_auto_indent_enter(hwnd: HWND) -> bool {
    let (sel_start, sel_end) = get_selection_u16(hwnd);
    if sel_start != sel_end {
        return false;
    }
    let text = normalized(&read_text(hwnd));
    let insert = compute_enter_indent(&text, sel_start);
    if insert == "\n" {
        return false;
    }
    let win_insert = insert.replace('\n', "\r\n");
    SendMessageW(hwnd, EM_REPLACESEL_MSG, 1, wide(win_insert).as_ptr() as isize);
    true
}

unsafe fn toggle_line_comment(hwnd: HWND) {
    let (sel_start, sel_end) = get_selection_u16(hwnd);
    let text = normalized(&read_text(hwnd));
    let (new_text, new_start, new_end) = toggle_comments_in_text(&text, sel_start, sel_end);
    if new_text != text {
        let total_u16 = text.encode_utf16().count();
        set_selection_u16(hwnd, 0, total_u16);
        SendMessageW(
            hwnd,
            EM_REPLACESEL_MSG,
            1,
            wide(new_text.replace('\n', "\r\n")).as_ptr() as isize,
        );
        set_selection_u16(hwnd, new_start, new_end);
    }
}

pub fn indent_lines(text: &str, sel_start_u16: usize, sel_end_u16: usize, unindent: bool) -> (String, usize, usize) {
    let u16_units: Vec<u16> = text.encode_utf16().collect();
    let sel_start = sel_start_u16.min(u16_units.len());
    let sel_end = sel_end_u16.min(u16_units.len());

    // Find line boundaries covering [sel_start..sel_end]
    let mut line_start = sel_start;
    while line_start > 0 && u16_units[line_start - 1] != b'\n' as u16 {
        line_start -= 1;
    }
    let effective_end = if sel_end > sel_start && sel_end > 0 && u16_units[sel_end - 1] == b'\n' as u16 {
        sel_end - 1
    } else {
        sel_end
    };
    let mut line_end = effective_end;
    while line_end < u16_units.len() && u16_units[line_end] != b'\n' as u16 {
        line_end += 1;
    }

    let prefix = String::from_utf16_lossy(&u16_units[..line_start]);
    let block = String::from_utf16_lossy(&u16_units[line_start..line_end]);
    let suffix = String::from_utf16_lossy(&u16_units[line_end..]);

    let mut out_lines = Vec::new();
    let mut first_delta: isize = 0;
    let mut total_delta: isize = 0;
    for (idx, line) in block.split('\n').enumerate() {
        if unindent {
            let spaces = line.bytes().take(4).take_while(|&b| b == b' ').count();
            let removed = if spaces > 0 {
                spaces
            } else if line.starts_with('\t') {
                1
            } else {
                0
            };
            out_lines.push(&line[removed..]);
            let d = -(removed as isize);
            if idx == 0 {
                first_delta = d;
            }
            total_delta += d;
        } else {
            // handled below
            out_lines.push(line);
            if idx == 0 {
                first_delta = 4;
            }
            total_delta += 4;
        }
    }

    let rebuilt = if unindent {
        out_lines.join("\n")
    } else {
        out_lines
            .into_iter()
            .map(|l| format!("    {l}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let new_text = format!("{prefix}{rebuilt}{suffix}");
    let new_start = (sel_start as isize + first_delta).max(line_start as isize) as usize;
    let new_end = (sel_end as isize + total_delta).max(new_start as isize) as usize;
    (new_text, new_start, new_end)
}

pub fn toggle_comments_in_text(text: &str, sel_start_u16: usize, sel_end_u16: usize) -> (String, usize, usize) {
    let u16_units: Vec<u16> = text.encode_utf16().collect();
    let sel_start = sel_start_u16.min(u16_units.len());
    let sel_end = sel_end_u16.min(u16_units.len());

    let mut line_start = sel_start;
    while line_start > 0 && u16_units[line_start - 1] != b'\n' as u16 {
        line_start -= 1;
    }
    let mut line_end = sel_end;
    while line_end < u16_units.len() && u16_units[line_end] != b'\n' as u16 {
        line_end += 1;
    }

    let prefix = String::from_utf16_lossy(&u16_units[..line_start]);
    let block = String::from_utf16_lossy(&u16_units[line_start..line_end]);
    let suffix = String::from_utf16_lossy(&u16_units[line_end..]);

    let lines: Vec<&str> = block.split('\n').collect();
    let all_commented = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .all(|l| l.trim_start().starts_with("//"));

    let mut out = Vec::with_capacity(lines.len());
    let mut delta_first: isize = 0;
    let mut delta_total: isize = 0;

    for (idx, line) in lines.iter().enumerate() {
        let indent_len = line.len() - line.trim_start().len();
        let (indent, rest) = line.split_at(indent_len);
        if all_commented {
            if let Some(stripped) = rest.strip_prefix("// ") {
                out.push(format!("{indent}{stripped}"));
                delta_total -= 3;
                if idx == 0 {
                    delta_first = -3;
                }
            } else if let Some(stripped) = rest.strip_prefix("//") {
                out.push(format!("{indent}{stripped}"));
                delta_total -= 2;
                if idx == 0 {
                    delta_first = -2;
                }
            } else {
                out.push((*line).to_string());
            }
        } else {
            out.push(format!("{indent}// {rest}"));
            delta_total += 3;
            if idx == 0 {
                delta_first = 3;
            }
        }
    }

    let new_text = format!("{prefix}{}{suffix}", out.join("\n"));
    let new_start = (sel_start as isize + delta_first).max(line_start as isize) as usize;
    let new_end = (sel_end as isize + delta_total).max(new_start as isize) as usize;
    (new_text, new_start, new_end)
}

pub fn compute_enter_indent(text: &str, caret_u16: usize) -> String {
    let u16_units: Vec<u16> = text.encode_utf16().collect();
    let pos = caret_u16.min(u16_units.len());
    let mut line_start = pos;
    while line_start > 0 && u16_units[line_start - 1] != b'\n' as u16 {
        line_start -= 1;
    }
    let before = String::from_utf16_lossy(&u16_units[line_start..pos]);
    let indent: String = before
        .chars()
        .take_while(|&c| c == ' ' || c == '\t')
        .collect();
    let extra = if before.trim_end().ends_with('{') {
        "    "
    } else {
        ""
    };
    format!("\n{indent}{extra}")
}

fn matching_pair(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        _ => None,
    }
}

unsafe fn handle_auto_pair_char(hwnd: HWND, ch: char) -> bool {
    let (sel_start, sel_end) = get_selection_u16(hwnd);
    if sel_start != sel_end {
        return false;
    }
    let text = normalized(&read_text(hwnd));
    let u16_units: Vec<u16> = text.encode_utf16().collect();
    let next = u16_units.get(sel_start).copied();

    // Skip over existing closing delimiter when typed directly before it
    if matches!(ch, ')' | ']' | '}' | '"') && next == Some(ch as u16) {
        set_selection_u16(hwnd, sel_start + 1, sel_start + 1);
        return true;
    }

    let Some(close) = matching_pair(ch) else {
        return false;
    };
    // Avoid auto-pairing quote immediately after identifier/digit or before alphanumeric
    if ch == '"' {
        let prev = sel_start.checked_sub(1).and_then(|i| u16_units.get(i).copied());
        if prev.is_some_and(|p| p < 128 && ((p as u8).is_ascii_alphanumeric() || p == b'_' as u16)) {
            return false;
        }
    }
    if next.is_some_and(|n| n < 128 && (n as u8).is_ascii_alphanumeric()) {
        return false;
    }
    let pair = format!("{ch}{close}");
    SendMessageW(hwnd, EM_REPLACESEL_MSG, 1, wide(pair).as_ptr() as isize);
    set_selection_u16(hwnd, sel_start + 1, sel_start + 1);
    true
}

unsafe fn handle_backspace_pair(hwnd: HWND) -> bool {
    let (sel_start, sel_end) = get_selection_u16(hwnd);
    if sel_start != sel_end || sel_start == 0 {
        return false;
    }
    let text = normalized(&read_text(hwnd));
    let u16_units: Vec<u16> = text.encode_utf16().collect();
    let prev = u16_units.get(sel_start - 1).copied();
    let next = u16_units.get(sel_start).copied();
    let is_empty_pair = matches!(
        (prev.map(|c| c as u8 as char), next.map(|c| c as u8 as char)),
        (Some('('), Some(')'))
            | (Some('['), Some(']'))
            | (Some('{'), Some('}'))
            | (Some('"'), Some('"'))
    );
    if is_empty_pair {
        set_selection_u16(hwnd, sel_start - 1, sel_start + 1);
        SendMessageW(hwnd, EM_REPLACESEL_MSG, 1, wide("").as_ptr() as isize);
        return true;
    }
    false
}

/// Tokenizes source code into UTF-16 highlight spans for Zenith, C++, Rust, JSON, YAML, and Markdown.
pub fn tokenize_syntax(text: &str, ext: &str) -> Vec<HighlightSpan> {
    let mut spans = Vec::new();
    let is_code = matches!(ext, "zen" | "cpp" | "cc" | "h" | "hpp" | "rs" | "py" | "js");
    let is_config = matches!(ext, "json" | "yaml" | "yml" | "toml");
    if !is_code && !is_config {
        return spans;
    }

    let bytes = text.as_bytes();
    let mut i = 0usize;
    let mut u16_pos = 0i32;

    let advance_slice = |slice: &str| -> i32 { slice.encode_utf16().count() as i32 };

    while i < bytes.len() {
        let b = bytes[i];
        // Line comments: // or # (for py/yaml/toml)
        if (b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/')
            || (b == b'#' && matches!(ext, "py" | "yaml" | "yml" | "toml"))
        {
            let start_i = i;
            let start_u16 = u16_pos;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            let len_u16 = advance_slice(&text[start_i..i]);
            spans.push(HighlightSpan {
                start_u16,
                end_u16: start_u16 + len_u16,
                color: SYN_COMMENT,
                bold: false,
            });
            u16_pos += len_u16;
            continue;
        }
        // Block comments: /* ... */
        if is_code && b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let start_i = i;
            let start_u16 = u16_pos;
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            let len_u16 = advance_slice(&text[start_i..i]);
            spans.push(HighlightSpan {
                start_u16,
                end_u16: start_u16 + len_u16,
                color: SYN_COMMENT,
                bold: false,
            });
            u16_pos += len_u16;
            continue;
        }
        // C++ preprocessor #include / #define
        if ext != "py" && !is_config && b == b'#' {
            let start_i = i;
            let start_u16 = u16_pos;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            let len_u16 = advance_slice(&text[start_i..i]);
            spans.push(HighlightSpan {
                start_u16,
                end_u16: start_u16 + len_u16,
                color: SYN_ANNOTATION,
                bold: false,
            });
            u16_pos += len_u16;
            continue;
        }
        // Strings "..." or '...'
        if b == b'"' || (b == b'\'' && ext != "rs") {
            let quote = b;
            let start_i = i;
            let start_u16 = u16_pos;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else if bytes[i] == quote || bytes[i] == b'\n' {
                    if bytes[i] == quote {
                        i += 1;
                    }
                    break;
                } else {
                    i += 1;
                }
            }
            let len_u16 = advance_slice(&text[start_i..i]);
            spans.push(HighlightSpan {
                start_u16,
                end_u16: start_u16 + len_u16,
                color: SYN_STRING,
                bold: false,
            });
            u16_pos += len_u16;
            continue;
        }
        // Annotations @managed, @weak, etc.
        if b == b'@' && ext == "zen" {
            let start_i = i;
            let start_u16 = u16_pos;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let len_u16 = advance_slice(&text[start_i..i]);
            spans.push(HighlightSpan {
                start_u16,
                end_u16: start_u16 + len_u16,
                color: SYN_ANNOTATION,
                bold: true,
            });
            u16_pos += len_u16;
            continue;
        }
        // Numbers
        if b.is_ascii_digit() {
            let start_i = i;
            let start_u16 = u16_pos;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            let len_u16 = advance_slice(&text[start_i..i]);
            spans.push(HighlightSpan {
                start_u16,
                end_u16: start_u16 + len_u16,
                color: SYN_NUMBER,
                bold: false,
            });
            u16_pos += len_u16;
            continue;
        }
        // Identifiers / keywords / types
        if b.is_ascii_alphabetic() || b == b'_' {
            let start_i = i;
            let start_u16 = u16_pos;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &text[start_i..i];
            let len_u16 = word.len() as i32;
            if let Some((color, bold)) = classify_word(word, ext) {
                spans.push(HighlightSpan {
                    start_u16,
                    end_u16: start_u16 + len_u16,
                    color,
                    bold,
                });
            } else if is_code {
                // Function calls/declarations: identifier followed by '('
                let mut look = i;
                while look < bytes.len() && bytes[look] == b' ' {
                    look += 1;
                }
                if look < bytes.len() && bytes[look] == b'(' {
                    spans.push(HighlightSpan {
                        start_u16,
                        end_u16: start_u16 + len_u16,
                        color: SYN_FUNCTION,
                        bold: false,
                    });
                }
            }
            u16_pos += len_u16;
            continue;
        }

        // Advance one UTF-8 char
        let ch = text[i..].chars().next().unwrap();
        i += ch.len_utf8();
        u16_pos += ch.len_utf16() as i32;
    }
    spans
}

fn classify_word(word: &str, ext: &str) -> Option<(u32, bool)> {
    match ext {
        "zen" => {
            if matches!(
                word,
                "agentic"
                    | "async"
                    | "if"
                    | "else"
                    | "return"
                    | "class"
                    | "while"
                    | "for"
                    | "struct"
                    | "import"
                    | "await"
                    | "setState"
                    | "interface"
                    | "implements"
                    | "let"
                    | "orchestration"
                    | "foreign"
                    | "break"
                    | "continue"
                    | "test"
                    | "match"
                    | "try"
                    | "catch"
                    | "mode"
                    | "agents"
                    | "prompt"
                    | "streaming"
                    | "multimodal"
                    | "true"
                    | "false"
                    | "null"
            ) {
                Some((SYN_KEYWORD, true))
            } else if matches!(
                word,
                "Int"
                    | "Float"
                    | "Bool"
                    | "String"
                    | "Void"
                    | "UI"
                    | "List"
                    | "Map"
                    | "Future"
                    | "Option"
                    | "Result"
                    | "Some"
                    | "None"
                    | "Ok"
                    | "Err"
                    | "Ref"
                    | "Weak"
                    | "Temp"
                    | "Pool"
                    | "EntityId"
                    | "Scene"
                    | "Canvas"
                    | "Character3DView"
                    | "Transform3DView"
                    | "Column"
                    | "Row"
                    | "Text"
                    | "Button"
                    | "Card"
                    | "Container"
                    | "TextField"
                    | "Image"
                    | "Video"
                    | "Scrolling"
                    | "Checkbox"
                    | "Slider"
                    | "Toggle"
                    | "Dropdown"
            ) {
                Some((SYN_TYPE, false))
            } else {
                None
            }
        }
        "cpp" | "cc" | "h" | "hpp" => {
            if matches!(
                word,
                "if" | "else"
                    | "for"
                    | "while"
                    | "return"
                    | "class"
                    | "struct"
                    | "namespace"
                    | "using"
                    | "const"
                    | "constexpr"
                    | "auto"
                    | "static"
                    | "public"
                    | "private"
                    | "switch"
                    | "case"
                    | "break"
                    | "continue"
                    | "true"
                    | "false"
                    | "nullptr"
            ) {
                Some((SYN_KEYWORD, true))
            } else if matches!(word, "void" | "int" | "float" | "double" | "bool" | "size_t" | "std") {
                Some((SYN_TYPE, false))
            } else {
                None
            }
        }
        "rs" => {
            if matches!(
                word,
                "fn" | "let"
                    | "mut"
                    | "pub"
                    | "struct"
                    | "enum"
                    | "impl"
                    | "use"
                    | "mod"
                    | "match"
                    | "if"
                    | "else"
                    | "for"
                    | "while"
                    | "loop"
                    | "return"
                    | "const"
                    | "unsafe"
                    | "true"
                    | "false"
            ) {
                Some((SYN_KEYWORD, true))
            } else if matches!(word, "Self" | "String" | "Vec" | "Option" | "Result" | "usize" | "i32" | "u32" | "bool") {
                Some((SYN_TYPE, false))
            } else {
                None
            }
        }
        "json" | "yaml" | "yml" | "toml" => {
            if matches!(word, "true" | "false" | "null") {
                Some((SYN_KEYWORD, true))
            } else {
                None
            }
        }
        _ => None,
    }
}

// Needed for clipboard text pasting
#[link(name = "kernel32")]
extern "system" {
    fn GlobalLock(hMem: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(hMem: *mut c_void) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn OpenClipboard(hWndNewOwner: HWND) -> i32;
    fn CloseClipboard() -> i32;
    fn GetClipboardData(uFormat: u32) -> *mut c_void;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_hides_block_bodies_without_changing_source_or_dirty_state() {
        unsafe {
            let parent = CreateWindowExW(0, wide("STATIC").as_ptr(), null(), WS_OVERLAPPEDWINDOW,
                0, 0, 640, 480, null_mut(), null_mut(), null_mut(), null());
            assert!(!parent.is_null());
            let font = windows_sys::Win32::Graphics::Gdi::GetStockObject(
                windows_sys::Win32::Graphics::Gdi::DEFAULT_GUI_FONT) as HFONT;
            let editor = create_editor(parent, font);
            assert!(editor.rich_edit);
            let source = "Void main() {\n    // } ignores a comment\n    String text = \"{हिन्दी}\";\n    if (true) {\n        println(text);\n    }\n}\n";
            editor.set_text_and_highlight_with_errors(source, "zen", (0, 0), 0, false, &[]);
            assert_eq!(editor.source_text(), source);
            assert_eq!(editor.fold_marker(1), Some(false));
            assert!(editor.toggle_line_fold(1));
            assert_eq!(editor.fold_marker(1), Some(true));
            assert!(!editor.rich_text(8).contains("println"));
            assert_eq!(editor.source_text(), source);
            assert_eq!(SendMessageW(editor.hwnd, EM_GETMODIFY, 0, 0), 0);
            editor.goto_line(5, None);
            assert_eq!(editor.cursor_line_col(), (5, 1));
            assert_eq!(editor.rich_text(8), source);
            DestroyWindow(parent);
        }
    }

    #[test]
    fn indents_and_unindents_blocks() {
        let src = "line1\n  line2\nline3";
        let (indented, s, e) = indent_lines(src, 0, src.len(), false);
        assert_eq!(indented, "    line1\n      line2\n    line3");
        assert!(e > s);
        let (unindented, _, _) = indent_lines(&indented, s, e, true);
        assert_eq!(unindented, src);
    }

    #[test]
    fn toggles_line_comments() {
        let src = "  Int x = 1;\n  Int y = 2;";
        let (commented, s, e) = toggle_comments_in_text(src, 2, src.len());
        assert_eq!(commented, "  // Int x = 1;\n  // Int y = 2;");
        let (uncommented, _, _) = toggle_comments_in_text(&commented, s, e);
        assert_eq!(uncommented, src);
    }

    #[test]
    fn auto_indents_after_open_brace() {
        let src = "    if (ok) {";
        assert_eq!(compute_enter_indent(src, src.len()), "\n        ");
    }

    #[test]
    fn tokenizes_zenith_keywords_and_strings() {
        let src = "import std.io;\n// hi\nVoid main() { println(\"ok\"); }";
        let spans = tokenize_syntax(src, "zen");
        assert!(spans.iter().any(|s| s.color == SYN_KEYWORD && s.bold));
        assert!(spans.iter().any(|s| s.color == SYN_COMMENT));
        assert!(spans.iter().any(|s| s.color == SYN_TYPE));
        assert!(spans.iter().any(|s| s.color == SYN_STRING));
    }

    #[test]
    fn moves_duplicates_and_deletes_lines() {
        let src = "a\nb\nc";
        let (moved, s, _) = move_lines_in_text(src, 2, 2, false);
        assert_eq!(moved, "b\na\nc");
        assert_eq!(s, 0);

        let (dup, ds, _) = duplicate_lines_in_text("  hi", 2, 2, true);
        assert_eq!(dup, "  hi\n  hi");
        assert_eq!(ds, 7);

        let (del, ls, _) = delete_lines_in_text("x\ny\nz", 2, 2);
        assert_eq!(del, "x\nz");
        assert_eq!(ls, 2);
    }

    #[test]
    fn inserts_line_below_and_matches_brackets() {
        let src = "    if (ok) {\n    }";
        let (inserted, caret, _) = insert_line_below_in_text(src, 6);
        assert_eq!(inserted, "    if (ok) {\n        \n    }");
        assert!(caret > 14);

        let code = "fn foo(a, (b + c)) {}";
        assert_eq!(find_matching_bracket(code, 6), Some(17));
        assert_eq!(find_matching_bracket(code, 17), Some(6));
    }
}
