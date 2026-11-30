use crate::theme::{bg, ink, panel};
use crate::win32::{control, enable_dark_title_bar, read_text, wide};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::BST_CHECKED;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Dialog {
    result: Option<bool>,
    comparison: Option<[HWND; 2]>,
    checkboxes: Vec<HWND>,
}

impl Dialog {
    fn can_submit(&self) -> bool {
        self.checkboxes.is_empty()
            || self.checkboxes.iter().any(|&checkbox| unsafe {
                SendMessageW(checkbox, BM_GETCHECK, 0, 0) == BST_CHECKED as isize
            })
    }
}

unsafe extern "system" fn dialog_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Dialog;
    match message {
        WM_COMMAND if !state.is_null() && w >> 16 == 0 && matches!(w & 0xffff, 1 | 2) => {
            let accepted = w & 0xffff == 1;
            if !accepted || (*state).can_submit() {
                (*state).result = Some(accepted);
            }
            return 0;
        }
        WM_COMMAND if !state.is_null() && (*state).checkboxes.contains(&(l as HWND)) => {
            EnableWindow(GetDlgItem(window, 1), (*state).can_submit() as i32);
            return 0;
        }
        WM_CLOSE if !state.is_null() => {
            (*state).result = Some(false);
            return 0;
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let dc = w as HDC;
            let color = if message == WM_CTLCOLORSTATIC && GetDlgCtrlID(l as HWND) >= 100 {
                bg()
            } else {
                panel()
            };
            SetTextColor(dc, ink());
            SetBkColor(dc, color);
            SetDCBrushColor(dc, color);
            return GetStockObject(DC_BRUSH) as LRESULT;
        }
        WM_ERASEBKGND => {
            let mut bounds = RECT::default();
            GetClientRect(window, &mut bounds);
            crate::win32::fill_rect(w as HDC, &bounds, panel());
            return 1;
        }
        WM_SIZE if !state.is_null() => {
            if let Some(panes) = (*state).comparison {
                layout_comparison(window, panes);
            }
        }
        _ => {}
    }
    DefWindowProcW(window, message, w, l)
}

