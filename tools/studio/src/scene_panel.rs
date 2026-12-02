use crate::theme::{ids, accent, accent_soft, bg, ink, muted};
use crate::scene_viewport::{self, Action as ViewAction, Id as ViewId, Object, Vec3, Viewport};
use crate::win32::{apply_dark_scrollbars, control, fill_rect, prompt_text, read_text, set_text, wide};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::ptr::null;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const SCENE_FILE: &str = "scene.tsv";
pub const SCENE_EDITS_FILE: &str = "zenith.scene-edits.tsv";
const SNAPSHOT_LIMIT: u64 = 1024 * 1024;
const ENTITY_LIMIT: usize = 1024;
const STATIC_END_ELLIPSIS: u32 = 0x4000;
const STATIC_OWNER_DRAW: u32 = 0x000d;
const STATIC_NOTIFY: u32 = 0x0100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct EntityId(u32, u32);

impl EntityId {
    fn parse(text: &str) -> Option<Self> {
        let (index, generation) = text.split_once(':')?;
        Some(Self(index.parse().ok()?, generation.parse().ok()?))
    }
}

struct Entity {
    id: EntityId,
    parent: EntityId,
    name: String,
    kind: String,
    properties: String,
    position: String,
    intensity: String,
    editable: u8,
}

struct Snapshot {
    name: String,
    total: usize,
    entities: Vec<Entity>,
    drafts: usize,
    reply: u64,
    status: String,
    objects: Vec<Object>,
}

impl Snapshot {
    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let mut heading = lines.next()?.split('\t');
        let current = match heading.next()? {
            "ZENITH_SCENE_V1" => false,
            "ZENITH_SCENE_V2" => true,
            _ => return None,
        };
        let total = heading.next()?.parse::<usize>().ok()?;
        let (drafts, reply) = if current {
            (heading.next()?.parse().ok()?, heading.next()?.parse().ok()?)
        } else { (0, 0) };
        let name = heading.next()?.to_owned();
        let status = heading.next().unwrap_or_default().to_owned();
        let mut entities = Vec::new();
        let mut objects = Vec::new();
        let mut ids = HashSet::new();
        for line in lines {
            let fields = line.split('\t').collect::<Vec<_>>();
            let [id, parent, name, kind, position, rotation, scale, velocity, grounded, clip, time, blend] =
                <[&str; 12]>::try_from(fields.get(..12)?).ok()?;
            let (editable, intensity) = if current {
                (fields.get(12)?.parse::<u8>().ok()?, *fields.get(13)?)
            } else { (0, "") };
            let id = EntityId::parse(id)?;
            let parent = EntityId::parse(parent)?;
            if id.0 == 0 || !ids.insert(id) || entities.len() >= ENTITY_LIMIT {
                return None;
            }
            let name = if name.is_empty() {
                format!("Entity {}", id.0)
            } else {
                name.to_owned()
            };
            let mut properties = format!("{name}\r\n{kind}   #{}/{}\r\n", id.0, id.1);
            for (label, value) in [
                ("Position", position),
                ("Rotation", rotation),
                ("Scale", scale),
                ("Velocity", velocity),
            ] {
                if !value.is_empty() {
                    let axes = ["X", "Y", "Z"];
                    let vector = value
                        .split_whitespace()
                        .zip(axes)
                        .map(|(value, axis)| format!("{axis} {}", decimal(value)))
                        .collect::<Vec<_>>()
                        .join("   ");
                    properties.push_str(&format!("\r\n{label}\r\n{vector}\r\n"));
                }
            }
            if !grounded.is_empty() {
                properties.push_str(&format!("\r\nGrounded   {grounded}\r\n"));
            }
            if !intensity.is_empty() {
                properties.push_str(&format!("\r\nLight intensity   {}\r\n", decimal(intensity)));
            }
            if !clip.is_empty() {
                properties.push_str(&format!(
                    "\r\nAnimation\r\nClip   {clip}\r\nTime   {} s\r\n",
                    decimal(time)
                ));
                if let Ok(blend) = blend.parse::<f32>() {
                    properties.push_str(&format!(
                        "Blend   {:.0}%\r\n",
                        blend.clamp(0.0, 1.0) * 100.0
                    ));
                }
            }
            if let (Some(position), Some(rotation), Some(scale)) =
                (numbers(position), numbers(rotation), numbers(scale)) {
                let bounds = fields.get(14).and_then(|value| numbers::<6>(value))
                    .map(|[a,b,c,d,e,f]| [[a,b,c], [d,e,f]]);
                objects.push(Object {
                    id: (id.0, id.1), parent: (parent.0, parent.1), position, rotation, scale, bounds,
                    kind: kind.to_owned(), name: name.clone(), movable: editable & 1 != 0,
                });
            }
            entities.push(Entity {
                id,
                parent,
                name,
                kind: kind.to_owned(),
                properties,
                position: position.to_owned(),
                intensity: intensity.to_owned(),
                editable,
            });
        }
        (entities.len() == total.min(ENTITY_LIMIT)).then_some(Self {
            name,
            total,
            entities,
            drafts,
            reply,
            status,
            objects,
        })
    }

    fn rows(&self, filter: &str, collapsed: &HashSet<EntityId>) -> Vec<SceneRow> {
        let index: HashMap<_, _> = self
            .entities
            .iter()
            .map(|entity| (entity.id, entity))
            .collect();
        let filter = filter.trim().to_lowercase();
        let mut included = HashSet::new();
        if !filter.is_empty() {
            for entity in &self.entities {
                if !(entity.name.to_lowercase().contains(&filter)
                    || entity.kind.to_lowercase().contains(&filter))
                {
                    continue;
                }
                let mut next = Some(entity);
                while let Some(ancestor) = next {
                    if !included.insert(ancestor.id) {
                        break;
                    }
                    next = index.get(&ancestor.parent).copied();
                }
            }
        }

        let mut groups: HashMap<EntityId, Vec<&Entity>> = HashMap::new();
        let root = EntityId(0, 0);
        for entity in &self.entities {
            if !filter.is_empty() && !included.contains(&entity.id) {
                continue;
            }
            let parent = if index.contains_key(&entity.parent) {
                entity.parent
            } else {
                root
            };
            groups.entry(parent).or_default().push(entity);
        }
        let mut rows = Vec::new();
        let mut pending = vec![(root, 0usize)];
        while let Some((parent, depth)) = pending.pop() {
            if parent != root {
                let entity = index[&parent];
                rows.push(SceneRow {
                    id: parent,
                    name: entity.name.clone(),
                    kind: entity.kind.clone(),
                    depth,
                    has_children: groups.contains_key(&parent),
                    expanded: !filter.is_empty() || !collapsed.contains(&parent),
                });
                if !rows.last().unwrap().expanded {
                    continue;
                }
            }
            if let Some(children) = groups.get(&parent) {
                let child_depth = depth + usize::from(parent != root);
                pending.extend(children.iter().rev().map(|entity| (entity.id, child_depth)));
            }
        }
        rows
    }
}

