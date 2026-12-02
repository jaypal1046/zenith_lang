use std::ffi::{c_void, OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, EM_SETSEL, ODS_SELECTED};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}

pub fn alert(message: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            wide("Zenith Studio").as_ptr(),
            MB_ICONERROR,
        );
    }
}

pub fn confirm_yes_no(owner: HWND, title: &str, question: &str) -> bool {
    unsafe {
        MessageBoxW(
            owner,
            wide(question).as_ptr(),
            wide(title).as_ptr(),
            MB_YESNO | MB_ICONQUESTION,
        ) == IDYES
    }
}

pub unsafe fn control(window: HWND, class: &str, label: &str, style: u32, id: usize) -> HWND {
    CreateWindowExW(
        0,
        wide(class).as_ptr(),
        wide(label).as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        0,
        0,
        30,
        25,
        window,
        id as *mut c_void,
        GetModuleHandleW(null()),
        null(),
    )
}

pub fn set_text(control: HWND, value: impl AsRef<OsStr>) {
    unsafe {
        SetWindowTextW(control, wide(value).as_ptr());
    }
}

pub fn read_text(control: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(control);
        if len <= 0 {
            return String::new();
        }
        // RichEdit's GetWindowTextLengthW counts '\r' as 1 unit while GetWindowTextW expands '\r' -> '\r\n'.
        let mut buffer = vec![0u16; len as usize * 2 + 2];
        let length = GetWindowTextW(control, buffer.as_mut_ptr(), buffer.len() as i32);
        String::from_utf16_lossy(&buffer[..length.max(0) as usize])
    }
}

pub fn client_point(value: LPARAM) -> (i32, i32) {
    (value as i16 as i32, (value >> 16) as i16 as i32)
}

pub unsafe fn fill_rect(dc: HDC, rect: &RECT, color: u32) {
    SetDCBrushColor(dc, color);
    FillRect(dc, rect, GetStockObject(DC_BRUSH) as HBRUSH);
}

pub unsafe fn draw_round_box(dc: HDC, rect: &RECT, fill: u32, border: u32, radius: i32) {
    let pen = CreatePen(PS_SOLID as i32, 1, border);
    let brush = CreateSolidBrush(fill);
    let old_pen = SelectObject(dc, pen);
    let old_brush = SelectObject(dc, brush);
    RoundRect(dc, rect.left, rect.top, rect.right, rect.bottom, radius, radius);
    SelectObject(dc, old_brush);
    SelectObject(dc, old_pen);
    DeleteObject(pen);
    DeleteObject(brush);
}

/// Enables Windows 10/11 immersive dark title bar and dark app scrollbar mode.
pub fn enable_dark_mode_app() {
    unsafe {
        let ux = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if ux.is_null() {
            return;
        }
        // Ordinal 135: SetPreferredAppMode(AllowDark = 1) on Win10 1903+ / Win11
        if let Some(func) = GetProcAddress(ux, 135usize as *const u8) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(func);
            let _ = set_mode(if crate::theme::is_light() { 3 } else { 1 });
        }
        // Ordinal 136: FlushMenuThemes
        if let Some(func) = GetProcAddress(ux, 136usize as *const u8) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(func);
            flush();
        }
    }
}

pub fn apply_dark_scrollbars(hwnd: HWND) {
    unsafe {
        let ux = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if ux.is_null() {
            return;
        }
        // Ordinal 133: AllowDarkModeForWindow(hwnd, true)
        if let Some(func) = GetProcAddress(ux, 133usize as *const u8) {
            let allow: unsafe extern "system" fn(HWND, i32) -> i32 = std::mem::transmute(func);
            let _ = allow(hwnd, i32::from(!crate::theme::is_light()));
        }
        if let Some(func) = GetProcAddress(ux, c"SetWindowTheme".as_ptr().cast()) {
            let set_theme: unsafe extern "system" fn(HWND, *const u16, *const u16) -> i32 =
                std::mem::transmute(func);
            let dark = wide("DarkMode_Explorer");
            let _ = set_theme(hwnd, if crate::theme::is_light() { null() } else { dark.as_ptr() }, null());
        }
    }
}

