use crate::theme::{accent, accent_soft, bg, ids, ink, muted};
use crate::win32::{apply_dark_scrollbars, control, fill_rect, read_text, set_text, wide};
use std::path::{Path, PathBuf};
use std::ptr::null;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, EM_SETMARGINS, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const INPUT_FILE: &str = "zenith.input.zen";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputAction {
    pub name: String,
    pub keyboard: String,
    pub mouse: String,
    pub controller: String,
}

impl InputAction {
    pub fn defaults() -> Vec<Self> {
        vec![
            Self {
                name: "Jump".into(),
                keyboard: "Space".into(),
                mouse: String::new(),
                controller: "GamepadA".into(),
            },
            Self {
                name: "Interact".into(),
                keyboard: "E".into(),
                mouse: "LeftClick".into(),
                controller: "GamepadX".into(),
            },
        ]
    }
}

pub struct InputPanel {
    list: HWND,
    labels: [HWND; 4],
    fields: [HWND; 4],
    add_btn: HWND,
    del_btn: HWND,
    apply_btn: HWND,
    save_btn: HWND,
    source_btn: HWND,
    pub actions: Vec<InputAction>,
    selected: Option<usize>,
    loaded_root: Option<PathBuf>,
}

impl InputPanel {
    pub unsafe fn new(window: HWND, font: HFONT) -> Self {
        let list = control(
            window,
            "LISTBOX",
            "",
            WS_VSCROLL | WS_TABSTOP | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32,
            ids::INPUT_LIST,
        );
        SendMessageW(list, LB_SETITEMHEIGHT, 0, 22);
        apply_dark_scrollbars(list);

        let labels = ["Action", "Keyboard", "Mouse", "Controller"].map(|l| control(window, "STATIC", l, 0x4000, 0));
        let fields = std::array::from_fn(|i| {
            let f = control(window, "EDIT", "", WS_TABSTOP | ES_AUTOHSCROLL as u32, ids::INPUT_FIELD_START + i);
            SendMessageW(f, EM_SETMARGINS, 3, 5 | (5 << 16));
            f
        });
        let add_btn = control(window, "BUTTON", "+ Action", WS_TABSTOP | BS_OWNERDRAW as u32, ids::INPUT_ADD);
        let del_btn = control(window, "BUTTON", "Delete", WS_TABSTOP | BS_OWNERDRAW as u32, ids::INPUT_DELETE);
        let apply_btn = control(window, "BUTTON", "Apply", WS_TABSTOP | BS_OWNERDRAW as u32, ids::INPUT_APPLY);
        let save_btn = control(window, "BUTTON", "Save Input", WS_TABSTOP | BS_OWNERDRAW as u32, ids::INPUT_SAVE);
        let source_btn = control(window, "BUTTON", "Source", WS_TABSTOP | BS_OWNERDRAW as u32, ids::INPUT_SOURCE);

        let obj = Self {
            list,
            labels,
            fields,
            add_btn,
            del_btn,
            apply_btn,
            save_btn,
            source_btn,
            actions: Vec::new(),
            selected: None,
            loaded_root: None,
        };
        for c in obj.controls() {
            SendMessageW(c, WM_SETFONT, font as usize, 0);
        }
        obj
    }

