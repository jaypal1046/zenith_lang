use crate::theme::{ids, accent, accent_soft, bg, ink, muted};
use crate::scene_inspector::{InspectorFields, Property};
use crate::scene_viewport::{self, Action as ViewAction, CameraInfo, Collider, Face, Light, Object, Vec3, ViewEdit, Viewport};
use crate::palette::{show_picker, PickerAction, PickerEntry};
use crate::win32::{apply_dark_scrollbars, control, fill_rect, prompt_text, read_text, set_text, wide};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetCapture, IsWindowEnabled, ReleaseCapture, SetCapture, SetFocus};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const HIERARCHY_DROP_MESSAGE: u32 = WM_APP + 16;

pub const SCENE_FILE: &str = "scene.tsv";
pub const SCENE_EDITS_FILE: &str = "zenith.scene-edits.zen";
const SNAPSHOT_LIMIT: u64 = 2 * 1024 * 1024;
const ENTITY_LIMIT: usize = 1024;
const STATIC_END_ELLIPSIS: u32 = 0x4000;
const STATIC_OWNER_DRAW: u32 = 0x000d;
const STATIC_NOTIFY: u32 = 0x0100;
const PRIMARY_VIEW_TOOLS: [usize; 12] = [
    ids::SCENE_NAVIGATE_TOOL, ids::SCENE_MOVE_TOOL, ids::SCENE_ROTATE_TOOL,
    ids::SCENE_SCALE_TOOL, ids::SCENE_FRAME, ids::SCENE_FIT, ids::SCENE_UNDO,
    ids::SCENE_REDO, ids::SCENE_CAMERA_VIEW, ids::SCENE_VIEW_LAYOUT,
    ids::SCENE_SNAP_MODE, ids::SCENE_MORE_TOOLS,
];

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
    stable_id: String,
    name: String,
    kind: String,
    properties: String,
    position: String,
    rotation: String,
    scale: String,
    intensity: String,
    direction: String,
    light_settings: String,
    mesh_tint: String,
    mesh_visible: String,
    mesh_asset: String,
    texture_asset: String,
    material_asset: String,
    collider_type: String,
    collider_offset: String,
    collider_size: String,
    collider_trigger: String,
    collider_enabled: String,
    camera_fov: String,
    camera_near: String,
    camera_far: String,
    camera_primary: String,
    editable: u16,
}

impl Entity {
    fn field(&self, property: Property) -> (&str, u16) {
        let light = |index| self.light_settings.split_whitespace().nth(index).unwrap_or_default();
        match property {
            Property::Position => (&self.position, 1),
            Property::Rotation => (&self.rotation, 4),
            Property::Scale => (&self.scale, 8),
            Property::Intensity => (&self.intensity, 2),
            Property::Direction => (&self.direction, 16),
            Property::LightColor => (light(0), 32),
            Property::LightEnabled => (light(1), 32),
            Property::Range => (light(2), 32),
            Property::MeshTint => (&self.mesh_tint, 64),
            Property::MeshVisible => (&self.mesh_visible, 64),
            Property::MeshAsset => (&self.mesh_asset, 64),
            Property::TextureAsset => (&self.texture_asset, 64),
            Property::MaterialAsset => (&self.material_asset, 64),
            Property::ColliderOffset => (&self.collider_offset, if self.collider_type.is_empty() { 0 } else { 2048 }),
            Property::ColliderSize => (&self.collider_size, if self.collider_type.is_empty() { 0 } else { 2048 }),
            Property::ColliderTrigger => (&self.collider_trigger, if self.collider_type.is_empty() { 0 } else { 2048 }),
            Property::ColliderEnabled => (&self.collider_enabled, if self.collider_type.is_empty() { 0 } else { 2048 }),
            Property::CameraFov => (&self.camera_fov, 1024),
            Property::CameraNear => (&self.camera_near, 1024),
            Property::CameraFar => (&self.camera_far, 1024),
            Property::CameraPrimary => (&self.camera_primary, 1024),
        }
    }

    fn command(&self, property: Property, value: &str) -> Result<String, &'static str> {
        let value = value.trim();
        let EntityId(index, generation) = self.id;
        let (name, values) = match property {
            Property::LightColor | Property::LightEnabled | Property::Range => {
                let color = if property == Property::LightColor { value } else { self.field(Property::LightColor).0 };
                let enabled = if property == Property::LightEnabled { value } else { self.field(Property::LightEnabled).0 };
                let range = if property == Property::Range { value } else { self.field(Property::Range).0 };
                let values = light_values(color, enabled, range, self.kind == "Point Light")?;
                ("light", values)
            }
            Property::MeshTint | Property::MeshVisible => {
                let color = if property == Property::MeshTint { value } else { &self.mesh_tint };
                let visible = if property == Property::MeshVisible { value } else { &self.mesh_visible };
                if !valid_hex(color) { return Err("Enter a mesh tint in #RRGGBB format."); }
                if !matches!(visible, "0" | "1") { return Err("Choose On or Off for mesh visibility."); }
                ("mesh", format!("{color} {visible}"))
            }
            Property::MeshAsset => {
                let path = value.replace('\\', "/");
                if !valid_scene_text(&path) { return Err("Enter a valid project mesh path."); }
                ("mesh_asset", quote_scene_text(&path))
            }
            Property::TextureAsset => {
                let path = if value == "(none)" { String::new() } else { value.replace('\\', "/") };
                if !path.is_empty() && !valid_scene_text(&path) { return Err("Enter a valid project texture path."); }
                ("texture_asset", quote_scene_text(&path))
            }
            Property::MaterialAsset => {
                let path = if value == "(none)" { String::new() } else { value.replace('\\', "/") };
                if !path.is_empty() && !valid_scene_text(&path) { return Err("Enter a valid project material path."); }
                ("material_asset", quote_scene_text(&path))
            }
            Property::ColliderOffset | Property::ColliderSize | Property::ColliderTrigger | Property::ColliderEnabled => {
                if self.collider_type.is_empty() { return Err("Entity has no 3D collider."); }
                let offset = if property == Property::ColliderOffset { value } else { &self.collider_offset };
                let size = if property == Property::ColliderSize { value } else { &self.collider_size };
                let trig = if property == Property::ColliderTrigger { value } else { &self.collider_trigger };
                let en = if property == Property::ColliderEnabled { value } else { &self.collider_enabled };
                let o = numbers::<3>(offset).ok_or("Enter offset X Y Z.")?;
                let s = numbers::<3>(size).ok_or("Enter size X Y Z from 0.001 to 10000.")?;
                if s.iter().any(|v| !(0.001..=10000.).contains(&v.abs())) { return Err("Enter size X Y Z from 0.001 to 10000."); }
                if !matches!(trig, "0" | "1") || !matches!(en, "0" | "1") { return Err("Choose On or Off."); }
                ("collider", format!("{} {} {} {} {} {} {} {trig} {en}", self.collider_type, o[0], o[1], o[2], s[0], s[1], s[2]))
            }
            Property::CameraFov | Property::CameraNear | Property::CameraFar | Property::CameraPrimary => {
                let fov = (if property == Property::CameraFov { value } else { &self.camera_fov })
                    .parse::<f32>().ok().filter(|v| (10.0..=160.0).contains(v))
                    .ok_or("Enter camera FOV from 10 to 160 degrees.")?;
                let near = (if property == Property::CameraNear { value } else { &self.camera_near })
                    .parse::<f32>().ok().filter(|v| (0.001..=1000.0).contains(v))
                    .ok_or("Enter near clip from 0.001 to 1000.")?;
                let far = (if property == Property::CameraFar { value } else { &self.camera_far })
                    .parse::<f32>().ok().filter(|v| (1.0..=1000000.0).contains(v))
                    .ok_or("Enter far clip from 1 to 1000000.")?;
                let prim = if property == Property::CameraPrimary { value } else { &self.camera_primary };
                if !matches!(prim, "0" | "1") { return Err("Choose On or Off for main camera."); }
                ("camera", format!("{fov} {near} {far} {prim}"))
            }
            _ => vector_or_scalar(property, value)?,
        };
        Ok(format!("{name} {index} {generation} {values}"))
    }
}

fn light_values(color: &str, enabled: &str, range: &str, point: bool) -> Result<String, &'static str> {
    if !valid_hex(color) { return Err("Enter a light color in #RRGGBB format."); }
    if !matches!(enabled, "0" | "1") { return Err("Choose On or Off for the light."); }
    let range = if point {
        range.parse::<f32>().ok().filter(|value| (0.001..=1000000.).contains(value))
            .ok_or("Enter a point-light range from 0.001 to 1000000.")?
    } else { 0. };
    Ok(format!("{color} {enabled} {range}"))
}

