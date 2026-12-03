use crate::theme::{accent, accent_soft, bg, edge, edge_bright, ids, ink, muted, panel};
use crate::win32::{apply_dark_scrollbars, control, fill_rect, read_text, set_text, wide};
use std::path::{Path, PathBuf};
use std::ptr::null;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, EM_SETMARGINS, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetCapture, ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const UI_FILE: &str = "zenith.ui.zen";
pub const CANVAS_WIDTH: f32 = 1280.0;
pub const CANVAS_HEIGHT: f32 = 720.0;
pub const CANVAS_MESSAGE: u32 = WM_APP + 18;

pub const SCREEN_PRESETS: [(&str, f32, f32); 4] = [
    ("1280×720 (HD)", 1280.0, 720.0),
    ("1920×1080 (FHD)", 1920.0, 1080.0),
    ("800×600 (4:3)", 800.0, 600.0),
    ("390×844 (Mobile)", 390.0, 844.0),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAnchor {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
    Stretch,
    TopStretch,
    BottomStretch,
}

impl UiAnchor {
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
        Self::Center,
        Self::Stretch,
        Self::TopStretch,
        Self::BottomStretch,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top_left",
            Self::TopRight => "top_right",
            Self::BottomLeft => "bottom_left",
            Self::BottomRight => "bottom_right",
            Self::Center => "center",
            Self::Stretch => "stretch",
            Self::TopStretch => "top_stretch",
            Self::BottomStretch => "bottom_stretch",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top-Left",
            Self::TopRight => "Top-Right",
            Self::BottomLeft => "Bottom-Left",
            Self::BottomRight => "Bottom-Right",
            Self::Center => "Center",
            Self::Stretch => "Stretch",
            Self::TopStretch => "Top-Stretch",
            Self::BottomStretch => "Bottom-Stretch",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.as_str() == s)
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&a| a == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiLayoutMode {
    Free,
    Column,
    Row,
    Stack,
}

impl UiLayoutMode {
    pub const ALL: [Self; 4] = [Self::Free, Self::Column, Self::Row, Self::Stack];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Column => "column",
            Self::Row => "row",
            Self::Stack => "stack",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Free => "Free",
            Self::Column => "Column",
            Self::Row => "Row",
            Self::Stack => "Stack",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.as_str() == s)
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&m| m == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiKind {
    Panel,
    Label,
    Button,
    Image,
}

impl UiKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::Label => "label",
            Self::Button => "button",
            Self::Image => "image",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Panel => "Panel",
            Self::Label => "Label",
            Self::Button => "Button",
            Self::Image => "Image",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "panel" => Some(Self::Panel),
            "label" => Some(Self::Label),
            "button" => Some(Self::Button),
            "image" => Some(Self::Image),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiElement {
    pub id: String,
    pub kind: UiKind,
    pub name: String,
    pub parent_id: String,
    pub anchor: UiAnchor,
    pub layout: UiLayoutMode,
    pub padding: f32,
    pub spacing: f32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub text: String,
    pub color: String,
    pub border_color: String,
    pub image_path: String,
    pub on_click: String,
    pub visible: bool,
}

impl UiElement {
    pub fn new(kind: UiKind, index: usize) -> Self {
        let (name, text, w, h, color, border) = match kind {
            UiKind::Panel => (format!("Panel {index}"), String::new(), 320., 180., "#2E221A", "#C89B54"),
            UiKind::Label => (format!("Label {index}"), "Label text".into(), 180., 36., "#F5ECE3", "#000000"),
            UiKind::Button => (format!("Button {index}"), "Click me".into(), 160., 44., "#824C17", "#FFDC9B"),
            UiKind::Image => (format!("Image {index}"), String::new(), 180., 180., "#3A4E5E", "#78C8F2"),
        };
        let id = format!("{}_{}", kind.as_str(), index);
        Self {
            id,
            kind,
            name,
            parent_id: String::new(),
            anchor: UiAnchor::TopLeft,
            layout: UiLayoutMode::Free,
            padding: 16.0,
            spacing: 10.0,
            x: 80.0 + ((index as f32 - 1.0) % 5.0) * 32.0,
            y: 80.0 + ((index as f32 - 1.0) % 5.0) * 32.0,
            width: w,
            height: h,
            text,
            color: color.into(),
            border_color: border.into(),
            image_path: String::new(),
            on_click: String::new(),
            visible: true,
        }
    }
}

#[derive(Clone, Copy)]
struct DragOp {
    index: usize,
    mode: u8, // 0 = move, 1..=4 = corners/edges (1=BR, 2=R, 3=B)
    start_x: f32,
    start_y: f32,
    orig_rect: [f32; 4],
}

thread_local! {
    static UI_DRAG: std::cell::Cell<Option<DragOp>> = const { std::cell::Cell::new(None) };
    static UI_CANVAS_RECT: std::cell::Cell<[f32; 4]> = const { std::cell::Cell::new([0., 0., 1., 1.]) };
    static UI_SNAPSHOT: std::cell::RefCell<Vec<UiElement>> = const { std::cell::RefCell::new(Vec::new()) };
    static UI_SELECTED: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    static UI_SCREEN_SIZE: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((CANVAS_WIDTH, CANVAS_HEIGHT)) };
    static UI_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

pub struct UiPanel {
    title: HWND,
    summary: HWND,
    list: HWND,
    canvas: HWND,
    caption: HWND,
    inspector_title: HWND,
    palette_buttons: [HWND; 8],
    labels: [HWND; 13],
    fields: [HWND; 9],
    visible_btn: HWND,
    anchor_btn: HWND,
    layout_btn: HWND,
    parent_btn: HWND,
    connect_btn: HWND,
    apply_btn: HWND,
    screen_btn: HWND,
    save_btn: HWND,
    source_btn: HWND,
    screen_preset: usize,
    elements: Vec<UiElement>,
    undo: Vec<Vec<UiElement>>,
    redo: Vec<Vec<UiElement>>,
    selected: Option<usize>,
    dirty: bool,
    loaded_root: Option<PathBuf>,
    status: String,
}

impl UiPanel {
    pub unsafe fn new(window: HWND, font: HFONT) -> Self {
        let title = control(window, "STATIC", "2D & UI Hierarchy", 0x4000, ids::UI_TITLE);
        let summary = control(window, "STATIC", "1280 × 720 Canvas", 0x4000, ids::UI_SUMMARY);
        let list = control(
            window,
            "LISTBOX",
            "",
            WS_VSCROLL | WS_TABSTOP | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32,
            ids::UI_LIST,
        );
        SendMessageW(list, LB_SETITEMHEIGHT, 0, 23);
        apply_dark_scrollbars(list);

        let palette_buttons = [
            (ids::UI_ADD_PANEL, "+ Panel"),
            (ids::UI_ADD_LABEL, "+ Label"),
            (ids::UI_ADD_BUTTON, "+ Button"),
            (ids::UI_ADD_IMAGE, "+ Image"),
            (ids::UI_DUPLICATE, "Duplicate"),
            (ids::UI_DELETE, "Delete"),
            (ids::UI_UNDO, "Undo"),
            (ids::UI_REDO, "Redo"),
        ].map(|(id, label)| control(window, "BUTTON", label, WS_TABSTOP | BS_OWNERDRAW as u32, id));

        let caption = control(window, "STATIC", "UI Canvas (1280 × 720)", 0x4000, ids::UI_CAPTION);
        let canvas = control(window, "STATIC", "", WS_TABSTOP | 0x000d /* SS_OWNERDRAW */ | 0x0100 /* SS_NOTIFY */, ids::UI_CANVAS);
        SetWindowSubclass(canvas, Some(canvas_proc), 1, 0);

        let inspector_title = control(window, "STATIC", "UI Inspector", 0, ids::UI_INSPECTOR);
        let label_names = ["Name", "X", "Y", "Width", "Height", "Text", "Color", "Image", "Visible", "Anchor", "Layout", "Parent", "On Click"];
        let labels = label_names.map(|l| control(window, "STATIC", l, 0x4000, 0));
        let fields = std::array::from_fn(|i| {
            let f = control(window, "EDIT", "", WS_TABSTOP | ES_AUTOHSCROLL as u32, ids::UI_FIELD_START + i);
            SendMessageW(f, EM_SETMARGINS, 3, 5 | (5 << 16));
            f
        });
        let visible_btn = control(window, "BUTTON", "Visible", WS_TABSTOP | BS_OWNERDRAW as u32, ids::UI_TOGGLE_VISIBLE);
        let anchor_btn = control(window, "BUTTON", "Top-Left", WS_TABSTOP | BS_OWNERDRAW as u32, ids::UI_ANCHOR);
        let layout_btn = control(window, "BUTTON", "Free", WS_TABSTOP | BS_OWNERDRAW as u32, ids::UI_LAYOUT_MODE);
        let parent_btn = control(window, "BUTTON", "Canvas", WS_TABSTOP | BS_OWNERDRAW as u32, ids::UI_PARENT);
        let connect_btn = control(window, "BUTTON", "Connect Click", WS_TABSTOP | BS_OWNERDRAW as u32, ids::UI_CONNECT_CLICK);
        let apply_btn = control(window, "BUTTON", "Apply", WS_TABSTOP | BS_OWNERDRAW as u32, ids::UI_APPLY_FIELD);
        let screen_btn = control(window, "BUTTON", SCREEN_PRESETS[0].0, WS_TABSTOP | BS_OWNERDRAW as u32, ids::UI_SCREEN_PRESET);
        let save_btn = control(window, "BUTTON", "Save UI", WS_TABSTOP | BS_OWNERDRAW as u32, ids::UI_SAVE);
        let source_btn = control(window, "BUTTON", "Source", WS_TABSTOP | BS_OWNERDRAW as u32, ids::UI_SOURCE);

        let panel_obj = Self {
            title,
            summary,
            list,
            canvas,
            caption,
            inspector_title,
            palette_buttons,
            labels,
            fields,
            visible_btn,
            anchor_btn,
            layout_btn,
            parent_btn,
            connect_btn,
            apply_btn,
            screen_btn,
            save_btn,
            source_btn,
            screen_preset: 0,
            elements: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            selected: None,
            dirty: false,
            loaded_root: None,
            status: "Ready".into(),
        };
        for ctrl in panel_obj.controls() {
            SendMessageW(ctrl, WM_SETFONT, font as usize, 0);
        }
        panel_obj
    }

    pub fn controls(&self) -> impl Iterator<Item = HWND> + '_ {
        [
            self.title,
            self.summary,
            self.list,
            self.canvas,
            self.caption,
            self.inspector_title,
            self.visible_btn,
            self.anchor_btn,
            self.layout_btn,
            self.parent_btn,
            self.connect_btn,
            self.apply_btn,
            self.screen_btn,
            self.save_btn,
            self.source_btn,
        ]
        .into_iter()
        .chain(self.palette_buttons)
        .chain(self.labels)
        .chain(self.fields)
    }

    pub fn hide(&self) {
        for child in self.controls() {
            unsafe { ShowWindow(child, SW_HIDE); }
        }
    }

    pub fn place_workspace(&mut self, hierarchy: RECT, canvas_area: RECT, inspector: RECT) {
        let place = |ctrl, r: RECT| unsafe {
            MoveWindow(ctrl, r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1), 1);
            ShowWindow(ctrl, SW_SHOWNA);
        };
        let band = |r: RECT, top, bottom| RECT { top: r.top + top, bottom: r.top + bottom, ..r };
        place(self.title, band(hierarchy, 0, 23));
        place(self.summary, band(hierarchy, 24, 45));

        let gap = 4;
        let hw = ((hierarchy.right - hierarchy.left - gap) / 2).max(1);
        for (i, btn) in self.palette_buttons.iter().enumerate() {
            let row = (i / 2) as i32;
            let col = (i % 2) as i32;
            let x = hierarchy.left + col * (hw + gap);
            let right = if col == 1 { hierarchy.right } else { x + hw };
            place(*btn, band(RECT { left: x, right, ..hierarchy }, 52 + row * 27, 75 + row * 27));
        }
        place(self.list, RECT { top: hierarchy.top + 166, ..hierarchy });

        place(self.caption, band(RECT { right: canvas_area.right - 294, ..canvas_area }, 0, 23));
        place(self.screen_btn, band(RECT { left: canvas_area.right - 288, right: canvas_area.right - 160, ..canvas_area }, 0, 23));
        place(self.save_btn, band(RECT { left: canvas_area.right - 154, right: canvas_area.right - 80, ..canvas_area }, 0, 23));
        place(self.source_btn, band(RECT { left: canvas_area.right - 76, right: canvas_area.right, ..canvas_area }, 0, 23));
        place(self.canvas, RECT { top: canvas_area.top + 28, ..canvas_area });

        place(self.inspector_title, band(inspector, 0, 23));
        let lw = ((inspector.right - inspector.left) * 32 / 100).clamp(62, 96);
        let fw = (inspector.right - inspector.left - lw - 6).max(40);
        for i in 0..8 {
            let y = inspector.top + 32 + i as i32 * 28;
            place(self.labels[i], RECT { left: inspector.left, top: y + 3, right: inspector.left + lw, bottom: y + 23 });
            place(self.fields[i], RECT { left: inspector.left + lw + 6, top: y, right: inspector.left + lw + 6 + fw, bottom: y + 22 });
        }
        let vy = inspector.top + 32 + 8 * 28;
        place(self.labels[8], RECT { left: inspector.left, top: vy + 3, right: inspector.left + lw, bottom: vy + 23 });
        place(self.visible_btn, RECT { left: inspector.left + lw + 6, top: vy, right: inspector.left + lw + 6 + fw, bottom: vy + 23 });
        let ay = vy + 28;
        place(self.labels[9], RECT { left: inspector.left, top: ay + 3, right: inspector.left + lw, bottom: ay + 23 });
        place(self.anchor_btn, RECT { left: inspector.left + lw + 6, top: ay, right: inspector.left + lw + 6 + fw, bottom: ay + 23 });
        let ly = ay + 28;
        place(self.labels[10], RECT { left: inspector.left, top: ly + 3, right: inspector.left + lw, bottom: ly + 23 });
        place(self.layout_btn, RECT { left: inspector.left + lw + 6, top: ly, right: inspector.left + lw + 6 + fw, bottom: ly + 23 });
        let py = ly + 28;
        place(self.labels[11], RECT { left: inspector.left, top: py + 3, right: inspector.left + lw, bottom: py + 23 });
        place(self.parent_btn, RECT { left: inspector.left + lw + 6, top: py, right: inspector.left + lw + 6 + fw, bottom: py + 23 });
        let cy = py + 28;
        place(self.labels[12], RECT { left: inspector.left, top: cy + 3, right: inspector.left + lw, bottom: cy + 23 });
        place(self.fields[8], RECT { left: inspector.left + lw + 6, top: cy, right: inspector.left + lw + 6 + fw, bottom: cy + 22 });
        let half_w = ((inspector.right - inspector.left - 6) / 2).max(60);
        place(self.connect_btn, RECT { left: inspector.left, top: cy + 30, right: inspector.left + half_w, bottom: cy + 56 });
        place(self.apply_btn, RECT { left: inspector.left + half_w + 6, top: cy + 30, right: inspector.right, bottom: cy + 56 });
    }

    pub fn ensure_loaded(&mut self, root: &Path) {
        if self.loaded_root.as_deref() == Some(root) {
            return;
        }
        self.loaded_root = Some(root.to_path_buf());
        let file = root.join(UI_FILE);
        if file.is_file() {
            if let Ok(elements) = load_ui_file(&file) {
                self.elements = elements;
                self.selected = (!self.elements.is_empty()).then_some(0);
                self.undo.clear();
                self.redo.clear();
                self.dirty = false;
                self.status = format!("Loaded {} elements.", self.elements.len());
                self.refresh();
                return;
            }
        }
        self.elements.clear();
        self.selected = None;
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
        self.status = "Empty canvas. Add panels, labels, buttons, or images.".into();
        self.refresh();
    }

    pub fn reset(&mut self) {
        self.loaded_root = None;
        self.elements.clear();
        self.selected = None;
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
    }

    pub fn action(&mut self, id: usize, root: &Path) -> crate::cli::Result<()> {
        match id {
            ids::UI_ADD_PANEL => self.add_element(UiKind::Panel),
            ids::UI_ADD_LABEL => self.add_element(UiKind::Label),
            ids::UI_ADD_BUTTON => self.add_element(UiKind::Button),
            ids::UI_ADD_IMAGE => self.add_element(UiKind::Image),
            ids::UI_DUPLICATE => self.duplicate_selected(),
            ids::UI_DELETE => self.delete_selected(),
            ids::UI_UNDO => self.undo(),
            ids::UI_REDO => self.redo(),
            ids::UI_TOGGLE_VISIBLE => self.toggle_visible(),
            ids::UI_ANCHOR => self.cycle_anchor(),
            ids::UI_LAYOUT_MODE => self.cycle_layout_mode(),
            ids::UI_PARENT => self.cycle_parent(),
            ids::UI_SCREEN_PRESET => self.cycle_screen_preset(),
            ids::UI_APPLY_FIELD => self.apply_inspector(),
            ids::UI_SAVE => self.save(root)?,
            _ => {}
        }
        Ok(())
    }

    pub fn add_element(&mut self, kind: UiKind) {
        self.push_undo();
        let next_idx = self.elements.len() + 1;
        let mut el = UiElement::new(kind, next_idx);
        let mut suffix = next_idx;
        while self.elements.iter().any(|e| e.id == el.id) {
            suffix += 1;
            el.id = format!("{}_{}", kind.as_str(), suffix);
        }
        self.elements.push(el);
        self.selected = Some(self.elements.len() - 1);
        self.dirty = true;
        self.status = format!("Added {}.", kind.label());
        self.refresh();
    }

    pub fn duplicate_selected(&mut self) {
        let Some(idx) = self.selected.filter(|&i| i < self.elements.len()) else { return; };
        self.push_undo();
        let mut copy = self.elements[idx].clone();
        copy.name = format!("{} Copy", copy.name);
        copy.x += 20.0;
        copy.y += 20.0;
        let mut n = 2usize;
        let base_id = copy.id.clone();
        while self.elements.iter().any(|e| e.id == copy.id) {
            copy.id = format!("{base_id}_{n}");
            n += 1;
        }
        self.elements.push(copy);
        self.selected = Some(self.elements.len() - 1);
        self.dirty = true;
        self.refresh();
    }

    pub fn delete_selected(&mut self) {
        let Some(idx) = self.selected.filter(|&i| i < self.elements.len()) else { return; };
        self.push_undo();
        self.elements.remove(idx);
        self.selected = if self.elements.is_empty() { None } else { Some(idx.min(self.elements.len() - 1)) };
        self.dirty = true;
        self.refresh();
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            self.redo.push(self.elements.clone());
            self.elements = prev;
            if self.selected.is_some_and(|i| i >= self.elements.len()) {
                self.selected = (!self.elements.is_empty()).then_some(0);
            }
            self.dirty = !self.undo.is_empty();
            self.refresh();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(self.elements.clone());
            self.elements = next;
            if self.selected.is_some_and(|i| i >= self.elements.len()) {
                self.selected = (!self.elements.is_empty()).then_some(0);
            }
            self.dirty = true;
            self.refresh();
        }
    }

    pub fn toggle_visible(&mut self) {
        let Some(idx) = self.selected.filter(|&i| i < self.elements.len()) else { return; };
        self.push_undo();
        self.elements[idx].visible = !self.elements[idx].visible;
        self.dirty = true;
        self.refresh();
    }

    pub fn cycle_anchor(&mut self) {
        let Some(idx) = self.selected.filter(|&i| i < self.elements.len()) else { return; };
        self.push_undo();
        self.elements[idx].anchor = self.elements[idx].anchor.next();
        self.dirty = true;
        self.refresh();
    }

    pub fn cycle_layout_mode(&mut self) {
        let Some(idx) = self.selected.filter(|&i| i < self.elements.len()) else { return; };
        self.push_undo();
        self.elements[idx].layout = self.elements[idx].layout.next();
        self.dirty = true;
        self.refresh();
    }

    pub fn cycle_parent(&mut self) {
        let Some(idx) = self.selected.filter(|&i| i < self.elements.len()) else { return; };
        let cur_id = self.elements[idx].id.clone();
        let mut candidates = vec![String::new()];
        for el in &self.elements {
            if el.kind == UiKind::Panel && el.id != cur_id {
                candidates.push(el.id.clone());
            }
        }
        let pos = candidates.iter().position(|p| p == &self.elements[idx].parent_id).unwrap_or(0);
        let next_parent = candidates[(pos + 1) % candidates.len()].clone();
        self.push_undo();
        self.elements[idx].parent_id = next_parent;
        self.dirty = true;
        self.refresh();
    }

    pub fn cycle_screen_preset(&mut self) {
        self.screen_preset = (self.screen_preset + 1) % SCREEN_PRESETS.len();
        self.refresh();
    }

    pub fn apply_inspector(&mut self) {
        let Some(idx) = self.selected.filter(|&i| i < self.elements.len()) else { return; };
        let name = read_text(self.fields[0]).trim().to_owned();
        let x = read_text(self.fields[1]).trim().parse::<f32>().ok().filter(|v| v.is_finite());
        let y = read_text(self.fields[2]).trim().parse::<f32>().ok().filter(|v| v.is_finite());
        let w = read_text(self.fields[3]).trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 4.0);
        let h = read_text(self.fields[4]).trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 4.0);
        let text = read_text(self.fields[5]);
        let color = read_text(self.fields[6]).trim().to_owned();
        let img = read_text(self.fields[7]).trim().replace('\\', "/");
        let on_click = sanitize_callback_name(read_text(self.fields[8]).trim());
        if name.is_empty() || x.is_none() || y.is_none() || w.is_none() || h.is_none() {
            return;
        }
        self.push_undo();
        let el = &mut self.elements[idx];
        el.name = name;
        el.x = x.unwrap();
        el.y = y.unwrap();
        el.width = w.unwrap();
        el.height = h.unwrap();
        el.text = text;
        if color.starts_with('#') && color.len() == 7 {
            el.color = color;
        }
        el.image_path = img;
        el.on_click = on_click;
        self.dirty = true;
        self.refresh();
    }

    pub fn connect_click(&mut self, root: &Path, entry: Option<&Path>) -> crate::cli::Result<Option<(PathBuf, usize)>> {
        let Some(idx) = self.selected.filter(|&i| i < self.elements.len()) else {
            return Ok(None);
        };
        let typed = sanitize_callback_name(read_text(self.fields[8]).trim());
        let callback = if !typed.is_empty() {
            typed
        } else if !self.elements[idx].on_click.is_empty() {
            sanitize_callback_name(&self.elements[idx].on_click)
        } else {
            default_click_callback(&self.elements[idx])
        };
        if self.elements[idx].on_click != callback {
            self.push_undo();
            self.elements[idx].on_click = callback.clone();
            self.dirty = true;
        }
        self.save(root)?;
        let target = resolve_callback_target(root, entry);
        let line = ensure_zenith_callback(&target, &callback)?;
        self.status = format!("Connected {} -> {}()", self.elements[idx].name, callback);
        Ok(Some((target, line)))
    }

    pub fn save(&mut self, root: &Path) -> crate::cli::Result<()> {
        save_ui_file(&root.join(UI_FILE), &self.elements)?;
        self.dirty = false;
        self.status = format!("Saved {}", UI_FILE);
        self.refresh();
        Ok(())
    }

    fn push_undo(&mut self) {
        self.redo.clear();
        if self.undo.len() >= 128 {
            self.undo.remove(0);
        }
        self.undo.push(self.elements.clone());
    }

    pub fn select_list(&mut self) {
        let idx = unsafe { SendMessageW(self.list, LB_GETCURSEL, 0, 0) } as isize;
        if idx >= 0 && (idx as usize) < self.elements.len() {
            self.selected = Some(idx as usize);
            self.sync_inspector();
            self.sync_canvas_cache();
            unsafe { InvalidateRect(self.canvas, null(), 0); }
        }
    }

    pub fn handle_canvas_message(&mut self, w: WPARAM, l: LPARAM) {
        if w == 0 {
            let sel = if l >= 0 && (l as usize) < self.elements.len() { Some(l as usize) } else { None };
            self.selected = sel;
            self.refresh();
        } else if w == 1 {
            // Drag finished: commit updated rect from UI_SNAPSHOT
            self.push_undo();
            UI_SNAPSHOT.with(|snap| {
                let s = snap.borrow();
                for (dst, src) in self.elements.iter_mut().zip(s.iter()) {
                    dst.x = src.x;
                    dst.y = src.y;
                    dst.width = src.width;
                    dst.height = src.height;
                }
            });
            self.dirty = true;
            self.refresh();
        }
    }

    fn sync_canvas_cache(&self) {
        let (_, sw, sh) = SCREEN_PRESETS[self.screen_preset];
        UI_SCREEN_SIZE.with(|s| s.set((sw, sh)));
        UI_ROOT.with(|r| *r.borrow_mut() = self.loaded_root.clone());
        UI_SNAPSHOT.with(|snap| {
            *snap.borrow_mut() = self.elements.clone();
        });
        UI_SELECTED.with(|s| s.set(self.selected));
    }

    fn sync_inspector(&self) {
        let el = self.selected.and_then(|i| self.elements.get(i));
        let enabled = el.is_some();
        for f in self.fields {
            unsafe { EnableWindow(f, i32::from(enabled)); }
        }
        unsafe {
            EnableWindow(self.visible_btn, i32::from(enabled));
            EnableWindow(self.anchor_btn, i32::from(enabled));
            EnableWindow(self.layout_btn, i32::from(enabled && el.is_some_and(|e| e.kind == UiKind::Panel)));
            EnableWindow(self.parent_btn, i32::from(enabled));
            EnableWindow(self.connect_btn, i32::from(enabled));
            EnableWindow(self.apply_btn, i32::from(enabled));
            EnableWindow(self.palette_buttons[4], i32::from(enabled));
            EnableWindow(self.palette_buttons[5], i32::from(enabled));
            EnableWindow(self.palette_buttons[6], i32::from(!self.undo.is_empty()));
            EnableWindow(self.palette_buttons[7], i32::from(!self.redo.is_empty()));
        }
        if let Some(el) = el {
            set_text(self.fields[0], &el.name);
            set_text(self.fields[1], format!("{:.0}", el.x));
            set_text(self.fields[2], format!("{:.0}", el.y));
            set_text(self.fields[3], format!("{:.0}", el.width));
            set_text(self.fields[4], format!("{:.0}", el.height));
            set_text(self.fields[5], &el.text);
            set_text(self.fields[6], &el.color);
            set_text(self.fields[7], &el.image_path);
            set_text(self.fields[8], &el.on_click);
            set_text(self.visible_btn, if el.visible { "Visible" } else { "Hidden" });
            set_text(self.anchor_btn, el.anchor.label());
            set_text(self.layout_btn, el.layout.label());
            let parent_label = if el.parent_id.is_empty() {
                "Canvas"
            } else {
                self.elements.iter().find(|p| p.id == el.parent_id).map_or(el.parent_id.as_str(), |p| p.name.as_str())
            };
            set_text(self.parent_btn, parent_label);
        } else {
            for f in self.fields {
                set_text(f, "");
            }
            set_text(self.visible_btn, "Visible");
            set_text(self.anchor_btn, "Top-Left");
            set_text(self.layout_btn, "Free");
            set_text(self.parent_btn, "Canvas");
        }
    }

    pub fn refresh(&mut self) {
        let (preset_label, sw, sh) = SCREEN_PRESETS[self.screen_preset];
        set_text(self.screen_btn, preset_label);
        set_text(self.caption, format!("UI Canvas ({:.0} × {:.0})", sw, sh));
        let sum = format!("{:.0} × {:.0}  ·  {} items{}", sw, sh, self.elements.len(), if self.dirty { " *" } else { "" });
        if read_text(self.summary) != sum {
            set_text(self.summary, sum);
        }
        unsafe {
            SendMessageW(self.list, WM_SETREDRAW, 0, 0);
            SendMessageW(self.list, LB_RESETCONTENT, 0, 0);
            for el in &self.elements {
                SendMessageW(self.list, LB_ADDSTRING, 0, wide(&el.name).as_ptr() as isize);
            }
            SendMessageW(self.list, LB_SETCURSEL, self.selected.unwrap_or(usize::MAX), 0);
            SendMessageW(self.list, WM_SETREDRAW, 1, 0);
            InvalidateRect(self.list, null(), 1);
        }
        self.sync_inspector();
        self.sync_canvas_cache();
        unsafe { InvalidateRect(self.canvas, null(), 0); }
    }

    pub unsafe fn draw_row(&self, item: &DRAWITEMSTRUCT, font: HFONT, small_font: HFONT) {
        let selected = item.itemState & ODS_SELECTED != 0;
        fill_rect(item.hDC, &item.rcItem, if selected { accent_soft() } else { bg() });
        let Some(el) = self.elements.get(item.itemID as usize) else { return; };
        let mut label = item.rcItem;
        label.left += if el.parent_id.is_empty() { 10 } else { 22 };
        label.right -= 96;
        let prev = SelectObject(item.hDC, font);
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(item.hDC, if selected { accent() } else { ink() });
        let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX;
        DrawTextW(item.hDC, wide(&el.name).as_ptr(), -1, &mut label, flags);
        let mut kind = item.rcItem;
        kind.left = label.right + 2;
        kind.right -= 8;
        SelectObject(item.hDC, small_font);
        SetTextColor(item.hDC, muted());
        let badge = if el.layout != UiLayoutMode::Free {
            format!("{}·{}", el.kind.label(), el.layout.label())
        } else {
            el.kind.label().to_owned()
        };
        DrawTextW(item.hDC, wide(&badge).as_ptr(), -1, &mut kind, flags);
        if item.itemState & ODS_FOCUS != 0 {
            DrawFocusRect(item.hDC, &item.rcItem);
        }
        SelectObject(item.hDC, prev);
    }

    pub unsafe fn draw_canvas(&self, item: &DRAWITEMSTRUCT, font: HFONT, small_font: HFONT) {
        let r = item.rcItem;
        fill_rect(item.hDC, &r, panel());
        let (screen_w, screen_h) = UI_SCREEN_SIZE.with(|s| s.get());
        let cw = (r.right - r.left - 24).max(1) as f32;
        let ch = (r.bottom - r.top - 24).max(1) as f32;
        let scale = (cw / screen_w).min(ch / screen_h).max(0.05);
        let draw_w = screen_w * scale;
        let draw_h = screen_h * scale;
        let ox = r.left as f32 + (r.right - r.left) as f32 * 0.5 - draw_w * 0.5;
        let oy = r.top as f32 + (r.bottom - r.top) as f32 * 0.5 - draw_h * 0.5;
        UI_CANVAS_RECT.with(|c| c.set([ox, oy, scale, 0.]));

        let stage = RECT {
            left: ox as i32,
            top: oy as i32,
            right: (ox + draw_w) as i32,
            bottom: (oy + draw_h) as i32,
        };
        fill_rect(item.hDC, &stage, 0x1a1410);
        let border_pen = CreatePen(PS_SOLID as i32, 1, edge_bright());
        let old_pen = SelectObject(item.hDC, border_pen);
        let old_brush = SelectObject(item.hDC, GetStockObject(NULL_BRUSH));
        Rectangle(item.hDC, stage.left, stage.top, stage.right, stage.bottom);

        let elements = UI_SNAPSHOT.with(|s| s.borrow().clone());
        let resolved = resolve_layout(&elements, screen_w, screen_h);
        let selected = UI_SELECTED.with(|s| s.get());
        SetBkMode(item.hDC, TRANSPARENT as i32);

        for (i, (el, rect)) in elements.iter().zip(resolved.iter()).enumerate() {
            if !el.visible { continue; }
            let er = RECT {
                left: (ox + rect[0] * scale) as i32,
                top: (oy + rect[1] * scale) as i32,
                right: (ox + (rect[0] + rect[2]) * scale) as i32,
                bottom: (oy + (rect[1] + rect[3]) * scale) as i32,
            };
            let color = parse_hex_colorref(&el.color).unwrap_or(0x30221a);
            let bcolor = parse_hex_colorref(&el.border_color).unwrap_or(edge());
            match el.kind {
                UiKind::Panel | UiKind::Button | UiKind::Image => {
                    fill_rect(item.hDC, &er, color);
                    let p = CreatePen(PS_SOLID as i32, 1, bcolor);
                    SelectObject(item.hDC, p);
                    Rectangle(item.hDC, er.left, er.top, er.right, er.bottom);
                    SelectObject(item.hDC, border_pen);
                    DeleteObject(p);
                    if el.kind == UiKind::Button && !el.text.is_empty() {
                        SelectObject(item.hDC, font);
                        SetTextColor(item.hDC, ink());
                        let mut tr = er;
                        DrawTextW(item.hDC, wide(&el.text).as_ptr(), -1, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                    } else if el.kind == UiKind::Image {
                        let drawn_img = if !el.image_path.is_empty() {
                            UI_ROOT.with(|r| {
                                r.borrow().as_ref().is_some_and(|root| draw_gdiplus_image(item.hDC, &root.join(&el.image_path), &er))
                            })
                        } else {
                            false
                        };
                        if !drawn_img {
                            SelectObject(item.hDC, small_font);
                            SetTextColor(item.hDC, ink());
                            let caption = if el.image_path.is_empty() { "Image" } else { el.image_path.as_str() };
                            let mut tr = er;
                            DrawTextW(item.hDC, wide(caption).as_ptr(), -1, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
                        }
                    }
                }
                UiKind::Label => {
                    SelectObject(item.hDC, font);
                    SetTextColor(item.hDC, color);
                    let mut tr = er;
                    DrawTextW(item.hDC, wide(&el.text).as_ptr(), -1, &mut tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                }
            }
            if Some(i) == selected {
                let sel_pen = CreatePen(PS_SOLID as i32, 2, accent());
                SelectObject(item.hDC, sel_pen);
                Rectangle(item.hDC, er.left, er.top, er.right, er.bottom);
                for (hx, hy) in [(er.right, er.bottom), (er.right, (er.top + er.bottom) / 2), ((er.left + er.right) / 2, er.bottom)] {
                    let hr = RECT { left: hx - 4, top: hy - 4, right: hx + 5, bottom: hy + 5 };
                    fill_rect(item.hDC, &hr, accent());
                }
                SelectObject(item.hDC, border_pen);
                DeleteObject(sel_pen);
            }
        }
        SelectObject(item.hDC, old_brush);
        SelectObject(item.hDC, old_pen);
        DeleteObject(border_pen);
    }
}

pub fn resolve_layout(elements: &[UiElement], screen_w: f32, screen_h: f32) -> Vec<[f32; 4]> {
    let mut design_rects: Vec<[f32; 4]> = elements.iter().map(|e| [e.x, e.y, e.width, e.height]).collect();
    let mut resolved = design_rects.clone();
    let id_index: std::collections::HashMap<&str, usize> = elements
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();

    // Resolve hierarchical containers and anchors across up to 8 nesting levels.
    for _pass in 0..8 {
        for (i, el) in elements.iter().enumerate() {
            if el.parent_id.is_empty() {
                design_rects[i] = [el.x, el.y, el.width, el.height];
                resolved[i] = resolve_anchored_rect(el, screen_w, screen_h, CANVAS_WIDTH, CANVAS_HEIGHT);
            } else if let Some(&pi) = id_index.get(el.parent_id.as_str()) {
                let pr = resolved[pi];
                let dpr = design_rects[pi];
                design_rects[i] = [dpr[0] + el.x, dpr[1] + el.y, el.width, el.height];
                let parent = &elements[pi];
                if parent.layout == UiLayoutMode::Free {
                    let local = resolve_anchored_rect(el, pr[2], pr[3], dpr[2], dpr[3]);
                    resolved[i] = [pr[0] + local[0], pr[1] + local[1], local[2], local[3]];
                } else if parent.layout == UiLayoutMode::Stack {
                    let pad = parent.padding.max(0.0);
                    let iw = (pr[2] - pad * 2.0).max(16.0);
                    let ih = (pr[3] - pad * 2.0).max(16.0);
                    let diw = (dpr[2] - pad * 2.0).max(16.0);
                    let dih = (dpr[3] - pad * 2.0).max(16.0);
                    let local = resolve_anchored_rect(el, iw, ih, diw, dih);
                    resolved[i] = [pr[0] + pad + local[0], pr[1] + pad + local[1], local[2], local[3]];
                }
            }
        }
        // Apply Column / Row flow layout for container panels.
        for (pi, parent) in elements.iter().enumerate() {
            if parent.layout != UiLayoutMode::Column && parent.layout != UiLayoutMode::Row {
                continue;
            }
            let pr = resolved[pi];
            let pad = parent.padding.max(0.0);
            let spacing = parent.spacing.max(0.0);
            let inner_w = (pr[2] - pad * 2.0).max(16.0);
            let inner_h = (pr[3] - pad * 2.0).max(16.0);
            let mut cursor = 0.0f32;
            for (ci, child) in elements.iter().enumerate() {
                if child.parent_id != parent.id || !child.visible {
                    continue;
                }
                if parent.layout == UiLayoutMode::Column {
                    let w = match child.anchor {
                        UiAnchor::Stretch | UiAnchor::TopStretch | UiAnchor::BottomStretch => inner_w,
                        _ => child.width.min(inner_w),
                    };
                    let x = match child.anchor {
                        UiAnchor::Center => pr[0] + pad + (inner_w - w) * 0.5,
                        UiAnchor::TopRight | UiAnchor::BottomRight => pr[0] + pad + inner_w - w,
                        _ => pr[0] + pad,
                    };
                    let y = pr[1] + pad + cursor;
                    resolved[ci] = [x, y, w, child.height];
                    cursor += child.height + spacing;
                } else {
                    let h = match child.anchor {
                        UiAnchor::Stretch => inner_h,
                        _ => child.height.min(inner_h),
                    };
                    let y = match child.anchor {
                        UiAnchor::Center => pr[1] + pad + (inner_h - h) * 0.5,
                        UiAnchor::BottomLeft | UiAnchor::BottomRight | UiAnchor::BottomStretch => pr[1] + pad + inner_h - h,
                        _ => pr[1] + pad,
                    };
                    let x = pr[0] + pad + cursor;
                    resolved[ci] = [x, y, child.width, h];
                    cursor += child.width + spacing;
                }
            }
        }
    }
    resolved
}

fn resolve_anchored_rect(el: &UiElement, pw: f32, ph: f32, dpw: f32, dph: f32) -> [f32; 4] {
    let left = el.x;
    let top = el.y;
    let right_margin = dpw - (el.x + el.width);
    let bottom_margin = dph - (el.y + el.height);
    let center_dx = (el.x + el.width * 0.5) - dpw * 0.5;
    let center_dy = (el.y + el.height * 0.5) - dph * 0.5;
    match el.anchor {
        UiAnchor::TopLeft => [left, top, el.width, el.height],
        UiAnchor::TopRight => [pw - right_margin - el.width, top, el.width, el.height],
        UiAnchor::BottomLeft => [left, ph - bottom_margin - el.height, el.width, el.height],
        UiAnchor::BottomRight => [pw - right_margin - el.width, ph - bottom_margin - el.height, el.width, el.height],
        UiAnchor::Center => [
            pw * 0.5 + center_dx - el.width * 0.5,
            ph * 0.5 + center_dy - el.height * 0.5,
            el.width,
            el.height,
        ],
        UiAnchor::Stretch => [
            left,
            top,
            (pw - left - right_margin).max(16.0),
            (ph - top - bottom_margin).max(16.0),
        ],
        UiAnchor::TopStretch => [left, top, (pw - left - right_margin).max(16.0), el.height],
        UiAnchor::BottomStretch => [
            left,
            ph - bottom_margin - el.height,
            (pw - left - right_margin).max(16.0),
            el.height,
        ],
    }
}

unsafe fn draw_gdiplus_image(hdc: HDC, path: &Path, rect: &RECT) -> bool {
    if !path.is_file() {
        return false;
    }
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryA};
    let lib = LoadLibraryA(b"gdiplus.dll\0".as_ptr());
    if lib.is_null() {
        return false;
    }
    #[repr(C)]
    struct StartupInput {
        version: u32,
        debug_cb: usize,
        suppress_bg: i32,
        suppress_ext: i32,
    }
    type FnStartup = unsafe extern "system" fn(*mut usize, *const StartupInput, usize) -> i32;
    type FnShutdown = unsafe extern "system" fn(usize);
    type FnFromHdc = unsafe extern "system" fn(HDC, *mut usize) -> i32;
    type FnDelGraphics = unsafe extern "system" fn(usize) -> i32;
    type FnLoadImg = unsafe extern "system" fn(*const u16, *mut usize) -> i32;
    type FnDisposeImg = unsafe extern "system" fn(usize) -> i32;
    type FnDrawRect = unsafe extern "system" fn(usize, usize, i32, i32, i32, i32) -> i32;

    let Some(p_start) = GetProcAddress(lib, b"GdiplusStartup\0".as_ptr()) else { return false; };
    let Some(p_stop) = GetProcAddress(lib, b"GdiplusShutdown\0".as_ptr()) else { return false; };
    let Some(p_gfx) = GetProcAddress(lib, b"GdipCreateFromHDC\0".as_ptr()) else { return false; };
    let Some(p_del_gfx) = GetProcAddress(lib, b"GdipDeleteGraphics\0".as_ptr()) else { return false; };
    let Some(p_load) = GetProcAddress(lib, b"GdipLoadImageFromFile\0".as_ptr()) else { return false; };
    let Some(p_disp) = GetProcAddress(lib, b"GdipDisposeImage\0".as_ptr()) else { return false; };
    let Some(p_draw) = GetProcAddress(lib, b"GdipDrawImageRectI\0".as_ptr()) else { return false; };

    let startup: FnStartup = std::mem::transmute(p_start);
    let shutdown: FnShutdown = std::mem::transmute(p_stop);
    let from_hdc: FnFromHdc = std::mem::transmute(p_gfx);
    let del_gfx: FnDelGraphics = std::mem::transmute(p_del_gfx);
    let load_img: FnLoadImg = std::mem::transmute(p_load);
    let dispose_img: FnDisposeImg = std::mem::transmute(p_disp);
    let draw_rect: FnDrawRect = std::mem::transmute(p_draw);

    let mut token = 0usize;
    let si = StartupInput { version: 1, debug_cb: 0, suppress_bg: 0, suppress_ext: 0 };
    if startup(&mut token, &si, 0) != 0 {
        return false;
    }
    let mut ok = false;
    let mut gfx = 0usize;
    let mut img = 0usize;
    let wpath = wide(path.to_string_lossy().as_ref());
    if from_hdc(hdc, &mut gfx) == 0 && load_img(wpath.as_ptr(), &mut img) == 0 && img != 0 {
        let w = (rect.right - rect.left).max(1);
        let h = (rect.bottom - rect.top).max(1);
        ok = draw_rect(gfx, img, rect.left, rect.top, w, h) == 0;
    }
    if img != 0 { dispose_img(img); }
    if gfx != 0 { del_gfx(gfx); }
    shutdown(token);
    ok
}

fn parse_hex_colorref(hex: &str) -> Option<u32> {
    let hex = hex.strip_prefix('#')?;
    if hex.len() != 6 { return None; }
    let r = u32::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u32::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u32::from_str_radix(&hex[4..6], 16).ok()?;
    Some((b << 16) | (g << 8) | r)
}

pub fn sanitize_callback_name(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_owned();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("on_{trimmed}")
    } else {
        trimmed
    }
}