    pub fn controls(&self) -> impl Iterator<Item = HWND> + '_ {
        [self.list, self.add_btn, self.del_btn, self.apply_btn, self.save_btn, self.source_btn]
            .into_iter()
            .chain(self.labels)
            .chain(self.fields)
    }

    pub fn place(&self, area: Option<RECT>) {
        let Some(r) = area else {
            for c in self.controls() {
                unsafe { ShowWindow(c, SW_HIDE); }
            }
            return;
        };
        let move_ctl = |c, x, y, w: i32, h: i32| unsafe {
            MoveWindow(c, x, y, w.max(1), h.max(1), 1);
            ShowWindow(c, SW_SHOWNA);
        };
        let list_w = ((r.right - r.left) * 42 / 100).clamp(180, 360);
        move_ctl(self.list, r.left + 8, r.top + 6, list_w, (r.bottom - r.top - 12).max(24));

        let fx = r.left + list_w + 18;
        let fw = (r.right - fx - 12).max(160);
        let btn_y = r.top + 6;
        let mut bx = fx;
        for (btn, w) in [
            (self.add_btn, 76),
            (self.del_btn, 66),
            (self.apply_btn, 66),
            (self.save_btn, 84),
            (self.source_btn, 66),
        ] {
            move_ctl(btn, bx, btn_y, w, 23);
            bx += w + 4;
        }

        let half = ((fw - 12) / 2).max(80);
        for i in 0..4 {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            let x = fx + col * (half + 12);
            let y = r.top + 36 + row * 28;
            move_ctl(self.labels[i], x, y + 3, 72, 20);
            move_ctl(self.fields[i], x + 76, y, (half - 76).max(60), 22);
        }
    }

    pub fn ensure_loaded(&mut self, root: &Path) {
        if self.loaded_root.as_deref() == Some(root) {
            return;
        }
        self.loaded_root = Some(root.to_path_buf());
        let file = root.join(INPUT_FILE);
        if file.is_file() {
            if let Ok(actions) = load_input_file(&file) {
                self.actions = actions;
                self.selected = (!self.actions.is_empty()).then_some(0);
                self.refresh();
                return;
            }
        }
        self.actions = InputAction::defaults();
        self.selected = Some(0);
        self.refresh();
    }

    pub fn reset(&mut self) {
        self.loaded_root = None;
        self.actions.clear();
        self.selected = None;
    }

    pub fn action(&mut self, id: usize, root: &Path) -> crate::cli::Result<()> {
        match id {
            ids::INPUT_ADD => {
                let n = self.actions.len() + 1;
                self.actions.push(InputAction {
                    name: format!("Action{n}"),
                    keyboard: "F".into(),
                    mouse: String::new(),
                    controller: "GamepadY".into(),
                });
                self.selected = Some(self.actions.len() - 1);
                self.refresh();
            }
            ids::INPUT_DELETE => {
                if let Some(idx) = self.selected.filter(|&i| i < self.actions.len()) {
                    self.actions.remove(idx);
                    self.selected = if self.actions.is_empty() { None } else { Some(idx.min(self.actions.len() - 1)) };
                    self.refresh();
                }
            }
            ids::INPUT_APPLY => {
                if let Some(idx) = self.selected.filter(|&i| i < self.actions.len()) {
                    let name = read_text(self.fields[0]).trim().to_owned();
                    if !name.is_empty() {
                        self.actions[idx] = InputAction {
                            name,
                            keyboard: read_text(self.fields[1]).trim().to_owned(),
                            mouse: read_text(self.fields[2]).trim().to_owned(),
                            controller: read_text(self.fields[3]).trim().to_owned(),
                        };
                        self.refresh();
                    }
                }
            }
            ids::INPUT_SAVE => {
                save_input_file(&root.join(INPUT_FILE), &self.actions)?;
            }
            _ => {}
        }
        Ok(())
    }

    pub fn select_list(&mut self) {
        let idx = unsafe { SendMessageW(self.list, LB_GETCURSEL, 0, 0) } as isize;
        if idx >= 0 && (idx as usize) < self.actions.len() {
            self.selected = Some(idx as usize);
            self.sync_fields();
        }
    }

    fn sync_fields(&self) {
        let cur = self.selected.and_then(|i| self.actions.get(i));
        let enabled = cur.is_some();
        for f in self.fields {
            unsafe { EnableWindow(f, i32::from(enabled)); }
        }
        unsafe {
            EnableWindow(self.del_btn, i32::from(enabled));
            EnableWindow(self.apply_btn, i32::from(enabled));
        }
        if let Some(a) = cur {
            set_text(self.fields[0], &a.name);
            set_text(self.fields[1], &a.keyboard);
            set_text(self.fields[2], &a.mouse);
            set_text(self.fields[3], &a.controller);
        } else {
            for f in self.fields {
                set_text(f, "");
            }
        }
    }

    pub fn refresh(&self) {
        unsafe {
            SendMessageW(self.list, WM_SETREDRAW, 0, 0);
            SendMessageW(self.list, LB_RESETCONTENT, 0, 0);
            for a in &self.actions {
                SendMessageW(self.list, LB_ADDSTRING, 0, wide(&a.name).as_ptr() as isize);
            }
            SendMessageW(self.list, LB_SETCURSEL, self.selected.unwrap_or(usize::MAX), 0);
            SendMessageW(self.list, WM_SETREDRAW, 1, 0);
            InvalidateRect(self.list, null(), 1);
        }
        self.sync_fields();
    }

    pub unsafe fn draw_row(&self, item: &DRAWITEMSTRUCT, font: HFONT, small_font: HFONT) {
        let selected = item.itemState & ODS_SELECTED != 0;
        fill_rect(item.hDC, &item.rcItem, if selected { accent_soft() } else { bg() });
        let Some(a) = self.actions.get(item.itemID as usize) else { return; };
        let mut label = item.rcItem;
        label.left += 10;
        label.right = (label.left + 110).min(item.rcItem.right - 8);
        let prev = SelectObject(item.hDC, font);
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(item.hDC, if selected { accent() } else { ink() });
        let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX;
        DrawTextW(item.hDC, wide(&a.name).as_ptr(), -1, &mut label, flags);

        let mut summary = String::new();
        for part in [&a.keyboard, &a.mouse, &a.controller] {
            if !part.is_empty() {
                if !summary.is_empty() { summary.push_str(" · "); }
                summary.push_str(part);
            }
        }
        let mut bind = item.rcItem;
        bind.left = label.right + 4;
        bind.right -= 8;
        SelectObject(item.hDC, small_font);
        SetTextColor(item.hDC, muted());
        DrawTextW(item.hDC, wide(&summary).as_ptr(), -1, &mut bind, flags);
        if item.itemState & ODS_FOCUS != 0 {
            DrawFocusRect(item.hDC, &item.rcItem);
        }
        SelectObject(item.hDC, prev);
    }
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn save_input_file(path: &Path, actions: &[InputAction]) -> std::io::Result<()> {
    let mut out = String::from("// ZENITH_INPUT_ACTIONS_V1\n");
    for (i, a) in actions.iter().enumerate() {
        out.push_str(&format!("Void inputAction{}() {{\n", i + 1));
        out.push_str(&format!("    String name = {};\n", quote(&a.name)));
        if !a.keyboard.is_empty() {
            out.push_str(&format!("    String keyboard = {};\n", quote(&a.keyboard)));
        }
        if !a.mouse.is_empty() {
            out.push_str(&format!("    String mouse = {};\n", quote(&a.mouse)));
        }
        if !a.controller.is_empty() {
            out.push_str(&format!("    String controller = {};\n", quote(&a.controller)));
        }
        out.push_str("}\n");
    }
    crate::session::write_atomic(path, out.as_bytes())
}