#[link(name = "user32")]
extern "system" {
    fn OpenClipboard(hwnd_new_owner: HWND) -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(u_format: u32, h_mem: *mut c_void) -> *mut c_void;
    fn CloseClipboard() -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
    fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(h_mem: *mut c_void) -> i32;
}

pub fn copy_to_clipboard(owner: HWND, text: &str) -> bool {
    unsafe {
        if OpenClipboard(owner) == 0 {
            return false;
        }
        EmptyClipboard();
        let utf16 = wide(text);
        let bytes = utf16.len() * size_of::<u16>();
        let mem = GlobalAlloc(0x0002 /* GMEM_MOVEABLE */, bytes);
        let mut ok = false;
        if !mem.is_null() {
            let ptr = GlobalLock(mem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
                GlobalUnlock(mem);
                ok = !SetClipboardData(13 /* CF_UNICODETEXT */, mem).is_null();
            }
        }
        CloseClipboard();
        ok
    }
}

pub fn reveal_in_explorer(path: &Path) {
    let mut cmd = std::process::Command::new("explorer.exe");
    let arg = format!("/select,\"{}\"", path.display());
    let _ = cmd.arg(arg).spawn();
}

pub fn open_in_chrome(path: &Path) -> crate::cli::Result<()> {
    let key = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe");
    let chrome = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|hive| {
        let mut buffer = [0u16; 1024];
        let mut bytes = size_of_val(&buffer) as u32;
        let result = unsafe {
            RegGetValueW(hive, key.as_ptr(), null(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                null_mut(), buffer.as_mut_ptr().cast(), &mut bytes)
        };
        if result != 0 {
            return None;
        }
        let end = buffer.iter().position(|&unit| unit == 0)?;
        let executable = std::path::PathBuf::from(OsString::from_wide(&buffer[..end]));
        (executable.is_absolute() && executable.is_file()).then_some(executable)
    }).ok_or("Google Chrome is required for the Web target. Install Chrome and run again.")?;

    std::process::Command::new(chrome).arg(path).spawn()
        .map_err(|error| format!("Could not open {} in Google Chrome: {error}", path.display()))?;
    Ok(())
}

/// Enables Windows 10/11 immersive dark title bar when `dwmapi.dll` is present.
pub fn enable_dark_title_bar(hwnd: HWND) {
    unsafe {
        let dwm = LoadLibraryW(wide("dwmapi.dll").as_ptr());
        if dwm.is_null() {
            return;
        }
        let proc = GetProcAddress(dwm, c"DwmSetWindowAttribute".as_ptr().cast());
        if let Some(func) = proc {
            let set_attr: unsafe extern "system" fn(HWND, u32, *const i32, u32) -> i32 =
                std::mem::transmute(func);
            let enabled = i32::from(!crate::theme::is_light());
            // Attribute 20 (Win11 / Win10 20H1+) and fallback 19 (older Win10)
            if set_attr(hwnd, 20, &enabled, 4) != 0 {
                let _ = set_attr(hwnd, 19, &enabled, 4);
            }
        }
    }
}

pub fn send_view(parent: HWND, message: u32, value: usize) -> bool {
    if parent.is_null() {
        return false;
    }
    unsafe {
        let child = FindWindowExW(
            parent,
            null_mut(),
            wide("ZenithWindowClass").as_ptr(),
            null(),
        );
        !child.is_null() && PostMessageW(child, message, value, 0) != 0
    }
}

pub fn send_game_window(pid: u32, message: u32, value: usize) -> bool {
    struct Search {
        pid: u32,
        window: HWND,
    }
    unsafe extern "system" fn find_game(hwnd: HWND, context: LPARAM) -> i32 {
        let search = &mut *(context as *mut Search);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == search.pid {
            let mut class = [0u16; 32];
            let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            if class[..len as usize].iter().copied().eq("ZenithWindowClass".encode_utf16()) {
                search.window = hwnd;
                return 0;
            }
        }
        1
    }
    let mut search = Search { pid, window: null_mut() };
    unsafe {
        EnumWindows(Some(find_game), (&mut search as *mut Search) as LPARAM);
        !search.window.is_null() && PostMessageW(search.window, message, value, 0) != 0
    }
}

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