fn decimal(text: &str) -> String {
    text.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
        .map_or_else(|| "—".to_owned(), |v| format!("{v:.2}"))
}

fn numbers<const N: usize>(text: &str) -> Option<[f32; N]> {
    let mut fields = text.split_whitespace();
    let mut result = [0.; N];
    for value in &mut result {
        *value = fields.next()?.parse::<f32>().ok().filter(|v| v.is_finite())?;
    }
    fields.next().is_none().then_some(result)
}

#[derive(PartialEq, Eq)]
struct SceneRow {
    id: EntityId,
    name: String,
    kind: String,
    depth: usize,
    has_children: bool,
    expanded: bool,
}

pub struct ScenePanel {
    title: HWND,
    summary: HWND,
    filter: HWND,
    list: HWND,
    inspector: HWND,
    details: HWND,
    actions: [HWND; 4],
    viewport_window: HWND,
    viewport_caption: HWND,
    viewport: Viewport,
    queued_move: Option<(ViewId, Vec3)>,
    visual_move: Option<(ViewId, Vec3)>,
    sent: u64,
    rows: Vec<SceneRow>,
    snapshot: Option<Snapshot>,
    last_read: Vec<u8>,
    next_read: Instant,
    selected: Option<EntityId>,
    collapsed: HashSet<EntityId>,
    message: &'static str,
    details_text: String,
}