pub fn default_click_callback(el: &UiElement) -> String {
    let base = sanitize_callback_name(&el.name);
    let stem = if base.is_empty() { sanitize_callback_name(&el.id) } else { base };
    let stem = if stem.is_empty() { "button".to_owned() } else { stem };
    format!("on_{stem}_click")
}

pub fn resolve_callback_target(root: &Path, entry: Option<&Path>) -> PathBuf {
    if let Some(p) = entry.filter(|p| p.is_file()) {
        return p.to_path_buf();
    }
    for rel in ["src/main.zen", "main.zen"] {
        let candidate = root.join(rel);
        if candidate.is_file() {
            return candidate;
        }
    }
    root.join("ui_callbacks.zen")
}

pub fn ensure_zenith_callback(path: &Path, callback_name: &str) -> std::io::Result<usize> {
    let existing = if path.is_file() {
        std::fs::read_to_string(path)?
    } else {
        String::new()
    };
    let sig = format!("Void {callback_name}(");
    if let Some(idx) = existing.lines().position(|l| l.contains(&sig)) {
        return Ok(idx + 1);
    }
    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    if !updated.is_empty() {
        updated.push('\n');
    }
    let line = updated.lines().count() + 1;
    updated.push_str(&format!("Void {callback_name}() {{\n    // Handle UI click\n}}\n"));
    crate::session::write_atomic(path, updated.as_bytes())?;
    Ok(line)
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn save_ui_file(path: &Path, elements: &[UiElement]) -> std::io::Result<()> {
    let mut out = String::from("// ZENITH_UI_CANVAS_V1\n");
    for (i, el) in elements.iter().enumerate() {
        out.push_str(&format!("Void uiElement{}() {{\n", i + 1));
        out.push_str(&format!("    String id = {};\n", quote(&el.id)));
        out.push_str(&format!("    String kind = {};\n", quote(el.kind.as_str())));
        out.push_str(&format!("    String name = {};\n", quote(&el.name)));
        if !el.parent_id.is_empty() {
            out.push_str(&format!("    String parentId = {};\n", quote(&el.parent_id)));
        }
        if el.anchor != UiAnchor::TopLeft {
            out.push_str(&format!("    String anchor = {};\n", quote(el.anchor.as_str())));
        }
        if el.layout != UiLayoutMode::Free {
            out.push_str(&format!("    String layout = {};\n", quote(el.layout.as_str())));
            out.push_str(&format!("    Float padding = {};\n", el.padding));
            out.push_str(&format!("    Float spacing = {};\n", el.spacing));
        }
        out.push_str(&format!("    Float x = {};\n", el.x));
        out.push_str(&format!("    Float y = {};\n", el.y));
        out.push_str(&format!("    Float width = {};\n", el.width));
        out.push_str(&format!("    Float height = {};\n", el.height));
        if !el.text.is_empty() {
            out.push_str(&format!("    String text = {};\n", quote(&el.text)));
        }
        out.push_str(&format!("    String color = {};\n", quote(&el.color)));
        out.push_str(&format!("    String borderColor = {};\n", quote(&el.border_color)));
        if !el.image_path.is_empty() {
            out.push_str(&format!("    String imagePath = {};\n", quote(&el.image_path)));
        }
        if !el.on_click.is_empty() {
            out.push_str(&format!("    String onClick = {};\n", quote(&el.on_click)));
        }
        out.push_str(&format!("    Bool visible = {};\n", if el.visible { "true" } else { "false" }));
        out.push_str("}\n");
    }
    crate::session::write_atomic(path, out.as_bytes())
}

pub fn load_ui_file(path: &Path) -> crate::cli::Result<Vec<UiElement>> {
    let text = std::fs::read_to_string(path)?;
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("// ZENITH_UI_CANVAS_V1") {
        return Err("Unsupported UI file header.".into());
    }
    let mut elements = Vec::new();
    let mut cur: Option<UiElement> = None;
    let unquote = |s: &str| -> Option<String> {
        let s = s.strip_prefix('"')?.strip_suffix('"')?;
        Some(s.replace("\\\"", "\"").replace("\\\\", "\\"))
    };
    for raw in lines {
        let t = raw.trim();
        if t.is_empty() || t.starts_with("//") { continue; }
        if cur.is_none() {
            if t.starts_with("Void ") && t.ends_with('{') {
                cur = Some(UiElement::new(UiKind::Panel, elements.len() + 1));
            }
            continue;
        }
        if t == "}" {
            elements.push(cur.take().unwrap());
            continue;
        }
        let Some(stmt) = t.strip_suffix(';') else { continue; };
        let Some((lhs, rhs)) = stmt.split_once('=') else { continue; };
        let field = lhs.split_whitespace().nth(1).unwrap_or("");
        let rhs = rhs.trim();
        let el = cur.as_mut().unwrap();
        match field {
            "id" => if let Some(v) = unquote(rhs) { el.id = v; },
            "kind" => if let Some(k) = unquote(rhs).and_then(|v| UiKind::parse(&v)) { el.kind = k; },
            "name" => if let Some(v) = unquote(rhs) { el.name = v; },
            "parentId" => if let Some(v) = unquote(rhs) { el.parent_id = v; },
            "anchor" => if let Some(a) = unquote(rhs).and_then(|v| UiAnchor::parse(&v)) { el.anchor = a; },
            "layout" => if let Some(l) = unquote(rhs).and_then(|v| UiLayoutMode::parse(&v)) { el.layout = l; },
            "padding" => if let Ok(v) = rhs.parse::<f32>() { el.padding = v; },
            "spacing" => if let Ok(v) = rhs.parse::<f32>() { el.spacing = v; },
            "x" => if let Ok(v) = rhs.parse::<f32>() { el.x = v; },
            "y" => if let Ok(v) = rhs.parse::<f32>() { el.y = v; },
            "width" => if let Ok(v) = rhs.parse::<f32>() { el.width = v; },
            "height" => if let Ok(v) = rhs.parse::<f32>() { el.height = v; },
            "text" => if let Some(v) = unquote(rhs) { el.text = v; },
            "color" => if let Some(v) = unquote(rhs) { el.color = v; },
            "borderColor" => if let Some(v) = unquote(rhs) { el.border_color = v; },
            "imagePath" => if let Some(v) = unquote(rhs) { el.image_path = v; },
            "onClick" => if let Some(v) = unquote(rhs) { el.on_click = v; },
            "visible" => el.visible = rhs == "true",
            _ => {}
        }
    }
    Ok(elements)
}

unsafe extern "system" fn canvas_proc(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match message {
        WM_LBUTTONDOWN => {
            let mx = (l & 0xffff) as i16 as f32;
            let my = ((l >> 16) & 0xffff) as i16 as f32;
            let [ox, oy, scale, _] = UI_CANVAS_RECT.with(|c| c.get());
            let cx = (mx - ox) / scale.max(0.01);
            let cy = (my - oy) / scale.max(0.01);
            let mut hit: Option<(usize, u8, [f32; 4])> = None;
            UI_SNAPSHOT.with(|snap| {
                let els = snap.borrow();
                let (sw, sh) = UI_SCREEN_SIZE.with(|s| s.get());
                let resolved = resolve_layout(&els, sw, sh);
                let sel = UI_SELECTED.with(|s| s.get());
                if let Some(si) = sel.filter(|&i| i < els.len()) {
                    let el = &els[si];
                    let r = resolved[si];
                    let handles = [
                        (1u8, r[0] + r[2], r[1] + r[3]),
                        (2u8, r[0] + r[2], r[1] + r[3] * 0.5),
                        (3u8, r[0] + r[2] * 0.5, r[1] + r[3]),
                    ];
                    for (mode, hx, hy) in handles {
                        if ((cx - hx) * scale).abs() <= 8.0 && ((cy - hy) * scale).abs() <= 8.0 {
                            hit = Some((si, mode, [el.x, el.y, el.width, el.height]));
                            break;
                        }
                    }
                }
                if hit.is_none() {
                    for (i, (el, r)) in els.iter().zip(resolved.iter()).enumerate().rev() {
                        if el.visible && cx >= r[0] && cx <= r[0] + r[2] && cy >= r[1] && cy <= r[1] + r[3] {
                            hit = Some((i, 0, [el.x, el.y, el.width, el.height]));
                            break;
                        }
                    }
                }
            });
            if let Some((idx, mode, orig_rect)) = hit {
                UI_SELECTED.with(|s| s.set(Some(idx)));
                UI_DRAG.with(|d| d.set(Some(DragOp { index: idx, mode, start_x: cx, start_y: cy, orig_rect })));
                SetCapture(hwnd);
                PostMessageW(GetParent(hwnd), CANVAS_MESSAGE, 0, idx as isize);
            } else {
                UI_SELECTED.with(|s| s.set(None));
                PostMessageW(GetParent(hwnd), CANVAS_MESSAGE, 0, -1);
            }
            InvalidateRect(hwnd, null(), 0);
            return 0;
        }
        WM_MOUSEMOVE => {
            if let Some(op) = UI_DRAG.with(|d| d.get()) {
                let mx = (l & 0xffff) as i16 as f32;
                let my = ((l >> 16) & 0xffff) as i16 as f32;
                let [ox, oy, scale, _] = UI_CANVAS_RECT.with(|c| c.get());
                let dx = (mx - ox) / scale.max(0.01) - op.start_x;
                let dy = (my - oy) / scale.max(0.01) - op.start_y;
                UI_SNAPSHOT.with(|snap| {
                    let mut els = snap.borrow_mut();
                    if let Some(el) = els.get_mut(op.index) {
                        match op.mode {
                            0 => {
                                el.x = (op.orig_rect[0] + dx).round();
                                el.y = (op.orig_rect[1] + dy).round();
                            }
                            1 => {
                                el.width = (op.orig_rect[2] + dx).max(16.0).round();
                                el.height = (op.orig_rect[3] + dy).max(16.0).round();
                            }
                            2 => el.width = (op.orig_rect[2] + dx).max(16.0).round(),
                            3 => el.height = (op.orig_rect[3] + dy).max(16.0).round(),
                            _ => {}
                        }
                    }
                });
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
        }
        WM_LBUTTONUP => {
            if UI_DRAG.with(|d| d.take()).is_some() {
                if GetCapture() == hwnd { ReleaseCapture(); }
                PostMessageW(GetParent(hwnd), CANVAS_MESSAGE, 1, 0);
                return 0;
            }
        }
        WM_CAPTURECHANGED => {
            UI_DRAG.with(|d| d.set(None));
        }
        _ => {}
    }
    DefSubclassProc(hwnd, message, w, l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_positions_and_round_trips_ui_elements() {
        let dir = std::env::temp_dir().join(format!("zenith_ui_panel_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(UI_FILE);

        let mut panel = UiElement::new(UiKind::Panel, 1);
        panel.x = 40.;
        panel.y = 60.;
        let mut label = UiElement::new(UiKind::Label, 2);
        label.text = "Score: 100".into();
        let mut button = UiElement::new(UiKind::Button, 3);
        button.text = "Start".into();
        let mut image = UiElement::new(UiKind::Image, 4);
        image.image_path = "assets/logo.png".into();

        save_ui_file(&file, &[panel, label, button, image]).unwrap();
        let loaded = load_ui_file(&file).unwrap();
        assert_eq!(loaded.len(), 4);
        assert_eq!(loaded[0].kind, UiKind::Panel);
        assert_eq!(loaded[0].x, 40.);
        assert_eq!(loaded[1].kind, UiKind::Label);
        assert_eq!(loaded[1].text, "Score: 100");
        assert_eq!(loaded[2].kind, UiKind::Button);
        assert_eq!(loaded[2].text, "Start");
        assert_eq!(loaded[3].kind, UiKind::Image);
        assert_eq!(loaded[3].image_path, "assets/logo.png");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn responsive_anchors_and_containers_adapt_to_screen_sizes() {
        let dir = std::env::temp_dir().join(format!("zenith_ui_responsive_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(UI_FILE);

        let mut hud_score = UiElement::new(UiKind::Label, 1);
        hud_score.x = 1080.;
        hud_score.y = 20.;
        hud_score.width = 160.;
        hud_score.height = 36.;
        hud_score.anchor = UiAnchor::TopRight;

        let mut bottom_bar = UiElement::new(UiKind::Panel, 2);
        bottom_bar.x = 20.;
        bottom_bar.y = 640.;
        bottom_bar.width = 1240.;
        bottom_bar.height = 60.;
        bottom_bar.anchor = UiAnchor::BottomStretch;

        let mut menu = UiElement::new(UiKind::Panel, 3);
        menu.x = 440.;
        menu.y = 180.;
        menu.width = 400.;
        menu.height = 360.;
        menu.anchor = UiAnchor::Center;
        menu.layout = UiLayoutMode::Column;
        menu.padding = 20.;
        menu.spacing = 12.;

        let mut play_btn = UiElement::new(UiKind::Button, 4);
        play_btn.parent_id = menu.id.clone();
        play_btn.anchor = UiAnchor::Stretch;
        play_btn.height = 48.;

        let mut quit_btn = UiElement::new(UiKind::Button, 5);
        quit_btn.parent_id = menu.id.clone();
        quit_btn.anchor = UiAnchor::Stretch;
        quit_btn.height = 48.;

        let els = vec![hud_score, bottom_bar, menu, play_btn, quit_btn];
        save_ui_file(&file, &els).unwrap();
        let loaded = load_ui_file(&file).unwrap();
        assert_eq!(loaded[0].anchor, UiAnchor::TopRight);
        assert_eq!(loaded[2].layout, UiLayoutMode::Column);
        assert_eq!(loaded[3].parent_id, loaded[2].id);

        // 1920x1080 Full HD
        let fhd = resolve_layout(&loaded, 1920.0, 1080.0);
        // TopRight: right margin was 1280 - (1080 + 160) = 40 -> x = 1920 - 40 - 160 = 1720
        assert_eq!(fhd[0][0], 1720.0);
        assert_eq!(fhd[0][1], 20.0);
        // BottomStretch: y = 1080 - 20 - 60 = 1000, width = 1920 - 40 = 1880
        assert_eq!(fhd[1], [20.0, 1000.0, 1880.0, 60.0]);
        // Center Column menu: x = (1920 - 400)/2 = 760, y = (1080 - 360)/2 = 360
        assert_eq!(fhd[2], [760.0, 360.0, 400.0, 360.0]);
        // Column children stacked with padding=20, spacing=12, stretched width=360
        assert_eq!(fhd[3], [780.0, 380.0, 360.0, 48.0]);
        assert_eq!(fhd[4], [780.0, 440.0, 360.0, 48.0]);

        // 390x844 Mobile
        let mob = resolve_layout(&loaded, 390.0, 844.0);
        assert_eq!(mob[0][0], 390.0 - 40.0 - 160.0);
        assert_eq!(mob[1], [20.0, 844.0 - 80.0, 350.0, 60.0]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn connects_button_click_signal_and_generates_zenith_callback() {
        let dir = std::env::temp_dir().join(format!("zenith_ui_signal_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let main_zen = dir.join("src").join("main.zen");
        std::fs::write(&main_zen, "Void main() {\n    println(\"hi\");\n}\n").unwrap();

        let mut btn = UiElement::new(UiKind::Button, 1);
        btn.name = "Start Game".into();
        let cb = default_click_callback(&btn);
        assert_eq!(cb, "on_start_game_click");
        btn.on_click = cb.clone();

        let ui_file = dir.join(UI_FILE);
        save_ui_file(&ui_file, &[btn]).unwrap();
        let loaded = load_ui_file(&ui_file).unwrap();
        assert_eq!(loaded[0].on_click, "on_start_game_click");

        let target = resolve_callback_target(&dir, Some(&main_zen));
        assert_eq!(target, main_zen);
        let line1 = ensure_zenith_callback(&target, &cb).unwrap();
        let line2 = ensure_zenith_callback(&target, &cb).unwrap();
        assert_eq!(line1, line2);
        let src = std::fs::read_to_string(&main_zen).unwrap();
        assert_eq!(src.matches("Void on_start_game_click()").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