fn vector_or_scalar(property: Property, input: &str) -> Result<(&'static str, String), &'static str> {
    let (name, label) = match property {
        Property::Position => ("position", "Enter position X, Y and Z within ±1000000."),
        Property::Rotation => ("rotation", "Enter rotation X, Y and Z in degrees."),
        Property::Scale => ("scale", "Enter X, Y and Z with magnitudes from 0.001 to 10000."),
        Property::Direction => ("direction", "Enter a nonzero direction vector."),
        Property::Intensity => ("intensity", "Enter a light intensity from 0 to 1000."),
        _ => return Err("This property does not take numeric values."),
    };
    let mut values = input.split_whitespace().map(str::parse::<f32>).collect::<Result<Vec<_>, _>>().map_err(|_| label)?;
    let valid = match property {
        Property::Intensity => values.len() == 1 && (0.0..=1000.0).contains(&values[0]),
        Property::Scale => values.len() == 3 && values.iter().all(|value| (0.001..=10000.).contains(&value.abs())),
        _ => values.len() == 3 && values.iter().all(|value| value.abs() <= 1_000_000.)
            && (property != Property::Direction || values.iter().map(|value| value * value).sum::<f32>() >= 1e-12),
    };
    if !valid { return Err(label); }
    if property == Property::Rotation { values.iter_mut().for_each(|value| *value = value.to_radians()); }
    Ok((name, values.iter().map(ToString::to_string).collect::<Vec<_>>().join(" ")))
}

struct Snapshot {
    name: String,
    total: usize,
    entities: Vec<Entity>,
    drafts: usize,
    undo: usize,
    redo: usize,
    reply: u64,
    status: String,
    objects: Vec<Object>,
}

impl Snapshot {
    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let mut heading = lines.next()?.split('\t');
        let version = match heading.next()? {
            "ZENITH_SCENE_V1" => 1u8,
            "ZENITH_SCENE_V2" => 2u8,
            "ZENITH_SCENE_V3" => 3u8,
            _ => return None,
        };
        let current = version >= 2;
        let total = heading.next()?.parse::<usize>().ok()?;
        let (drafts, reply) = if current {
            (heading.next()?.parse().ok()?, heading.next()?.parse().ok()?)
        } else { (0, 0) };
        let name = heading.next()?.to_owned();
        let status = heading.next().unwrap_or_default().to_owned();
        let undo = heading.next().and_then(|value| value.parse().ok()).unwrap_or(0);
        let redo = heading.next().and_then(|value| value.parse().ok()).unwrap_or(0);
        let mut entities = Vec::new();
        let mut objects = Vec::new();
        let mut ids = HashSet::new();
        for line in lines {
            let fields = line.split('\t').collect::<Vec<_>>();
            let [id, parent, name, kind, position, rotation, scale, velocity, grounded, clip, time, blend] =
                <[&str; 12]>::try_from(fields.get(..12)?).ok()?;
            let (editable, intensity) = if current {
                (fields.get(12)?.parse::<u16>().ok()?, *fields.get(13)?)
            } else { (0, "") };
            let id = EntityId::parse(id)?;
            let parent = EntityId::parse(parent)?;
            if id.0 == 0 || !ids.insert(id) || entities.len() >= ENTITY_LIMIT {
                return None;
            }
            let stable_id = fields.get(23).copied().filter(|s| !s.is_empty())
                .map(str::to_owned).unwrap_or_else(|| format!("{}_{}", id.0, id.1));
            let name = if name.is_empty() {
                format!("Entity {}", id.0)
            } else {
                name.to_owned()
            };
            let mut properties = format!("{name}\r\n{kind}   #{}/{}   [{stable_id}]\r\n", id.0, id.1);
            let rotation_degrees = numbers::<3>(rotation).map(|values| {
                values.map(|value| format!("{:.4}", value.to_degrees())).join(" ")
            });
            let direction = fields.get(18).copied().unwrap_or_default();
            for (label, value) in [
                ("Position", position),
                (if rotation_degrees.is_some() { "Rotation (degrees)" } else { "Rotation" }, rotation_degrees.as_deref().unwrap_or(rotation)),
                ("Scale", scale),
                ("Velocity", velocity),
                ("Direction", direction),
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
            let mut light = None;
            let mut light_settings = String::new();
            if let (Some(color), Ok(intensity), Some(enabled)) = (
                fields.get(17).and_then(|value| numbers::<3>(value)), intensity.parse::<f32>(), fields.get(20),
            ) {
                let color_text = color_hex(color);
                let range = fields.get(19).and_then(|value| value.parse::<f32>().ok()).unwrap_or(0.);
                light_settings = format!("{color_text} {enabled}");
                properties.push_str(&format!("Light color   {color_text}\r\nLight   {}\r\n", if *enabled == "1" { "Enabled" } else { "Disabled" }));
                if kind == "Point Light" {
                    properties.push_str(&format!("Range   {range:.2}\r\n"));
                    light_settings.push_str(&format!(" {range}"));
                }
                light = Some(Light { color, intensity, enabled: *enabled == "1", direction: numbers(direction), range });
            }
            let mesh_tint = fields.get(21).and_then(|value| numbers::<3>(value)).map(color_hex).unwrap_or_default();
            let mesh_visible = fields.get(22).copied().filter(|value| matches!(*value, "0" | "1")).unwrap_or_default();
            if !mesh_visible.is_empty() {
                properties.push_str(&format!("\r\nMesh tint   {mesh_tint}\r\nMesh   {}\r\n", if mesh_visible == "1" { "Visible" } else { "Hidden" }));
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
            let collider_type = fields.get(27).copied().unwrap_or_default().to_owned();
            let collider_offset = fields.get(28).copied().unwrap_or_default().to_owned();
            let collider_size = fields.get(29).copied().unwrap_or_default().to_owned();
            let collider_trigger = fields.get(30).copied().unwrap_or_default().to_owned();
            let collider_enabled = fields.get(31).copied().unwrap_or_default().to_owned();
            let camera_fov = fields.get(32).copied().unwrap_or_default().to_owned();
            let camera_near = fields.get(33).copied().unwrap_or_default().to_owned();
            let camera_far = fields.get(34).copied().unwrap_or_default().to_owned();
            let camera_primary = fields.get(35).copied().unwrap_or_default().to_owned();
            let collider = if !collider_type.is_empty() {
                if let (Some(offset), Some(size_v)) = (numbers(collider_offset.as_str()), numbers(collider_size.as_str())) {
                    Some(Collider {
                        kind: collider_type.clone(),
                        offset,
                        size: size_v,
                        is_trigger: collider_trigger == "1",
                        enabled: collider_enabled != "0",
                    })
                } else { None }
            } else { None };
            let camera = if !camera_fov.is_empty() {
                if let (Ok(fov), Ok(near_clip), Ok(far_clip)) = (
                    camera_fov.parse::<f32>(),
                    camera_near.parse::<f32>(),
                    camera_far.parse::<f32>(),
                ) {
                    Some(CameraInfo { fov, near_clip, far_clip, primary: camera_primary == "1" })
                } else { None }
            } else { None };
            if let (Some(position), Some(rotation), Some(scale)) =
                (numbers(position), numbers(rotation), numbers(scale)) {
                let bounds = fields.get(14).and_then(|value| numbers::<6>(value))
                    .map(|[a,b,c,d,e,f]| [[a,b,c], [d,e,f]]);
                let tint = fields.get(15).and_then(|value| numbers::<3>(value)).unwrap_or([1.; 3]);
                let faces = match (bounds, fields.get(16)) {
                    (Some(bounds), Some(encoded)) => decode_faces(encoded, bounds, tint)?,
                    _ => Vec::new(),
                };
                objects.push(Object {
                    id: (id.0, id.1), parent: (parent.0, parent.1), position, rotation, scale, bounds, faces, light,
                    collider, camera,
                    kind: kind.to_owned(), name: name.clone(), movable: editable & 1 != 0, aimable: editable & 16 != 0,
                    rotatable: editable & 4 != 0, scalable: editable & 8 != 0,
                });
            }
            let mesh_asset = fields.get(24).copied().unwrap_or_default().to_owned();
            let texture_asset = fields.get(25).copied().unwrap_or_default().to_owned();
            let material_asset = fields.get(26).copied().unwrap_or_default().to_owned();
            entities.push(Entity {
                id,
                parent,
                stable_id,
                name,
                kind: kind.to_owned(),
                properties,
                position: position.to_owned(),
                rotation: rotation_degrees.unwrap_or_else(|| rotation.to_owned()),
                scale: scale.to_owned(),
                intensity: intensity.to_owned(),
                direction: direction.to_owned(),
                light_settings,
                mesh_tint,
                mesh_visible: mesh_visible.to_owned(),
                mesh_asset,
                texture_asset,
                material_asset,
                collider_type,
                collider_offset,
                collider_size,
                collider_trigger,
                collider_enabled,
                camera_fov,
                camera_near,
                camera_far,
                camera_primary,
                editable,
            });
        }
        (entities.len() == total.min(ENTITY_LIMIT)).then_some(Self {
            name,
            total,
            entities,
            drafts,
            undo,
            redo,
            reply,
            status,
            objects,
        })
    }

    fn rows(&self, filter: &str, collapsed: &HashSet<String>) -> Vec<SceneRow> {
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
                    expanded: !filter.is_empty() || !collapsed.contains(&entity.stable_id),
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

fn color_hex(color: Vec3) -> String {
    let [r, g, b] = color.map(|value| (value.clamp(0., 1.) * 255.).round() as u8);
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn valid_hex(color: &str) -> bool {
    color.len() == 7 && color.starts_with('#') && color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

fn decode_faces(encoded: &str, [low, high]: [Vec3; 2], tint: Vec3) -> Option<Vec<Face>> {
    const FACE_WIDTH: usize = 42;
    if encoded.len() > 2048 * FACE_WIDTH || encoded.len() % FACE_WIDTH != 0 || !encoded.is_ascii() {
        return None;
    }
    fn hex(bytes: &[u8]) -> Option<u16> {
        bytes.iter().try_fold(0u16, |value, digit| {
            Some(value * 16 + char::from(*digit).to_digit(16)? as u16)
        })
    }
    encoded.as_bytes().chunks_exact(FACE_WIDTH).map(|data| {
        let mut vertices = [[0.; 3]; 3];
        for (i, coordinate) in data[..36].chunks_exact(4).enumerate() {
            let axis = i % 3;
            vertices[i / 3][axis] = low[axis] + (high[axis] - low[axis]) * f32::from(hex(coordinate)?) / 65535.;
        }
        let mut color = [0.; 3];
        for (i, channel) in data[36..].chunks_exact(2).enumerate() {
            color[i] = tint[i] * f32::from(hex(channel)?);
        }
        Some(Face { vertices, color })
    }).collect()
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewLayout {
    #[default]
    Single,
    Split,
    Quad,
    GameSplit,
}

pub struct ScenePanel {
    title: HWND,
    summary: HWND,
    filter: HWND,
    list: HWND,
    inspector: HWND,
    details: HWND,
    fields: InspectorFields,
    fields_entity: Option<EntityId>,
    fields_pending: Option<(EntityId, Property)>,
    fields_error: Option<&'static str>,
    actions: [HWND; 8],
    view_tools: [HWND; 33],
    hierarchy_tools: [HWND; 7],
    pending_selection: Option<String>,
    viewport_window: HWND,
    extra_viewport_windows: [HWND; 3],
    viewport_caption: HWND,
    viewport: Viewport,
    extra_viewports: [Viewport; 3],
    view_layout: ViewLayout,
    active_view: usize,
    queued_edit: Option<ViewEdit>,
    queued_drag: u64,
    drag: u64,
    history_request: Option<bool>,
    visual_edit: Option<ViewEdit>,
    sent: u64,
    rows: Vec<SceneRow>,
    snapshot: Option<Snapshot>,
    last_read: Vec<u8>,
    next_read: Instant,
    selected: Option<EntityId>,
    selected_stable: Option<String>,
    selected_ids: Vec<EntityId>,
    selected_stables: Vec<String>,
    collapsed: HashSet<String>,
    direct_scene: Option<DirectPrefabScene>,
    message: &'static str,
    connected: bool,
    cache_checked: bool,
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
                | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_MULTIPLESEL | LBS_EXTENDEDSEL) as u32,
            ids::SCENE_LIST,
        );
        SendMessageW(list, LB_SETITEMHEIGHT, 0, 23);
        SetWindowSubclass(list, Some(hierarchy_list_proc), 1, 0);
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
            (ids::SCENE_ROTATION, "Rotate Live"),
            (ids::SCENE_SCALE, "Scale Live"),
            (ids::SCENE_LIGHT, "Light Intensity"),
            (ids::SCENE_LIGHT_DIRECTION, "Light Direction"),
            (ids::SCENE_LIGHT_SETTINGS, "Light Settings"),
            (ids::SCENE_APPLY, "Apply to Scene"),
            (ids::SCENE_REVERT, "Revert Edits"),
        ].map(|(id, label)| control(window, "BUTTON", label, WS_TABSTOP | BS_OWNERDRAW as u32, id));
        let view_tools = [
            (ids::SCENE_FRAME, "Frame"),
            (ids::SCENE_FIT, "Fit All"),
            (ids::SCENE_HIDE, "Hide"),
            (ids::SCENE_SHOW, "Show All"),
            (ids::SCENE_LIGHTING, "Lighting On"),
            (ids::SCENE_MOVE_TOOL, "Move"),
            (ids::SCENE_ROTATE_TOOL, "Rotate"),
            (ids::SCENE_SCALE_TOOL, "Scale"),
            (ids::SCENE_RECT_TOOL, "Rect"),
            (ids::SCENE_TRANSFORM_TOOL, "Transform"),
            (ids::SCENE_UNDO, "Undo"),
            (ids::SCENE_REDO, "Redo"),
            (ids::SCENE_CAMERA_VIEW, "View"),
            (ids::SCENE_SOURCE, "Source"),
            (ids::SCENE_PLAYER_CAMERA, "Player Cam"),
            (ids::SCENE_ADD_COLLIDER, "+ Collider"),
            (ids::SCENE_2D_MODE, "2D"),
            (ids::SCENE_CAMERA_SETTINGS, "Cam Settings"),
            (ids::SCENE_VIEW_LAYOUT, "1 View"),
            (ids::SCENE_PIVOT_MODE, "Pivot"),
            (ids::SCENE_SPACE_MODE, "Local"),
            (ids::SCENE_SNAP_MODE, "Snap Off"),
            (ids::SCENE_GRID_SETTINGS, "Grid/Snap"),
            (ids::SCENE_PICK_LOCK, "Lock Pick"),
            (ids::SCENE_ISOLATE, "Isolate"),
            (ids::SCENE_RESTORE_VIS, "Restore Vis"),
            (ids::SCENE_DRAW_MODE, "Shaded"),
            (ids::SCENE_GIZMOS, "Gizmos"),
            (ids::SCENE_EFFECTS, "Effects"),
            (ids::SCENE_OVERLAYS, "Overlays"),
            (ids::SCENE_GAME_VIEW, "Game View"),
            (ids::SCENE_NAVIGATE_TOOL, "Navigate"),
            (ids::SCENE_MORE_TOOLS, "More Tools"),
        ].map(|(id, label)| control(window, "BUTTON", label, WS_TABSTOP | BS_OWNERDRAW as u32, id));
        let hierarchy_tools = [
            (ids::SCENE_ADD_ENTITY, "Add Entity"),
            (ids::SCENE_RENAME_ENTITY, "Rename"),
            (ids::SCENE_DUPLICATE_ENTITY, "Duplicate"),
            (ids::SCENE_DELETE_ENTITY, "Delete"),
            (ids::SCENE_CHANGE_PARENT, "Change Parent"),
            (ids::SCENE_SAVE_BRANCH, "Save Branch"),
            (ids::SCENE_PLACE_SCENE, "Place Scene"),
        ].map(|(id, title)| control(window, "BUTTON", title, WS_TABSTOP | BS_OWNERDRAW as u32, id));
        let viewport_window = control(window, "STATIC", "", WS_TABSTOP | STATIC_OWNER_DRAW | STATIC_NOTIFY, ids::SCENE_VIEWPORT);
        let extra_viewport_windows = [
            ids::SCENE_VIEWPORT_2,
            ids::SCENE_VIEWPORT_3,
            ids::SCENE_VIEWPORT_4,
        ].map(|id| control(window, "STATIC", "", WS_TABSTOP | STATIC_OWNER_DRAW | STATIC_NOTIFY, id));
        let viewport_caption = control(window, "STATIC", "Live Scene", STATIC_END_ELLIPSIS, ids::SCENE_VIEWPORT_CAPTION);
        windows_sys::Win32::UI::Shell::SetWindowSubclass(viewport_window, Some(scene_viewport::mouse_proc), 0, 0);
        for (i, hwnd) in extra_viewport_windows.iter().enumerate() {
            windows_sys::Win32::UI::Shell::SetWindowSubclass(*hwnd, Some(scene_viewport::mouse_proc), i + 1, 0);
        }
        let panel = Self {
            title,
            summary,
            filter,
            list,
            inspector,
            details,
            fields: InspectorFields::new(window),
            fields_entity: None,
            fields_pending: None,
            fields_error: None,
            actions,
            view_tools,
            hierarchy_tools,
            pending_selection: None,
            viewport_window,
            extra_viewport_windows,
            viewport_caption,
            viewport: Viewport::default(),
            extra_viewports: std::array::from_fn(|_| Viewport::default()),
            view_layout: ViewLayout::Single,
            active_view: 0,
            queued_edit: None,
            queued_drag: 0,
            drag: 0,
            history_request: None,
            visual_edit: None,
            sent: 0,
            rows: Vec::new(),
            snapshot: None,
            last_read: Vec::new(),
            next_read: Instant::now(),
            selected: None,
            selected_stable: None,
            selected_ids: Vec::new(),
            selected_stables: Vec::new(),
            collapsed: HashSet::new(),
            direct_scene: None,
            message: "Opening Scene loads a preview of your project.",
            connected: false,
            cache_checked: false,
            details_text: String::new(),
        };
        for child in panel.controls().chain(panel.fields.controls()) {
            SendMessageW(child, WM_SETFONT, font as usize, 0);
            ShowWindow(child, SW_HIDE);
        }
        panel
    }

    fn controls(&self) -> impl Iterator<Item = HWND> {
        [
            self.title,
            self.summary,
            self.filter,
            self.list,
            self.inspector,
            self.details,
            self.viewport_window,
            self.viewport_caption,
        ].into_iter()
            .chain(self.extra_viewport_windows)
            .chain(self.actions)
            .chain(self.view_tools)
            .chain(self.hierarchy_tools)
    }

    pub fn place(&mut self, area: Option<RECT>) {
        self.fields.place(None, self.details);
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
                let list_height = ((height - 210) * 45 / 100).max(32);
                let controls = [
                    (self.title, 0, 21),
                    (self.summary, 22, 20),
                    (self.filter, 45, 23),
                    (self.list, 72, list_height),
                    (self.inspector, 78 + list_height, 22),
                    (self.details, 102 + list_height, height - 220 - list_height),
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
                               area.bottom - 114 + (i / 2) as i32 * 29, width, 25, 0);
                }
            }
            for child in self.controls() {
                ShowWindow(child, if area.is_some()
                    && child != self.viewport_caption
                    && !self.extra_viewport_windows.contains(&child)
                    && !self.view_tools.contains(&child)
                    && !self.hierarchy_tools.contains(&child) { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }

    pub fn place_workspace(&mut self, hierarchy: RECT, viewport: RECT, inspector: RECT, font: HFONT) {
        let place = |control, area: RECT| unsafe {
            MoveWindow(control, area.left, area.top, (area.right - area.left).max(1),
                       (area.bottom - area.top).max(1), 1);
            ShowWindow(control, SW_SHOWNA);
        };
        let band = |area: RECT, top, bottom| RECT { top: area.top + top, bottom: area.top + bottom, ..area };
        place(self.title, band(hierarchy, 0, 23));
        place(self.summary, band(hierarchy, 24, 45));
        place(self.filter, band(hierarchy, 48, 71));
        let gap = 4;
        let button_width = ((hierarchy.right - hierarchy.left - gap * 2) / 3).max(1);
        for (i, button) in self.hierarchy_tools[..3].iter().enumerate() {
            let x = hierarchy.left + i as i32 * (button_width + gap);
            let right = if i == 2 { hierarchy.right } else { x + button_width };
            place(*button, band(RECT { left: x, right, ..hierarchy }, 77, 100));
        }
        let half_width = ((hierarchy.right - hierarchy.left - gap) / 2).max(1);
        for (i, button) in self.hierarchy_tools[3..5].iter().enumerate() {
            let x = hierarchy.left + i as i32 * (half_width + gap);
            let right = if i == 1 { hierarchy.right } else { x + half_width };
            place(*button, band(RECT { left: x, right, ..hierarchy }, 104, 127));
        }
        for (i, button) in self.hierarchy_tools[5..].iter().enumerate() {
            let x = hierarchy.left + i as i32 * (half_width + gap);
            let right = if i == 1 { hierarchy.right } else { x + half_width };
            place(*button, band(RECT { left: x, right, ..hierarchy }, 131, 154));
        }
        place(self.list, RECT { top: hierarchy.top + 160, ..hierarchy });
        place(self.viewport_caption, band(viewport, 0, 23));
        let toolbar_height = self.place_view_tools(viewport, font);
        let view_area = RECT { top: viewport.top + toolbar_height, ..viewport };
        let gap = 4;
        let vw = (view_area.right - view_area.left).max(1);
        let vh = (view_area.bottom - view_area.top).max(1);
        let half_w = ((vw - gap) / 2).max(1);
        let half_h = ((vh - gap) / 2).max(1);
        let panes: [Option<RECT>; 4] = match self.view_layout {
            ViewLayout::Single => [Some(view_area), None, None, None],
            ViewLayout::Split | ViewLayout::GameSplit => [
                Some(RECT { right: view_area.left + half_w, ..view_area }),
                Some(RECT { left: view_area.left + half_w + gap, ..view_area }),
                None,
                None,
            ],
            ViewLayout::Quad => [
                Some(RECT { right: view_area.left + half_w, bottom: view_area.top + half_h, ..view_area }),
                Some(RECT { left: view_area.left + half_w + gap, bottom: view_area.top + half_h, ..view_area }),
                Some(RECT { right: view_area.left + half_w, top: view_area.top + half_h + gap, ..view_area }),
                Some(RECT { left: view_area.left + half_w + gap, top: view_area.top + half_h + gap, ..view_area }),
            ],
        };
        for (i, pane) in panes.into_iter().enumerate() {
            let hwnd = self.viewport_hwnd_at(i);
            if let Some(r) = pane {
                place(hwnd, r);
            } else {
                unsafe { ShowWindow(hwnd, SW_HIDE); }
            }
        }
        place(self.inspector, band(inspector, 0, 23));
        self.fields.place(Some(RECT { top: inspector.top + 28, bottom: inspector.bottom - 36, ..inspector }), self.details);
        let column = ((inspector.right - inspector.left - 6) / 2).max(1);
        for button in &self.actions[..6] { unsafe { ShowWindow(*button, SW_HIDE); } }
        for (i, button) in self.actions[6..].iter().enumerate() {
            let x = inspector.left + i as i32 * (column + 6);
            let y = inspector.bottom - 26;
            place(*button, RECT { left: x, top: y, right: x + column, bottom: y + 25 });
        }
    }

    fn place_view_tools(&self, area: RECT, font: HFONT) -> i32 {
        unsafe {
            for tool in self.view_tools {
                if !PRIMARY_VIEW_TOOLS.contains(&(GetDlgCtrlID(tool) as usize)) {
                    ShowWindow(tool, SW_HIDE);
                }
            }
            let parent = GetParent(self.viewport_window);
            let dc = GetDC(parent);
            let old_font = if dc.is_null() { null_mut() } else { SelectObject(dc, font) };
            let available = (area.right - area.left).max(1);
            let mut x = area.left;
            let mut top = 28;
            for id in PRIMARY_VIEW_TOOLS {
                let tool = GetDlgItem(parent, id as i32);
                let label = match id {
                    ids::SCENE_VIEW_LAYOUT => "Scene+Game".to_owned(),
                    ids::SCENE_SNAP_MODE => "Snap: Surface".to_owned(),
                    _ => read_text(tool),
                };
                let label = wide(&label);
                let mut size = SIZE::default();
                if dc.is_null() || GetTextExtentPoint32W(dc, label.as_ptr(), label.len() as i32 - 1, &mut size) == 0 {
                    size.cx = (label.len() as i32 - 1) * 8;
                }
                let width = (size.cx + 20).max(48).min(available);
                if x != area.left && x + width > area.right {
                    x = area.left;
                    top += 27;
                }
                MoveWindow(tool, x, area.top + top, width, 23, 0);
                ShowWindow(tool, SW_SHOWNA);
                x += width + 4;
            }
            if !dc.is_null() {
                SelectObject(dc, old_font);
                ReleaseDC(parent, dc);
            }
            top + 27
        }
    }

    pub fn choose_more_tools(&self, owner: HWND, font: HFONT) -> Option<usize> {
        let entries = self.view_tools.iter().filter_map(|&tool| {
            let id = unsafe { GetDlgCtrlID(tool) as usize };
            if PRIMARY_VIEW_TOOLS.contains(&id) || unsafe { IsWindowEnabled(tool) } == 0 {
                return None;
            }
            Some(PickerEntry {
                label: read_text(tool),
                detail: String::new(),
                action: PickerAction::Command(id),
            })
        }).collect();
        match show_picker(owner, "Scene Tools", "Filter scene tools", entries, None, font) {
            Some(PickerAction::Command(id)) => Some(id),
            _ => None,
        }
    }

    pub fn reset(&mut self, message: &'static str) {
        self.snapshot = None;
        self.cache_checked = false;
        let show_colliders = self.viewport.show_colliders;
        let scroll_orbit = self.viewport.scroll_orbit;
        self.viewport = Viewport::default();
        self.viewport.show_colliders = show_colliders;
        self.viewport.scroll_orbit = scroll_orbit;
        set_text(self.view_tools[4], "Lighting On");
        self.sync_player_camera_label();
        self.selected = None;
        self.selected_stable = None;
        self.selected_ids.clear();
        self.selected_stables.clear();
        self.collapsed.clear();
        set_text(self.viewport_caption, "Scene");
        self.disconnect(message);
    }

    pub fn connect(&mut self, preview: bool) {
        set_text(self.viewport_caption, if preview { "Scene Preview" } else { "Live Scene" });
        self.disconnect(if preview { "Loading the scene preview..." } else { "Waiting for the running game to publish its scene..." });
    }

    pub fn disconnect(&mut self, message: &'static str) {
        self.connected = false;
        self.pending_selection = None;
        self.fields_entity = None;
        self.fields_pending = None;
        self.fields_error = None;
        self.viewport.cancel_gesture();
        self.sent = 0;
        self.queued_edit = None;
        self.history_request = None;
        self.queued_drag = 0;
        self.visual_edit = None;
        self.last_read.clear();
        self.next_read = Instant::now();
        self.message = message;
        self.refresh();
    }

    pub fn is_connected(&self) -> bool {
        self.connected
    }

    pub fn needs_cache(&self) -> bool {
        !self.cache_checked && self.snapshot.is_none()
    }

    pub fn has_snapshot(&self) -> bool {
        self.snapshot.is_some()
    }

    pub fn clear_filter(&mut self) {
        set_text(self.filter, "");
        self.refresh();
    }

    pub fn show_cached(&mut self, path: &Path) {
        if std::mem::replace(&mut self.cache_checked, true) || self.snapshot.is_some() {
            return;
        }
        self.show_cached_for(path);
    }

    pub fn show_cached_for(&mut self, path: &Path) {
        self.direct_scene = None;
        self.cache_checked = true;
        let Some(bytes) = Self::read_snapshot(path) else { return; };
        if let Some(snapshot) = Snapshot::parse(&String::from_utf8_lossy(&bytes)) {
            self.snapshot = Some(snapshot);
            set_text(self.viewport_caption, "Cached Scene Preview");
            self.disconnect("Showing the last saved preview while Studio loads the current scene.");
        }
    }

    pub fn is_direct_scene(&self) -> bool {
        self.direct_scene.is_some()
    }

    pub fn source_path(&self) -> Option<std::path::PathBuf> {
        self.direct_scene.as_ref().map(|d| d.path.clone())
    }

    pub fn viewport_hwnd_at(&self, index: usize) -> HWND {
        match index {
            0 => self.viewport_window,
            1..=3 => self.extra_viewport_windows[index - 1],
            _ => self.viewport_window,
        }
    }

    pub fn viewport_index_for_ctl(&self, ctl_id: usize) -> Option<usize> {
        match ctl_id {
            ids::SCENE_VIEWPORT => Some(0),
            ids::SCENE_VIEWPORT_2 => Some(1),
            ids::SCENE_VIEWPORT_3 => Some(2),
            ids::SCENE_VIEWPORT_4 => Some(3),
            _ => None,
        }
    }

    pub fn visible_viewport_count(&self) -> usize {
        match self.view_layout {
            ViewLayout::Single => 1,
            ViewLayout::Split | ViewLayout::GameSplit => 2,
            ViewLayout::Quad => 4,
        }
    }

    pub fn viewport_at_screen_point(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.visible_viewport_count()).find(|&i| {
            let hwnd = self.viewport_hwnd_at(i);
            let mut bounds = RECT::default();
            unsafe {
                IsWindowVisible(hwnd) != 0
                    && GetWindowRect(hwnd, &mut bounds) != 0
                    && (bounds.left..bounds.right).contains(&x)
                    && (bounds.top..bounds.bottom).contains(&y)
            }
        })
    }

    fn viewport_ref(&self, index: usize) -> &Viewport {
        match index {
            0 => &self.viewport,
            1..=3 => &self.extra_viewports[index - 1],
            _ => &self.viewport,
        }
    }

fn select_viewport_mut<'a>(primary: &'a mut Viewport, extra: &'a mut [Viewport; 3], index: usize) -> &'a mut Viewport {
    match index {
        0 => primary,
        1..=3 => &mut extra[index - 1],
        _ => primary,
    }
}

    pub fn invalidate_viewports(&self) {
        for i in 0..self.visible_viewport_count() {
            unsafe { InvalidateRect(self.viewport_hwnd_at(i), null(), 0); }
        }
    }

    pub fn tick_smoothing(&mut self, dt: f32) {
        let count = self.visible_viewport_count();
        for i in 0..count {
            let changed = Self::select_viewport_mut(&mut self.viewport, &mut self.extra_viewports, i)
                .tick_smoothing(dt);
            if changed {
                unsafe { InvalidateRect(self.viewport_hwnd_at(i), null(), 0); }
            }
        }
    }

    pub fn set_view_layout(&mut self, layout: ViewLayout) {
        if self.view_layout == layout {
            return;
        }
        self.view_layout = layout;
        if self.active_view >= self.visible_viewport_count() {
            self.active_view = 0;
        }
        let objects = self.snapshot.as_ref().map_or(&[][..], |s| s.objects.as_slice());
        let selected = self.selected.map(|id| (id.0, id.1));
        let visual_edit = self.visual_edit;
        let presets = [2usize, 3, 4];
        for (i, preset) in presets.into_iter().enumerate() {
            let mut rect = RECT::default();
            unsafe { GetClientRect(self.extra_viewport_windows[i], &mut rect); }
            let size = [
                (rect.right - rect.left).max(200) as f32,
                (rect.bottom - rect.top).max(160) as f32,
            ];
            self.extra_viewports[i].game_view = layout == ViewLayout::GameSplit && i == 0;
            if !self.extra_viewports[i].game_view {
                self.extra_viewports[i].set_camera(preset, size, objects, selected, visual_edit);
            }
        }
        let label = match layout {
            ViewLayout::Single => "1 View",
            ViewLayout::Split => "2 Views",
            ViewLayout::Quad => "4 Views",
            ViewLayout::GameSplit => "Scene+Game",
        };
        set_text(self.view_tools[18], label);
        unsafe { InvalidateRect(self.view_tools[18], null(), 0); }
        self.invalidate_viewports();
    }

    pub fn cycle_view_layout(&mut self) {
        let next = match self.view_layout {
            ViewLayout::Single => ViewLayout::Split,
            ViewLayout::Split => ViewLayout::Quad,
            ViewLayout::Quad => ViewLayout::GameSplit,
            ViewLayout::GameSplit => ViewLayout::Single,
        };
        self.set_view_layout(next);
    }

    pub fn game_view_active(&self) -> bool {
        self.view_layout == ViewLayout::GameSplit
    }

    pub fn choose_game_view(&mut self, owner: HWND, font: HFONT) {
        let gs = self.extra_viewports[0].game_settings;
        let aspect_name = match gs.aspect {
            scene_viewport::AspectPreset::Free => "Free Aspect",
            scene_viewport::AspectPreset::Aspect16x9 => "16:9",
            scene_viewport::AspectPreset::Aspect16x10 => "16:10",
            scene_viewport::AspectPreset::Aspect4x3 => "4:3",
            scene_viewport::AspectPreset::Fixed1280x720 => "1280x720",
            scene_viewport::AspectPreset::Fixed1920x1080 => "1920x1080",
        };
        let focus_name = match gs.play_focus {
            scene_viewport::PlayFocus::PlayFocused => "Play Focused",
            scene_viewport::PlayFocus::PlayUnfocused => "Play Unfocused",
            scene_viewport::PlayFocus::PlayMaximized => "Play Maximized",
        };
        let entries = vec![
            PickerEntry {
                label: if self.view_layout == ViewLayout::GameSplit { "Hide Separate Game View".into() } else { "Show Separate Game View (Scene + Game)".into() },
                detail: "Keep Scene View for editing alongside Game View".into(),
                action: PickerAction::Command(0),
            },
            PickerEntry { label: format!("Aspect / Resolution: {aspect_name}"), detail: "Cycle Free, 16:9, 16:10, 4:3, 1280x720, 1920x1080".into(), action: PickerAction::Command(1) },
            PickerEntry { label: format!("Target Display: Display {}", gs.target_display), detail: "Cycle Display 1..4".into(), action: PickerAction::Command(2) },
            PickerEntry { label: format!("Stats Overlay: {}", if gs.show_stats { "On" } else { "Off" }), detail: "Resolution, display, object & triangle count".into(), action: PickerAction::Command(3) },
            PickerEntry { label: format!("Play Focus: {focus_name}"), detail: "Cycle Play Focused, Unfocused, Maximized".into(), action: PickerAction::Command(4) },
        ];
        let Some(PickerAction::Command(cmd)) = show_picker(owner, "Game View", "Configure separate Game View output", entries, None, font) else {
            return;
        };
        match cmd {
            0 => {
                let next = if self.view_layout == ViewLayout::GameSplit { ViewLayout::Single } else { ViewLayout::GameSplit };
                self.set_view_layout(next);
            }
            1 => {
                self.extra_viewports[0].game_settings.aspect = match gs.aspect {
                    scene_viewport::AspectPreset::Free => scene_viewport::AspectPreset::Aspect16x9,
                    scene_viewport::AspectPreset::Aspect16x9 => scene_viewport::AspectPreset::Aspect16x10,
                    scene_viewport::AspectPreset::Aspect16x10 => scene_viewport::AspectPreset::Aspect4x3,
                    scene_viewport::AspectPreset::Aspect4x3 => scene_viewport::AspectPreset::Fixed1280x720,
                    scene_viewport::AspectPreset::Fixed1280x720 => scene_viewport::AspectPreset::Fixed1920x1080,
                    scene_viewport::AspectPreset::Fixed1920x1080 => scene_viewport::AspectPreset::Free,
                };
                if self.view_layout != ViewLayout::GameSplit { self.set_view_layout(ViewLayout::GameSplit); }
            }
            2 => {
                self.extra_viewports[0].game_settings.target_display = (gs.target_display % 4) + 1;
                if self.view_layout != ViewLayout::GameSplit { self.set_view_layout(ViewLayout::GameSplit); }
            }
            3 => {
                self.extra_viewports[0].game_settings.show_stats = !gs.show_stats;
                if self.view_layout != ViewLayout::GameSplit { self.set_view_layout(ViewLayout::GameSplit); }
            }
            4 => {
                self.extra_viewports[0].game_settings.play_focus = match gs.play_focus {
                    scene_viewport::PlayFocus::PlayFocused => scene_viewport::PlayFocus::PlayUnfocused,
                    scene_viewport::PlayFocus::PlayUnfocused => scene_viewport::PlayFocus::PlayMaximized,
                    scene_viewport::PlayFocus::PlayMaximized => scene_viewport::PlayFocus::PlayFocused,
                };
                if self.view_layout != ViewLayout::GameSplit { self.set_view_layout(ViewLayout::GameSplit); }
            }
            _ => {}
        }
        self.invalidate_viewports();
    }

    pub fn clear_direct_scene(&mut self) {
        self.direct_scene = None;
    }

    pub fn open_reusable_scene(&mut self, path: &Path) -> crate::cli::Result<()> {
        let direct = DirectPrefabScene::load(path)?;
        let snapshot = direct.to_snapshot(0);
        self.direct_scene = Some(direct);
        self.snapshot = Some(snapshot);
        self.connected = true;
        self.cache_checked = true;
        self.sent = 0;
        self.queued_edit = None;
        self.history_request = None;
        self.visual_edit = None;
        set_text(self.viewport_caption, "Reusable Scene");
        self.refresh();
        Ok(())
    }

    fn read_snapshot(path: &Path) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        File::open(path).ok()?.take(SNAPSHOT_LIMIT + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= SNAPSHOT_LIMIT).then_some(bytes)
    }

    pub fn poll(&mut self, path: &Path) -> bool {
        if Instant::now() < self.next_read {
            return false;
        }
        self.next_read = Instant::now() + Duration::from_millis(150);
        let Some(bytes) = Self::read_snapshot(path) else { return false; };
        if bytes == self.last_read { return false; }
        let Some(snapshot) = Snapshot::parse(&String::from_utf8_lossy(&bytes)) else {
            return false;
        };
        if !self.connected {
            self.selected = self.selected_stable.as_ref().and_then(|sid| {
                snapshot.entities.iter().find(|entity| &entity.stable_id == sid).map(|entity| entity.id)
            }).or_else(|| self.snapshot.as_ref().and_then(|previous| {
                let selected = previous.entities.iter().find(|entity| Some(entity.id) == self.selected)?;
                let occurrence = previous.entities.iter().filter(|entity| entity.name == selected.name)
                    .position(|entity| entity.id == selected.id)?;
                snapshot.entities.iter().filter(|entity| entity.name == selected.name).nth(occurrence).map(|entity| entity.id)
            }));
            self.selected_ids = self.selected_stables.iter().filter_map(|sid| {
                snapshot.entities.iter().find(|entity| &entity.stable_id == sid).map(|entity| entity.id)
            }).collect();
        }
        self.last_read = bytes;
        if !self.collapsed.is_empty() {
            let live: HashSet<_> = snapshot.entities.iter().map(|entity| entity.stable_id.as_str()).collect();
            self.collapsed.retain(|sid| live.contains(sid.as_str()));
        }
        let clean = snapshot.drafts == 0;
        if snapshot.reply >= self.sent {
            if let Some(name) = self.pending_selection.take() {
                if let Some(entity) = snapshot.entities.iter().find(|entity| snapshot.status.starts_with("Entity created.") && entity.name == name) {
                    self.selected = Some(entity.id);
                    self.selected_ids = vec![entity.id];
                    set_text(self.filter, "");
                }
            }
        }
        self.snapshot = Some(snapshot);
        self.connected = true;
        if self.queued_edit.is_none() && self.command_ready() { self.visual_edit = None; }
        self.refresh();
        clean
    }

    pub fn cache_snapshot(&self, path: &Path) -> std::io::Result<()> {
        crate::session::write_atomic(path, &self.last_read)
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
                self.selected_ids.retain(|id| self.rows.iter().any(|row| row.id == *id));
                if self.selected_ids.is_empty() {
                    if let Some(id) = self.selected {
                        self.selected_ids.push(id);
                    }
                }
                SendMessageW(self.list, LB_SETSEL, 0, -1);
                for (i, row) in self.rows.iter().enumerate() {
                    if self.selected_ids.contains(&row.id) {
                        SendMessageW(self.list, LB_SETSEL, 1, i as isize);
                    }
                }
                if let Some(i) = index {
                    SendMessageW(self.list, LB_SETCARETINDEX, i, 0);
                }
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
        self.selected_stable = self.snapshot.as_ref().and_then(|snapshot| {
            snapshot.entities.iter().find(|entity| Some(entity.id) == self.selected).map(|entity| entity.stable_id.clone())
        });
        self.selected_stables = self.snapshot.as_ref().map_or_else(Vec::new, |snapshot| {
            self.selected_ids.iter().filter_map(|id| {
                snapshot.entities.iter().find(|entity| entity.id == *id).map(|entity| entity.stable_id.clone())
            }).collect()
        });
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
        if let Some((snapshot, entity)) = snapshot.and_then(|snapshot| self.selected_entity().map(|entity| (snapshot, entity))) {
            if let Some(parent) = snapshot.entities.iter().find(|parent| parent.id == entity.parent) {
                text.push_str(&format!("\r\nParent   {}\r\n", parent.name));
            }
        }
        if snapshot.is_some() && !self.connected {
            text.push_str("\r\n");
            text.push_str(self.message);
        } else if let Some(snapshot) = snapshot.filter(|snapshot| !snapshot.status.is_empty()) {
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
        self.sync_fields();
        unsafe { InvalidateRect(self.viewport_window, null(), 0); }
    }

    fn selected_entity(&self) -> Option<&Entity> {
        self.snapshot.as_ref()?.entities.iter().find(|entity| Some(entity.id) == self.selected)
    }

    pub fn selected_transform_for_anim(&self) -> Option<(&str, &str, [f32; 3], [f32; 3], [f32; 3])> {
        let e = self.selected_entity()?;
        let parse3 = |s: &str, default: [f32; 3]| -> [f32; 3] {
            let mut p = s.split_whitespace().filter_map(|v| v.parse::<f32>().ok());
            [
                p.next().unwrap_or(default[0]),
                p.next().unwrap_or(default[1]),
                p.next().unwrap_or(default[2]),
            ]
        };
        Some((
            &e.stable_id,
            &e.name,
            parse3(&e.position, [0., 0., 0.]),
            parse3(&e.rotation, [0., 0., 0.]),
            parse3(&e.scale, [1., 1., 1.]),
        ))
    }

    pub fn show_colliders(&self) -> bool {
        self.viewport.show_colliders
    }

    pub fn set_show_colliders(&mut self, show: bool) {
        self.viewport.show_colliders = show;
        for viewport in &mut self.extra_viewports {
            viewport.show_colliders = show;
        }
        self.invalidate_viewports();
    }

    pub fn profiler_counts(&self) -> (usize, usize) {
        let Some(ref snap) = self.snapshot else { return (0, 0); };
        let colliders = snap.entities.iter().filter(|e| !e.collider_size.is_empty()).count();
        (snap.entities.len(), colliders)
    }

    pub fn preview_anim_pose(&mut self, target_id: &str, pos: [f32; 3], rot: [f32; 3], scale: [f32; 3]) {
        let Some(ref mut snap) = self.snapshot else { return; };
        let Some(ent_id) = snap.entities.iter().find(|e| e.stable_id == target_id).map(|e| e.id) else { return; };
        if let Some(obj) = snap.objects.iter_mut().find(|o| o.id == (ent_id.0, ent_id.1)) {
            obj.position = pos;
            obj.rotation = rot;
            obj.scale = scale;
            unsafe { InvalidateRect(self.viewport_window, null(), 0); }
        }
    }

    fn selected_entities(&self) -> Vec<&Entity> {
        let Some(snapshot) = self.snapshot.as_ref() else { return Vec::new(); };
        if self.selected_ids.is_empty() {
            return self.selected_entity().into_iter().collect();
        }
        snapshot.entities.iter().filter(|entity| self.selected_ids.contains(&entity.id)).collect()
    }

    fn sync_fields(&mut self) {
        let entity = self.snapshot.as_ref().and_then(|snapshot| snapshot.entities.iter().find(|entity| Some(entity.id) == self.selected));
        let id = entity.map(|entity| entity.id);
        let reset = self.fields_entity != id;
        if reset { self.fields_error = None; }
        self.fields_entity = id;
        let ready = self.command_ready() && self.queued_edit.is_none();
        let applied = if ready { self.fields_pending.take() } else { None };
        let title = entity.map(|entity| format!("{}  ·  {}", entity.name, entity.kind)).unwrap_or_default();
        let values = Property::ALL.map(|property| entity.map_or(("", false), |entity| {
            let (value, flag) = entity.field(property);
            (value, self.connected && entity.editable & flag != 0 && self.fields_pending != Some((entity.id, property)))
        }));
        self.fields.sync(&title, values, reset, ready, self.details);
        if let Some((pending_id, property)) = applied {
            if Some(pending_id) == id { self.fields.restore(property); }
        }
        let feedback = self.fields_error.unwrap_or(if self.fields_pending.is_some() { "Applying change…" }
            else if !self.connected { self.message } else if !ready { "Waiting for the scene…" } else { "Enter or Set applies each row." });
        self.fields.feedback(feedback);
    }

    pub fn edit_field(&mut self, property: Property, restore: bool, folder: Option<&Path>) -> crate::cli::Result<()> {
        if restore {
            self.fields.restore(property);
            self.fields_error = None;
            self.sync_fields();
            return Ok(());
        }
        let Some(folder) = folder.filter(|_| self.command_ready() && self.queued_edit.is_none()) else { return Ok(()); };
        let Some(entity) = self.selected_entity().filter(|entity| entity.editable & entity.field(property).1 != 0) else { return Ok(()); };
        let Some(value) = self.fields.value(property) else { return Ok(()); };
        let id = entity.id;
        match entity.command(property, &value) {
            Ok(command) => {
                self.send(folder, &command)?;
                self.fields_pending = Some((id, property));
                self.fields_error = None;
            }
            Err(message) => self.fields_error = Some(message),
        }
        self.sync_fields();
        Ok(())
    }

    pub fn pick_asset_property(&mut self, property: Property, folder: Option<&Path>, root: &Path, owner: HWND, font: HFONT) -> crate::cli::Result<()> {
        let Some(folder) = folder.filter(|_| self.command_ready() && self.queued_edit.is_none()) else { return Ok(()); };
        let Some(entity) = self.selected_entity().filter(|entity| entity.editable & 64 != 0) else { return Ok(()); };
        let id = entity.id;
        let paths = crate::project::project_files(root, false).files;
        let (title, hint, exts, allow_clear): (&str, &str, &[&str], bool) = match property {
            Property::MeshAsset => ("Replace Mesh", "Filter .obj and .zmodel meshes", &["obj", "zmodel"], false),
            Property::TextureAsset => ("Replace Texture", "Filter image textures", &["png", "jpg", "jpeg", "bmp", "tga"], true),
            Property::MaterialAsset => ("Replace Material", "Filter material files", &["zmat", "mtl", "mat", "json"], true),
            _ => return Ok(()),
        };
        let mut assets: Vec<String> = paths.iter()
            .filter(|path| path.extension().and_then(|e| e.to_str()).is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x))))
            .filter_map(|path| path.strip_prefix(root).ok()?.to_str())
            .map(|value| value.replace('\\', "/"))
            .filter(|value| valid_scene_text(value))
            .collect();
        assets.sort();
        let mut entries = Vec::new();
        let mut values = Vec::new();
        if allow_clear {
            entries.push(PickerEntry { label: "(Clear)".into(), detail: "Remove override".into(), action: PickerAction::Command(0) });
            values.push(String::new());
        }
        for asset in assets {
            entries.push(PickerEntry { label: asset.clone(), detail: String::new(), action: PickerAction::Command(values.len()) });
            values.push(asset);
        }
        let Some(PickerAction::Command(i)) = show_picker(owner, title, hint, entries, None, font) else { return Ok(()); };
        let chosen = &values[i];
        let cmd = entity.command(property, chosen)?;
        self.send(folder, &cmd)?;
        self.fields_pending = Some((id, property));
        self.fields_error = None;
        self.sync_fields();
        Ok(())
    }

    pub fn drop_mesh_asset(&mut self, rel_path: &str, folder: &Path) -> crate::cli::Result<()> {
        if !self.command_ready() || self.queued_edit.is_some() { return Ok(()); }
        let Some(snapshot) = &self.snapshot else { return Ok(()); };
        if snapshot.total >= ENTITY_LIMIT || !valid_scene_text(rel_path) { return Ok(()); }
        let stem = Path::new(rel_path).file_stem().and_then(|s| s.to_str()).unwrap_or("Mesh");
        let base = stem.trim();
        let base = if base.is_empty() { "Mesh" } else { base };
        let name = (1..=ENTITY_LIMIT + 1).map(|n| if n == 1 { base.to_owned() } else { format!("{base} {n}") })
            .find(|candidate| !snapshot.entities.iter().any(|e| e.name == *candidate))
            .unwrap_or_else(|| base.to_owned());
        self.send(folder, &format!("create {} mesh {}", quote_scene_text(&name), quote_scene_text(rel_path)))?;
        self.pending_selection = Some(name);
        Ok(())
    }

    pub fn drop_reusable_scene(&mut self, rel_path: &str, folder: &Path) -> crate::cli::Result<()> {
        if !self.command_ready() || self.queued_edit.is_some() { return Ok(()); }
        let Some(snapshot) = &self.snapshot else { return Ok(()); };
        if snapshot.total >= ENTITY_LIMIT || !valid_scene_text(rel_path) { return Ok(()); }
        self.send(folder, &format!("place_scene {}", quote_scene_text(rel_path)))?;
        Ok(())
    }

    pub fn filter_fields(&self) {
        self.fields.change_filter(self.details);
    }

    pub fn toggle_field_group(&mut self, id: usize) {
        self.fields.toggle_group(id, self.details);
    }

    pub fn refresh_script_properties(&mut self, root: &Path) {
        let props = crate::script_props::scan_project_script_properties(root);
        self.fields.sync_script_props(&props, self.details);
    }

    pub fn edit_script_property(&mut self, idx: usize, revert: bool) -> crate::cli::Result<()> {
        if let Some(msg) = self.fields.apply_script_property(idx, revert)? {
            self.fields.feedback(&msg);
        }
        Ok(())
    }

    fn command_ready(&self) -> bool {
        self.connected && self.snapshot.as_ref().is_some_and(|snapshot| snapshot.reply >= self.sent)
    }

    pub fn viewport_edit_pending(&self) -> bool {
        self.queued_edit.is_some() || self.history_request.is_some() || (self.visual_edit.is_some() && !self.command_ready())
    }

    fn update_actions(&self) {
        let ready = self.command_ready() && self.queued_edit.is_none();
        let mask = self.selected_entity().map_or(0, |entity| entity.editable);
        let drafts = self.snapshot.as_ref().is_some_and(|snapshot| snapshot.drafts > 0);
        for (control, enabled) in self.actions.iter().zip([mask & 1 != 0, mask & 4 != 0, mask & 8 != 0, mask & 2 != 0, mask & 16 != 0, mask & 32 != 0, drafts, drafts]) {
            unsafe { EnableWindow(*control, i32::from(ready && enabled)); }
        }
        let selected = self.selected_entities();
        let can_reparent = !selected.is_empty() && selected.iter().all(|entity| entity.editable & 128 != 0);
        unsafe {
            EnableWindow(self.hierarchy_tools[0], i32::from(ready && self.snapshot.as_ref().is_some_and(|s| s.total < ENTITY_LIMIT)));
            EnableWindow(self.hierarchy_tools[1], i32::from(ready && mask & 512 != 0));
            EnableWindow(self.hierarchy_tools[2], i32::from(ready && !selected.is_empty()));
            EnableWindow(self.hierarchy_tools[3], i32::from(ready && !selected.is_empty()));
            EnableWindow(self.hierarchy_tools[4], i32::from(ready && can_reparent));
            EnableWindow(self.hierarchy_tools[5], i32::from(ready && mask & 512 != 0));
            EnableWindow(self.hierarchy_tools[6], i32::from(ready && self.snapshot.as_ref().is_some_and(|s| s.total < ENTITY_LIMIT)));
            EnableWindow(self.view_tools[10], i32::from(ready && self.snapshot.as_ref().is_some_and(|s| s.undo > 0)));
            EnableWindow(self.view_tools[11], i32::from(ready && self.snapshot.as_ref().is_some_and(|s| s.redo > 0)));
            EnableWindow(self.view_tools[14], i32::from(self.snapshot.as_ref().is_some_and(|s| s.objects.iter().any(|o| o.camera.is_some()))));
            EnableWindow(self.view_tools[15], i32::from(ready && mask & 256 != 0));
        }
    }

    pub fn choose_player_camera(&mut self, owner: HWND, font: HFONT, folder: Option<&Path>) -> crate::cli::Result<()> {
        let Some(snapshot) = self.snapshot.as_ref() else { return Ok(()); };
        let cameras: Vec<_> = snapshot.objects.iter().filter(|o| o.camera.is_some()).collect();
        let mut entries = Vec::new();
        let mut actions: Vec<(usize, Option<(u32, u32)>)> = Vec::new();
        if self.viewport_ref(self.active_view).preview_main_camera {
            entries.push(PickerEntry {
                label: "Return to Editor View".into(),
                detail: "Exit camera preview".into(),
                action: PickerAction::Command(actions.len()),
            });
            actions.push((0, None));
        }
        for cam in &cameras {
            let info = cam.camera.unwrap();
            let detail = if info.primary {
                format!("Primary · FOV {:.0}°", info.fov)
            } else {
                format!("FOV {:.0}°", info.fov)
            };
            entries.push(PickerEntry {
                label: format!("Look Through: {}", cam.name),
                detail,
                action: PickerAction::Command(actions.len()),
            });
            actions.push((1, Some(cam.id)));
        }
        let align_target = self
            .selected
            .map(|id| (id.0, id.1))
            .or_else(|| cameras.iter().find(|c| c.camera.is_some_and(|i| i.primary)).map(|c| c.id))
            .or_else(|| cameras.first().map(|c| c.id));
        if let Some(target_id) = align_target {
            entries.push(PickerEntry {
                label: "Align Selected / Camera to View".into(),
                detail: "Move and orient target to match the editor camera".into(),
                action: PickerAction::Command(actions.len()),
            });
            actions.push((2, Some(target_id)));
        }
        if entries.is_empty() { return Ok(()); }
        let Some(PickerAction::Command(idx)) = show_picker(owner, "Scene Cameras", "Filter cameras or actions", entries, None, font) else {
            return Ok(());
        };
        let active = self.active_view;
        match actions[idx] {
            (0, _) => {
                let vp = Self::select_viewport_mut(&mut self.viewport, &mut self.extra_viewports, active);
                vp.preview_main_camera = false;
                vp.preview_camera_id = None;
                vp.cancel_gesture();
            }
            (1, Some(cam_id)) => {
                let vp = Self::select_viewport_mut(&mut self.viewport, &mut self.extra_viewports, active);
                vp.preview_camera_id = Some(cam_id);
                vp.preview_main_camera = true;
                vp.cancel_gesture();
            }
            (2, Some(target_id)) => {
                if let Some(folder) = folder.filter(|_| self.command_ready() && self.queued_edit.is_none()) {
                    let mut rect = RECT::default();
                    unsafe { GetClientRect(self.viewport_hwnd_at(active), &mut rect); }
                    let size = [rect.right as f32, rect.bottom as f32];
                    let objects = self.snapshot.as_ref().map_or(&[][..], |s| s.objects.as_slice());
                    let (pos, rot) = self.viewport_ref(active).view_transform(size, objects, target_id, self.visual_edit);
                    self.send(folder, &format!("position {} {} {} {} {}", target_id.0, target_id.1, pos[0], pos[1], pos[2]))?;
                    self.send(folder, &format!("rotation {} {} {} {} {}", target_id.0, target_id.1, rot[0], rot[1], rot[2]))?;
                }
            }
            _ => {}
        }
        self.sync_player_camera_label();
        self.invalidate_viewports();
        Ok(())
    }

    fn sync_player_camera_label(&self) {
        set_text(self.view_tools[14], if self.viewport.preview_main_camera { "Player Cam On" } else { "Player Cam" });
        unsafe { InvalidateRect(self.view_tools[14], null(), 0); }
    }

    pub fn viewport_tool(&mut self, id: usize) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_HOME;
        let key = match id {
            ids::SCENE_FRAME => b'F' as isize,
            ids::SCENE_FIT => VK_HOME as isize,
            ids::SCENE_HIDE => b'H' as isize,
            ids::SCENE_SHOW => b'J' as isize,
            ids::SCENE_LIGHTING => b'L' as isize,
            ids::SCENE_MOVE_TOOL => b'W' as isize,
            ids::SCENE_ROTATE_TOOL => b'E' as isize,
            ids::SCENE_SCALE_TOOL => b'R' as isize,
            ids::SCENE_RECT_TOOL => b'T' as isize,
            ids::SCENE_TRANSFORM_TOOL => b'Y' as isize,
            ids::SCENE_NAVIGATE_TOOL => b'Q' as isize,
            _ => return,
        };
        self.viewport_input(WM_KEYDOWN, key);
        if self.viewport.tool == scene_viewport::Tool::Navigate {
            unsafe { SetFocus(self.viewport_window); }
        }
        if id == ids::SCENE_LIGHTING {
            set_text(self.view_tools[4], if self.viewport.scene_lighting { "Lighting On" } else { "Lighting Off" });
        }
    }

    pub fn transform_tool_active(&self, id: usize) -> bool {
        match self.viewport.tool {
            scene_viewport::Tool::Move => id == ids::SCENE_MOVE_TOOL,
            scene_viewport::Tool::Rotate => id == ids::SCENE_ROTATE_TOOL,
            scene_viewport::Tool::Scale => id == ids::SCENE_SCALE_TOOL,
            scene_viewport::Tool::Rect => id == ids::SCENE_RECT_TOOL,
            scene_viewport::Tool::Transform => id == ids::SCENE_TRANSFORM_TOOL,
            scene_viewport::Tool::Navigate => id == ids::SCENE_NAVIGATE_TOOL,
        }
    }

    pub fn player_camera_active(&self) -> bool {
        self.viewport.preview_main_camera
    }

    pub fn is_2d_mode(&self) -> bool {
        self.viewport.mode_2d
    }

    pub fn is_center_pivot(&self) -> bool {
        self.viewport_ref(self.active_view).center_pivot
    }

    pub fn is_global_space(&self) -> bool {
        self.viewport_ref(self.active_view).global_space
    }

    pub fn is_snap_enabled(&self) -> bool {
        self.viewport_ref(self.active_view).snap_enabled
    }

    pub fn has_unpickable(&self) -> bool {
        !self.viewport_ref(self.active_view).unpickable.is_empty()
    }

    pub fn is_isolated(&self) -> bool {
        self.viewport_ref(self.active_view).isolated
    }

    pub fn choose_draw_mode(&mut self, owner: HWND, font: HFONT) {
        let modes = [
            (scene_viewport::DrawMode::Shaded, "Shaded", "Lit mesh rendering"),
            (scene_viewport::DrawMode::Unlit, "Unlit", "Flat albedo without lighting"),
            (scene_viewport::DrawMode::Wireframe, "Wireframe", "Mesh triangle edges only"),
            (scene_viewport::DrawMode::ShadedWireframe, "Shaded Wire", "Lit mesh with wireframe overlay"),
            (scene_viewport::DrawMode::Normals, "Normals", "Debug world-space normals"),
            (scene_viewport::DrawMode::Depth, "Depth", "Debug camera depth"),
            (scene_viewport::DrawMode::LightOnly, "Light Only", "Debug illumination without albedo"),
        ];
        let entries = modes.iter().enumerate().map(|(i, (_, label, detail))| PickerEntry {
            label: (*label).to_owned(),
            detail: (*detail).to_owned(),
            action: PickerAction::Command(i),
        }).collect();
        if let Some(PickerAction::Command(i)) = show_picker(owner, "Draw Mode", "Filter shading & debug modes", entries, None, font) {
            let (mode, label, _) = modes[i];
            self.viewport.draw_mode = mode;
            for vp in &mut self.extra_viewports {
                vp.draw_mode = mode;
            }
            set_text(self.view_tools[26], label);
            unsafe { InvalidateRect(self.view_tools[26], null(), 0); }
            self.invalidate_viewports();
        }
    }

    pub fn choose_gizmos(&mut self, owner: HWND, font: HFONT) {
        let vp = self.viewport_ref(self.active_view);
        let on_off = |b: bool| if b { "On" } else { "Off" };
        let mut entries = vec![
            PickerEntry { label: format!("All Gizmos: {}", on_off(vp.show_gizmos)), detail: "Master guide visibility".into(), action: PickerAction::Command(0) },
            PickerEntry { label: format!("Selection Bounds: {}", on_off(vp.show_bounds)), detail: "Wireframe bounding boxes".into(), action: PickerAction::Command(1) },
            PickerEntry { label: format!("Collider Guides: {}", on_off(vp.show_colliders)), detail: "Show box, sphere, capsule, and trigger outlines in Scene views".into(), action: PickerAction::Command(2) },
            PickerEntry { label: format!("Camera Frustums: {}", on_off(vp.show_cameras)), detail: "Camera FOV frustum guides".into(), action: PickerAction::Command(3) },
            PickerEntry { label: format!("Light Guides: {}", on_off(vp.show_lights)), detail: "Light aim and range guides".into(), action: PickerAction::Command(4) },
        ];
        if let Some(sel) = self.selected.map(|id| (id.0, id.1)) {
            let kinds = [
                (scene_viewport::GizmoKind::Bounds, "Selected: Toggle Bounds", 5),
                (scene_viewport::GizmoKind::Collider, "Selected: Toggle Collider", 6),
                (scene_viewport::GizmoKind::Camera, "Selected: Toggle Camera Guide", 7),
                (scene_viewport::GizmoKind::Light, "Selected: Toggle Light Guide", 8),
            ];
            for (kind, label, cmd) in kinds {
                let vis = vp.gizmo_visible(sel, kind);
                entries.push(PickerEntry {
                    label: format!("{label} ({})", on_off(vis)),
                    detail: "Per-object component override".into(),
                    action: PickerAction::Command(cmd),
                });
            }
        }
        let Some(PickerAction::Command(cmd)) = show_picker(owner, "Gizmos & Guides", "Filter global or per-component guides", entries, None, font) else {
            return;
        };
        if cmd == 2 {
            self.set_show_colliders(!self.show_colliders());
            return;
        }
        let sel = self.selected.map(|id| (id.0, id.1));
        let apply = |vp: &mut Viewport| match cmd {
            0 => vp.show_gizmos = !vp.show_gizmos,
            1 => vp.show_bounds = !vp.show_bounds,
            3 => vp.show_cameras = !vp.show_cameras,
            4 => vp.show_lights = !vp.show_lights,
            5 => if let Some(id) = sel { vp.toggle_component_gizmo(id, scene_viewport::GizmoKind::Bounds); }
            6 => if let Some(id) = sel { vp.toggle_component_gizmo(id, scene_viewport::GizmoKind::Collider); }
            7 => if let Some(id) = sel { vp.toggle_component_gizmo(id, scene_viewport::GizmoKind::Camera); }
            8 => if let Some(id) = sel { vp.toggle_component_gizmo(id, scene_viewport::GizmoKind::Light); }
            _ => {}
        };
        apply(&mut self.viewport);
        for extra in &mut self.extra_viewports {
            apply(extra);
        }
        set_text(self.view_tools[27], if self.viewport.show_gizmos { "Gizmos" } else { "Gizmos Off" });
        unsafe { InvalidateRect(self.view_tools[27], null(), 0); }
        self.invalidate_viewports();
    }

    pub fn choose_effects(&mut self, owner: HWND, font: HFONT) {
        let vp = self.viewport_ref(self.active_view);
        let on_off = |b: bool| if b { "On" } else { "Off" };
        let mut entries = vec![
            PickerEntry { label: format!("Skybox: {}", on_off(vp.show_skybox)), detail: "Sky gradient background".into(), action: PickerAction::Command(0) },
            PickerEntry { label: format!("Fog: {}", on_off(vp.show_fog)), detail: "Depth-based scene fog".into(), action: PickerAction::Command(1) },
            PickerEntry { label: format!("Particles: {}", on_off(vp.show_particles)), detail: "Particle and emitter visibility".into(), action: PickerAction::Command(2) },
            PickerEntry { label: format!("Post-Processing: {}", on_off(vp.show_post_processing)), detail: "Viewport post-process tone curve".into(), action: PickerAction::Command(3) },
            PickerEntry { label: format!("Audio Preview: {}", on_off(vp.preview_audio)), detail: "Scene audio preview toggle".into(), action: PickerAction::Command(4) },
        ];
        let mut layers: Vec<String> = self
            .snapshot
            .as_ref()
            .map(|s| s.objects.iter().map(|o| o.kind.clone()).collect::<HashSet<_>>().into_iter().collect())
            .unwrap_or_default();
        layers.sort();
        for (i, layer) in layers.iter().enumerate() {
            let visible = !vp.hidden_layers.contains(layer);
            entries.push(PickerEntry {
                label: format!("Layer [{layer}]: {}", on_off(visible)),
                detail: "Toggle layer visibility".into(),
                action: PickerAction::Command(5 + i),
            });
        }
        let Some(PickerAction::Command(cmd)) = show_picker(owner, "Effects, Audio & Layers", "Filter display and layer toggles", entries, None, font) else {
            return;
        };
        let layer_name = (cmd >= 5).then(|| layers.get(cmd - 5).cloned()).flatten();
        let apply = |vp: &mut Viewport| match cmd {
            0 => vp.show_skybox = !vp.show_skybox,
            1 => vp.show_fog = !vp.show_fog,
            2 => vp.show_particles = !vp.show_particles,
            3 => vp.show_post_processing = !vp.show_post_processing,
            4 => vp.preview_audio = !vp.preview_audio,
            _ => if let Some(ref layer) = layer_name {
                if !vp.hidden_layers.remove(layer) {
                    vp.hidden_layers.insert(layer.clone());
                }
            }
        };
        apply(&mut self.viewport);
        for extra in &mut self.extra_viewports {
            apply(extra);
        }
        self.invalidate_viewports();
    }

    pub fn choose_overlays(&mut self, owner: HWND, font: HFONT) {
        let vp = self.viewport_ref(self.active_view);
        let on_off = |b: bool| if b { "Shown" } else { "Hidden" };
        let corner_name = |c: scene_viewport::OverlayCorner| match c {
            scene_viewport::OverlayCorner::TopLeft => "Top-Left",
            scene_viewport::OverlayCorner::TopRight => "Top-Right",
            scene_viewport::OverlayCorner::BottomLeft => "Bottom-Left",
            scene_viewport::OverlayCorner::BottomRight => "Bottom-Right",
        };
        let entries = vec![
            PickerEntry { label: format!("All Overlays: {}", on_off(vp.overlay_visible)), detail: "Show or hide all viewport overlays".into(), action: PickerAction::Command(0) },
            PickerEntry { label: format!("Orientation Gizmo: {}", on_off(vp.show_orientation_overlay)), detail: "Show or hide axis orientation widget".into(), action: PickerAction::Command(1) },
            PickerEntry { label: format!("Status Hint Bar: {}", on_off(vp.show_status_overlay)), detail: "Show or hide hint overlay".into(), action: PickerAction::Command(2) },
            PickerEntry { label: format!("Move Orientation Gizmo ({})", corner_name(vp.gizmo_corner)), detail: "Cycle corner placement".into(), action: PickerAction::Command(3) },
            PickerEntry { label: format!("Move Status Hint ({})", corner_name(vp.status_corner)), detail: "Cycle corner placement".into(), action: PickerAction::Command(4) },
        ];
        let Some(PickerAction::Command(cmd)) = show_picker(owner, "Viewport Overlays", "Configure and move overlays", entries, None, font) else {
            return;
        };
        let next_corner = |c: scene_viewport::OverlayCorner| match c {
            scene_viewport::OverlayCorner::TopLeft => scene_viewport::OverlayCorner::TopRight,
            scene_viewport::OverlayCorner::TopRight => scene_viewport::OverlayCorner::BottomRight,
            scene_viewport::OverlayCorner::BottomRight => scene_viewport::OverlayCorner::BottomLeft,
            scene_viewport::OverlayCorner::BottomLeft => scene_viewport::OverlayCorner::TopLeft,
        };
        let apply = |vp: &mut Viewport| match cmd {
            0 => vp.overlay_visible = !vp.overlay_visible,
            1 => vp.show_orientation_overlay = !vp.show_orientation_overlay,
            2 => vp.show_status_overlay = !vp.show_status_overlay,
            3 => vp.gizmo_corner = next_corner(vp.gizmo_corner),
            4 => vp.status_corner = next_corner(vp.status_corner),
            _ => {}
        };
        apply(&mut self.viewport);
        for extra in &mut self.extra_viewports {
            apply(extra);
        }
        self.invalidate_viewports();
    }

    pub fn toggle_isolate(&mut self) {
        let objects = self.snapshot.as_ref().map_or(&[][..], |s| s.objects.as_slice());
        let selected = self.selected.map(|id| (id.0, id.1));
        self.viewport.toggle_isolate(objects, selected);
        let isolated = self.viewport.isolated;
        for vp in &mut self.extra_viewports {
            vp.toggle_isolate(objects, selected);
        }
        set_text(self.view_tools[24], if isolated { "Isolated" } else { "Isolate" });
        unsafe { InvalidateRect(self.view_tools[24], null(), 0); }
        self.invalidate_viewports();
    }

    pub fn restore_visibility(&mut self) {
        self.viewport.restore_visibility();
        for vp in &mut self.extra_viewports {
            vp.restore_visibility();
        }
        set_text(self.view_tools[24], if self.viewport.isolated { "Isolated" } else { "Isolate" });
        unsafe { InvalidateRect(self.view_tools[24], null(), 0); }
        self.invalidate_viewports();
    }

    pub fn toggle_pick_lock(&mut self) {
        let targets: Vec<_> = self.selected_ids.iter().map(|id| (id.0, id.1)).collect();
        if targets.is_empty() {
            self.viewport.unpickable.clear();
            for vp in &mut self.extra_viewports {
                vp.unpickable.clear();
            }
        } else {
            let any_locked = targets.iter().any(|id| self.viewport.unpickable.contains(id));
            for id in targets {
                if any_locked {
                    self.viewport.unpickable.remove(&id);
                    for vp in &mut self.extra_viewports { vp.unpickable.remove(&id); }
                } else {
                    self.viewport.unpickable.insert(id);
                    for vp in &mut self.extra_viewports { vp.unpickable.insert(id); }
                }
            }
        }
        let label = if self.has_unpickable() { "Unlock Pick" } else { "Lock Pick" };
        set_text(self.view_tools[23], label);
        unsafe { InvalidateRect(self.view_tools[23], null(), 0); }
        self.invalidate_viewports();
    }

    pub fn cycle_snap_mode(&mut self) {
        let cur = self.viewport_ref(self.active_view);
        let (enabled, mode, label) = match (cur.snap_enabled, cur.snap_mode) {
            (false, _) => (true, scene_viewport::SnapMode::Grid, "Snap: Grid"),
            (true, scene_viewport::SnapMode::Grid) => (true, scene_viewport::SnapMode::Surface, "Snap: Surface"),
            (true, scene_viewport::SnapMode::Surface) => (true, scene_viewport::SnapMode::Vertex, "Snap: Vertex"),
            (true, scene_viewport::SnapMode::Vertex) => (false, scene_viewport::SnapMode::Grid, "Snap Off"),
        };
        self.viewport.snap_enabled = enabled;
        self.viewport.snap_mode = mode;
        for vp in &mut self.extra_viewports {
            vp.snap_enabled = enabled;
            vp.snap_mode = mode;
        }
        set_text(self.view_tools[21], label);
        unsafe { InvalidateRect(self.view_tools[21], null(), 0); }
        self.invalidate_viewports();
    }

    pub fn edit_grid_and_snap(&mut self, owner: HWND, font: HFONT) -> crate::cli::Result<()> {
        let vp = self.viewport_ref(self.active_view);
        let plane_name = match vp.grid_plane {
            scene_viewport::GridPlane::XZ => "XZ",
            scene_viewport::GridPlane::XY => "XY",
            scene_viewport::GridPlane::YZ => "YZ",
        };
        let current = format!(
            "{plane_name} {:.2} {:.2} {:.2} {:.1} {:.2}",
            vp.grid_spacing,
            vp.grid_opacity,
            vp.move_snap,
            vp.rotate_snap,
            vp.scale_snap,
        );
        let label = "Enter plane (XZ/XY/YZ), spacing (0=auto), opacity (0-1), move snap, rotate deg, and scale snap separated by spaces.";
        let Some(input) = prompt_text(owner, "Grid & Snap Settings", label, &current, font) else {
            return Ok(());
        };
        let mut fields = input.split_whitespace();
        let plane = match fields.next().map(|s| s.to_ascii_uppercase()).as_deref() {
            Some("XZ") => scene_viewport::GridPlane::XZ,
            Some("XY") => scene_viewport::GridPlane::XY,
            Some("YZ") => scene_viewport::GridPlane::YZ,
            _ => return Err(label.into()),
        };
        let parse = |val: Option<&str>| val.and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite());
        let (Some(spacing), Some(opacity), Some(move_snap), Some(rotate_snap), Some(scale_snap)) = (
            parse(fields.next()),
            parse(fields.next()),
            parse(fields.next()),
            parse(fields.next()),
            parse(fields.next()),
        ) else {
            return Err(label.into());
        };
        if fields.next().is_some() {
            return Err(label.into());
        }
        self.viewport.set_grid_and_snap(plane, spacing, opacity, move_snap, rotate_snap, scale_snap);
        for extra in &mut self.extra_viewports {
            extra.set_grid_and_snap(plane, spacing, opacity, move_snap, rotate_snap, scale_snap);
        }
        self.invalidate_viewports();
        Ok(())
    }

    pub fn toggle_pivot_mode(&mut self) {
        let next = !self.is_center_pivot();
        self.viewport.center_pivot = next;
        for vp in &mut self.extra_viewports {
            vp.center_pivot = next;
        }
        set_text(self.view_tools[19], if next { "Center" } else { "Pivot" });
        unsafe { InvalidateRect(self.view_tools[19], null(), 0); }
        self.invalidate_viewports();
    }

    pub fn toggle_space_mode(&mut self) {
        let next = !self.is_global_space();
        self.viewport.global_space = next;
        for vp in &mut self.extra_viewports {
            vp.global_space = next;
        }
        set_text(self.view_tools[20], if next { "Global" } else { "Local" });
        unsafe { InvalidateRect(self.view_tools[20], null(), 0); }
        self.invalidate_viewports();
    }

    pub fn toggle_2d_mode(&mut self) {
        let mut rect = RECT::default();
        unsafe { GetClientRect(self.viewport_window, &mut rect); }
        let size = [rect.right as f32, rect.bottom as f32];
        let objects = self.snapshot.as_ref().map_or(&[][..], |snapshot| snapshot.objects.as_slice());
        let selected = self.selected.map(|id| (id.0, id.1));
        self.viewport.set_2d_mode(!self.viewport.mode_2d, size, objects, selected, self.visual_edit);
        set_text(self.view_tools[16], if self.viewport.mode_2d { "2D On" } else { "2D" });
        unsafe {
            InvalidateRect(self.view_tools[16], null(), 0);
            InvalidateRect(self.viewport_window, null(), 0);
        }
    }

    pub fn edit_camera_settings(&mut self, owner: HWND, font: HFONT) -> crate::cli::Result<()> {
        let current = format!(
            "{:.2} {:.1} {:.3} {:.1}",
            self.viewport.camera_speed,
            self.viewport.fov,
            self.viewport.near_clip,
            self.viewport.far_clip,
        );
        let label = "Enter camera speed (0.1-20), FOV degrees (15-120), near clip, and far clip separated by spaces.";
        let Some(input) = prompt_text(owner, "Scene Camera Settings", label, &current, font) else {
            return Ok(());
        };
        let mut fields = input.split_whitespace();
        let parse = |val: Option<&str>| val.and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite());
        let (Some(speed), Some(fov), Some(near_clip), Some(far_clip)) = (
            parse(fields.next()),
            parse(fields.next()),
            parse(fields.next()),
            parse(fields.next()),
        ) else {
            return Err(label.into());
        };
        if fields.next().is_some() {
            return Err(label.into());
        }
        self.viewport.set_camera_settings(speed, fov, near_clip, far_clip);
        unsafe { InvalidateRect(self.viewport_window, null(), 0); }
        Ok(())
    }

    pub fn flush_viewport_edit(&mut self, folder: &Path) -> crate::cli::Result<()> {
        // Draw the draft during the drag and send only its final transform.
        if !self.command_ready() || self.viewport.editing_transform() { return Ok(()); }
        let Some(edit) = self.queued_edit.take() else {
            if let Some(redo) = self.history_request.take() { self.send(folder, if redo { "redo" } else { "undo" })?; }
            return Ok(());
        };
        let drag = self.queued_drag;
        let group = if drag != 0 { format!(" drag {drag}") } else { String::new() };
        if let ViewEdit::ColliderSize(id, [sx, sy, sz]) = edit {
            let Some(entity) = self.snapshot.as_ref().and_then(|s| s.entities.iter().find(|e| (e.id.0, e.id.1) == id)) else {
                self.visual_edit = None;
                return Ok(());
            };
            let o = numbers::<3>(&entity.collider_offset).unwrap_or([0., 0., 0.]);
            let trig = if entity.collider_trigger == "1" { "1" } else { "0" };
            let en = if entity.collider_enabled == "0" { "0" } else { "1" };
            let cmd = format!("collider {} {} {} {} {} {} {sx} {sy} {sz} {trig} {en}{group}", id.0, id.1, entity.collider_type, o[0], o[1], o[2]);
            if let Err(error) = self.send(folder, &cmd) {
                self.visual_edit = None;
                self.refresh_details();
                return Err(error);
            }
            return Ok(());
        }
        let (command, (index, generation), [x, y, z]) = match edit {
            ViewEdit::Position(id, vector) => ("position", id, vector),
            ViewEdit::Direction(id, vector) => ("direction", id, vector),
            ViewEdit::Rotation(id, vector) => ("rotation", id, vector),
            ViewEdit::Scale(id, vector) => ("scale", id, vector),
            ViewEdit::ColliderSize(_, _) => unreachable!(),
        };
        if let Err(error) = self.send(folder, &format!("{command} {index} {generation} {x} {y} {z}{group}")) {
            self.visual_edit = None;
            self.refresh_details();
            return Err(error);
        }
        Ok(())
    }

    pub fn viewport_input(&mut self, message: u32, data: isize) {
        self.viewport_input_at(self.active_view, message, data);
    }

    pub fn viewport_input_at(&mut self, index: usize, message: u32, data: isize) {
        let index = if index < self.visible_viewport_count() { index } else { 0 };
        if matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
            self.active_view = index;
        }
        if message == WM_LBUTTONDOWN { self.drag = self.drag.wrapping_add(1).max(1); }
        let mut rect = RECT::default();
        unsafe { GetClientRect(self.viewport_hwnd_at(index), &mut rect); }
        let objects = self.snapshot.as_ref().map_or(&[][..], |snapshot| snapshot.objects.as_slice());
        let selected = self.selected.map(|id| (id.0, id.1));
        let ready = self.command_ready() && self.queued_edit.is_none();
        let previous_tool = self.viewport_ref(index).tool;
        let was_player_camera = self.viewport_ref(index).preview_main_camera;
        let visual_edit = self.visual_edit;
        let mut redraw = false;
        let mut redraw_all = false;
        let action = Self::select_viewport_mut(&mut self.viewport, &mut self.extra_viewports, index).input(
            message,
            data,
            [rect.right as f32, rect.bottom as f32],
            objects,
            selected,
            visual_edit,
            ready,
        );
        match action {
            Some(ViewAction::Select(id)) if id == selected && self.selected_ids.len() <= 1 => {}
            Some(ViewAction::Select(id)) => {
                self.selected = id.map(|(index, generation)| EntityId(index, generation));
                self.selected_ids = self.selected.into_iter().collect();
                if self.selected.is_some() && !self.rows.iter().any(|row| Some(row.id) == self.selected) {
                    self.collapsed.clear();
                    self.clear_filter();
                }
                let row = self.rows.iter().position(|row| Some(row.id) == self.selected);
                unsafe {
                    SendMessageW(self.list, LB_SETSEL, 0, -1);
                    if let Some(r) = row {
                        SendMessageW(self.list, LB_SETSEL, 1, r as isize);
                        SendMessageW(self.list, LB_SETCARETINDEX, r, 0);
                    }
                }
                self.selected_stable = self.snapshot.as_ref().and_then(|snapshot| {
                    snapshot.entities.iter().find(|entity| Some(entity.id) == self.selected).map(|entity| entity.stable_id.clone())
                });
                self.selected_stables = self.selected_stable.iter().cloned().collect();
                self.refresh_details();
                redraw_all = true;
            }
            Some(ViewAction::SelectAdd(id)) => {
                let eid = EntityId(id.0, id.1);
                if let Some(pos) = self.selected_ids.iter().position(|x| *x == eid) {
                    self.selected_ids.remove(pos);
                } else {
                    self.selected_ids.push(eid);
                }
                self.selected = self.selected_ids.last().copied();
                unsafe {
                    SendMessageW(self.list, LB_SETSEL, 0, -1);
                    for (r, row) in self.rows.iter().enumerate() {
                        if self.selected_ids.contains(&row.id) {
                            SendMessageW(self.list, LB_SETSEL, 1, r as isize);
                        }
                    }
                }
                self.selected_stable = self.snapshot.as_ref().and_then(|snapshot| {
                    snapshot.entities.iter().find(|entity| Some(entity.id) == self.selected).map(|entity| entity.stable_id.clone())
                });
                self.selected_stables = self.snapshot.as_ref().map_or_else(Vec::new, |snapshot| {
                    self.selected_ids.iter().filter_map(|id| {
                        snapshot.entities.iter().find(|entity| entity.id == *id).map(|entity| entity.stable_id.clone())
                    }).collect()
                });
                self.refresh_details();
                redraw_all = true;
            }
            Some(ViewAction::SelectBox(ids, additive)) => {
                if !additive {
                    self.selected_ids.clear();
                }
                for id in ids {
                    let eid = EntityId(id.0, id.1);
                    if !self.selected_ids.contains(&eid) {
                        self.selected_ids.push(eid);
                    }
                }
                self.selected = self.selected_ids.last().copied();
                unsafe {
                    SendMessageW(self.list, LB_SETSEL, 0, -1);
                    for (r, row) in self.rows.iter().enumerate() {
                        if self.selected_ids.contains(&row.id) {
                            SendMessageW(self.list, LB_SETSEL, 1, r as isize);
                        }
                    }
                }
                self.selected_stable = self.snapshot.as_ref().and_then(|snapshot| {
                    snapshot.entities.iter().find(|entity| Some(entity.id) == self.selected).map(|entity| entity.stable_id.clone())
                });
                self.selected_stables = self.snapshot.as_ref().map_or_else(Vec::new, |snapshot| {
                    self.selected_ids.iter().filter_map(|id| {
                        snapshot.entities.iter().find(|entity| entity.id == *id).map(|entity| entity.stable_id.clone())
                    }).collect()
                });
                self.refresh_details();
                redraw_all = true;
            }
            Some(ViewAction::Edit(edit)) if self.visual_edit != Some(edit) => {
                let first_update = self.queued_edit.is_none();
                self.queued_edit = Some(edit);
                self.queued_drag = self.drag;
                self.visual_edit = self.queued_edit;
                if first_update { self.update_actions(); }
                redraw_all = true;
            }
            Some(ViewAction::Redraw) => redraw = true,
            Some(ViewAction::Edit(_)) | None => {}
        }
        if self.viewport_ref(index).tool != previous_tool {
            for control in &self.view_tools[5..] {
                unsafe { InvalidateRect(*control, null(), 0); }
            }
        }
        if self.viewport_ref(index).preview_main_camera != was_player_camera {
            self.sync_player_camera_label();
        }
        if redraw_all {
            self.invalidate_viewports();
        } else if redraw {
            unsafe { InvalidateRect(self.viewport_hwnd_at(index), null(), 0); }
        }
    }

    pub fn request_history(&mut self, redo: bool) {
        if self.connected { self.history_request = Some(redo); }
    }

    pub fn choose_camera(&mut self, owner: HWND, font: HFONT) {
        let lock_label = if self.viewport.rotation_locked {
            "Unlock Camera Rotation"
        } else {
            "Lock Camera Rotation"
        };
        let views = [
            "Perspective",
            "Orthographic",
            "Top",
            "Front",
            "Right",
            "Bottom",
            "Back",
            "Left",
            "Toggle Perspective / Orthographic",
            "Reset Camera Angle",
            lock_label,
            if self.viewport.mode_2d { "Exit 2D Mode" } else { "2D Mode" },
            "Camera Settings...",
            "Layout: Single View",
            "Layout: Split (Perspective + Top)",
            "Layout: Quad (4 Views)",
            if self.viewport.scroll_orbit {
                "Two-finger Orbit in Edit Tools: On"
            } else {
                "Two-finger Orbit in Edit Tools: Off"
            },
        ];
        let options = views.iter().enumerate().map(|(i, name)| PickerEntry {
            label: (*name).to_owned(),
            detail: if i == 16 { "Scroll or swipe to orbit while Move, Rotate, or Scale is active. Ctrl+scroll zooms.".into() } else { String::new() },
            action: PickerAction::Command(i),
        }).collect();
        if let Some(PickerAction::Command(i)) = show_picker(owner, "Scene View", "Filter views", options, None, font) {
            if i == 16 {
                let enabled = !self.viewport.scroll_orbit;
                self.viewport.scroll_orbit = enabled;
                for viewport in &mut self.extra_viewports {
                    viewport.scroll_orbit = enabled;
                }
                self.invalidate_viewports();
                return;
            }
            let idx = self.active_view;
            let mut rect = RECT::default();
            unsafe { GetClientRect(self.viewport_hwnd_at(idx), &mut rect); }
            let size = [rect.right as f32, rect.bottom as f32];
            let objects = self.snapshot.as_ref().map_or(&[][..], |snapshot| snapshot.objects.as_slice());
            let selected = self.selected.map(|id| (id.0, id.1));
            let visual_edit = self.visual_edit;
            let vp = Self::select_viewport_mut(&mut self.viewport, &mut self.extra_viewports, idx);
            match i {
                8 => vp.toggle_projection(size, objects, selected, visual_edit),
                9 => vp.reset_angle(size, objects, selected, visual_edit),
                10 => vp.rotation_locked = !vp.rotation_locked,
                11 => { self.toggle_2d_mode(); return; }
                12 => { let _ = self.edit_camera_settings(owner, font); return; }
                13 => { self.set_view_layout(ViewLayout::Single); return; }
                14 => { self.set_view_layout(ViewLayout::Split); return; }
                15 => { self.set_view_layout(ViewLayout::Quad); return; }
                _ => vp.set_camera(i, size, objects, selected, visual_edit),
            }
            self.sync_player_camera_label();
            unsafe {
                if self.viewport_ref(idx).tool == scene_viewport::Tool::Navigate {
                    SetFocus(self.viewport_hwnd_at(idx));
                }
                InvalidateRect(self.viewport_hwnd_at(idx), null(), 0);
            }
        }
    }

    pub unsafe fn draw_viewport_at(&mut self, index: usize, item: &DRAWITEMSTRUCT, font: HFONT) {
        let objects = self.snapshot.as_ref().map_or(&[][..], |snapshot| snapshot.objects.as_slice());
        let selected = self.selected.map(|id| (id.0, id.1));
        let visual_edit = self.visual_edit;
        let status = (!self.connected).then_some(self.message);
        Self::select_viewport_mut(&mut self.viewport, &mut self.extra_viewports, index)
            .draw(item, font, objects, selected, visual_edit, status);
    }

    pub fn edit(&mut self, button: usize, folder: &Path, owner: HWND, font: HFONT) -> crate::cli::Result<()> {
        let Some(snapshot) = self.snapshot.as_ref().filter(|_| self.command_ready() && self.queued_edit.is_none()) else {
            return Ok(());
        };
        let command = match button {
            ids::SCENE_APPLY if snapshot.drafts > 0 => "save".to_owned(),
            ids::SCENE_REVERT if snapshot.drafts > 0 => "discard".to_owned(),
            ids::SCENE_LIGHT_SETTINGS => {
                let Some(entity) = self.selected_entity().filter(|entity| entity.editable & 32 != 0) else { return Ok(()); };
                let point = entity.kind == "Point Light";
                let label = if point { "Enter #RRGGBB, enabled (1 or 0), then range from 0.001 to 1000000. Separate with spaces." }
                    else { "Enter #RRGGBB and enabled (1 or 0), separated by a space." };
                let Some(input) = prompt_text(owner, "Light Settings", label, &entity.light_settings, font) else { return Ok(()); };
                let mut fields = input.split_whitespace();
                let color = fields.next().unwrap_or_default();
                let enabled = fields.next().unwrap_or_default();
                let range = if point { fields.next().unwrap_or_default() } else { "" };
                if fields.next().is_some() { return Err(label.into()); }
                let values = light_values(color, enabled, range, point)?;
                format!("light {} {} {values}", entity.id.0, entity.id.1)
            }
            ids::SCENE_POSITION | ids::SCENE_LIGHT | ids::SCENE_ROTATION | ids::SCENE_SCALE | ids::SCENE_LIGHT_DIRECTION => {
                let Some(entity) = self.selected_entity() else { return Ok(()); };
                let (property, title, label) = match button {
                    ids::SCENE_POSITION => (Property::Position, "Move Live", "Enter local X Y Z separated by spaces."),
                    ids::SCENE_ROTATION => (Property::Rotation, "Rotate Live", "Enter local X Y Z angles in degrees."),
                    ids::SCENE_SCALE => (Property::Scale, "Scale Live", "Enter local X Y Z scale. Absolute values from 0.001 to 10000."),
                    ids::SCENE_LIGHT_DIRECTION => (Property::Direction, "Light Direction", "Enter world X Y Z for the direction light travels."),
                    _ => (Property::Intensity, "Light Intensity", "Enter a light intensity from 0 to 1000."),
                };
                let (initial, mask) = entity.field(property);
                if entity.editable & mask == 0 { return Ok(()); }
                let Some(input) = prompt_text(owner, title, label, initial, font) else { return Ok(()); };
                entity.command(property, &input)?
            }
            _ => return Ok(()),
        };
        self.send(folder, &command)
    }

    pub fn edit_hierarchy(&mut self, button: usize, folder: &Path, root: &Path, owner: HWND, font: HFONT) -> crate::cli::Result<()> {
        if !self.command_ready() || self.queued_edit.is_some() { return Ok(()); }
        let Some(snapshot) = &self.snapshot else { return Ok(()); };
        if button == ids::SCENE_ADD_ENTITY {
            if snapshot.total >= ENTITY_LIMIT { return Ok(()); }
            let types = [
                ("Empty 3D Entity", "Group other entities", "empty", "Entity"),
                ("Mesh", "Place an OBJ or Zenith model from this project", "mesh", "Mesh"),
                ("Point Light", "Light with a position and range", "point", "Point Light"),
                ("Directional Light", "Light with a world-space direction", "sun", "Directional Light"),
                ("Camera 3D", "Player or cutscene camera", "camera", "Camera"),
            ];
            let entries = types.iter().enumerate().map(|(i, (label, detail, _, _))| PickerEntry {
                label: (*label).to_owned(), detail: (*detail).to_owned(), action: PickerAction::Command(i),
            }).collect();
            let Some(PickerAction::Command(i)) = show_picker(owner, "Add Entity", "Filter entity types", entries, None, font) else { return Ok(()); };
            let (_, _, kind, default) = types[i];
            let asset = if kind == "mesh" {
                let paths = crate::project::project_files(root, false).files;
                let assets = paths.iter().filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("obj") || ext.eq_ignore_ascii_case("zmodel")))
                    .filter_map(|path| path.strip_prefix(root).ok()?.to_str())
                    .map(|value| value.replace('\\', "/")).filter(|value| valid_scene_text(value)).collect::<Vec<_>>();
                let entries = assets.iter().enumerate().map(|(i, path)| PickerEntry {
                    label: path.clone(), detail: String::new(), action: PickerAction::Command(i),
                }).collect();
                let Some(PickerAction::Command(i)) = show_picker(owner, "Choose Project Mesh", "Filter OBJ and Zenith models", entries, None, font) else { return Ok(()); };
                assets[i].clone()
            } else { String::new() };
            let default = (1..=ENTITY_LIMIT + 1).map(|number| {
                if number == 1 { default.to_owned() } else { format!("{default} {number}") }
            }).find(|name| !snapshot.entities.iter().any(|entity| entity.name == *name)).unwrap_or_else(|| default.to_owned());
            let Some(name) = prompt_text(owner, "Name Entity", "Enter a unique scene name for the new entity.", &default, font) else { return Ok(()); };
            let name = name.trim();
            if !valid_scene_text(name) || snapshot.entities.iter().any(|entity| entity.name == name) {
                return Err("Enter a unique entity name of at most 240 bytes.".into());
            }
            self.send(folder, &format!("create {} {kind} {}", quote_scene_text(name), quote_scene_text(&asset)))?;
            self.pending_selection = Some(name.to_owned());
        } else if button == ids::SCENE_RENAME_ENTITY {
            let Some(entity) = self.selected_entity().filter(|entity| entity.editable & 512 != 0) else { return Ok(()); };
            let Some(name) = prompt_text(owner, "Rename Entity", "Enter a new name for this entity.", &entity.name, font) else { return Ok(()); };
            let name = name.trim();
            if !valid_scene_text(name) {
                return Err("Enter a valid entity name of at most 240 bytes.".into());
            }
            if name == entity.name { return Ok(()); }
            self.send(folder, &format!("rename {} {} {}", entity.id.0, entity.id.1, quote_scene_text(name)))?;
        } else if button == ids::SCENE_DUPLICATE_ENTITY {
            let targets = self.selected_entities();
            if targets.is_empty() { return Ok(()); }
            let args = targets.iter().map(|e| format!("{} {}", e.id.0, e.id.1)).collect::<Vec<_>>().join(" ");
            self.send(folder, &format!("duplicate {args}"))?;
        } else if button == ids::SCENE_DELETE_ENTITY {
            let targets = self.selected_entities();
            if targets.is_empty() { return Ok(()); }
            let args = targets.iter().map(|e| format!("{} {}", e.id.0, e.id.1)).collect::<Vec<_>>().join(" ");
            self.send(folder, &format!("delete {args}"))?;
        } else if button == ids::SCENE_SAVE_BRANCH {
            let Some(entity) = self.selected_entity().filter(|entity| entity.editable & 512 != 0) else { return Ok(()); };
            let slug: String = entity.name.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch.to_ascii_lowercase() } else { '_' }).collect();
            let default_path = format!("scenes/{}.zscene.zen", slug.trim_matches('_'));
            let Some(rel_path) = prompt_text(owner, "Save Reusable Scene", "Enter a project-relative .zscene.zen path.", &default_path, font) else { return Ok(()); };
            let rel_path = rel_path.trim().replace('\\', "/");
            if !valid_scene_text(&rel_path) || !rel_path.to_ascii_lowercase().ends_with(".zscene.zen") {
                return Err("Enter a valid project-relative .zscene.zen path.".into());
            }
            self.send(folder, &format!("save_branch {} {} {}", entity.id.0, entity.id.1, quote_scene_text(&rel_path)))?;
        } else if button == ids::SCENE_ADD_COLLIDER {
            let Some(entity) = self.selected_entity().filter(|entity| entity.editable & 256 != 0) else { return Ok(()); };
            let shapes = [
                ("Box Collider", "Axis-aligned box collision shape", "box", "1 1 1"),
                ("Sphere Collider", "Spherical collision shape", "sphere", "0.5 0.5 0.5"),
                ("Capsule Collider", "Capsule collision shape", "capsule", "0.5 2 0.5"),
            ];
            let entries = shapes.iter().enumerate().map(|(i, (label, detail, _, _))| PickerEntry {
                label: (*label).to_owned(), detail: (*detail).to_owned(), action: PickerAction::Command(i),
            }).collect();
            let Some(PickerAction::Command(i)) = show_picker(owner, "Add Collider", "Choose collision shape", entries, None, font) else { return Ok(()); };
            let (_, _, kind, size) = shapes[i];
            self.send(folder, &format!("collider {} {} {kind} 0 0 0 {size} 0 1", entity.id.0, entity.id.1))?;
        } else if button == ids::SCENE_PLACE_SCENE {
            let paths = crate::project::project_files(root, false).files;
            let scenes = paths.iter()
                .filter_map(|path| path.strip_prefix(root).ok()?.to_str())
                .map(|value| value.replace('\\', "/"))
                .filter(|value| value.to_ascii_lowercase().ends_with(".zscene.zen") && valid_scene_text(value))
                .collect::<Vec<_>>();
            if scenes.is_empty() {
                return Err("No saved .zscene.zen reusable scenes found. Use Save Branch first.".into());
            }
            let entries = scenes.iter().enumerate().map(|(i, path)| PickerEntry {
                label: path.clone(), detail: String::new(), action: PickerAction::Command(i),
            }).collect();
            let Some(PickerAction::Command(i)) = show_picker(owner, "Place Reusable Scene", "Filter .zscene.zen files", entries, None, font) else { return Ok(()); };
            self.send(folder, &format!("place_scene {}", quote_scene_text(&scenes[i])))?;
        } else {
            let targets_sel = self.selected_entities();
            if targets_sel.is_empty() || !targets_sel.iter().all(|entity| entity.editable & 128 != 0) { return Ok(()); }
            let selected_set: HashSet<_> = targets_sel.iter().map(|e| e.id).collect();
            let links = snapshot.entities.iter().map(|entity| (entity.id, entity.parent)).collect::<HashMap<_, _>>();
            let mut candidates = snapshot.entities.iter().filter(|candidate| {
                candidate.editable & 256 != 0
                    && !std::iter::successors(Some(candidate.id), |id| links.get(id).copied())
                        .take(links.len()).any(|id| selected_set.contains(&id))
            }).collect::<Vec<_>>();
            candidates.sort_by_key(|entity| (&entity.name, entity.id.0));
            let mut targets = vec![EntityId(0, 0)];
            let mut entries = vec![PickerEntry {
                label: "Scene root".into(), detail: "Remove the parent".into(), action: PickerAction::Command(0),
            }];
            for candidate in candidates {
                entries.push(PickerEntry {
                    label: candidate.name.clone(), detail: format!("{}   #{}/{}", candidate.kind, candidate.id.0, candidate.id.1),
                    action: PickerAction::Command(targets.len()),
                });
                targets.push(candidate.id);
            }
            let Some(PickerAction::Command(i)) = show_picker(owner, "Change Parent", "Filter parents", entries, None, font) else { return Ok(()); };
            let parent = targets[i];
            let child_ids: Vec<_> = targets_sel.iter().filter(|e| e.parent != parent).map(|e| e.id).collect();
            if child_ids.is_empty() { return Ok(()); }
            self.reparent_ids(folder, &child_ids, parent)?;
        }
        Ok(())
    }

    fn reparent_ids(&mut self, folder: &Path, child_ids: &[EntityId], parent: EntityId) -> crate::cli::Result<()> {
        let Some(snapshot) = &self.snapshot else { return Ok(()); };
        let links = snapshot.entities.iter().map(|entity| (entity.id, entity.parent)).collect::<HashMap<_, _>>();
        let by_id: HashMap<_, _> = snapshot.entities.iter().map(|entity| (entity.id, entity.stable_id.clone())).collect();
        let ancestors: Vec<_> = std::iter::successors(Some(parent), |id| links.get(id).copied())
            .take(links.len())
            .filter_map(|id| by_id.get(&id).cloned())
            .collect();
        if child_ids.len() == 1 {
            let child = child_ids[0];
            self.send(folder, &format!("reparent {} {} {} {}", child.0, child.1, parent.0, parent.1))?;
        } else {
            let args = child_ids.iter().map(|c| format!("{} {}", c.0, c.1)).collect::<Vec<_>>().join(" ");
            self.send(folder, &format!("reparent_many {} {} {args}", parent.0, parent.1))?;
        }
        for sid in ancestors {
            self.collapsed.remove(&sid);
        }
        Ok(())
    }

    pub fn finish_hierarchy_drag(&mut self, target_row_plus_1: usize, folder: &Path) -> crate::cli::Result<()> {
        if !self.command_ready() || self.queued_edit.is_some() { return Ok(()); }
        let parent = if target_row_plus_1 == 0 {
            EntityId(0, 0)
        } else if let Some(row) = self.rows.get(target_row_plus_1 - 1) {
            row.id
        } else {
            return Ok(());
        };
        let child_ids: Vec<_> = self.selected_entities().into_iter()
            .filter(|e| e.editable & 128 != 0 && e.id != parent && e.parent != parent)
            .map(|e| e.id)
            .collect();
        if child_ids.is_empty() { return Ok(()); }
        self.reparent_ids(folder, &child_ids, parent)
    }

    fn send(&mut self, folder: &Path, command: &str) -> crate::cli::Result<()> {
        let sequence = self.sent + 1;
        if let Some(direct) = self.direct_scene.as_mut() {
            direct.apply_command(command)?;
            let snapshot = direct.to_snapshot(sequence);
            self.sent = sequence;
            self.snapshot = Some(snapshot);
            self.connected = true;
            if self.queued_edit.is_none() {
                self.visual_edit = None;
            }
            self.refresh();
            return Ok(());
        }
        crate::session::write_atomic(&folder.join("scene-request.tsv"), format!("{sequence} {command}\n").as_bytes())?;
        self.sent = sequence;
        self.update_actions();
        Ok(())
    }

    pub fn select(&mut self, toggle: bool) {
        let count = unsafe { SendMessageW(self.list, LB_GETSELCOUNT, 0, 0) };
        let mut indices = if count > 0 {
            let mut buf = vec![0i32; count as usize];
            let got = unsafe { SendMessageW(self.list, LB_GETSELITEMS, buf.len(), buf.as_mut_ptr() as isize) };
            buf.truncate(got.max(0) as usize);
            buf
        } else {
            let single = unsafe { SendMessageW(self.list, LB_GETCURSEL, 0, 0) } as i32;
            if single >= 0 { vec![single] } else { Vec::new() }
        };
        let caret = unsafe { SendMessageW(self.list, LB_GETCARETINDEX, 0, 0) } as usize;
        let primary_idx = if self.rows.get(caret).is_some() && indices.contains(&(caret as i32)) {
            caret
        } else if let Some(&first) = indices.first() {
            first as usize
        } else {
            return;
        };
        let Some(row) = self.rows.get(primary_idx) else { return; };
        let changed = self.selected != Some(row.id) || self.selected_ids.len() != indices.len();
        self.selected = Some(row.id);
        self.selected_ids = indices.drain(..).filter_map(|i| self.rows.get(i as usize).map(|r| r.id)).collect();
        self.selected_stable = self.snapshot.as_ref().and_then(|snapshot| {
            snapshot.entities.iter().find(|entity| entity.id == row.id).map(|entity| entity.stable_id.clone())
        });
        self.selected_stables = self.snapshot.as_ref().map_or_else(Vec::new, |snapshot| {
            self.selected_ids.iter().filter_map(|id| {
                snapshot.entities.iter().find(|entity| entity.id == *id).map(|entity| entity.stable_id.clone())
            }).collect()
        });
        if toggle && row.has_children && read_text(self.filter).trim().is_empty() {
            if let Some(sid) = self.selected_stable.clone() {
                if !self.collapsed.remove(&sid) {
                    self.collapsed.insert(sid);
                }
            }
            self.refresh();
        } else if changed {
            self.refresh_details();
        }
    }

    pub unsafe fn draw_row(&self, item: &DRAWITEMSTRUCT, font: HFONT, small_font: HFONT) {
        let selected = item.itemState & ODS_SELECTED != 0;
        let drop_highlight = HIERARCHY_DRAG.with(|state| {
            let s = state.get();
            s.dragging && s.drop_row == item.itemID as isize
        });
        fill_rect(
            item.hDC,
            &item.rcItem,
            if drop_highlight || selected { accent_soft() } else { bg() },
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

fn valid_scene_text(value: &str) -> bool {
    !value.is_empty() && value.len() <= 240 && !value.bytes().any(|byte| byte < 32 || byte == 127)
}

fn quote_scene_text(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

#[derive(Clone, Copy, Default)]
struct HierarchyDragState {
    pressed: bool,
    dragging: bool,
    start_x: i32,
    start_y: i32,
    drop_row: isize,
}

thread_local! {
    static HIERARCHY_DRAG: std::cell::Cell<HierarchyDragState> = const { std::cell::Cell::new(HierarchyDragState {
        pressed: false, dragging: false, start_x: 0, start_y: 0, drop_row: -2,
    }) };
}

unsafe extern "system" fn hierarchy_list_proc(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match message {
        WM_LBUTTONDOWN => {
            let x = (l & 0xffff) as i16 as i32;
            let y = ((l >> 16) & 0xffff) as i16 as i32;
            HIERARCHY_DRAG.with(|state| {
                state.set(HierarchyDragState {
                    pressed: true,
                    dragging: false,
                    start_x: x,
                    start_y: y,
                    drop_row: -2,
                });
            });
        }
        WM_MOUSEMOVE => {
            let x = (l & 0xffff) as i16 as i32;
            let y = ((l >> 16) & 0xffff) as i16 as i32;
            let handled = HIERARCHY_DRAG.with(|state| {
                let mut s = state.get();
                if !s.pressed || (w & 1) == 0 {
                    return false;
                }
                if !s.dragging && ((x - s.start_x).abs() > 6 || (y - s.start_y).abs() > 6) {
                    s.dragging = true;
                    SetCapture(hwnd);
                }
                if s.dragging {
                    let hit = SendMessageW(hwnd, LB_ITEMFROMPOINT, 0, (((y as u16 as u32) << 16) | (x as u16 as u32)) as isize);
                    let next_drop = if (hit >> 16) == 0 { (hit & 0xffff) as isize } else { -1 };
                    if next_drop != s.drop_row {
                        s.drop_row = next_drop;
                        InvalidateRect(hwnd, null(), 0);
                    }
                    state.set(s);
                    return true;
                }
                state.set(s);
                false
            });
            if handled { return 0; }
        }
        WM_LBUTTONUP => {
            let result = HIERARCHY_DRAG.with(|state| {
                let s = state.get();
                state.set(HierarchyDragState { pressed: false, dragging: false, start_x: 0, start_y: 0, drop_row: -2 });
                s.dragging.then_some(s.drop_row)
            });
            if let Some(target) = result {
                if GetCapture() == hwnd { ReleaseCapture(); }
                InvalidateRect(hwnd, null(), 0);
                let wparam = if target < 0 { 0 } else { (target as usize) + 1 };
                PostMessageW(GetParent(hwnd), HIERARCHY_DROP_MESSAGE, wparam, 0);
                return 0;
            }
        }
        WM_CAPTURECHANGED => {
            HIERARCHY_DRAG.with(|state| {
                state.set(HierarchyDragState { pressed: false, dragging: false, start_x: 0, start_y: 0, drop_row: -2 });
            });
            InvalidateRect(hwnd, null(), 0);
        }
        _ => {}
    }
    DefSubclassProc(hwnd, message, w, l)
}

#[derive(Clone)]
struct DirectNode {
    node_id: String,
    parent_node: String,
    name: String,
    create_type: String,
    create_asset: String,
    position: [f32; 3],
    rotation: [f32; 3],
    scale: [f32; 3],
    direction: [f32; 3],
    intensity: f32,
    light_color: String,
    light_enabled: bool,
    light_range: f32,
    mesh_tint: String,
    mesh_visible: bool,
}

impl Default for DirectNode {
    fn default() -> Self {
        Self {
            node_id: String::new(),
            parent_node: String::new(),
            name: "Entity".into(),
            create_type: "empty".into(),
            create_asset: String::new(),
            position: [0., 0., 0.],
            rotation: [0., 0., 0.],
            scale: [1., 1., 1.],
            direction: [0., -1., 0.],
            intensity: 1.,
            light_color: "#FFFFFF".into(),
            light_enabled: true,
            light_range: 10.,
            mesh_tint: "#FFFFFF".into(),
            mesh_visible: true,
        }
    }
}

struct DirectPrefabScene {
    path: std::path::PathBuf,
    nodes: Vec<DirectNode>,
    undo: Vec<Vec<DirectNode>>,
    redo: Vec<Vec<DirectNode>>,
    dirty: bool,
    status: String,
}

impl DirectPrefabScene {
    fn load(path: &Path) -> crate::cli::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        let mut lines = text.lines();
        if lines.next().map(str::trim) != Some("// ZENITH_REUSABLE_SCENE_V1") {
            return Err("Unsupported reusable scene header.".into());
        }
        let mut nodes = Vec::new();
        let mut current: Option<DirectNode> = None;
        for raw in lines {
            let t = raw.trim();
            if t.is_empty() || t.starts_with("//") { continue; }
            if current.is_none() {
                if t.starts_with("Void ") && t.ends_with('{') {
                    current = Some(DirectNode::default());
                    continue;
                }
                return Err("Invalid reusable scene block.".into());
            }
            if t == "}" {
                let node = current.take().unwrap();
                if node.node_id.is_empty() { return Err("Reusable scene node missing nodeId.".into()); }
                nodes.push(node);
                continue;
            }
            let Some(stmt) = t.strip_suffix(';') else { return Err("Missing semicolon in reusable scene.".into()); };
            let Some((lhs, rhs)) = stmt.split_once('=') else { return Err("Invalid assignment in reusable scene.".into()); };
            let mut lhs_parts = lhs.split_whitespace();
            let (_ty, field) = (lhs_parts.next().unwrap_or(""), lhs_parts.next().unwrap_or(""));
            let rhs = rhs.trim();
            let node = current.as_mut().unwrap();
            let unquote = |s: &str| -> Option<String> {
                let s = s.strip_prefix('"')?.strip_suffix('"')?;
                Some(s.replace("\\\"", "\"").replace("\\\\", "\\"))
            };
            let parse_vec3 = |s: &str| -> Option<[f32; 3]> {
                let inner = s.strip_prefix("Vec3")?.trim().strip_prefix('(')?.strip_suffix(')')?;
                let mut parts = inner.split(',').map(|p| p.trim().parse::<f32>().ok());
                Some([parts.next()??, parts.next()??, parts.next()??])
            };
            match field {
                "nodeId" => if let Some(v) = unquote(rhs) { node.node_id = v; },
                "parentNode" => if let Some(v) = unquote(rhs) { node.parent_node = v; },
                "name" => if let Some(v) = unquote(rhs) { node.name = v; },
                "createType" => if let Some(v) = unquote(rhs) { node.create_type = v; },
                "createAsset" => if let Some(v) = unquote(rhs) { node.create_asset = v; },
                "position" => if let Some(v) = parse_vec3(rhs) { node.position = v; },
                "rotation" => if let Some(v) = parse_vec3(rhs) { node.rotation = v; },
                "scale" => if let Some(v) = parse_vec3(rhs) { node.scale = v; },
                "direction" => if let Some(v) = parse_vec3(rhs) { node.direction = v; },
                "lightIntensity" => if let Ok(v) = rhs.parse::<f32>() { node.intensity = v; },
                "lightColor" => if let Some(v) = unquote(rhs) { node.light_color = v; },
                "lightEnabled" => node.light_enabled = rhs == "true",
                "lightRange" => if let Ok(v) = rhs.parse::<f32>() { node.light_range = v; },
                "meshTint" => if let Some(v) = unquote(rhs) { node.mesh_tint = v; },
                "meshVisible" => node.mesh_visible = rhs == "true",
                _ => {}
            }
        }
        if nodes.is_empty() { return Err("Reusable scene has no nodes.".into()); }
        Ok(Self {
            path: path.to_path_buf(),
            nodes,
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
            status: "Reusable scene loaded directly.".into(),
        })
    }

    fn save(&mut self) -> crate::cli::Result<()> {
        let mut out = String::from("// ZENITH_REUSABLE_SCENE_V1\n");
        for (i, n) in self.nodes.iter().enumerate() {
            out.push_str(&format!("Void prefabNode{}() {{\n", i + 1));
            out.push_str(&format!("    String nodeId = {};\n", quote_scene_text(&n.node_id)));
            if !n.parent_node.is_empty() {
                out.push_str(&format!("    String parentNode = {};\n", quote_scene_text(&n.parent_node)));
            }
            out.push_str(&format!("    String name = {};\n", quote_scene_text(&n.name)));
            out.push_str(&format!("    String createType = {};\n", quote_scene_text(&n.create_type)));
            if !n.create_asset.is_empty() {
                out.push_str(&format!("    String createAsset = {};\n", quote_scene_text(&n.create_asset)));
            }
            out.push_str(&format!("    Vec3 position = Vec3({}, {}, {});\n", n.position[0], n.position[1], n.position[2]));
            out.push_str(&format!("    Vec3 rotation = Vec3({}, {}, {});\n", n.rotation[0], n.rotation[1], n.rotation[2]));
            out.push_str(&format!("    Vec3 scale = Vec3({}, {}, {});\n", n.scale[0], n.scale[1], n.scale[2]));
            if n.create_type == "sun" {
                out.push_str(&format!("    Vec3 direction = Vec3({}, {}, {});\n", n.direction[0], n.direction[1], n.direction[2]));
            }
            if n.create_type == "point" || n.create_type == "sun" {
                out.push_str(&format!("    Float lightIntensity = {};\n", n.intensity));
                out.push_str(&format!("    String lightColor = {};\n", quote_scene_text(&n.light_color)));
                out.push_str(&format!("    Bool lightEnabled = {};\n", if n.light_enabled { "true" } else { "false" }));
                if n.create_type == "point" {
                    out.push_str(&format!("    Float lightRange = {};\n", n.light_range));
                }
            }
            if n.create_type == "mesh" {
                out.push_str(&format!("    String meshTint = {};\n", quote_scene_text(&n.mesh_tint)));
                out.push_str(&format!("    Bool meshVisible = {};\n", if n.mesh_visible { "true" } else { "false" }));
            }
            out.push_str("}\n");
        }
        crate::session::write_atomic(&self.path, out.as_bytes())?;
        self.dirty = false;
        self.undo.clear();
        self.redo.clear();
        self.status = "Saved reusable scene.".into();
        Ok(())
    }

    fn apply_command(&mut self, command: &str) -> crate::cli::Result<()> {
        let mut parts = command.split_whitespace();
        let cmd = parts.next().unwrap_or("");
        match cmd {
            "save" => return self.save(),
            "discard" => {
                let reloaded = Self::load(&self.path)?;
                self.nodes = reloaded.nodes;
                self.undo.clear();
                self.redo.clear();
                self.dirty = false;
                self.status = "Reverted live edits.".into();
                return Ok(());
            }
            "undo" => {
                if let Some(prev) = self.undo.pop() {
                    self.redo.push(self.nodes.clone());
                    self.nodes = prev;
                    self.dirty = !self.undo.is_empty();
                    self.status = "Undid scene edit.".into();
                }
                return Ok(());
            }
            "redo" => {
                if let Some(next) = self.redo.pop() {
                    self.undo.push(self.nodes.clone());
                    self.nodes = next;
                    self.dirty = true;
                    self.status = "Redid scene edit.".into();
                }
                return Ok(());
            }
            "place_scene" => {
                let rest = command.split_once(' ').map(|(_, r)| r.trim()).unwrap_or("");
                let rel = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(rest);
                if rel.is_empty() { return Err("Missing reusable scene path.".into()); }
                let candidate = self.path.parent().unwrap_or_else(|| Path::new(".")).join(rel);
                let target = if candidate.is_file() { candidate } else { Path::new(rel).to_path_buf() };
                let loaded = Self::load(&target)?;
                self.undo.push(self.nodes.clone());
                self.redo.clear();
                let mut id_map = HashMap::new();
                let mut counter = 1usize;
                for node in &loaded.nodes {
                    let mut nid = format!("node_{counter}");
                    while self.nodes.iter().any(|n| n.node_id == nid) || id_map.values().any(|v| v == &nid) {
                        counter += 1;
                        nid = format!("node_{counter}");
                    }
                    id_map.insert(node.node_id.clone(), nid);
                }
                for mut node in loaded.nodes {
                    node.node_id = id_map.get(&node.node_id).cloned().unwrap_or(node.node_id);
                    if !node.parent_node.is_empty() {
                        node.parent_node = id_map.get(&node.parent_node).cloned().unwrap_or(node.parent_node);
                    }
                    self.nodes.push(node);
                }
                self.dirty = true;
                self.status = format!("Placed {rel}.");
                return Ok(());
            }
            "create" => {
                let kind = parts.next().unwrap_or("empty");
                let rest = command.splitn(3, ' ').nth(2).unwrap_or("").trim();
                let mut quoted = Vec::new();
                let mut cur = String::new();
                let mut in_q = false;
                let mut esc = false;
                for ch in rest.chars() {
                    if esc { cur.push(ch); esc = false; }
                    else if ch == '\\' { esc = true; }
                    else if ch == '"' {
                        if in_q { quoted.push(std::mem::take(&mut cur)); }
                        in_q = !in_q;
                    } else if in_q {
                        cur.push(ch);
                    }
                }
                let name = quoted.first().cloned().unwrap_or_else(|| "Entity".into());
                let asset = quoted.get(1).cloned().unwrap_or_default();
                self.undo.push(self.nodes.clone());
                self.redo.clear();
                let mut n = 1usize;
                let mut node_id = format!("node_{n}");
                while self.nodes.iter().any(|nd| nd.node_id == node_id) {
                    n += 1;
                    node_id = format!("node_{n}");
                }
                self.nodes.push(DirectNode {
                    node_id,
                    parent_node: String::new(),
                    name,
                    create_type: kind.to_owned(),
                    create_asset: asset,
                    scale: [1., 1., 1.],
                    intensity: 1.0,
                    light_color: "#FFFFFF".into(),
                    light_enabled: true,
                    light_range: 10.0,
                    mesh_tint: "#FFFFFF".into(),
                    mesh_visible: true,
                    ..Default::default()
                });
                self.dirty = true;
                self.status = "Created entity in reusable scene.".into();
                return Ok(());
            }
            "delete" => {
                let indices: Vec<usize> = parts
                    .step_by(2)
                    .filter_map(|s| s.parse::<usize>().ok()?.checked_sub(1))
                    .filter(|&i| i < self.nodes.len())
                    .collect();
                if indices.is_empty() { return Ok(()); }
                self.undo.push(self.nodes.clone());
                self.redo.clear();
                let mut doomed: HashSet<String> = indices.iter().map(|&i| self.nodes[i].node_id.clone()).collect();
                loop {
                    let before = doomed.len();
                    for n in &self.nodes {
                        if !n.parent_node.is_empty() && doomed.contains(&n.parent_node) {
                            doomed.insert(n.node_id.clone());
                        }
                    }
                    if doomed.len() == before { break; }
                }
                self.nodes.retain(|n| !doomed.contains(&n.node_id));
                self.dirty = true;
                self.status = "Deleted entity branch.".into();
                return Ok(());
            }
            "duplicate" => {
                let indices: Vec<usize> = parts
                    .step_by(2)
                    .filter_map(|s| s.parse::<usize>().ok()?.checked_sub(1))
                    .filter(|&i| i < self.nodes.len())
                    .collect();
                if indices.is_empty() { return Ok(()); }
                self.undo.push(self.nodes.clone());
                self.redo.clear();
                let mut branch_ids: HashSet<String> = indices.iter().map(|&i| self.nodes[i].node_id.clone()).collect();
                loop {
                    let before = branch_ids.len();
                    for n in &self.nodes {
                        if !n.parent_node.is_empty() && branch_ids.contains(&n.parent_node) {
                            branch_ids.insert(n.node_id.clone());
                        }
                    }
                    if branch_ids.len() == before { break; }
                }
                let mut remap = HashMap::new();
                for n in &self.nodes {
                    if branch_ids.contains(&n.node_id) {
                        let mut k = 2usize;
                        let mut nid = format!("{}_{k}", n.node_id);
                        while self.nodes.iter().any(|e| e.node_id == nid) || remap.values().any(|v| v == &nid) {
                            k += 1;
                            nid = format!("{}_{k}", n.node_id);
                        }
                        remap.insert(n.node_id.clone(), nid);
                    }
                }
                let clones: Vec<DirectNode> = self.nodes.iter().filter(|n| branch_ids.contains(&n.node_id)).map(|n| {
                    let mut c = n.clone();
                    c.node_id = remap[&n.node_id].clone();
                    if let Some(new_p) = remap.get(&n.parent_node) {
                        c.parent_node = new_p.clone();
                    } else {
                        c.position[0] += 1.0;
                    }
                    c.name = format!("{} Copy", c.name);
                    c
                }).collect();
                self.nodes.extend(clones);
                self.dirty = true;
                self.status = "Duplicated entity branch.".into();
                return Ok(());
            }
            "reparent" | "reparent_many" => {
                let nums: Vec<usize> = parts.filter_map(|s| s.parse::<usize>().ok()).collect();
                if nums.len() < 4 || nums.len() % 2 != 0 { return Ok(()); }
                let (children_nums, parent_pair) = nums.split_at(nums.len() - 2);
                let parent_id = parent_pair[0].checked_sub(1).and_then(|pi| self.nodes.get(pi)).map(|n| n.node_id.clone()).unwrap_or_default();
                self.undo.push(self.nodes.clone());
                self.redo.clear();
                for pair in children_nums.chunks_exact(2) {
                    if let Some(ci) = pair[0].checked_sub(1).filter(|&i| i < self.nodes.len()) {
                        let cid = self.nodes[ci].node_id.clone();
                        if cid != parent_id {
                            self.nodes[ci].parent_node = parent_id.clone();
                        }
                    }
                }
                self.dirty = true;
                self.status = "Reparented entity.".into();
                return Ok(());
            }
            _ => {}
        }
        let idx = parts.next().and_then(|s| s.parse::<usize>().ok()).and_then(|i| i.checked_sub(1));
        let _gen = parts.next();
        let Some(idx) = idx.filter(|&i| i < self.nodes.len()) else { return Ok(()); };
        self.undo.push(self.nodes.clone());
        self.redo.clear();
        match cmd {
            "position" => {
                if let (Some(x), Some(y), Some(z)) = (parts.next().and_then(|s| s.parse().ok()), parts.next().and_then(|s| s.parse().ok()), parts.next().and_then(|s| s.parse().ok())) {
                    self.nodes[idx].position = [x, y, z];
                }
            }
            "rotation" => {
                if let (Some(x), Some(y), Some(z)) = (parts.next().and_then(|s| s.parse().ok()), parts.next().and_then(|s| s.parse().ok()), parts.next().and_then(|s| s.parse().ok())) {
                    self.nodes[idx].rotation = [x, y, z];
                }
            }
            "scale" => {
                if let (Some(x), Some(y), Some(z)) = (parts.next().and_then(|s| s.parse().ok()), parts.next().and_then(|s| s.parse().ok()), parts.next().and_then(|s| s.parse().ok())) {
                    self.nodes[idx].scale = [x, y, z];
                }
            }
            "direction" => {
                if let (Some(x), Some(y), Some(z)) = (parts.next().and_then(|s| s.parse().ok()), parts.next().and_then(|s| s.parse().ok()), parts.next().and_then(|s| s.parse().ok())) {
                    self.nodes[idx].direction = [x, y, z];
                }
            }
            "intensity" => {
                if let Some(v) = parts.next().and_then(|s| s.parse().ok()) {
                    self.nodes[idx].intensity = v;
                }
            }
            "light" => {
                if let (Some(c), Some(e), Some(r)) = (parts.next(), parts.next(), parts.next().and_then(|s| s.parse().ok())) {
                    self.nodes[idx].light_color = c.to_owned();
                    self.nodes[idx].light_enabled = e == "1";
                    if r > 0. { self.nodes[idx].light_range = r; }
                }
            }
            "mesh" => {
                if let (Some(c), Some(v)) = (parts.next(), parts.next()) {
                    self.nodes[idx].mesh_tint = c.to_owned();
                    self.nodes[idx].mesh_visible = v == "1";
                }
            }
            "mesh_asset" => {
                let rest = command.splitn(4, ' ').nth(3).unwrap_or("").trim();
                if let Some(val) = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                    self.nodes[idx].create_asset = val.replace("\\\"", "\"").replace("\\\\", "\\");
                    self.nodes[idx].create_type = "mesh".into();
                }
            }
            "rename" => {
                let rest = command.splitn(4, ' ').nth(3).unwrap_or("").trim();
                if let Some(name) = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
                    self.nodes[idx].name = name.replace("\\\"", "\"").replace("\\\\", "\\");
                }
            }
            _ => {}
        }
        self.dirty = true;
        self.status = "Live edit applied. Save it with Apply to Scene.".into();
        Ok(())
    }

    fn to_snapshot(&self, reply: u64) -> Snapshot {
        let mut tsv = format!(
            "ZENITH_SCENE_V3\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            self.nodes.len(),
            usize::from(self.dirty),
            reply,
            self.path.file_name().unwrap_or_default().to_string_lossy(),
            self.status,
            self.undo.len(),
            self.redo.len(),
        );
        let id_map: HashMap<&str, usize> = self.nodes.iter().enumerate().map(|(i, n)| (n.node_id.as_str(), i + 1)).collect();
        for (i, n) in self.nodes.iter().enumerate() {
            let parent_idx = id_map.get(n.parent_node.as_str()).copied().unwrap_or(0);
            let parent_gen = usize::from(parent_idx > 0);
            let kind = match n.create_type.as_str() {
                "mesh" => "Mesh",
                "point" => "Point Light",
                "sun" => "Directional Light",
                _ => "Entity 3D",
            };
            let mut editable = 1u16 + 4 + 8 + 128 + 256 + 512;
            if n.create_type == "point" || n.create_type == "sun" {
                editable = 1 + 2 + 32 + 128 + 256 + 512;
                if n.create_type == "sun" { editable += 16; }
            }
            if n.create_type == "mesh" { editable += 64; }
            let parse_hex = |hex: &str| -> [f32; 3] {
                if hex.len() == 7 && hex.starts_with('#') {
                    let r = u8::from_str_radix(&hex[1..3], 16).unwrap_or(255) as f32 / 255.;
                    let g = u8::from_str_radix(&hex[3..5], 16).unwrap_or(255) as f32 / 255.;
                    let b = u8::from_str_radix(&hex[5..7], 16).unwrap_or(255) as f32 / 255.;
                    return [r, g, b];
                }
                [1., 1., 1.]
            };
            let intensity_str = if n.create_type == "point" || n.create_type == "sun" {
                format!("{}", n.intensity)
            } else { String::new() };
            let light_cols = if n.create_type == "point" || n.create_type == "sun" {
                let c = parse_hex(&n.light_color);
                let dir = if n.create_type == "sun" { format!("{} {} {}", n.direction[0], n.direction[1], n.direction[2]) } else { String::new() };
                let rng = if n.create_type == "point" { format!("{}", n.light_range) } else { String::new() };
                format!("{} {} {}\t{dir}\t{rng}\t{}", c[0], c[1], c[2], usize::from(n.light_enabled))
            } else { "\t\t\t".to_owned() };
            let mesh_cols = if n.create_type == "mesh" {
                let c = parse_hex(&n.mesh_tint);
                format!("{} {} {}\t{}", c[0], c[1], c[2], usize::from(n.mesh_visible))
            } else { "\t".to_owned() };
            tsv.push_str(&format!(
                "{}:1\t{parent_idx}:{parent_gen}\t{}\t{kind}\t{} {} {}\t{} {} {}\t{} {} {}\t\t\t\t\t\t{editable}\t{intensity_str}\t\t\t\t{light_cols}\t{mesh_cols}\t{}\t{}\t\t\n",
                i + 1, n.name, n.position[0], n.position[1], n.position[2],
                n.rotation[0], n.rotation[1], n.rotation[2],
                n.scale[0], n.scale[1], n.scale[2], n.node_id, n.create_asset
            ));
        }
        let mut snapshot = Snapshot::parse(&tsv).unwrap_or(Snapshot {
            name: String::new(), total: 0, entities: Vec::new(), drafts: 0, undo: 0, redo: 0, reply, status: String::new(), objects: Vec::new(),
        });
        let project_root = self.path.ancestors().find(|a| a.join("zenith.toml").is_file() || a.join("assets").is_dir()).or_else(|| self.path.parent());
        if let Some(root) = project_root {
            for (n, obj) in self.nodes.iter().zip(snapshot.objects.iter_mut()) {
                if n.create_type == "mesh" && !n.create_asset.is_empty() {
                    let asset_path = root.join(&n.create_asset);
                    if let Some((bounds, faces)) = load_obj_preview(&asset_path) {
                        obj.bounds = Some(bounds);
                        obj.faces = faces;
                    }
                }
            }
        }
        snapshot
    }
}