const CLSID_FILE_OPEN_DIALOG: Guid = Guid {
    data1: 0xDC1C5A9C,
    data2: 0xE88A,
    data3: 0x4DDE,
    data4: [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7],
};
const IID_IFILE_OPEN_DIALOG: Guid = Guid {
    data1: 0xD57C7288,
    data2: 0xD4AD,
    data3: 0x4768,
    data4: [0xBE, 0x02, 0x9D, 0x96, 0x95, 0x32, 0xD9, 0x60],
};

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> i32;
    fn CoCreateInstance(
        rclsid: *const Guid,
        p_unk_outer: *mut c_void,
        dw_cls_context: u32,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32;
    fn CoTaskMemFree(pv: *mut c_void);
}

/// Opens a modern Windows folder picker dialog (`IFileOpenDialog` with `FOS_PICKFOLDERS`).
pub fn choose_folder(owner: HWND, title: &str) -> Option<std::path::PathBuf> {
    unsafe {
        let _ = CoInitializeEx(null_mut(), 0x2 /* COINIT_APARTMENTTHREADED */);
        let mut raw_dlg: *mut c_void = null_mut();
        let hr = CoCreateInstance(
            &CLSID_FILE_OPEN_DIALOG,
            null_mut(),
            0x1 /* CLSCTX_INPROC_SERVER */,
            &IID_IFILE_OPEN_DIALOG,
            &mut raw_dlg,
        );
        if hr != 0 || raw_dlg.is_null() {
            return None;
        }
        let dlg = raw_dlg as *mut *const usize;
        let vt = *dlg;
        let release: unsafe extern "system" fn(*mut *const usize) -> u32 =
            std::mem::transmute(*vt.add(2));
        let show: unsafe extern "system" fn(*mut *const usize, HWND) -> i32 =
            std::mem::transmute(*vt.add(3));
        let set_options: unsafe extern "system" fn(*mut *const usize, u32) -> i32 =
            std::mem::transmute(*vt.add(9));
        let get_options: unsafe extern "system" fn(*mut *const usize, *mut u32) -> i32 =
            std::mem::transmute(*vt.add(10));
        let set_title: unsafe extern "system" fn(*mut *const usize, *const u16) -> i32 =
            std::mem::transmute(*vt.add(17));
        let get_result: unsafe extern "system" fn(*mut *const usize, *mut *mut c_void) -> i32 =
            std::mem::transmute(*vt.add(20));

        let mut opts = 0u32;
        let _ = get_options(dlg, &mut opts);
        let _ = set_options(dlg, opts | 0x20 | 0x40 | 0x800 /* PICKFOLDERS | FORCEFS | PATHMUSTEXIST */);
        let _ = set_title(dlg, wide(title).as_ptr());

        let mut picked = None;
        if show(dlg, owner) == 0 {
            let mut raw_item: *mut c_void = null_mut();
            if get_result(dlg, &mut raw_item) == 0 && !raw_item.is_null() {
                let item = raw_item as *mut *const usize;
                let item_vt = *item;
                let item_release: unsafe extern "system" fn(*mut *const usize) -> u32 =
                    std::mem::transmute(*item_vt.add(2));
                let get_display_name: unsafe extern "system" fn(
                    *mut *const usize,
                    u32,
                    *mut *mut u16,
                ) -> i32 = std::mem::transmute(*item_vt.add(5));
                let mut name_ptr: *mut u16 = null_mut();
                if get_display_name(item, 0x80058000 /* SIGDN_FILESYSPATH */, &mut name_ptr) == 0
                    && !name_ptr.is_null()
                {
                    let mut len = 0usize;
                    while *name_ptr.add(len) != 0 {
                        len += 1;
                    }
                    let path_str = OsString::from_wide(std::slice::from_raw_parts(name_ptr, len));
                    picked = Some(std::path::PathBuf::from(path_str));
                    CoTaskMemFree(name_ptr.cast());
                }
                item_release(item);
            }
        }
        release(dlg);
        picked
    }
}

