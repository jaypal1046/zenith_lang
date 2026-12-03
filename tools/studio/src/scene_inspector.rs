use crate::script_props::{parse_vec3_components, update_script_property_in_file, ScriptPropType, ScriptProperty};
use crate::win32::{control, read_text, set_text, wide};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETMARGINS, EM_SETREADONLY};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, VK_ESCAPE, VK_RETURN};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const APPLY_START: usize = 520;
pub const FIELD_START: usize = 540;
pub const FIELD_END: usize = FIELD_START + 30;
pub const MESSAGE: u32 = WM_APP + 15;
pub const FILTER: usize = 570;
pub const GROUP_START: usize = 571;
const GROUPS: [&str; 6] = ["Transform", "Lighting", "Mesh renderer", "Collider", "Camera", "Script"];
pub const GROUP_END: usize = GROUP_START + GROUPS.len();
pub const SCRIPT_APPLY_START: usize = 700;
pub const MAX_SCRIPT_ROWS: usize = 8;
pub const SCRIPT_FIELD_START: usize = 710;

pub fn script_index_from_button(id: usize) -> Option<usize> {
    id.checked_sub(SCRIPT_APPLY_START).filter(|&i| i < MAX_SCRIPT_ROWS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    Position,
    Rotation,
    Scale,
    Intensity,
    Direction,
    LightColor,
    LightEnabled,
    Range,
    MeshTint,
    MeshVisible,
    MeshAsset,
    TextureAsset,
    MaterialAsset,
    ColliderOffset,
    ColliderSize,
    ColliderTrigger,
    ColliderEnabled,
    CameraFov,
    CameraNear,
    CameraFar,
    CameraPrimary,
}

impl Property {
    pub const ALL: [Self; 21] = [
        Self::Position,
        Self::Rotation,
        Self::Scale,
        Self::Intensity,
        Self::Direction,
        Self::LightColor,
        Self::LightEnabled,
        Self::Range,
        Self::MeshTint,
        Self::MeshVisible,
        Self::MeshAsset,
        Self::TextureAsset,
        Self::MaterialAsset,
        Self::ColliderOffset,
        Self::ColliderSize,
        Self::ColliderTrigger,
        Self::ColliderEnabled,
        Self::CameraFov,
        Self::CameraNear,
        Self::CameraFar,
        Self::CameraPrimary,
    ];

    pub fn from_button(id: usize) -> Option<Self> {
        if let Some(i) = id.checked_sub(APPLY_START).filter(|&i| i < 20) {
            return Self::ALL.get(i).copied();
        }
        if let Some(i) = id.checked_sub(640) {
            return Self::ALL.get(20 + i).copied();
        }
        None
    }

    pub fn button_id(self) -> usize {
        let index = self as usize;
        if index < 20 { APPLY_START + index } else { 640 + (index - 20) }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Position => "Position",
            Self::Rotation => "Rotation (°)",
            Self::Scale => "Scale",
            Self::Intensity => "Intensity",
            Self::Direction => "Direction",
            Self::LightColor => "Light color",
            Self::LightEnabled => "Light enabled",
            Self::Range => "Range",
            Self::MeshTint => "Mesh tint",
            Self::MeshVisible => "Mesh visible",
            Self::MeshAsset => "Mesh asset",
            Self::TextureAsset => "Texture",
            Self::MaterialAsset => "Material",
            Self::ColliderOffset => "Offset",
            Self::ColliderSize => "Size / Radius",
            Self::ColliderTrigger => "Trigger",
            Self::ColliderEnabled => "Collider on",
            Self::CameraFov => "Field of view",
            Self::CameraNear => "Near clip",
            Self::CameraFar => "Far clip",
            Self::CameraPrimary => "Main camera",
        }
    }

    fn is_vector(self) -> bool {
        matches!(
            self,
            Self::Position | Self::Rotation | Self::Scale | Self::Direction | Self::ColliderOffset | Self::ColliderSize
        )
    }

    pub fn is_toggle(self) -> bool {
        matches!(self, Self::LightEnabled | Self::MeshVisible | Self::ColliderTrigger | Self::ColliderEnabled | Self::CameraPrimary)
    }

    pub fn is_picker(self) -> bool {
        matches!(self, Self::MeshAsset | Self::TextureAsset | Self::MaterialAsset)
    }

    fn group(self) -> usize {
        match self {
            Self::Position | Self::Rotation | Self::Scale => 0,
            Self::MeshTint | Self::MeshVisible | Self::MeshAsset | Self::TextureAsset | Self::MaterialAsset => 2,
            Self::ColliderOffset | Self::ColliderSize | Self::ColliderTrigger | Self::ColliderEnabled => 3,
            Self::CameraFov | Self::CameraNear | Self::CameraFar | Self::CameraPrimary => 4,
            _ => 1,
        }
    }
}