pub fn load_input_file(path: &Path) -> crate::cli::Result<Vec<InputAction>> {
    let text = std::fs::read_to_string(path)?;
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("// ZENITH_INPUT_ACTIONS_V1") {
        return Err("Unsupported input file header.".into());
    }
    let unquote = |s: &str| -> Option<String> {
        let s = s.strip_prefix('"')?.strip_suffix('"')?;
        Some(s.replace("\\\"", "\"").replace("\\\\", "\\"))
    };
    let mut actions = Vec::new();
    let mut cur: Option<InputAction> = None;
    for raw in lines {
        let t = raw.trim();
        if t.is_empty() || t.starts_with("//") { continue; }
        if cur.is_none() {
            if t.starts_with("Void ") && t.ends_with('{') {
                cur = Some(InputAction {
                    name: String::new(),
                    keyboard: String::new(),
                    mouse: String::new(),
                    controller: String::new(),
                });
            }
            continue;
        }
        if t == "}" {
            let a = cur.take().unwrap();
            if !a.name.is_empty() {
                actions.push(a);
            }
            continue;
        }
        let Some(stmt) = t.strip_suffix(';') else { continue; };
        let Some((lhs, rhs)) = stmt.split_once('=') else { continue; };
        let field = lhs.split_whitespace().nth(1).unwrap_or("");
        let rhs = rhs.trim();
        let a = cur.as_mut().unwrap();
        match field {
            "name" => if let Some(v) = unquote(rhs) { a.name = v; },
            "keyboard" => if let Some(v) = unquote(rhs) { a.keyboard = v; },
            "mouse" => if let Some(v) = unquote(rhs) { a.mouse = v; },
            "controller" => if let Some(v) = unquote(rhs) { a.controller = v; },
            _ => {}
        }
    }
    Ok(actions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_and_round_trips_input_action_bindings() {
        let dir = std::env::temp_dir().join(format!("zenith_input_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(INPUT_FILE);

        let mut actions = InputAction::defaults();
        actions.push(InputAction {
            name: "Fire".into(),
            keyboard: "F".into(),
            mouse: "LeftClick".into(),
            controller: "RightTrigger".into(),
        });

        save_input_file(&file, &actions).unwrap();
        let loaded = load_input_file(&file).unwrap();
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded[0].name, "Jump");
        assert_eq!(loaded[0].keyboard, "Space");
        assert_eq!(loaded[0].controller, "GamepadA");
        assert_eq!(loaded[1].name, "Interact");
        assert_eq!(loaded[1].mouse, "LeftClick");
        assert_eq!(loaded[2].name, "Fire");
        assert_eq!(loaded[2].controller, "RightTrigger");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
