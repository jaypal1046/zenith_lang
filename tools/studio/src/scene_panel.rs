use crate::theme::{ids, accent, accent_soft, bg, ink, muted};
use crate::win32::{apply_dark_scrollbars, control, fill_rect, read_text, set_text, wide};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::ptr::null;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const SCENE_FILE: &str = "scene.tsv";
const SNAPSHOT_LIMIT: u64 = 1024 * 1024;
const ENTITY_LIMIT: usize = 1024;
const STATIC_END_ELLIPSIS: u32 = 0x4000;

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
}

struct Snapshot {
    name: String,
    total: usize,
    entities: Vec<Entity>,
}

impl Snapshot {
    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let mut heading = lines.next()?.splitn(3, '\t');
        if heading.next()? != "ZENITH_SCENE_V1" {
            return None;
        }
        let total = heading.next()?.parse::<usize>().ok()?;
        let name = heading.next()?.to_owned();
        let mut entities = Vec::new();
        let mut ids = HashSet::new();
        for line in lines {
            let fields: [&str; 12] = line.split('\t').collect::<Vec<_>>().try_into().ok()?;
            let [id, parent, name, kind, position, rotation, scale, velocity, grounded, clip, time, blend] =
                fields;
            let id = EntityId::parse(id)?;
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
            entities.push(Entity {
                id,
                parent: EntityId::parse(parent)?,
                name,
                kind: kind.to_owned(),
                properties,
            });
        }
        (entities.len() == total.min(ENTITY_LIMIT)).then_some(Self {
            name,
            total,
            entities,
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
        let panel = Self {
            title,
            summary,
            filter,
            list,
            inspector,
            details,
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

    fn controls(&self) -> [HWND; 6] {
        [
            self.title,
            self.summary,
            self.filter,
            self.list,
            self.inspector,
            self.details,
        ]
    }

    pub fn place(&self, area: Option<RECT>) {
        unsafe {
            if let Some(area) = area {
                let height = area.bottom - area.top;
                let list_height = ((height - 90) * 47 / 100).max(32);
                let controls = [
                    (self.title, 0, 21),
                    (self.summary, 22, 20),
                    (self.filter, 45, 23),
                    (self.list, 72, list_height),
                    (self.inspector, 78 + list_height, 22),
                    (self.details, 102 + list_height, height - 102 - list_height),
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
            }
            for child in self.controls() {
                ShowWindow(child, if area.is_some() { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }

    pub fn reset(&mut self, message: &'static str) {
        self.snapshot = None;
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
        if self.details_text != text {
            self.details_text = text.to_owned();
            unsafe {
                let start = SendMessageW(self.details, 0x00ce, 0, 0);
                set_text(self.details, text);
                SendMessageW(self.details, 0x00b6, 0, start);
            }
        }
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