pub fn choose_file(owner: HWND, root: &Path, title: &str, filter_label: &str, extension: &str) -> Option<std::path::PathBuf> {
    unsafe {
        let _ = CoInitializeEx(null_mut(), 0x2);
        let mut raw_dlg: *mut c_void = null_mut();
        let hr = CoCreateInstance(
            &CLSID_FILE_OPEN_DIALOG,
            null_mut(),
            0x1,
            &IID_IFILE_OPEN_DIALOG,
            &mut raw_dlg,
        );
        if hr == 0 && !raw_dlg.is_null() {
            let dlg = raw_dlg as *mut *const usize;
            let vt = *dlg;
            let release: unsafe extern "system" fn(*mut *const usize) -> u32 =
                std::mem::transmute(*vt.add(2));
            let show: unsafe extern "system" fn(*mut *const usize, HWND) -> i32 =
                std::mem::transmute(*vt.add(3));
            let set_file_types: unsafe extern "system" fn(
                *mut *const usize,
                u32,
                *const [*const u16; 2],
            ) -> i32 = std::mem::transmute(*vt.add(4));
            let set_options: unsafe extern "system" fn(*mut *const usize, u32) -> i32 =
                std::mem::transmute(*vt.add(9));
            let get_options: unsafe extern "system" fn(*mut *const usize, *mut u32) -> i32 =
                std::mem::transmute(*vt.add(10));
            let set_folder: unsafe extern "system" fn(*mut *const usize, *mut c_void) -> i32 =
                std::mem::transmute(*vt.add(12));
            let set_title: unsafe extern "system" fn(*mut *const usize, *const u16) -> i32 =
                std::mem::transmute(*vt.add(17));
            let get_result: unsafe extern "system" fn(*mut *const usize, *mut *mut c_void) -> i32 =
                std::mem::transmute(*vt.add(20));

            let mut opts = 0u32;
            let _ = get_options(dlg, &mut opts);
            let _ = set_options(dlg, (opts & !0x20) | 0x40 | 0x800 | 0x1000 /* FORCEFS | PATHMUSTEXIST | FILEMUSTEXIST */);
            let _ = set_title(dlg, wide(title).as_ptr());

            let lbl_w = wide(filter_label);
            let pat_w = wide(format!("*.{extension}"));
            let all_lbl = wide("All files");
            let all_pat = wide("*.*");
            let specs = [[lbl_w.as_ptr(), pat_w.as_ptr()], [all_lbl.as_ptr(), all_pat.as_ptr()]];
            let _ = set_file_types(dlg, 2, specs.as_ptr());

            if root.is_dir() {
                if let Some(shell_item) = shell_item_from_path(root) {
                    let _ = set_folder(dlg, shell_item);
                    let item = shell_item as *mut *const usize;
                    let item_release: unsafe extern "system" fn(*mut *const usize) -> u32 =
                        std::mem::transmute(*(*item).add(2));
                    item_release(item);
                }
            }

            let mut picked = None;
            if show(dlg, owner) == 0 {
                let mut raw_item: *mut c_void = null_mut();
                if get_result(dlg, &mut raw_item) == 0 && !raw_item.is_null() {
                    let item = raw_item as *mut *const usize;
                    let item_vt = *item;
                    let item_release: unsafe extern "system" fn(*mut *const usize) -> u32 =
                        std::mem::transmute(*item_vt.add(2));
                    let get_display_name: unsafe extern "system" fn(
                        *mut *const usize,
                        u32,
                        *mut *mut u16,
                    ) -> i32 = std::mem::transmute(*item_vt.add(5));
                    let mut name_ptr: *mut u16 = null_mut();
                    if get_display_name(item, 0x80058000, &mut name_ptr) == 0 && !name_ptr.is_null() {
                        let mut len = 0usize;
                        while *name_ptr.add(len) != 0 {
                            len += 1;
                        }
                        let path_str = OsString::from_wide(std::slice::from_raw_parts(name_ptr, len));
                        picked = Some(std::path::PathBuf::from(path_str));
                        CoTaskMemFree(name_ptr.cast());
                    }
                    item_release(item);
                }
            }
            release(dlg);
            return picked;
        }
    }

    let mut filename = vec![0u16; 32768];
    let folder = if root.is_dir() { wide(root) } else { wide(".") };
    let title = wide(title);
    let filter = wide(format!("{filter_label}\0*.{extension}\0All files\0*.*\0\0"));
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFile: filename.as_mut_ptr(),
        nMaxFile: filename.len() as u32,
        lpstrInitialDir: folder.as_ptr(),
        lpstrTitle: title.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let length = filename.iter().position(|value| *value == 0)?;
    Some(std::path::PathBuf::from(OsString::from_wide(&filename[..length])))
}