fn load_obj_preview(path: &Path) -> Option<([[f32; 3]; 2], Vec<Face>)> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut verts: Vec<[f32; 3]> = Vec::new();
    let mut min_v = [f32::INFINITY; 3];
    let mut max_v = [f32::NEG_INFINITY; 3];
    let mut faces = Vec::new();
    for raw in text.lines() {
        let t = raw.trim();
        if let Some(rest) = t.strip_prefix("v ") {
            let mut p = rest.split_whitespace().filter_map(|s| s.parse::<f32>().ok());
            if let (Some(x), Some(y), Some(z)) = (p.next(), p.next(), p.next()) {
                verts.push([x, y, z]);
                for i in 0..3 {
                    min_v[i] = min_v[i].min([x, y, z][i]);
                    max_v[i] = max_v[i].max([x, y, z][i]);
                }
            }
        } else if let Some(rest) = t.strip_prefix("f ") {
            let idxs: Vec<usize> = rest
                .split_whitespace()
                .filter_map(|tok| tok.split('/').next()?.parse::<usize>().ok()?.checked_sub(1))
                .filter(|&i| i < verts.len())
                .collect();
            for win in idxs.windows(2).skip(1) {
                let (a, b, c) = (verts[idxs[0]], verts[win[0]], verts[win[1]]);
                let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let nx = u[1] * v[2] - u[2] * v[1];
                let ny = u[2] * v[0] - u[0] * v[2];
                let nz = u[0] * v[1] - u[1] * v[0];
                let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-5);
                let shade = 0.6 + 0.35 * (ny / len).max(0.0);
                faces.push(Face {
                    vertices: [a, b, c],
                    color: [0.85 * shade, 0.80 * shade, 0.72 * shade],
                });
                if faces.len() >= 1500 {
                    return Some(([min_v, max_v], faces));
                }
            }
        }
    }
    (!verts.is_empty()).then_some(([min_v, max_v], faces))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_reusable_scene_loads_edits_and_saves_without_build() {
        let dir = std::env::temp_dir().join(format!("zenith_direct_scene_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("lamp_post.zscene.zen");
        std::fs::write(&file, "// ZENITH_REUSABLE_SCENE_V1\nVoid prefabNode1() {\n    String nodeId = \"root\";\n    String name = \"Lamp post\";\n    String createType = \"empty\";\n    Vec3 position = Vec3(0, 0, 0);\n}\nVoid prefabNode2() {\n    String nodeId = \"lamp\";\n    String parentNode = \"root\";\n    String name = \"Lantern\";\n    String createType = \"point\";\n    Vec3 position = Vec3(0, 3, 0);\n    Float lightIntensity = 1.5;\n    String lightColor = \"#FFE0AA\";\n    Bool lightEnabled = true;\n    Float lightRange = 10;\n}\n").unwrap();

        let mut scene = DirectPrefabScene::load(&file).unwrap();
        let snap = scene.to_snapshot(0);
        assert_eq!(snap.entities.len(), 2);
        assert_eq!(snap.entities[1].stable_id, "lamp");

        scene.apply_command("position 1 1 2 0 5").unwrap();
        scene.apply_command("light 2 1 #88CCFF 1 20").unwrap();
        scene.apply_command("save").unwrap();

        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(saved.contains("Vec3 position = Vec3(2, 0, 5);"));
        assert!(saved.contains("String lightColor = \"#88CCFF\";"));
        assert!(saved.contains("Float lightRange = 20;"));

        // Hierarchy editing in direct scene: create, duplicate, reparent, delete, plus OBJ mesh geometry
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("assets").join("tri.obj"), "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        scene.apply_command("create mesh \"Arm\" \"assets/tri.obj\"").unwrap();
        assert_eq!(scene.nodes.len(), 3);
        let snap_mesh = scene.to_snapshot(1);
        assert_eq!(snap_mesh.objects[2].faces.len(), 1);

        scene.apply_command("reparent 3 1 1 1").unwrap();
        assert_eq!(scene.nodes[2].parent_node, "root");
        scene.apply_command("duplicate 3 1").unwrap();
        assert_eq!(scene.nodes.len(), 4);
        scene.apply_command("delete 4 1").unwrap();
        assert_eq!(scene.nodes.len(), 3);
        scene.apply_command("undo").unwrap();
        assert_eq!(scene.nodes.len(), 4);
        scene.apply_command("redo").unwrap();
        assert_eq!(scene.nodes.len(), 3);

        let prop = dir.join("crate.zscene.zen");
        std::fs::write(&prop, "// ZENITH_REUSABLE_SCENE_V1\nVoid prefabNode1() {\n    String nodeId = \"crate_root\";\n    String name = \"Crate\";\n    String createType = \"empty\";\n    Vec3 position = Vec3(1, 0, 0);\n}\n").unwrap();
        scene.apply_command("place_scene \"crate.zscene.zen\"").unwrap();
        assert_eq!(scene.nodes.len(), 4);
        assert_eq!(scene.nodes[3].name, "Crate");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