struct FieldRow {
    label: HWND,
    fields: Vec<HWND>,
    button: HWND,
    baseline: Vec<String>,
    shown: bool,
}

struct ScriptRow {
    label: HWND,
    fields: [HWND; 3],
    button: HWND,
    prop: Option<ScriptProperty>,
}

pub struct InspectorFields {
    entity: HWND,
    status: HWND,
    filter: HWND,
    groups: [HWND; GROUPS.len()],
    collapsed: [bool; GROUPS.len()],
    axes: [HWND; 3],
    rows: [FieldRow; Property::ALL.len()],
    script_rows: [ScriptRow; MAX_SCRIPT_ROWS],
    area: Option<RECT>,
}

impl InspectorFields {
    pub unsafe fn new(owner: HWND) -> Self {
        let rows = Property::ALL.map(|property| {
            let index = property as usize;
            let label = control(owner, "STATIC", property.label(), 0x4000, 0);
            let button = control(
                owner,
                "BUTTON",
                if property.is_picker() { "Pick" } else { "Set" },
                WS_TABSTOP | BS_OWNERDRAW as u32,
                property.button_id(),
            );
            let count = if property.is_toggle() {
                0
            } else if property.is_vector() {
                3
            } else {
                1
            };
            let fields = (0..count)
                .map(|axis| {
                    let field_id = if index >= 10 { 590 + (index - 10) * 3 + axis } else { FIELD_START + index * 3 + axis };
                    let field = control(
                        owner,
                        "EDIT",
                        "",
                        WS_TABSTOP | ES_AUTOHSCROLL as u32,
                        field_id,
                    );
                    SendMessageW(field, EM_SETLIMITTEXT, if property.is_picker() { 240 } else { 32 }, 0);
                    SendMessageW(field, EM_SETMARGINS, 3, 5 | (5 << 16));
                    SetWindowSubclass(field, Some(field_proc), 1, index);
                    field
                })
                .collect();
            FieldRow {
                label,
                fields,
                button,
                baseline: Vec::new(),
                shown: false,
            }
        });
        let axes = ["X", "Y", "Z"].map(|axis| control(owner, "STATIC", axis, 1, 0));
        let groups = std::array::from_fn(|i| {
            control(
                owner,
                "BUTTON",
                GROUPS[i],
                WS_TABSTOP | BS_OWNERDRAW as u32,
                GROUP_START + i,
            )
        });
        let filter = control(
            owner,
            "EDIT",
            "",
            WS_TABSTOP | ES_AUTOHSCROLL as u32,
            FILTER,
        );
        SendMessageW(
            filter,
            0x1501,
            0,
            wide("Filter properties").as_ptr() as isize,
        );
        SendMessageW(filter, EM_SETMARGINS, 3, 5 | (5 << 16));
        let script_rows = std::array::from_fn(|slot| {
            let label = control(owner, "STATIC", "", 0x4000, 0);
            let button = control(
                owner,
                "BUTTON",
                "Set",
                WS_TABSTOP | BS_OWNERDRAW as u32,
                SCRIPT_APPLY_START + slot,
            );
            let fields = std::array::from_fn(|axis| {
                let field = control(
                    owner,
                    "EDIT",
                    "",
                    WS_TABSTOP | ES_AUTOHSCROLL as u32,
                    SCRIPT_FIELD_START + slot * 3 + axis,
                );
                SendMessageW(field, EM_SETLIMITTEXT, 128, 0);
                SendMessageW(field, EM_SETMARGINS, 3, 5 | (5 << 16));
                SetWindowSubclass(field, Some(field_proc), 1, 1000 + slot);
                field
            });
            ScriptRow {
                label,
                fields,
                button,
                prop: None,
            }
        });
        Self {
            entity: control(owner, "STATIC", "", 0x4000, 0),
            status: control(owner, "STATIC", "", 0x4000, 0),
            filter,
            groups,
            collapsed: [false; GROUPS.len()],
            axes,
            rows,
            script_rows,
            area: None,
        }
    }