pub fn choose_save_path(owner: HWND, source: &Path) -> Option<std::path::PathBuf> {
    let mut filename = vec![0u16; 32768];
    let name = wide(source.file_name().unwrap_or_default());
    if name.len() > filename.len() { return None; }
    filename[..name.len()].copy_from_slice(&name);
    let folder = wide(source.parent().unwrap_or_else(|| Path::new(".")));
    let title = wide("Save As");
    let filter = wide("All files\0*.*\0\0");
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFile: filename.as_mut_ptr(),
        nMaxFile: filename.len() as u32,
        lpstrInitialDir: folder.as_ptr(),
        lpstrTitle: title.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
        ..Default::default()
    };
    if unsafe { GetSaveFileNameW(&mut dialog) } == 0 { return None; }
    let length = filename.iter().position(|&unit| unit == 0)?;
    Some(std::path::PathBuf::from(OsString::from_wide(&filename[..length])))
}

unsafe fn shell_item_from_path(path: &Path) -> Option<*mut c_void> {
    const IID_ISHELL_ITEM: Guid = Guid {
        data1: 0x43826D1E,
        data2: 0xE718,
        data3: 0x42EE,
        data4: [0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE],
    };
    let shell32 = LoadLibraryW(wide("shell32.dll").as_ptr());
    if shell32.is_null() {
        return None;
    }
    let func = GetProcAddress(shell32, c"SHCreateItemFromParsingName".as_ptr().cast())?;
    let create_item: unsafe extern "system" fn(
        *const u16,
        *mut c_void,
        *const Guid,
        *mut *mut c_void,
    ) -> i32 = std::mem::transmute(func);
    let mut raw: *mut c_void = null_mut();
    let w = wide(path);
    if create_item(w.as_ptr(), null_mut(), &IID_ISHELL_ITEM, &mut raw) == 0 && !raw.is_null() {
        Some(raw)
    } else {
        None
    }
}

struct PromptState {
    edit: HWND,
    result: Option<String>,
    done: bool,
    font: HFONT,
    bg_brush: HBRUSH,
}

unsafe extern "system" fn prompt_proc(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    let state_ptr = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut PromptState;
    match message {
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            let dc = w as HDC;
            SetTextColor(dc, 0xf4efe9);
            let bg = if message == WM_CTLCOLOREDIT { 0x1b1714 } else { 0x241f1c };
            SetBkColor(dc, bg);
            SetDCBrushColor(dc, bg);
            return GetStockObject(DC_BRUSH) as LRESULT;
        }
        WM_DRAWITEM => {
            let item = &*(l as *const DRAWITEMSTRUCT);
            let primary = item.CtlID == 1;
            let pressed = item.itemState & ODS_SELECTED != 0;
            fill_rect(item.hDC, &item.rcItem, 0x241f1c);
            let fill = match (primary, pressed) {
                (true, true) => 0xa7bd6c,
                (true, false) => 0xc9e587,
                (false, true) => 0x4b4139,
                (false, false) => 0x312a25,
            };
            let border = if primary { 0xc9e587 } else { 0x4e433c };
            draw_round_box(item.hDC, &item.rcItem, fill, border, 8);
            if !state_ptr.is_null() {
                let prev = SelectObject(item.hDC, (*state_ptr).font);
                SetTextColor(item.hDC, if primary { 0x1b1714 } else { 0xf4efe9 });
                SetBkMode(item.hDC, TRANSPARENT as i32);
                let label = wide(read_text(item.hwndItem));
                let mut rc = item.rcItem;
                DrawTextW(
                    item.hDC,
                    label.as_ptr(),
                    -1,
                    &mut rc,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                SelectObject(item.hDC, prev);
            }
            return 1;
        }
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(window, &mut paint);
            let mut rect = RECT::default();
            GetClientRect(window, &mut rect);
            fill_rect(dc, &rect, 0x241f1c);
            draw_round_box(
                dc,
                &RECT {
                    left: 15,
                    top: 39,
                    right: rect.right - 31,
                    bottom: 69,
                },
                0x1b1714,
                0x4e433c,
                6,
            );
            EndPaint(window, &paint);
            return 0;
        }
        WM_COMMAND => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                match w & 0xffff {
                    1 => {
                        state.result = Some(read_text(state.edit));
                        state.done = true;
                        DestroyWindow(window);
                        return 0;
                    }
                    2 => {
                        state.result = None;
                        state.done = true;
                        DestroyWindow(window);
                        return 0;
                    }
                    _ => {}
                }
            }
        }
        WM_CLOSE => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                state.result = None;
                state.done = true;
            }
            DestroyWindow(window);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(window, message, w, l)
}