impl ScenePanel {
    pub unsafe fn new(window: HWND, font: HFONT) -> Self {
        let title = control(
            window,
            "STATIC",
            "Scene Hierarchy",
            STATIC_END_ELLIPSIS,
            ids::SCENE_TITLE,
        );
        let summary = control(
            window,
            "STATIC",
            "",
            STATIC_END_ELLIPSIS,
            ids::SCENE_SUMMARY,
        );
        let filter = control(
            window,
            "EDIT",
            "",
            ES_AUTOHSCROLL as u32 | WS_TABSTOP,
            ids::SCENE_FILTER,
        );
        SendMessageW(filter, 0x1501, 0, wide("Filter entities").as_ptr() as isize);
        SendMessageW(filter, 0x00d3, 3, 8 | (8 << 16));
        let list = control(
            window,
            "LISTBOX",
            "",
            WS_VSCROLL
                | WS_TABSTOP
                | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32,
            ids::SCENE_LIST,
        );
        SendMessageW(list, LB_SETITEMHEIGHT, 0, 23);
        let inspector = control(window, "STATIC", "Inspector", 0, ids::SCENE_INSPECTOR);
        let details = control(
            window,
            "EDIT",
            "",
            WS_VSCROLL | WS_TABSTOP | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
            ids::SCENE_DETAILS,
        );
        SendMessageW(details, 0x00d3, 3, 10 | (10 << 16));
        apply_dark_scrollbars(list);
        apply_dark_scrollbars(details);
        let actions = [
            (ids::SCENE_POSITION, "Move Live"),
            (ids::SCENE_LIGHT, "Light Intensity"),
            (ids::SCENE_APPLY, "Apply to Scene"),
            (ids::SCENE_REVERT, "Revert Edits"),
        ].map(|(id, label)| control(window, "BUTTON", label, WS_TABSTOP | BS_OWNERDRAW as u32, id));
        let viewport_window = control(window, "STATIC", "", WS_TABSTOP | STATIC_OWNER_DRAW | STATIC_NOTIFY, ids::SCENE_VIEWPORT);
        let viewport_caption = control(window, "STATIC", "Live Scene", STATIC_END_ELLIPSIS, ids::SCENE_VIEWPORT_CAPTION);
        windows_sys::Win32::UI::Shell::SetWindowSubclass(viewport_window, Some(scene_viewport::mouse_proc), 1, 0);
        let panel = Self {
            title,
            summary,
            filter,
            list,
            inspector,
            details,
            actions,
            viewport_window,
            viewport_caption,
            viewport: Viewport::default(),
            queued_move: None,
            visual_move: None,
            sent: 0,
            rows: Vec::new(),
            snapshot: None,
            last_read: Vec::new(),
            next_read: Instant::now(),
            selected: None,
            collapsed: HashSet::new(),
            message: "Run a scene to inspect its entities.",
            details_text: String::new(),
        };
        for child in panel.controls() {
            SendMessageW(child, WM_SETFONT, font as usize, 0);
            ShowWindow(child, SW_HIDE);
        }
        panel
    }

    fn controls(&self) -> [HWND; 12] {
        [
            self.title,
            self.summary,
            self.filter,
            self.list,
            self.inspector,
            self.details,
            self.actions[0],
            self.actions[1],
            self.actions[2],
            self.actions[3],
            self.viewport_window,
            self.viewport_caption,
        ]
    }