unsafe fn in_dialog<T>(
    owner: HWND,
    title: &str,
    width: i32,
    height: i32,
    resize: bool,
    populate: impl FnOnce(HWND, &mut Dialog) -> (HWND, Vec<HWND>),
    read: impl FnOnce(Vec<HWND>) -> T,
) -> Option<T> {
    let instance = GetModuleHandleW(null());
    let class = wide("ZenithStudioWorkspaceDialog");
    let registration = WNDCLASSW {
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        lpfnWndProc: Some(dialog_proc),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    if RegisterClassW(&registration) == 0 {
        return None;
    }
    let mut parent = RECT::default();
    GetWindowRect(owner, &mut parent);
    let window = CreateWindowExW(
        WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT,
        class.as_ptr(),
        wide(title).as_ptr(),
        WS_POPUP | WS_CAPTION | WS_SYSMENU | if resize { WS_THICKFRAME } else { 0 },
        parent.left + (parent.right - parent.left - width) / 2,
        parent.top + (parent.bottom - parent.top - height) / 2,
        width,
        height,
        owner,
        null_mut(),
        instance,
        null(),
    );
    if window.is_null() {
        UnregisterClassW(class.as_ptr(), instance);
        return None;
    }
    let mut state = Dialog {
        result: None,
        comparison: None,
        checkboxes: Vec::new(),
    };
    SetWindowLongPtrW(window, GWLP_USERDATA, &mut state as *mut _ as isize);
    let (focus, fields) = populate(window, &mut state);
    enable_dark_title_bar(window);
    EnableWindow(owner, 0);
    ShowWindow(window, SW_SHOW);
    SetFocus(focus);
    let mut msg = MSG::default();
    while state.result.is_none() {
        let next = GetMessageW(&mut msg, null_mut(), 0, 0);
        if next <= 0 {
            if next == 0 {
                PostQuitMessage(msg.wParam as i32);
            }
            break;
        }
        if state.result.is_some() {
            DispatchMessageW(&msg);
            break;
        }
        if msg.message == WM_KEYDOWN && (msg.hwnd == window || IsChild(window, msg.hwnd) != 0) {
            if msg.wParam == 0x1b {
                state.result = Some(false);
                break;
            }
            if msg.wParam == 0x0d
                && !fields.is_empty()
                && SendMessageW(msg.hwnd, CB_GETDROPPEDSTATE, 0, 0) == 0
            {
                let accepted = GetDlgCtrlID(msg.hwnd) != 2;
                if !accepted || state.can_submit() {
                    state.result = Some(accepted);
                    break;
                }
            }
        }
        if IsDialogMessageW(window, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let result = (state.result == Some(true)).then(|| read(fields));
    EnableWindow(owner, 1);
    DestroyWindow(window);
    SetForegroundWindow(owner);
    UnregisterClassW(class.as_ptr(), instance);
    result
}

pub struct Field<'a> {
    pub label: &'a str,
    pub value: &'a str,
    pub choices: &'a [&'a str],
}

pub fn form(
    owner: HWND,
    title: &str,
    note: &str,
    fields: &[Field<'_>],
    platform_labels: &[&str],
    font: HFONT,
) -> Option<(Vec<String>, Vec<bool>)> {
    let platform_height = if platform_labels.is_empty() {
        0
    } else {
        27 + 25 * platform_labels.len().div_ceil(3) as i32
    };
    unsafe {
        in_dialog(
            owner,
            title,
            610,
            133 + fields.len() as i32 * 55 + platform_height,
            false,
            |window, dialog| {
                let note = control(window, "STATIC", note, 0, 10);
                MoveWindow(note, 14, 12, 570, 34, 0);
                let mut controls = Vec::with_capacity(fields.len());
                let mut position = 48;
                for (index, field) in fields.iter().enumerate() {
                    let label = control(window, "STATIC", field.label, 0, 20 + index);
                    MoveWindow(label, 14, position, 570, 20, 0);
                    SendMessageW(label, WM_SETFONT, font as usize, 0);
                    let id = 100 + index;
                    let input = if field.choices.is_empty() {
                        control(
                            window,
                            "EDIT",
                            field.value,
                            WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                            id,
                        )
                    } else {
                        let combo = control(
                            window,
                            "COMBOBOX",
                            "",
                            WS_TABSTOP | CBS_DROPDOWNLIST as u32,
                            id,
                        );
                        for choice in field.choices {
                            SendMessageW(combo, CB_ADDSTRING, 0, wide(choice).as_ptr() as isize);
                        }
                        let selected = field
                            .choices
                            .iter()
                            .position(|&choice| choice == field.value)
                            .unwrap_or(0);
                        SendMessageW(combo, CB_SETCURSEL, selected, 0);
                        combo
                    };
                    MoveWindow(
                        input,
                        14,
                        position + 20,
                        565,
                        if field.choices.is_empty() { 26 } else { 130 },
                        0,
                    );
                    SendMessageW(input, WM_SETFONT, font as usize, 0);
                    controls.push(input);
                    position += 55;
                }
                if !platform_labels.is_empty() {
                    let label = control(window, "STATIC", "Platforms", 0, 30);
                    MoveWindow(label, 14, position, 565, 20, 0);
                    SendMessageW(label, WM_SETFONT, font as usize, 0);
                    for (index, label) in platform_labels.iter().enumerate() {
                        let checkbox = control(window, "BUTTON", label, WS_TABSTOP | BS_AUTOCHECKBOX as u32,
                                               200 + index);
                        let column = (index % 3) as i32;
                        let row = (index / 3) as i32;
                        MoveWindow(checkbox, 14 + column * 187, position + 22 + row * 25, 177, 23, 0);
                        SendMessageW(checkbox, WM_SETFONT, font as usize, 0);
                        SendMessageW(checkbox, BM_SETCHECK, BST_CHECKED as usize, 0);
                        dialog.checkboxes.push(checkbox);
                    }
                    position += platform_height;
                }
                let ok = control(
                    window,
                    "BUTTON",
                    if platform_labels.is_empty() { "OK" } else { "Create" },
                    WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
                    1,
                );
                let cancel = control(window, "BUTTON", "Cancel", WS_TABSTOP, 2);
                MoveWindow(ok, 409, position + 6, 80, 27, 0);
                MoveWindow(cancel, 499, position + 6, 80, 27, 0);
                for child in [note, ok, cancel] {
                    SendMessageW(child, WM_SETFONT, font as usize, 0);
                }
                let focus = controls.first().copied().unwrap_or(ok);
                controls.extend(&dialog.checkboxes);
                (focus, controls)
            },
            |controls| {
                let (inputs, checkboxes) = controls.split_at(fields.len());
                let values = inputs
                    .iter().copied()
                    .zip(fields)
                    .map(|(control, field)| {
                        if field.choices.is_empty() {
                            read_text(control)
                        } else {
                            let index = SendMessageW(control, CB_GETCURSEL, 0, 0) as usize;
                            field.choices.get(index).unwrap_or(&field.value).to_string()
                        }
                    })
                    .collect();
                let checked = checkboxes.iter().map(|&checkbox| {
                    SendMessageW(checkbox, BM_GETCHECK, 0, 0) == BST_CHECKED as isize
                }).collect();
                (values, checked)
            },
        )
    }
}

unsafe fn layout_comparison(window: HWND, panes: [HWND; 2]) {
    let mut bounds = RECT::default();
    GetClientRect(window, &mut bounds);
    let width = ((bounds.right - 42) / 2).max(80);
    let height = (bounds.bottom - 110).max(60);
    MoveWindow(GetDlgItem(window, 10), 14, 12, width * 2 + 14, 23, 1);
    MoveWindow(GetDlgItem(window, 11), 14, 38, width, 20, 1);
    MoveWindow(GetDlgItem(window, 12), 28 + width, 38, width, 20, 1);
    for (index, pane) in panes.into_iter().enumerate() {
        MoveWindow(pane, 14 + index as i32 * (width + 14), 60, width, height, 1);
    }
    MoveWindow(
        GetDlgItem(window, 2),
        (bounds.right - 94).max(14),
        67 + height,
        80,
        27,
        1,
    );
}

pub fn compare(
    owner: HWND,
    note: &str,
    disk: &str,
    local: &str,
    line: i32,
    font: HFONT,
    mono: HFONT,
) {
    unsafe {
        in_dialog(
            owner,
            "Compare with Disk",
            1060,
            650,
            true,
            |window, state| {
                let header = control(window, "STATIC", note, 0x4000, 10);
                let left = control(window, "STATIC", "On Disk", 0, 11);
                let right = control(window, "STATIC", "Studio Buffer", 0, 12);
                let close = control(
                    window,
                    "BUTTON",
                    "Close",
                    WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
                    2,
                );
                for child in [header, left, right, close] {
                    SendMessageW(child, WM_SETFONT, font as usize, 0);
                }
                let panes = [(100, disk), (101, local)].map(|(id, text)| {
                    control(
                        window,
                        "EDIT",
                        &text.replace('\n', "\r\n"),
                        WS_TABSTOP
                            | WS_VSCROLL
                            | WS_HSCROLL
                            | WS_BORDER
                            | (ES_MULTILINE | ES_READONLY | ES_AUTOHSCROLL | ES_AUTOVSCROLL) as u32,
                        id,
                    )
                });
                state.comparison = Some(panes);
                layout_comparison(window, panes);
                for pane in panes {
                    SendMessageW(pane, WM_SETFONT, mono as usize, 0);
                    SendMessageW(pane, 0x00b6, 0, line.max(0) as isize);
                }
                (panes[1], Vec::new())
            },
            |_| (),
        );
    }
}