/// Displays a lightweight modal input prompt centered over `owner`.
pub fn prompt_text(
    owner: HWND,
    title: &str,
    label: &str,
    initial: &str,
    font: HFONT,
) -> Option<String> {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class_name = wide("ZenithStudioPrompt");
        let brush = CreateSolidBrush(0x241f1c);
        let wc = WNDCLASSW {
            hInstance: instance,
            lpszClassName: class_name.as_ptr(),
            lpfnWndProc: Some(prompt_proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: brush,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let mut parent_rect = RECT::default();
        GetWindowRect(owner, &mut parent_rect);
        let width = 430;
        let height = 162;
        let x = parent_rect.left + ((parent_rect.right - parent_rect.left) - width) / 2;
        let y = parent_rect.top + ((parent_rect.bottom - parent_rect.top) - height) / 2;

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

        let prompt_label = control(dialog, "STATIC", label, 0, 10);
        MoveWindow(prompt_label, 16, 14, width - 38, 22, 0);
        let edit = control(
            dialog,
            "EDIT",
            initial,
            WS_TABSTOP | ES_AUTOHSCROLL as u32,
            11,
        );
        MoveWindow(edit, 20, 44, width - 56, 20, 0);
        let ok_btn = control(
            dialog,
            "BUTTON",
            "OK",
            WS_TABSTOP | BS_OWNERDRAW as u32,
            1,
        );
        MoveWindow(ok_btn, width - 194, 84, 78, 30, 0);
        let cancel_btn = control(dialog, "BUTTON", "Cancel", WS_TABSTOP | BS_OWNERDRAW as u32, 2);
        MoveWindow(cancel_btn, width - 108, 84, 78, 30, 0);

        for child in [prompt_label, edit, ok_btn, cancel_btn] {
            SendMessageW(child, WM_SETFONT, font as usize, 0);
        }
        SendMessageW(edit, EM_SETSEL, 0, -1);

        let mut state = PromptState {
            edit,
            result: None,
            done: false,
            font,
            bg_brush: brush,
        };
        SetWindowLongPtrW(dialog, GWLP_USERDATA, (&mut state as *mut PromptState) as isize);
        enable_dark_title_bar(dialog);
        EnableWindow(owner, 0);
        SetFocus(edit);

        let mut msg = MSG::default();
        while !state.done && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN {
                if msg.wParam as u16 == 0x0d {
                    // Enter
                    SendMessageW(dialog, WM_COMMAND, 1, 0);
                    continue;
                }
                if msg.wParam as u16 == 0x1b {
                    // Escape
                    SendMessageW(dialog, WM_COMMAND, 2, 0);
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
        let _ = state.font;
        DeleteObject(state.bg_brush);
        UnregisterClassW(class_name.as_ptr(), instance);
        state.result
    }
}