    pub fn place(&self, area: Option<RECT>) {
        unsafe {
            if let Some(mut area) = area {
                let width = area.right - area.left;
                let height = area.bottom - area.top;
                if width >= 500 {
                    let view_width = width - (width / 3).clamp(220, 310) - 8;
                    MoveWindow(self.viewport_window, area.left, area.top, view_width, height.max(1), 1);
                    area.left += view_width + 8;
                } else {
                    let view_height = (height / 3).max(1);
                    MoveWindow(self.viewport_window, area.left, area.top, width.max(1), view_height, 1);
                    area.top += view_height + 5;
                }
                let height = area.bottom - area.top;
                let list_height = ((height - 152) * 45 / 100).max(32);
                let controls = [
                    (self.title, 0, 21),
                    (self.summary, 22, 20),
                    (self.filter, 45, 23),
                    (self.list, 72, list_height),
                    (self.inspector, 78 + list_height, 22),
                    (self.details, 102 + list_height, height - 162 - list_height),
                ];
                for (control, y, h) in controls {
                    MoveWindow(
                        control,
                        area.left,
                        area.top + y,
                        (area.right - area.left).max(1),
                        h.max(1),
                        0,
                    );
                }
                let width = ((area.right - area.left - 4) / 2).max(1);
                for (i, button) in self.actions.iter().enumerate() {
                    MoveWindow(*button, area.left + (i % 2) as i32 * (width + 4),
                               area.bottom - 56 + (i / 2) as i32 * 29, width, 25, 0);
                }
            }
            for child in self.controls() {
                ShowWindow(child, if area.is_some() && child != self.viewport_caption { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }

    pub fn place_workspace(&self, hierarchy: RECT, viewport: RECT, inspector: RECT) {
        let place = |control, area: RECT| unsafe {
            MoveWindow(control, area.left, area.top, (area.right - area.left).max(1),
                       (area.bottom - area.top).max(1), 1);
            ShowWindow(control, SW_SHOWNA);
        };
        let band = |area: RECT, top, bottom| RECT { top: area.top + top, bottom: area.top + bottom, ..area };
        place(self.title, band(hierarchy, 0, 23));
        place(self.summary, band(hierarchy, 24, 45));
        place(self.filter, band(hierarchy, 48, 71));
        place(self.list, RECT { top: hierarchy.top + 77, ..hierarchy });
        place(self.viewport_caption, band(viewport, 0, 23));
        place(self.viewport_window, RECT { top: viewport.top + 28, ..viewport });
        place(self.inspector, band(inspector, 0, 23));
        place(self.details, RECT { top: inspector.top + 28, bottom: inspector.bottom - 60, ..inspector });
        let column = ((inspector.right - inspector.left - 6) / 2).max(1);
        for (i, button) in self.actions.iter().enumerate() {
            let x = inspector.left + (i % 2) as i32 * (column + 6);
            let y = inspector.bottom - 55 + (i / 2) as i32 * 29;
            place(*button, RECT { left: x, top: y, right: x + column, bottom: y + 25 });
        }
    }

    pub fn reset(&mut self, message: &'static str) {
        self.snapshot = None;
        self.sent = 0;
        self.viewport = Viewport::default();
        self.queued_move = None;
        self.visual_move = None;
        self.last_read.clear();
        self.next_read = Instant::now();
        self.selected = None;
        self.collapsed.clear();
        self.message = message;
        self.refresh();
    }

    pub fn clear_filter(&mut self) {
        set_text(self.filter, "");
        self.refresh();
    }

    pub fn poll(&mut self, path: &Path) {
        if Instant::now() < self.next_read {
            return;
        }
        self.next_read = Instant::now() + Duration::from_millis(150);
        let Ok(file) = File::open(path) else {
            return;
        };
        let mut bytes = Vec::new();
        if file
            .take(SNAPSHOT_LIMIT + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() as u64 > SNAPSHOT_LIMIT
            || bytes == self.last_read
        {
            return;
        }
        let Some(snapshot) = Snapshot::parse(&String::from_utf8_lossy(&bytes)) else {
            return;
        };
        self.last_read = bytes;
        if !self.collapsed.is_empty() {
            let live: HashSet<_> = snapshot.entities.iter().map(|entity| entity.id).collect();
            self.collapsed.retain(|id| live.contains(id));
        }
        self.snapshot = Some(snapshot);
        if self.queued_move.is_none() && self.command_ready() { self.visual_move = None; }
        self.refresh();
    }

    pub fn refresh(&mut self) {
        let filter = read_text(self.filter);
        let rows = self
            .snapshot
            .as_ref()
            .map_or_else(Vec::new, |snapshot| snapshot.rows(&filter, &self.collapsed));
        let summary = self.snapshot.as_ref().map_or_else(
            || "No scene connected".to_owned(),
            |snapshot| {
                let count = if snapshot.total > ENTITY_LIMIT {
                    format!("{} of {} entities", ENTITY_LIMIT, snapshot.total)
                } else {
                    format!("{} entities", snapshot.total)
                };
                format!("{}  ·  {count}", snapshot.name)
            },
        );
        if read_text(self.summary) != summary {
            set_text(self.summary, summary);
        }
        if self.rows != rows {
            self.rows = rows;
            unsafe {
                let top = SendMessageW(self.list, LB_GETTOPINDEX, 0, 0).max(0) as usize;
                SendMessageW(self.list, WM_SETREDRAW, 0, 0);
                SendMessageW(self.list, LB_RESETCONTENT, 0, 0);
                for row in &self.rows {
                    SendMessageW(
                        self.list,
                        LB_ADDSTRING,
                        0,
                        wide(&row.name).as_ptr() as isize,
                    );
                }
                let index = self
                    .rows
                    .iter()
                    .position(|row| Some(row.id) == self.selected)
                    .or_else(|| (!self.rows.is_empty()).then_some(0));
                self.selected = index.map(|i| self.rows[i].id);
                SendMessageW(self.list, LB_SETCURSEL, index.unwrap_or(usize::MAX), 0);
                SendMessageW(
                    self.list,
                    LB_SETTOPINDEX,
                    top.min(self.rows.len().saturating_sub(1)),
                    0,
                );
                SendMessageW(self.list, WM_SETREDRAW, 1, 0);
                InvalidateRect(self.list, null(), 1);
            }
        }
        self.refresh_details();
    }

    fn refresh_details(&mut self) {
        let text = match self.snapshot.as_ref() {
            Some(snapshot) if snapshot.entities.is_empty() => "This scene has no entities.",
            Some(snapshot) => snapshot
                .entities
                .iter()
                .find(|entity| Some(entity.id) == self.selected)
                .map_or("No matching entities.", |entity| entity.properties.as_str()),
            None => self.message,
        };
        let snapshot = self.snapshot.as_ref();
        let mut text = text.to_owned();
        if let Some(snapshot) = snapshot.filter(|snapshot| !snapshot.status.is_empty()) {
            text.push_str("\r\n");
            text.push_str(&snapshot.status);
        }
        if self.details_text != text {
            self.details_text = text.clone();
            unsafe {
                let start = SendMessageW(self.details, 0x00ce, 0, 0);
                set_text(self.details, &text);
                SendMessageW(self.details, 0x00b6, 0, start);
            }
        }
        self.update_actions();
        unsafe { InvalidateRect(self.viewport_window, null(), 0); }
    }

    fn selected_entity(&self) -> Option<&Entity> {
        self.snapshot.as_ref()?.entities.iter().find(|entity| Some(entity.id) == self.selected)
    }

    fn command_ready(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|snapshot| snapshot.reply >= self.sent)
    }

    pub fn viewport_edit_pending(&self) -> bool {
        self.queued_move.is_some() || (self.visual_move.is_some() && !self.command_ready())
    }

    fn update_actions(&self) {
        let ready = self.command_ready() && self.queued_move.is_none();
        let mask = self.selected_entity().map_or(0, |entity| entity.editable);
        let drafts = self.snapshot.as_ref().is_some_and(|snapshot| snapshot.drafts > 0);
        for (control, enabled) in self.actions.iter().zip([mask & 1 != 0, mask & 2 != 0, drafts, drafts]) {
            unsafe { EnableWindow(*control, i32::from(ready && enabled)); }
        }
    }

    pub fn flush_viewport_move(&mut self, folder: &Path) -> crate::cli::Result<()> {
        if !self.command_ready() { return Ok(()); }
        let Some(((index, generation), [x, y, z])) = self.queued_move.take() else { return Ok(()); };
        if let Err(error) = self.send(folder, &format!("position {index} {generation} {x} {y} {z}")) {
            self.visual_move = None;
            self.update_actions();
            return Err(error);
        }
        Ok(())
    }

    pub fn viewport_input(&mut self, message: u32, data: isize) {
        let mut rect = RECT::default();
        unsafe { GetClientRect(self.viewport_window, &mut rect); }
        let objects = self.snapshot.as_ref().map_or(&[][..], |snapshot| snapshot.objects.as_slice());
        let selected = self.selected.map(|id| (id.0, id.1));
        let ready = self.command_ready() && self.queued_move.is_none();
        match self.viewport.input(message, data, [rect.right as f32, rect.bottom as f32],
                                  objects, selected, self.visual_move, ready) {
            Some(ViewAction::Select(id)) => {
                self.selected = id.map(|(index, generation)| EntityId(index, generation));
                if self.selected.is_some() && !self.rows.iter().any(|row| Some(row.id) == self.selected) {
                    self.collapsed.clear();
                    self.clear_filter();
                }
                let row = self.rows.iter().position(|row| Some(row.id) == self.selected);
                unsafe { SendMessageW(self.list, LB_SETCURSEL, row.unwrap_or(usize::MAX), 0); }
                self.refresh_details();
            }
            Some(ViewAction::Move(id, position)) => {
                self.queued_move = Some((id, position));
                self.visual_move = self.queued_move;
                self.update_actions();
            }
            None => {}
        }
        unsafe { InvalidateRect(self.viewport_window, null(), 0); }
    }

    pub unsafe fn draw_viewport(&mut self, item: &DRAWITEMSTRUCT, font: HFONT) {
        let objects = self.snapshot.as_ref().map_or(&[][..], |snapshot| snapshot.objects.as_slice());
        self.viewport.draw(item, font, objects, self.selected.map(|id| (id.0, id.1)), self.visual_move);
    }

    pub fn edit(&mut self, button: usize, folder: &Path, owner: HWND, font: HFONT) -> crate::cli::Result<()> {
        let Some(snapshot) = self.snapshot.as_ref().filter(|snapshot| snapshot.reply >= self.sent && self.queued_move.is_none()) else {
            return Ok(());
        };
        let command = match button {
            ids::SCENE_APPLY if snapshot.drafts > 0 => "save".to_owned(),
            ids::SCENE_REVERT if snapshot.drafts > 0 => "discard".to_owned(),
            ids::SCENE_POSITION | ids::SCENE_LIGHT => {
                let Some(entity) = self.selected_entity() else { return Ok(()); };
                let moving = button == ids::SCENE_POSITION;
                if entity.editable & (if moving { 1 } else { 2 }) == 0 { return Ok(()); }
                let id = entity.id;
                let (title, label, initial) = if moving {
                    ("Move Live", "Enter local X Y Z separated by spaces.", entity.position.as_str())
                } else {
                    ("Light Intensity", "Enter a light intensity from 0 to 1000.", entity.intensity.as_str())
                };
                let Some(input) = prompt_text(owner, title, label, initial, font) else { return Ok(()); };
                let values = input.split_whitespace().map(str::parse::<f32>).collect::<Result<Vec<_>, _>>()?;
                let valid = if moving {
                    values.len() == 3 && values.iter().all(|value| value.abs() <= 1_000_000.0)
                } else {
                    values.len() == 1 && (0.0..=1000.0).contains(&values[0])
                };
                if !valid { return Err(label.into()); }
                let values = values.iter().map(ToString::to_string).collect::<Vec<_>>().join(" ");
                format!("{} {} {} {values}", if moving { "position" } else { "intensity" }, id.0, id.1)
            }
            _ => return Ok(()),
        };
        self.send(folder, &command)
    }

    fn send(&mut self, folder: &Path, command: &str) -> crate::cli::Result<()> {
        let sequence = self.sent + 1;
        crate::session::write_atomic(&folder.join("scene-request.tsv"), format!("{sequence} {command}\n").as_bytes())?;
        self.sent = sequence;
        self.update_actions();
        Ok(())
    }

    pub fn select(&mut self, toggle: bool) {
        let index = unsafe { SendMessageW(self.list, LB_GETCURSEL, 0, 0) } as usize;
        let Some(row) = self.rows.get(index) else {
            return;
        };
        let changed = self.selected != Some(row.id);
        self.selected = Some(row.id);
        if toggle && row.has_children && read_text(self.filter).trim().is_empty() {
            if !self.collapsed.remove(&row.id) {
                self.collapsed.insert(row.id);
            }
            self.refresh();
        } else if changed {
            self.refresh_details();
        }
    }

    pub unsafe fn draw_row(&self, item: &DRAWITEMSTRUCT, font: HFONT, small_font: HFONT) {
        let selected = item.itemState & ODS_SELECTED != 0;
        fill_rect(
            item.hDC,
            &item.rcItem,
            if selected { accent_soft() } else { bg() },
        );
        let Some(row) = self.rows.get(item.itemID as usize) else {
            return;
        };
        let mut label = item.rcItem;
        let width = label.right - label.left;
        label.left += 8 + (row.depth.min(12) as i32 * 12).min(width / 3);
        let prefix = if row.has_children {
            if row.expanded {
                "⌄  "
            } else {
                "›  "
            }
        } else {
            "    "
        };
        label.right -= if width >= 222 { 86 } else { 8 };
        let prev = SelectObject(item.hDC, font);
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(item.hDC, if selected { accent() } else { ink() });
        let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX;
        DrawTextW(
            item.hDC,
            wide(format!("{prefix}{}", row.name)).as_ptr(),
            -1,
            &mut label,
            flags,
        );
        if width >= 222 {
            let mut kind = item.rcItem;
            kind.left = label.right + 2;
            kind.right -= 6;
            SelectObject(item.hDC, small_font);
            SetTextColor(item.hDC, muted());
            DrawTextW(item.hDC, wide(&row.kind).as_ptr(), -1, &mut kind, flags);
        }
        if item.itemState & ODS_FOCUS != 0 {
            DrawFocusRect(item.hDC, &item.rcItem);
        }
        SelectObject(item.hDC, prev);
    }
}