    pub fn controls(&self) -> impl Iterator<Item = HWND> + '_ {
        [self.entity, self.status, self.filter]
            .into_iter()
            .chain(self.axes)
            .chain(self.groups)
            .chain(self.rows.iter().flat_map(|row| {
                [row.label, row.button]
                    .into_iter()
                    .chain(row.fields.iter().copied())
            }))
            .chain(self.script_rows.iter().flat_map(|row| {
                [row.label, row.button]
                    .into_iter()
                    .chain(row.fields.iter().copied())
            }))
    }

    pub fn place(&mut self, area: Option<RECT>, details: HWND) {
        self.area = area;
        self.layout(details);
    }

    pub fn change_filter(&self, details: HWND) {
        self.layout(details);
    }

    pub fn toggle_group(&mut self, id: usize, details: HWND) {
        let group = id - GROUP_START;
        self.collapsed[group] = !self.collapsed[group];
        self.layout(details);
    }

    fn layout(&self, details: HWND) {
        let Some(area) = self.area else {
            for child in self.controls() {
                unsafe {
                    ShowWindow(child, SW_HIDE);
                }
            }
            return;
        };
        let place = |hwnd, x, y, width: i32, height| unsafe {
            MoveWindow(hwnd, x, y, width.max(1), height, 1);
            ShowWindow(hwnd, SW_SHOWNA);
        };
        let x = area.left;
        let width = area.right - x;
        let label_width = (width * 31 / 100).clamp(70, 105);
        let mut y = area.top;
        place(self.entity, x, y, width, 23);
        y += 25;
        place(self.filter, x, y, width, 23);
        y += 29;
        let filter = read_text(self.filter).trim().to_lowercase();
        let matches = |property: Property| {
            self.rows[property as usize].shown
                && (filter.is_empty()
                    || property.label().to_lowercase().contains(&filter)
                    || GROUPS[property.group()].to_lowercase().contains(&filter))
        };
        let mut visible_groups = [false; GROUPS.len()];
        for property in Property::ALL
            .into_iter()
            .filter(|property| matches(*property))
        {
            visible_groups[property.group()] = true;
        }
        let mut previous_group = None;
        let mut axes_placed = false;
        for (property, row) in Property::ALL.into_iter().zip(&self.rows) {
            let group = property.group();
            let opened = !self.collapsed[group] || !filter.is_empty();
            if previous_group != Some(group) {
                let header = self.groups[group];
                if visible_groups[group] {
                    let label = format!("{} {}", if opened { "▾" } else { "▸" }, GROUPS[group]);
                    if read_text(header) != label {
                        set_text(header, label);
                    }
                    unsafe {
                        EnableWindow(header, i32::from(filter.is_empty()));
                    }
                    place(header, x, y, width, 23);
                    y += 27;
                } else {
                    unsafe {
                        ShowWindow(header, SW_HIDE);
                    }
                }
                previous_group = Some(group);
            }
            if !opened || !matches(property) {
                for child in [row.label, row.button]
                    .into_iter()
                    .chain(row.fields.iter().copied())
                {
                    unsafe {
                        ShowWindow(child, SW_HIDE);
                    }
                }
                continue;
            }
            if !axes_placed && property.is_vector() {
                let cell = (width - label_width - 42) / 3;
                for (i, axis) in self.axes.into_iter().enumerate() {
                    place(axis, x + label_width + i as i32 * cell, y, cell - 4, 18);
                }
                y += 19;
                axes_placed = true;
            }
            let button_width = if row.fields.is_empty() { 68 } else { 38 };
            place(row.label, x, y + 3, label_width - 4, 21);
            place(row.button, area.right - button_width, y, button_width, 23);
            if !row.fields.is_empty() {
                let columns = row.fields.len() as i32;
                let cell = (width - label_width - button_width - 4) / columns;
                for (i, field) in row.fields.iter().enumerate() {
                    place(
                        *field,
                        x + label_width + i as i32 * cell,
                        y + 1,
                        cell - 4,
                        21,
                    );
                }
            }
            y += 27;
        }
        if !axes_placed {
            for axis in self.axes {
                unsafe {
                    ShowWindow(axis, SW_HIDE);
                }
            }
        }
        // Group 5: Script properties exposed from .zen files
        let script_group = 5;
        let script_opened = !self.collapsed[script_group] || !filter.is_empty();
        let script_matches = |row: &ScriptRow| {
            row.prop.as_ref().is_some_and(|p| {
                filter.is_empty()
                    || p.name.to_lowercase().contains(&filter)
                    || GROUPS[script_group].to_lowercase().contains(&filter)
            })
        };
        let has_script = self.script_rows.iter().any(script_matches);
        let script_header = self.groups[script_group];
        if has_script {
            let label = format!("{} {}", if script_opened { "▾" } else { "▸" }, GROUPS[script_group]);
            if read_text(script_header) != label {
                set_text(script_header, label);
            }
            unsafe { EnableWindow(script_header, i32::from(filter.is_empty())); }
            place(script_header, x, y, width, 23);
            y += 27;
        } else {
            unsafe { ShowWindow(script_header, SW_HIDE); }
        }
        for row in &self.script_rows {
            if !script_opened || !script_matches(row) {
                for child in [row.label, row.button].into_iter().chain(row.fields.iter().copied()) {
                    unsafe { ShowWindow(child, SW_HIDE); }
                }
                continue;
            }
            let prop = row.prop.as_ref().unwrap();
            let field_count: usize = if prop.ty.is_toggle() {
                0
            } else if prop.ty.is_vector() {
                3
            } else {
                1
            };
            let button_width = if field_count == 0 { 68 } else { 38 };
            place(row.label, x, y + 3, label_width - 4, 21);
            place(row.button, area.right - button_width, y, button_width, 23);
            if field_count > 0 {
                let cell = (width - label_width - button_width - 4) / field_count as i32;
                for (i, field) in row.fields.iter().enumerate() {
                    if i < field_count {
                        place(*field, x + label_width + i as i32 * cell, y + 1, cell - 4, 21);
                    } else {
                        unsafe { ShowWindow(*field, SW_HIDE); }
                    }
                }
            } else {
                for field in &row.fields {
                    unsafe { ShowWindow(*field, SW_HIDE); }
                }
            }
            y += 27;
        }
        place(self.status, x, y + 1, width, 21);
        y += 25;
        place(details, x, y, width, (area.bottom - y).max(1));
    }

    pub fn sync(
        &mut self,
        title: &str,
        values: [(&str, bool); Property::ALL.len()],
        reset: bool,
        ready: bool,
        details: HWND,
    ) {
        let mut changed = false;
        if read_text(self.entity) != title {
            set_text(self.entity, title);
        }
        for (property, (row, (value, editable))) in Property::ALL.into_iter().zip(self.rows.iter_mut().zip(values)) {
            let expected = row.fields.len().max(1);
            let parts: Vec<&str> = if property.is_picker() {
                if editable { vec![if value.is_empty() { "(none)" } else { value }] } else { Vec::new() }
            } else {
                value.split_whitespace().collect()
            };
            let shown = parts.len() == expected;
            changed |= shown != row.shown;
            row.shown = shown;
            if !shown {
                row.baseline.clear();
                continue;
            }
            for (i, (field, value)) in row.fields.iter().zip(&parts).enumerate() {
                let text = read_text(*field);
                if text != *value && (reset || row.baseline.get(i).is_none_or(|last| text == *last))
                {
                    set_text(*field, *value);
                }
                let readonly = unsafe { GetWindowLongW(*field, GWL_STYLE) } & ES_READONLY != 0;
                if readonly == editable {
                    unsafe {
                        SendMessageW(*field, EM_SETREADONLY, usize::from(!editable), 0);
                    }
                }
            }
            if row.fields.is_empty() {
                let label = if parts[0] == "1" { "On" } else { "Off" };
                if read_text(row.button) != label {
                    set_text(row.button, label);
                }
            }
            unsafe {
                EnableWindow(row.button, i32::from(editable && ready));
            }
            row.baseline = parts.into_iter().map(str::to_owned).collect();
        }
        if changed {
            self.layout(details);
        }
    }

    pub fn feedback(&self, text: &str) {
        if read_text(self.status) != text {
            set_text(self.status, text);
        }
    }

    pub fn value(&self, property: Property) -> Option<String> {
        let row = &self.rows[property as usize];
        if !row.shown {
            return None;
        }
        if property.is_toggle() {
            return Some(
                if row.baseline.first()?.as_str() == "1" {
                    "0"
                } else {
                    "1"
                }
                .to_owned(),
            );
        }
        let typed = row
            .fields
            .iter()
            .map(|field| read_text(*field))
            .collect::<Vec<_>>();
        (typed != row.baseline).then(|| typed.join(" "))
    }

    pub fn restore(&self, property: Property) {
        let row = &self.rows[property as usize];
        for (field, value) in row.fields.iter().zip(&row.baseline) {
            set_text(*field, value);
        }
    }

    pub fn sync_script_props(&mut self, props: &[ScriptProperty], details: HWND) {
        let mut changed = false;
        for (slot, row) in self.script_rows.iter_mut().enumerate() {
            let next = props.get(slot).cloned();
            if row.prop != next {
                changed = true;
                row.prop = next.clone();
                if let Some(ref p) = next {
                    let lbl = format!("{} ({})", p.name, p.ty.type_name());
                    set_text(row.label, lbl);
                    if p.ty.is_toggle() {
                        set_text(row.button, if p.value == "true" { "On" } else { "Off" });
                    } else {
                        set_text(row.button, "Set");
                        if p.ty.is_vector() {
                            let comps = parse_vec3_components(&p.value);
                            for (f, val) in row.fields.iter().zip(comps) {
                                set_text(*f, val);
                            }
                        } else {
                            set_text(row.fields[0], &p.value);
                        }
                    }
                }
            }
        }
        if changed {
            self.layout(details);
        }
    }

    pub fn apply_script_property(&mut self, idx: usize, revert: bool) -> std::io::Result<Option<String>> {
        let Some(row) = self.script_rows.get_mut(idx) else { return Ok(None); };
        let Some(ref mut prop) = row.prop else { return Ok(None); };
        if revert {
            if prop.ty.is_vector() {
                let comps = parse_vec3_components(&prop.value);
                for (f, val) in row.fields.iter().zip(comps) {
                    set_text(*f, val);
                }
            } else if !prop.ty.is_toggle() {
                set_text(row.fields[0], &prop.value);
            }
            return Ok(None);
        }
        let inputs: Vec<String> = if prop.ty == ScriptPropType::Bool {
            vec![if prop.value == "true" { "false" } else { "true" }.to_owned()]
        } else if prop.ty.is_vector() {
            row.fields.iter().map(|f| read_text(*f)).collect()
        } else {
            vec![read_text(row.fields[0])]
        };
        if update_script_property_in_file(prop, &inputs)? {
            if prop.ty == ScriptPropType::Bool {
                prop.value = inputs[0].clone();
                set_text(row.button, if prop.value == "true" { "On" } else { "Off" });
            } else if let Some(formatted) = crate::script_props::format_script_rhs(prop.ty, &inputs) {
                prop.value = formatted.trim_matches('"').to_owned();
            }
            return Ok(Some(format!("Updated {} = {}", prop.name, prop.value)));
        }
        Ok(Some(format!("Invalid {} value for {}.", prop.ty.type_name(), prop.name)))
    }
}

unsafe extern "system" fn field_proc(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    row: usize,
) -> LRESULT {
    if message == WM_KEYDOWN && (w == VK_RETURN as usize || w == VK_ESCAPE as usize) {
        let cmd = if row >= 1000 {
            SCRIPT_APPLY_START + (row - 1000)
        } else {
            Property::ALL[row].button_id()
        };
        SendMessageW(
            GetParent(hwnd),
            MESSAGE,
            cmd,
            isize::from(w == VK_ESCAPE as usize),
        );
        return 0;
    }
    if message == WM_CHAR && (w == VK_RETURN as usize || w == VK_ESCAPE as usize) {
        return 0;
    }
    DefSubclassProc(hwnd, message, w, l)
}
