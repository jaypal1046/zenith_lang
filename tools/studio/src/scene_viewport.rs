use crate::win32::wide;
use std::collections::{HashMap, HashSet};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_DOWN, VK_HOME, VK_LEFT,
    VK_MENU, VK_RIGHT, VK_SHIFT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const MESSAGE: u32 = WM_APP + 14;
const ZOOM_DRAG: u32 = WM_APP + 15;
const CTRL_LBUTTONDOWN: u32 = WM_APP + 16;
const WHEEL_LBUTTON: usize = 0x0001;
const WHEEL_SHIFT: usize = 0x0004;
const WHEEL_CTRL: usize = 0x0008;
const KEY_SHIFT: usize = 0x10000;
pub type Id = (u32, u32);
pub type Vec3 = [f32; 3];
const AXES: [Vec3; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
const EDGES: [(usize, usize); 12] = [
    (0, 1),
    (2, 3),
    (4, 5),
    (6, 7),
    (0, 2),
    (1, 3),
    (4, 6),
    (5, 7),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

pub(crate) struct Object {
    pub id: Id,
    pub parent: Id,
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
    pub bounds: Option<[Vec3; 2]>,
    pub faces: Vec<Face>,
    pub light: Option<Light>,
    pub collider: Option<Collider>,
    pub camera: Option<CameraInfo>,
    pub kind: String,
    pub name: String,
    pub movable: bool,
    pub rotatable: bool,
    pub scalable: bool,
    pub aimable: bool,
}

#[derive(Clone)]
pub(crate) struct Collider {
    pub kind: String,
    pub offset: Vec3,
    pub size: Vec3,
    pub is_trigger: bool,
    pub enabled: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct CameraInfo {
    pub fov: f32,
    pub near_clip: f32,
    #[allow(dead_code)]
    pub far_clip: f32,
    pub primary: bool,
}

pub(crate) struct Face {
    pub vertices: [Vec3; 3],
    pub color: Vec3,
}

#[derive(Clone, Copy)]
pub(crate) struct Light {
    pub color: Vec3,
    pub intensity: f32,
    pub enabled: bool,
    pub direction: Option<Vec3>,
    pub range: f32,
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}
fn mul(a: Vec3, scale: f32) -> Vec3 {
    a.map(|v| v * scale)
}
fn dot(a: Vec3, b: Vec3) -> f32 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn perspective_scale(distance: f32, depth: f32) -> f32 {
    distance / (distance - depth).max(distance * 0.025)
}

fn cross([x, y, z]: Vec3, [a, b, c]: Vec3) -> Vec3 {
    [y * c - z * b, z * a - x * c, x * b - y * a]
}

fn normalized(v: Vec3) -> Option<Vec3> {
    let length = v[0].hypot(v[1]).hypot(v[2]);
    (length.is_finite() && length > 0.).then(|| mul(v, length.recip()))
}

fn illuminate(normal: Vec3, center: Vec3, lights: &[(Light, Vec3)]) -> Vec3 {
    if lights.is_empty() {
        return [0.55 + 0.45 * dot(normal, [0.36, 0.82, 0.44]).abs(); 3];
    }
    let mut light_color = [0.30; 3];
    for (light, position) in lights {
        let (toward, falloff) = match light.direction {
            Some(direction) => (mul(direction, -1.), 1.),
            None => {
                let offset = sub(*position, center);
                let relative_distance = offset[0].hypot(offset[1]).hypot(offset[2]) / light.range;
                (offset, (1. + 9. * relative_distance.powi(2)).recip())
            }
        };
        if let Some(toward) = normalized(toward) {
            let strength = dot(normal, toward).max(0.) * falloff * light.intensity;
            light_color = add(light_color, mul(light.color, strength));
        }
    }
    light_color
}

fn snap_step(value: f32, step: f32) -> f32 {
    if step > 0. {
        (value / step).round() * step
    } else {
        value
    }
}

fn world_to_parent_local(world_pos: Vec3, parent: Transform) -> Vec3 {
    let offset = sub(world_pos, parent.origin);
    std::array::from_fn(|c| {
        let len_sq = dot(parent.basis[c], parent.basis[c]);
        if len_sq > 1e-6 {
            dot(offset, parent.basis[c]) / len_sq
        } else {
            0.
        }
    })
}

struct ScreenFace {
    vertices: [Vec3; 3],
    edges: [Vec3; 2],
    inverse_area: f32,
    color: u32,
}

impl ScreenFace {
    fn new(vertices: [Vec3; 3], color: u32) -> Option<Self> {
        let [a, b, c] = vertices;
        let edges = [sub(b, a), sub(c, a)];
        let area = cross(edges[0], edges[1])[2];
        (area.is_finite() && area.abs() >= 0.0001).then(|| Self {
            vertices,
            edges,
            inverse_area: area.recip(),
            color,
        })
    }

    fn barycentric(&self, x: f32, y: f32) -> Option<(f32, f32, f32)> {
        let [ax, ay, az] = self.vertices[0];
        let [[bx, by, bz], [cx, cy, cz]] = self.edges;
        let [dx, dy] = [x - ax, y - ay];
        let u = (dx * cy - dy * cx) * self.inverse_area;
        let v = (bx * dy - by * dx) * self.inverse_area;
        (u >= 0. && v >= 0. && u + v <= 1.).then_some((u, v, az + u * bz + v * cz))
    }

    fn depth_at(&self, x: f32, y: f32) -> Option<f32> {
        self.barycentric(x, y).map(|(_, _, depth)| depth)
    }
}

#[derive(Default)]
struct Surface {
    size: [usize; 2],
    color: Vec<u32>,
    depth: Vec<f32>,
}

struct FrameBuffer {
    dc: HDC,
    previous_bitmap: HGDIOBJ,
    bitmap: HBITMAP,
    size: SIZE,
}

impl FrameBuffer {
    unsafe fn new(target: HDC, size: SIZE) -> Option<Self> {
        let dc = CreateCompatibleDC(target);
        if dc.is_null() {
            return None;
        }
        let bitmap = CreateCompatibleBitmap(target, size.cx, size.cy);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let previous_bitmap = SelectObject(dc, bitmap);
        if previous_bitmap.is_null() {
            DeleteObject(bitmap);
            DeleteDC(dc);
            return None;
        }
        Some(Self {
            dc,
            previous_bitmap,
            bitmap,
            size,
        })
    }
}

impl Drop for FrameBuffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous_bitmap);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

impl Surface {
    fn clear(&mut self, size: [usize; 2]) {
        self.size = size;
        let count = size[0] * size[1];
        self.color.resize(count, 0);
        self.depth.resize(count, 0.);
        self.color.fill(0x171a20);
        self.depth.fill(f32::NEG_INFINITY);
    }

    fn plot(&mut self, x: usize, y: usize, depth: f32, color: u32) {
        let at = y * self.size[0] + x;
        if depth >= self.depth[at] {
            self.depth[at] = depth;
            self.color[at] = color;
        }
    }

    fn triangle(&mut self, face: ScreenFace) {
        let size = self.size;
        let range = |axis: usize| {
            let [a, b, c] = face.vertices.map(|point| point[axis]);
            let low = a.min(b).min(c).floor().max(0.) as usize;
            let high = (a.max(b).max(c).ceil() as usize).min(size[axis]);
            low..high
        };
        for y in range(1) {
            for x in range(0) {
                if let Some(depth) = face.depth_at(x as f32 + 0.5, y as f32 + 0.5) {
                    self.plot(x, y, depth, face.color);
                }
            }
        }
    }

    fn grid_line(&mut self, a: Vec3, b: Vec3, color: u32) {
        let d = sub(b, a);
        let (mut start, mut end) = (0.0f32, 1.0f32);
        for axis in 0..2 {
            let limit = self.size[axis].saturating_sub(1) as f32;
            if d[axis].abs() < 0.001 {
                if !(0.0..=limit).contains(&a[axis]) {
                    return;
                }
                continue;
            }
            let t0 = -a[axis] / d[axis];
            let t1 = (limit - a[axis]) / d[axis];
            start = start.max(t0.min(t1));
            end = end.min(t0.max(t1));
        }
        if start > end {
            return;
        }
        let steps = (d[0].abs().max(d[1].abs()) * (end - start)).ceil().max(1.) as usize;
        for i in 0..=steps {
            let p = add(a, mul(d, start + (end - start) * i as f32 / steps as f32));
            let x = (p[0].round() as usize).min(self.size[0] - 1);
            let y = (p[1].round() as usize).min(self.size[1] - 1);
            self.plot(x, y, p[2] - 0.001, color);
        }
    }
}

#[derive(Clone, Copy)]
struct Transform {
    origin: Vec3,
    basis: [Vec3; 3],
}

impl Transform {
    const IDENTITY: Self = Self {
        origin: [0.; 3],
        basis: AXES,
    };
    fn vector(self, value: Vec3) -> Vec3 {
        std::array::from_fn(|i| (0..3).map(|axis| value[axis] * self.basis[axis][i]).sum())
    }
    fn point(self, value: Vec3) -> Vec3 {
        add(self.origin, self.vector(value))
    }

    fn child(self, position: Vec3, rotation: Vec3, scale: Vec3) -> Self {
        let [(sx, cx), (sy, cy), (sz, cz)] = rotation.map(f32::sin_cos);
        let rotate = |[x, y, z]: Vec3| {
            let [x, y, z] = [x, y * cx - z * sx, y * sx + z * cx];
            let [x, y, z] = [x * cy + z * sy, y, -x * sy + z * cy];
            [x * cz - y * sz, x * sz + y * cz, z]
        };
        Self {
            origin: self.point(position),
            basis: std::array::from_fn(|i| self.vector(rotate(mul(AXES[i], scale[i])))),
        }
    }
}

struct Projected<'a> {
    object: &'a Object,
    parent: Transform,
    world: Transform,
    center: Vec3,
    corners: [Vec3; 8],
    light: Option<Light>,
}

enum Gesture {
    Orbit {
        point: [f32; 2],
        pivot: Vec3,
        fly: bool,
    },
    Pan {
        point: [f32; 2],
    },
    Zoom {
        point: [f32; 2],
    },
    Aim {
        id: Id,
        point: [f32; 2],
        start: Vec3,
    },
    Move {
        id: Id,
        point: [f32; 2],
        start: Vec3,
        axes: [usize; 2],
        screen: [[f32; 2]; 2],
        single: bool,
        global: bool,
        parent_basis: [Vec3; 3],
    },
    Adjust {
        id: Id,
        start: Vec3,
        axis: usize,
        point: [f32; 2],
        screen: [f32; 2],
        mode: Tool,
    },
    ResizeCollider {
        id: Id,
        kind: String,
        axis: usize,
        start: Vec3,
        point: [f32; 2],
        screen: [f32; 2],
    },
    BoxSelect {
        start: [f32; 2],
        current: [f32; 2],
        additive: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GridPlane {
    #[default]
    XZ,
    XY,
    YZ,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SnapMode {
    #[default]
    Grid,
    Surface,
    Vertex,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AspectPreset {
    #[default]
    Free,
    Aspect16x9,
    Aspect16x10,
    Aspect4x3,
    Fixed1280x720,
    Fixed1920x1080,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayFocus {
    #[default]
    PlayFocused,
    PlayUnfocused,
    PlayMaximized,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameViewSettings {
    pub aspect: AspectPreset,
    pub target_display: usize,
    pub show_stats: bool,
    pub play_focus: PlayFocus,
}

impl Default for GameViewSettings {
    fn default() -> Self {
        Self {
            aspect: AspectPreset::Free,
            target_display: 1,
            show_stats: false,
            play_focus: PlayFocus::PlayFocused,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverlayCorner {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GizmoKind {
    Bounds,
    Collider,
    Camera,
    Light,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DrawMode {
    #[default]
    Shaded,
    Unlit,
    Wireframe,
    ShadedWireframe,
    Normals,
    Depth,
    LightOnly,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Move,
    Rotate,
    Scale,
    Rect,
    Transform,
    Navigate,
}

impl Tool {
    fn available(self, object: &Object) -> bool {
        match self {
            Self::Move => object.movable,
            Self::Rotate => object.rotatable,
            Self::Scale => object.scalable,
            Self::Rect => object.movable || object.scalable,
            Self::Transform => object.movable || object.rotatable || object.scalable,
            Self::Navigate => false,
        }
    }
}

pub struct Viewport {
    yaw: f32,
    pitch: f32,
    target: Vec3,
    zoom: f32,
    smooth_yaw: f32,
    smooth_pitch: f32,
    smooth_target: Vec3,
    smooth_zoom: f32,
    fitted: bool,
    gesture: Option<Gesture>,
    hidden: HashSet<Id>,
    pub unpickable: HashSet<Id>,
    visibility_stack: Vec<(HashSet<Id>, bool)>,
    pub isolated: bool,
    surface: Surface,
    frame: Option<FrameBuffer>,
    last_pointer: Option<[f32; 2]>,
    pub scene_lighting: bool,
    pub draw_mode: DrawMode,
    pub tool: Tool,
    pub scroll_orbit: bool,
    perspective: bool,
    free_angles: [f32; 2],
    fixed_view: bool,
    pub preview_main_camera: bool,
    pub preview_camera_id: Option<Id>,
    pub show_gizmos: bool,
    pub show_bounds: bool,
    pub show_colliders: bool,
    pub show_cameras: bool,
    pub show_lights: bool,
    pub hidden_component_gizmos: HashSet<(Id, GizmoKind)>,
    pub show_skybox: bool,
    pub show_fog: bool,
    pub show_particles: bool,
    pub show_post_processing: bool,
    pub preview_audio: bool,
    pub hidden_layers: HashSet<String>,
    pub overlay_visible: bool,
    pub show_orientation_overlay: bool,
    pub show_status_overlay: bool,
    pub gizmo_corner: OverlayCorner,
    pub status_corner: OverlayCorner,
    pub game_view: bool,
    pub game_settings: GameViewSettings,
    pub rotation_locked: bool,
    pub follow_selection: bool,
    pub mode_2d: bool,
    saved_3d: (bool, f32, f32, bool),
    pub camera_speed: f32,
    pub fov: f32,
    pub near_clip: f32,
    pub far_clip: f32,
    pub center_pivot: bool,
    pub global_space: bool,
    pub grid_plane: GridPlane,
    pub grid_spacing: f32,
    pub grid_opacity: f32,
    pub snap_enabled: bool,
    pub snap_mode: SnapMode,
    pub move_snap: f32,
    pub rotate_snap: f32,
    pub scale_snap: f32,
}

pub enum Action {
    Select(Option<Id>),
    SelectAdd(Id),
    SelectBox(Vec<Id>, bool),
    Edit(ViewEdit),
    Redraw,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ViewEdit {
    Position(Id, Vec3),
    Direction(Id, Vec3),
    Rotation(Id, Vec3),
    Scale(Id, Vec3),
    ColliderSize(Id, Vec3),
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            yaw: 0.7,
            pitch: 0.55,
            target: [0.; 3],
            zoom: 26.,
            smooth_yaw: 0.7,
            smooth_pitch: 0.55,
            smooth_target: [0.; 3],
            smooth_zoom: 26.,
            fitted: false,
            gesture: None,
            hidden: HashSet::new(),
            unpickable: HashSet::new(),
            visibility_stack: Vec::new(),
            isolated: false,
            surface: Surface::default(),
            frame: None,
            last_pointer: None,
            scene_lighting: true,
            draw_mode: DrawMode::Shaded,
            tool: Tool::Move,
            scroll_orbit: false,
            perspective: false,
            free_angles: [0.7, 0.55],
            fixed_view: false,
            preview_main_camera: false,
            preview_camera_id: None,
            show_gizmos: true,
            show_bounds: true,
            show_colliders: false,
            show_cameras: true,
            show_lights: true,
            hidden_component_gizmos: HashSet::new(),
            show_skybox: true,
            show_fog: false,
            show_particles: true,
            show_post_processing: true,
            preview_audio: true,
            hidden_layers: HashSet::new(),
            overlay_visible: true,
            show_orientation_overlay: true,
            show_status_overlay: true,
            gizmo_corner: OverlayCorner::TopRight,
            status_corner: OverlayCorner::TopLeft,
            game_view: false,
            game_settings: GameViewSettings::default(),
            rotation_locked: false,
            follow_selection: false,
            mode_2d: false,
            saved_3d: (false, 0.7, 0.55, false),
            camera_speed: 1.0,
            fov: 60.0,
            near_clip: 0.1,
            far_clip: 1000.0,
            center_pivot: false,
            global_space: false,
            grid_plane: GridPlane::XZ,
            grid_spacing: 0.0,
            grid_opacity: 1.0,
            snap_enabled: false,
            snap_mode: SnapMode::Grid,
            move_snap: 0.5,
            rotate_snap: 15.0,
            scale_snap: 0.1,
        }
    }
}

impl Viewport {
    fn reanchor_around(
        &mut self,
        pivot: Vec3,
        offset: Vec3,
        previous_scale: f32,
        size: [f32; 2],
    ) {
        let scale_ratio = previous_scale / self.projection_scale(offset[2], size);
        self.anchor_camera(
            pivot,
            [offset[0] * scale_ratio, offset[1] * scale_ratio, offset[2]],
        );
        self.preview_main_camera = false;
        self.cancel_gesture();
    }

    pub fn set_camera(
        &mut self,
        view: usize,
        size: [f32; 2],
        objects: &[Object],
        selected: Option<Id>,
        draft: Option<ViewEdit>,
    ) {
        let pivot = self.orbit_pivot(size, objects, selected, draft);
        let offset = self.camera_offset(pivot);
        let previous_scale = self.projection_scale(offset[2], size);
        if !self.fixed_view {
            self.free_angles = [self.yaw, self.pitch];
        }
        self.fixed_view = view >= 2;
        self.perspective = view == 0;
        [self.yaw, self.pitch] = match view {
            2 => [0., std::f32::consts::FRAC_PI_2],
            3 => [0., 0.],
            4 => [std::f32::consts::FRAC_PI_2, 0.],
            5 => [0., -std::f32::consts::FRAC_PI_2],
            6 => [std::f32::consts::PI, 0.],
            7 => [-std::f32::consts::FRAC_PI_2, 0.],
            _ => self.free_angles,
        };
        self.reanchor_around(pivot, offset, previous_scale, size);
    }

    pub fn toggle_projection(
        &mut self,
        size: [f32; 2],
        objects: &[Object],
        selected: Option<Id>,
        draft: Option<ViewEdit>,
    ) {
        let pivot = self.orbit_pivot(size, objects, selected, draft);
        let offset = self.camera_offset(pivot);
        let previous_scale = self.projection_scale(offset[2], size);
        self.perspective = !self.perspective;
        self.reanchor_around(pivot, offset, previous_scale, size);
    }

    pub fn reset_angle(
        &mut self,
        size: [f32; 2],
        objects: &[Object],
        selected: Option<Id>,
        draft: Option<ViewEdit>,
    ) {
        if self.mode_2d {
            return;
        }
        let pivot = self.orbit_pivot(size, objects, selected, draft);
        let offset = self.camera_offset(pivot);
        let previous_scale = self.projection_scale(offset[2], size);
        self.fixed_view = false;
        self.free_angles = [0.7, 0.55];
        [self.yaw, self.pitch] = self.free_angles;
        self.reanchor_around(pivot, offset, previous_scale, size);
    }

    pub fn set_2d_mode(
        &mut self,
        enabled: bool,
        size: [f32; 2],
        objects: &[Object],
        selected: Option<Id>,
        draft: Option<ViewEdit>,
    ) {
        if self.mode_2d == enabled {
            return;
        }
        let pivot = self.orbit_pivot(size, objects, selected, draft);
        let offset = self.camera_offset(pivot);
        let previous_scale = self.projection_scale(offset[2], size);
        if enabled {
            self.saved_3d = (self.perspective, self.yaw, self.pitch, self.rotation_locked);
            self.mode_2d = true;
            self.perspective = false;
            self.fixed_view = true;
            self.yaw = 0.;
            self.pitch = 0.;
            self.rotation_locked = true;
        } else {
            let (perspective, yaw, pitch, rotation_locked) = self.saved_3d;
            self.mode_2d = false;
            self.perspective = perspective;
            self.fixed_view = false;
            self.yaw = yaw;
            self.pitch = pitch;
            self.rotation_locked = rotation_locked;
        }
        self.reanchor_around(pivot, offset, previous_scale, size);
    }

    pub fn set_camera_settings(&mut self, speed: f32, fov: f32, near_clip: f32, far_clip: f32) {
        self.camera_speed = speed.clamp(0.1, 20.0);
        self.fov = fov.clamp(15.0, 120.0);
        self.near_clip = near_clip.clamp(0.001, 100.0);
        self.far_clip = far_clip.clamp((self.near_clip + 0.1).max(1.0), 100_000.0);
    }

    pub fn view_transform(
        &self,
        size: [f32; 2],
        objects: &[Object],
        target_id: Id,
        draft: Option<ViewEdit>,
    ) -> (Vec3, Vec3) {
        let [_, _, forward] = self.camera_axes();
        let eye = add(self.target, mul(forward, self.camera_distance(size)));
        let local_pos = self
            .model(objects, draft)
            .into_iter()
            .find(|item| item.object.id == target_id)
            .map_or(eye, |item| world_to_parent_local(eye, item.parent));
        (local_pos, [-self.pitch, self.yaw, 0.])
    }

    pub fn game_view_rect(&self, size: [f32; 2]) -> [f32; 4] {
        let [w, h] = [size[0].max(1.), size[1].max(1.)];
        let target_ratio = match self.game_settings.aspect {
            AspectPreset::Free => return [0., 0., w, h],
            AspectPreset::Aspect16x9 | AspectPreset::Fixed1280x720 | AspectPreset::Fixed1920x1080 => 16. / 9.,
            AspectPreset::Aspect16x10 => 16. / 10.,
            AspectPreset::Aspect4x3 => 4. / 3.,
        };
        let (gw, gh) = if w / h > target_ratio {
            (h * target_ratio, h)
        } else {
            (w, w / target_ratio)
        };
        let x = (w - gw) * 0.5;
        let y = (h - gh) * 0.5;
        [x, y, gw, gh]
    }

    pub fn game_view_resolution(&self, size: [f32; 2]) -> [u32; 2] {
        match self.game_settings.aspect {
            AspectPreset::Fixed1280x720 => [1280, 720],
            AspectPreset::Fixed1920x1080 => [1920, 1080],
            _ => {
                let [_, _, gw, gh] = self.game_view_rect(size);
                [gw.round().max(1.) as u32, gh.round().max(1.) as u32]
            }
        }
    }

    fn preview_camera_index(&self, model: &[Projected], selected: Option<Id>) -> Option<usize> {
        if !self.preview_main_camera && !self.game_view {
            return None;
        }
        if self.game_view {
            let cams: Vec<usize> = model
                .iter()
                .enumerate()
                .filter_map(|(i, item)| item.object.camera.map(|_| i))
                .collect();
            if let Some(&idx) = cams.get(self.game_settings.target_display.saturating_sub(1)) {
                return Some(idx);
            }
        }
        self.preview_camera_id
            .and_then(|cid| {
                model
                    .iter()
                    .position(|item| item.object.id == cid && item.object.camera.is_some())
            })
            .or_else(|| {
                model
                    .iter()
                    .position(|item| item.object.camera.is_some_and(|c| c.primary))
            })
            .or_else(|| {
                model
                    .iter()
                    .position(|item| Some(item.object.id) == selected && item.object.camera.is_some())
            })
            .or_else(|| model.iter().position(|item| item.object.camera.is_some()))
    }

    pub fn gizmo_visible(&self, id: Id, kind: GizmoKind) -> bool {
        if !self.show_gizmos || self.hidden_component_gizmos.contains(&(id, kind)) {
            return false;
        }
        match kind {
            GizmoKind::Bounds => self.show_bounds,
            GizmoKind::Collider => self.show_colliders,
            GizmoKind::Camera => self.show_cameras,
            GizmoKind::Light => self.show_lights,
        }
    }

    pub fn toggle_component_gizmo(&mut self, id: Id, kind: GizmoKind) {
        if !self.hidden_component_gizmos.remove(&(id, kind)) {
            self.hidden_component_gizmos.insert((id, kind));
        }
    }

    fn collider_guide_visible(&self, id: Id, collider: &Collider) -> bool {
        self.tool != Tool::Navigate && collider.enabled && self.gizmo_visible(id, GizmoKind::Collider)
    }

    pub fn snap_smoothing(&mut self) {
        self.smooth_yaw = self.yaw;
        self.smooth_pitch = self.pitch;
        self.smooth_target = self.target;
        self.smooth_zoom = self.zoom;
    }

    pub fn tick_smoothing(&mut self, dt: f32) -> bool {
        let mut dyaw = (self.yaw - self.smooth_yaw).rem_euclid(std::f32::consts::TAU);
        if dyaw > std::f32::consts::PI {
            dyaw -= std::f32::consts::TAU;
        }
        let dpitch = self.pitch - self.smooth_pitch;
        let dtarget = sub(self.target, self.smooth_target);
        let dzoom = self.zoom - self.smooth_zoom;
        if dyaw.abs() < 1e-4
            && dpitch.abs() < 1e-4
            && dot(dtarget, dtarget) < 1e-6
            && dzoom.abs() < 1e-3
        {
            let changed = self.smooth_yaw != self.yaw
                || self.smooth_pitch != self.pitch
                || self.smooth_target != self.target
                || self.smooth_zoom != self.zoom;
            self.snap_smoothing();
            return changed;
        }
        let alpha = (1. - (-18. * dt.clamp(0.001, 0.1)).exp()).clamp(0.0, 1.0);
        self.smooth_yaw = (self.smooth_yaw + dyaw * alpha).rem_euclid(std::f32::consts::TAU);
        self.smooth_pitch += dpitch * alpha;
        self.smooth_target = add(self.smooth_target, mul(dtarget, alpha));
        self.smooth_zoom += dzoom * alpha;
        true
    }

    pub fn set_grid_and_snap(
        &mut self,
        plane: GridPlane,
        spacing: f32,
        opacity: f32,
        move_snap: f32,
        rotate_snap: f32,
        scale_snap: f32,
    ) {
        self.grid_plane = plane;
        self.grid_spacing = if spacing <= 0. { 0. } else { spacing.clamp(0.05, 1000.) };
        self.grid_opacity = opacity.clamp(0.0, 1.0);
        self.move_snap = move_snap.clamp(0.01, 1000.0);
        self.rotate_snap = rotate_snap.clamp(0.5, 180.0);
        self.scale_snap = scale_snap.clamp(0.01, 100.0);
    }

    fn collect_subtree(objects: &[Object], root: Id) -> HashSet<Id> {
        let mut set = HashSet::from([root]);
        loop {
            let before = set.len();
            for obj in objects {
                if set.contains(&obj.parent) {
                    set.insert(obj.id);
                }
            }
            if set.len() == before {
                break;
            }
        }
        set
    }

    pub fn hide_selection(&mut self, objects: &[Object], id: Id) {
        self.visibility_stack.push((self.hidden.clone(), self.isolated));
        self.hidden.extend(Self::collect_subtree(objects, id));
    }

    pub fn toggle_isolate(&mut self, objects: &[Object], selected: Option<Id>) {
        if self.isolated {
            self.restore_visibility();
            return;
        }
        let Some(sel) = selected else {
            return;
        };
        self.visibility_stack.push((self.hidden.clone(), self.isolated));
        let keep = Self::collect_subtree(objects, sel);
        self.hidden = objects
            .iter()
            .map(|o| o.id)
            .filter(|id| !keep.contains(id))
            .collect();
        self.isolated = true;
    }

    pub fn restore_visibility(&mut self) -> bool {
        let Some((prev_hidden, prev_isolated)) = self.visibility_stack.pop() else {
            return false;
        };
        self.hidden = prev_hidden;
        self.isolated = prev_isolated;
        true
    }

    pub fn show_all(&mut self) {
        if !self.hidden.is_empty() || self.isolated {
            self.visibility_stack.push((self.hidden.clone(), self.isolated));
        }
        self.hidden.clear();
        self.isolated = false;
    }

    fn orbit_pivot(
        &self,
        size: [f32; 2],
        objects: &[Object],
        selected: Option<Id>,
        draft: Option<ViewEdit>,
    ) -> Vec3 {
        if self.tool == Tool::Navigate {
            return self.target;
        }
        let Some(selected) = selected else {
            return self.target;
        };
        self.model(objects, draft)
            .into_iter()
            .find(|item| item.object.id == selected)
            .map(|item| item.center)
            .filter(|&center| {
                let [x, y] = self.project(center, size);
                (0. ..=size[0]).contains(&x)
                    && (0. ..=size[1]).contains(&y)
                    && self
                        .near_plane(size)
                        .is_none_or(|(normal, limit)| dot(center, normal) < limit)
            })
            .unwrap_or(self.target)
    }

    fn camera_offset(&self, pivot: Vec3) -> Vec3 {
        self.camera_axes()
            .map(|axis| dot(sub(pivot, self.target), axis))
    }

    fn anchor_camera(&mut self, pivot: Vec3, [x, y, z]: Vec3) {
        let [right, up, forward] = self.camera_axes();
        self.target = sub(pivot, add(add(mul(right, x), mul(up, y)), mul(forward, z)));
    }

    fn orbit(&mut self, pivot: Vec3, yaw: f32, pitch: f32) {
        if self.rotation_locked {
            return;
        }
        let offset = self.camera_offset(pivot);
        self.yaw = (self.yaw + yaw).rem_euclid(std::f32::consts::TAU);
        let pole = std::f32::consts::FRAC_PI_2;
        self.pitch = (self.pitch + pitch).clamp(-pole, pole);
        self.fixed_view = false;
        self.anchor_camera(pivot, offset);
        self.preview_main_camera = false;
    }

    fn projection_scale(&self, depth: f32, size: [f32; 2]) -> f32 {
        if self.perspective {
            perspective_scale(self.camera_distance(size), depth)
        } else {
            1.
        }
    }
    pub fn cancel_gesture(&mut self) {
        self.gesture = None;
        self.last_pointer = None;
    }

    pub fn editing_transform(&self) -> bool {
        matches!(
            self.gesture,
            Some(
                Gesture::Aim { .. }
                    | Gesture::Move { .. }
                    | Gesture::Adjust { .. }
                    | Gesture::ResizeCollider { .. }
            )
        )
    }

    fn model<'a>(&self, objects: &'a [Object], draft: Option<ViewEdit>) -> Vec<Projected<'a>> {
        let index: HashMap<_, _> = objects.iter().map(|object| (object.id, object)).collect();
        let mut resolved = HashMap::new();
        let mut result = Vec::with_capacity(objects.len());
        for object in objects {
            if self.hidden.contains(&object.id)
                || self.hidden_layers.contains(&object.kind)
                || (!self.show_particles
                    && (object.kind.contains("Particle") || object.kind.contains("Emitter")))
            {
                continue;
            }
            let mut chain = Vec::new();
            let mut id = object.id;
            while !resolved.contains_key(&id) && chain.len() < objects.len() {
                let Some(node) = index.get(&id) else {
                    break;
                };
                chain.push(*node);
                id = node.parent;
            }
            if chain.len() == objects.len()
                && index.contains_key(&id)
                && !resolved.contains_key(&id)
            {
                continue;
            }
            let mut parent = resolved.get(&id).copied().unwrap_or(Transform::IDENTITY);
            for node in chain.into_iter().rev() {
                let (mut position, mut rotation, mut scale) =
                    (node.position, node.rotation, node.scale);
                match draft {
                    Some(ViewEdit::Position(id, value)) if id == node.id => position = value,
                    Some(ViewEdit::Rotation(id, value)) if id == node.id => rotation = value,
                    Some(ViewEdit::Scale(id, value)) if id == node.id => scale = value,
                    _ => {}
                }
                parent = parent.child(position, rotation, scale);
                resolved.insert(node.id, parent);
            }
            let Some(&world) = resolved.get(&object.id) else {
                continue;
            };
            let parent = resolved
                .get(&object.parent)
                .copied()
                .unwrap_or(Transform::IDENTITY);
            let [low, high] = object.bounds.unwrap_or([[-0.18; 3], [0.18; 3]]);
            let center = world.point(mul(add(low, high), 0.5));
            let corners = std::array::from_fn(|i| {
                world.point(std::array::from_fn(|axis| {
                    if i & (1 << axis) == 0 {
                        low[axis]
                    } else {
                        high[axis]
                    }
                }))
            });
            if corners.iter().flatten().all(|v| v.is_finite()) {
                result.push(Projected {
                    object,
                    parent,
                    world,
                    center,
                    corners,
                    light: object.light.map(|mut light| {
                        if let Some(ViewEdit::Direction(id, value)) = draft {
                            if id == object.id {
                                light.direction = Some(value);
                            }
                        }
                        light
                    }),
                });
            }
        }
        result
    }

    fn vector(&self, v: Vec3) -> [f32; 2] {
        let [right, up, _] = self.camera_axes();
        [self.zoom * dot(v, right), -self.zoom * dot(v, up)]
    }

    fn camera_axes(&self) -> [Vec3; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        [
            [cy, 0., -sy],
            [-sy * sp, cp, -cy * sp],
            [sy * cp, sp, cy * cp],
        ]
    }

    fn projector(&self, size: [f32; 2], ratio: f32) -> impl Fn(Vec3) -> Vec3 {
        let [right, up, forward] = self.camera_axes();
        let target = self.target;
        let zoom = self.zoom;
        let distance = self.camera_distance(size);
        let perspective = self.perspective;
        move |point| {
            let p = sub(point, target);
            let depth = dot(p, forward);
            let factor = if perspective {
                perspective_scale(distance, depth)
            } else {
                1.
            };
            [
                ratio * (size[0] / 2. + zoom * dot(p, right) * factor),
                ratio * (size[1] / 2. - zoom * dot(p, up) * factor),
                if perspective { factor } else { depth },
            ]
        }
    }

    fn camera_distance(&self, size: [f32; 2]) -> f32 {
        let half_tan = (self.fov.to_radians() * 0.5).tan().max(0.05);
        ((size[1] * 0.5) / (self.zoom * half_tan)).max(0.001)
    }

    fn near_plane(&self, size: [f32; 2]) -> Option<(Vec3, f32)> {
        let forward = self.camera_axes()[2];
        let distance = self.camera_distance(size);
        self.perspective.then_some((
            forward,
            dot(self.target, forward) + (distance - self.near_clip).max(distance * 0.025),
        ))
    }

    fn far_plane(&self, size: [f32; 2]) -> Option<(Vec3, f32)> {
        let forward = self.camera_axes()[2];
        let distance = self.camera_distance(size);
        self.perspective
            .then_some((forward, dot(self.target, forward) + distance - self.far_clip))
    }

    fn faces<'a>(
        item: &'a Projected,
        project: &'a impl Fn(Vec3) -> Vec3,
        lights: &'a [(Light, Vec3)],
        near: Option<(Vec3, f32)>,
        far: Option<(Vec3, f32)>,
    ) -> impl Iterator<Item = ScreenFace> + 'a {
        Self::faces_with_mode(item, project, lights, near, far, DrawMode::Shaded)
    }

    fn faces_with_mode<'a>(
        item: &'a Projected,
        project: &'a impl Fn(Vec3) -> Vec3,
        lights: &'a [(Light, Vec3)],
        near: Option<(Vec3, f32)>,
        far: Option<(Vec3, f32)>,
        draw_mode: DrawMode,
    ) -> impl Iterator<Item = ScreenFace> + 'a {
        item.object.faces.iter().flat_map(move |face| {
            if draw_mode == DrawMode::Wireframe {
                return [None, None].into_iter().flatten();
            }
            let vertices = face.vertices.map(|p| item.world.point(p));
            if let Some((normal, limit)) = far {
                if vertices.iter().all(|v| dot(*v, normal) < limit) {
                    return [None, None].into_iter().flatten();
                }
            }
            let Some(normal) = normalized(cross(
                sub(vertices[1], vertices[0]),
                sub(vertices[2], vertices[0]),
            )) else {
                return [None, None].into_iter().flatten();
            };
            let center = mul(add(add(vertices[0], vertices[1]), vertices[2]), 1. / 3.);
            let [r, g, b] = match draw_mode {
                DrawMode::Unlit => std::array::from_fn(|axis| face.color[axis].clamp(0., 255.) as u32),
                DrawMode::Normals => std::array::from_fn(|axis| ((normal[axis] * 0.5 + 0.5) * 255.).clamp(0., 255.) as u32),
                DrawMode::Depth => {
                    let p = project(center);
                    let lum = (p[2].clamp(0.1, 1.5) / 1.5 * 255.).clamp(20., 255.) as u32;
                    [lum, lum, lum]
                }
                DrawMode::LightOnly => {
                    let shade = illuminate(normal, center, lights);
                    std::array::from_fn(|axis| (shade[axis] * 200.).clamp(0., 255.) as u32)
                }
                _ => {
                    let shade = illuminate(normal, center, lights);
                    std::array::from_fn(|axis| (shade[axis] * face.color[axis]).clamp(0., 255.) as u32)
                }
            };
            let color = (r << 16) | (g << 8) | b;
            if let Some((normal, plane)) = near {
                let mut polygon = [[0.; 3]; 4];
                let mut count = 0;
                for i in 0..3 {
                    let a = vertices[i];
                    let b = vertices[(i + 1) % 3];
                    let da = plane - dot(a, normal);
                    let db = plane - dot(b, normal);
                    if da >= 0. {
                        polygon[count] = a;
                        count += 1;
                    }
                    if (da >= 0.) != (db >= 0.) {
                        polygon[count] = add(a, mul(sub(b, a), da / (da - db)));
                        count += 1;
                    }
                }
                let screen = polygon.map(project);
                [
                    if count >= 3 {
                        ScreenFace::new([screen[0], screen[1], screen[2]], color)
                    } else {
                        None
                    },
                    if count == 4 {
                        ScreenFace::new([screen[0], screen[2], screen[3]], color)
                    } else {
                        None
                    },
                ]
                .into_iter()
                .flatten()
            } else {
                [ScreenFace::new(vertices.map(project), color), None]
                    .into_iter()
                    .flatten()
            }
        })
    }

    fn project(&self, v: Vec3, size: [f32; 2]) -> [f32; 2] {
        let [x, y, _] = self.projector(size, 1.)(v);
        [x, y]
    }

    fn fit(&mut self, model: &[Projected], size: [f32; 2]) {
        let meshes = model.iter().any(|item| item.object.bounds.is_some());
        let mut points = model
            .iter()
            .filter(|item| !meshes || item.object.bounds.is_some())
            .flat_map(|item| item.corners);
        let Some(first) = points.next() else {
            return;
        };
        let (mut low, mut high) = (first, first);
        for point in points {
            for axis in 0..3 {
                low[axis] = low[axis].min(point[axis]);
                high[axis] = high[axis].max(point[axis]);
            }
        }
        self.target = mul(add(low, high), 0.5);
        let diameter = sub(high, low)
            .into_iter()
            .map(|v| v * v)
            .sum::<f32>()
            .sqrt()
            .max(5.);
        self.zoom = (size[0].min(size[1]) * 0.7 / diameter).clamp(0.01, 180.);
        self.fitted = true;
    }

    fn update_follow(&mut self, model: &[Projected], selected: Option<Id>) {
        if self.follow_selection && !self.editing_transform() {
            if let Some(item) = model.iter().find(|item| Some(item.object.id) == selected) {
                self.target = item.center;
            }
        }
    }

    fn handle_origin(&self, item: &Projected) -> Vec3 {
        if self.center_pivot {
            item.center
        } else {
            item.world.origin
        }
    }

    fn handle_basis(&self, item: &Projected) -> [Vec3; 3] {
        if self.tool == Tool::Scale {
            item.world.basis
        } else if self.global_space {
            AXES
        } else {
            item.parent.basis
        }
    }

    fn handles(&self, item: &Projected) -> [[f32; 2]; 3] {
        self.handle_basis(item).map(|axis| {
            let [x, y] = self.vector(axis);
            let length = x.hypot(y).max(0.01);
            [x * 35. / length, y * 35. / length]
        })
    }

    fn light_handle(&self, direction: Vec3) -> Option<[f32; 2]> {
        let [x, y] = self
            .vector(normalized(direction)?)
            .map(|value| value * 70. / self.zoom);
        Some(if x.hypot(y) < 14. { [14., 0.] } else { [x, y] })
    }

    fn drag_axis(&self, item: &Projected, axis: usize, size: [f32; 2]) -> [f32; 2] {
        let direction = if self.global_space {
            AXES[axis]
        } else {
            item.parent.basis[axis]
        };
        if !self.perspective {
            return self.vector(direction);
        }
        let origin = self.handle_origin(item);
        let [x, y] = self.project(origin, size);
        let [dx, dy] = self.project(add(origin, mul(direction, 0.01)), size);
        [(dx - x) * 100., (dy - y) * 100.]
    }

    fn plane_handles(&self, item: &Projected, size: [f32; 2]) -> [([f32; 2], [usize; 2]); 3] {
        let [x, y] = self.project(self.handle_origin(item), size);
        let h = self.handles(item);
        [[0, 1], [1, 2], [0, 2]].map(|[a, b]| {
            (
                [x + (h[a][0] + h[b][0]) * 0.35, y + (h[a][1] + h[b][1]) * 0.35],
                [a, b],
            )
        })
    }

    fn rotation_ring(
        &self,
        item: &Projected,
        axis: usize,
        size: [f32; 2],
        world_radius: f32,
    ) -> [[f32; 2]; 25] {
        let basis = self.handle_basis(item);
        let origin = self.handle_origin(item);
        let u = normalized(basis[(axis + 1) % 3]).unwrap_or(AXES[(axis + 1) % 3]);
        let v = normalized(basis[(axis + 2) % 3]).unwrap_or(AXES[(axis + 2) % 3]);
        std::array::from_fn(|step| {
            let (s, c) = (step as f32 * std::f32::consts::TAU / 24.).sin_cos();
            let offset = add(mul(u, world_radius * c), mul(v, world_radius * s));
            self.project(add(origin, offset), size)
        })
    }

    fn rect_corners(&self, item: &Projected, size: [f32; 2]) -> [[f32; 2]; 4] {
        let [ox, oy] = self.project(item.world.origin, size);
        let pts = item.corners.map(|c| self.project(c, size));
        let mut min_x = pts.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        let mut max_x = pts.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
        let mut min_y = pts.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        let mut max_y = pts.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
        if max_x - min_x < 24. {
            min_x = ox - 18.;
            max_x = ox + 18.;
        }
        if max_y - min_y < 24. {
            min_y = oy - 18.;
            max_y = oy + 18.;
        }
        [[min_x, min_y], [max_x, min_y], [max_x, max_y], [min_x, max_y]]
    }

    fn snap_surface_world(
        &self,
        point: [f32; 2],
        size: [f32; 2],
        objects: &[Object],
        exclude_id: Id,
        draft: Option<ViewEdit>,
    ) -> Option<Vec3> {
        let project = self.projector(size, 1.);
        let mut best: Option<(f32, Vec3)> = None;
        for item in self.model(objects, draft) {
            if item.object.id == exclude_id {
                continue;
            }
            for face in &item.object.faces {
                let w = face.vertices.map(|p| item.world.point(p));
                let Some(sf) = ScreenFace::new(w.map(&project), 0) else {
                    continue;
                };
                if let Some((u, v, depth)) = sf.barycentric(point[0], point[1]) {
                    let hit = add(w[0], add(mul(sub(w[1], w[0]), u), mul(sub(w[2], w[0]), v)));
                    if best.is_none_or(|(d, _)| depth > d) {
                        best = Some((depth, hit));
                    }
                }
            }
        }
        best.map(|(_, hit)| hit)
    }

    fn snap_vertex_world(
        &self,
        point: [f32; 2],
        size: [f32; 2],
        objects: &[Object],
        exclude_id: Id,
        draft: Option<ViewEdit>,
    ) -> Option<Vec3> {
        let dist = |p: [f32; 2]| (point[0] - p[0]).hypot(point[1] - p[1]);
        let mut best: Option<(f32, Vec3)> = None;
        for item in self.model(objects, draft) {
            if item.object.id == exclude_id {
                continue;
            }
            let face_verts = item
                .object
                .faces
                .iter()
                .flat_map(|f| f.vertices.into_iter().map(|v| item.world.point(v)));
            let corner_verts = item.corners.into_iter();
            for v in face_verts.chain(corner_verts) {
                let d = dist(self.project(v, size));
                if d <= 24. && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, v));
                }
            }
        }
        best.map(|(_, v)| v)
    }

    fn orientation_origin(&self, size: [f32; 2]) -> Option<[f32; 2]> {
        if self.game_view || !self.overlay_visible || !self.show_orientation_overlay || size[0] < 142. || size[1] < 100. {
            return None;
        }
        Some(match self.gizmo_corner {
            OverlayCorner::TopLeft => [52., 53.],
            OverlayCorner::TopRight => [size[0] - 52., 53.],
            OverlayCorner::BottomLeft => [52., size[1] - 53.],
            OverlayCorner::BottomRight => [size[0] - 52., size[1] - 53.],
        })
    }

    fn orientation_handles(
        &self,
        size: [f32; 2],
    ) -> Option<([f32; 2], [(usize, [f32; 2], f32, usize, bool); 6])> {
        let origin = self.orientation_origin(size)?;
        let [right, up, forward] = self.camera_axes();
        let specs = [
            (0, [1., 0., 0.], 4, true),
            (0, [-1., 0., 0.], 7, false),
            (1, [0., 1., 0.], 2, true),
            (1, [0., -1., 0.], 5, false),
            (2, [0., 0., 1.], 3, true),
            (2, [0., 0., -1.], 6, false),
        ];
        let mut handles = specs.map(|(axis, dir, view, positive)| {
            let pos = [
                origin[0] + dot(dir, right) * 28.,
                origin[1] - dot(dir, up) * 28.,
            ];
            (axis, pos, dot(dir, forward), view, positive)
        });
        handles.sort_by(|a, b| a.2.total_cmp(&b.2));
        Some((origin, handles))
    }

    fn gizmo_buttons(&self, size: [f32; 2]) -> Option<[[f32; 4]; 3]> {
        let origin = self.orientation_origin(size)?;
        if size[1] < 130. {
            return None;
        }
        let top = if matches!(self.gizmo_corner, OverlayCorner::BottomLeft | OverlayCorner::BottomRight) {
            origin[1] - 72.
        } else {
            origin[1] + 37.
        };
        Some([
            [origin[0] - 44., top, origin[0] - 8., top + 16.],
            [origin[0] - 6., top, origin[0] + 28., top + 16.],
            [origin[0] - 28., top + 19., origin[0] + 28., top + 35.],
        ])
    }

    fn hit_orientation_gizmo(
        &mut self,
        point: [f32; 2],
        size: [f32; 2],
        objects: &[Object],
        selected: Option<Id>,
        draft: Option<ViewEdit>,
    ) -> bool {
        let Some((origin, handles)) = self.orientation_handles(size) else {
            return false;
        };
        let dist = |p: [f32; 2]| (point[0] - p[0]).hypot(point[1] - p[1]);
        if let Some((_, _, _, view, _)) = handles.into_iter().rev().find(|(_, pos, _, _, _)| dist(*pos) <= 9.) {
            self.set_camera(view, size, objects, selected, draft);
            return true;
        }
        if dist(origin) <= 7. {
            self.toggle_projection(size, objects, selected, draft);
            return true;
        }
        if let Some(buttons) = self.gizmo_buttons(size) {
            let inside = |r: [f32; 4]| {
                (r[0]..=r[2]).contains(&point[0]) && (r[1]..=r[3]).contains(&point[1])
            };
            if inside(buttons[0]) {
                self.toggle_projection(size, objects, selected, draft);
                return true;
            }
            if inside(buttons[1]) {
                self.reset_angle(size, objects, selected, draft);
                return true;
            }
            if inside(buttons[2]) {
                self.rotation_locked = !self.rotation_locked;
                return true;
            }
        }
        false
    }

    pub fn input(
        &mut self,
        message: u32,
        data: LPARAM,
        size: [f32; 2],
        objects: &[Object],
        selected: Option<Id>,
        draft: Option<ViewEdit>,
        ready: bool,
    ) -> Option<Action> {
        let point = [(data as i16) as f32, ((data >> 16) as i16) as f32];
        if message == WM_LBUTTONDOWN
            && self.hit_orientation_gizmo(point, size, objects, selected, draft)
        {
            return Some(Action::Redraw);
        }
        match message {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
                if message != WM_LBUTTONDOWN || self.tool == Tool::Navigate =>
            {
                self.last_pointer = Some(point);
                self.gesture = Some(if message == WM_MBUTTONDOWN {
                    Gesture::Pan { point }
                } else {
                    Gesture::Orbit {
                        point,
                        pivot: self.orbit_pivot(size, objects, selected, draft),
                        fly: message == WM_RBUTTONDOWN,
                    }
                });
            }
            ZOOM_DRAG => {
                self.last_pointer = Some(point);
                self.gesture = Some(Gesture::Zoom { point });
            }
            WM_RBUTTONUP | WM_LBUTTONUP | WM_MBUTTONUP | WM_CAPTURECHANGED => {
                if message == WM_LBUTTONUP {
                    if let Some(Gesture::BoxSelect {
                        start,
                        current,
                        additive,
                    }) = self.gesture.take()
                    {
                        self.last_pointer = None;
                        if (current[0] - start[0]).hypot(current[1] - start[1]) <= 4. {
                            return (!additive).then_some(Action::Select(None)).or(Some(Action::Redraw));
                        }
                        let [min_x, max_x] = [start[0].min(current[0]), start[0].max(current[0])];
                        let [min_y, max_y] = [start[1].min(current[1]), start[1].max(current[1])];
                        let ids = self
                            .model(objects, draft)
                            .into_iter()
                            .filter(|item| !self.unpickable.contains(&item.object.id))
                            .filter(|item| {
                                let [cx, cy] = self.project(item.center, size);
                                (min_x..=max_x).contains(&cx) && (min_y..=max_y).contains(&cy)
                            })
                            .map(|item| item.object.id)
                            .collect();
                        return Some(Action::SelectBox(ids, additive));
                    }
                }
                self.cancel_gesture();
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let steps = ((data as usize >> 16) as i16) as f32 / 120.;
                let modifiers = data as usize & 0xffff;
                if steps == 0. || self.editing_transform() {
                    return None;
                }
                if !self.mode_2d
                    && (self.tool == Tool::Navigate || self.scroll_orbit)
                    && modifiers & (WHEEL_CTRL | WHEEL_LBUTTON) == 0
                {
                    if self.rotation_locked {
                        return None;
                    }
                    let turn = steps * 0.18;
                    let [yaw, pitch] = if message == WM_MOUSEHWHEEL || modifiers & WHEEL_SHIFT != 0 {
                        [turn, 0.]
                    } else {
                        [0., turn]
                    };
                    let pivot = self.orbit_pivot(size, objects, selected, draft);
                    self.orbit(pivot, yaw, pitch);
                } else if message == WM_MOUSEHWHEEL
                    || (message == WM_MOUSEWHEEL && modifiers & WHEEL_SHIFT != 0)
                {
                    let [right, _, _] = self.camera_axes();
                    self.target = add(self.target, mul(right, -steps * 40. / self.zoom.max(0.01)));
                    self.follow_selection = false;
                    self.preview_main_camera = false;
                } else if message == WM_MOUSEWHEEL
                    && (modifiers & WHEEL_LBUTTON != 0
                        || (self.tool != Tool::Navigate
                            && !self.scroll_orbit
                            && modifiers & WHEEL_CTRL != 0))
                {
                    let [_, up, _] = self.camera_axes();
                    self.target = add(self.target, mul(up, steps * 40. / self.zoom.max(0.01)));
                    self.follow_selection = false;
                    self.preview_main_camera = false;
                } else if message == WM_MOUSEWHEEL {
                    self.zoom = (self.zoom * 1.18_f32.powf(steps)).clamp(0.01, 300.);
                    self.preview_main_camera = false;
                } else {
                    return None;
                }
                return Some(Action::Redraw);
            }
            WM_KEYDOWN
                if matches!(
                    (data as usize & 0xffff) as u16,
                    VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT
                ) =>
            {
                let key = (data as usize & 0xffff) as u16;
                let shift = (data as usize) & KEY_SHIFT != 0;
                let [right, up, forward] = self.camera_axes();
                let dir = match key {
                    VK_UP => if self.mode_2d { up } else { mul(forward, -1.) },
                    VK_DOWN => if self.mode_2d { mul(up, -1.) } else { forward },
                    VK_RIGHT => right,
                    VK_LEFT => mul(right, -1.),
                    _ => return None,
                };
                let step = (10. / self.zoom.max(1.)).max(0.25)
                    * self.camera_speed
                    * if shift { 3. } else { 1. };
                let delta = mul(dir, step);
                self.target = add(self.target, delta);
                if let Some(Gesture::Orbit { pivot, .. }) = self.gesture.as_mut() {
                    *pivot = add(*pivot, delta);
                }
                self.follow_selection = false;
                self.preview_main_camera = false;
                return Some(Action::Redraw);
            }
            WM_KEYDOWN if matches!(self.gesture, Some(Gesture::Orbit { fly: true, .. })) => {
                let key = (data as usize) & 0xffff;
                let shift = (data as usize) & KEY_SHIFT != 0;
                let [right, _, forward] = self.camera_axes();
                let dir = match key as u8 {
                    b'W' => mul(forward, -1.),
                    b'S' => forward,
                    b'D' => right,
                    b'A' => mul(right, -1.),
                    b'E' => [0., 1., 0.],
                    b'Q' => [0., -1., 0.],
                    _ => return None,
                };
                let step = (10. / self.zoom.max(1.)).max(0.25)
                    * self.camera_speed
                    * if shift { 3. } else { 1. };
                let delta = mul(dir, step);
                self.target = add(self.target, delta);
                if let Some(Gesture::Orbit { pivot, .. }) = self.gesture.as_mut() {
                    *pivot = add(*pivot, delta);
                }
                self.follow_selection = false;
                self.preview_main_camera = false;
                return Some(Action::Redraw);
            }
            WM_KEYDOWN if (data as usize & 0xffff) == b'F' as usize => {
                let shift = (data as usize) & KEY_SHIFT != 0;
                let mut model = self.model(objects, draft);
                let has_selected = model.iter().any(|item| Some(item.object.id) == selected);
                if has_selected {
                    model.retain(|item| Some(item.object.id) == selected);
                }
                if shift {
                    self.follow_selection = has_selected && !self.follow_selection;
                }
                self.fit(&model, size);
                self.preview_main_camera = false;
            }
            WM_KEYDOWN if (data as usize & 0xffff) == VK_HOME as usize => {
                self.follow_selection = false;
                self.fit(&self.model(objects, draft), size);
                self.preview_main_camera = false;
            }
            WM_KEYDOWN if (data as usize & 0xffff) == b'H' as usize => {
                if (data as usize) & KEY_SHIFT != 0 {
                    self.toggle_isolate(objects, selected);
                } else if let Some(id) = selected {
                    self.hide_selection(objects, id);
                }
            }
            WM_KEYDOWN if (data as usize & 0xffff) == b'I' as usize => {
                self.toggle_isolate(objects, selected);
            }
            WM_KEYDOWN if (data as usize & 0xffff) == b'J' as usize => self.show_all(),
            WM_KEYDOWN if (data as usize & 0xffff) == b'L' as usize => {
                self.scene_lighting = !self.scene_lighting
            }
            WM_KEYDOWN
                if matches!(
                    (data as usize & 0xffff) as u8,
                    b'W' | b'E' | b'R' | b'T' | b'Y' | b'Q'
                ) =>
            {
                self.tool = match (data as usize & 0xffff) as u8 {
                    b'E' => Tool::Rotate,
                    b'R' => Tool::Scale,
                    b'T' => Tool::Rect,
                    b'Y' => Tool::Transform,
                    b'Q' => Tool::Navigate,
                    _ => Tool::Move,
                };
                self.cancel_gesture();
                if self.tool == Tool::Navigate {
                    self.preview_main_camera = false;
                }
            }
            WM_MOUSEMOVE if self.last_pointer == Some(point) => return None,
            WM_MOUSEMOVE => {
                self.last_pointer = Some(point);
                match self.gesture.as_mut() {
                    Some(Gesture::Orbit {
                        point: previous,
                        pivot,
                        ..
                    }) => {
                        let [dx, dy] = [point[0] - previous[0], point[1] - previous[1]];
                        let pivot = *pivot;
                        *previous = point;
                        self.orbit(pivot, dx * 0.012, dy * 0.010);
                        return Some(Action::Redraw);
                    }
                    Some(Gesture::Pan { point: previous }) => {
                        let [dx, dy] = [
                            (previous[0] - point[0]) / self.zoom,
                            (point[1] - previous[1]) / self.zoom,
                        ];
                        *previous = point;
                        let [right, up, _] = self.camera_axes();
                        self.target = add(self.target, add(mul(right, dx), mul(up, dy)));
                        self.follow_selection = false;
                        self.preview_main_camera = false;
                        return Some(Action::Redraw);
                    }
                    Some(Gesture::Zoom { point: previous }) => {
                        let delta = (point[0] - previous[0]) - (point[1] - previous[1]);
                        *previous = point;
                        self.zoom = (self.zoom * 1.01_f32.powf(delta)).clamp(0.01, 300.);
                        self.preview_main_camera = false;
                        return Some(Action::Redraw);
                    }
                    Some(Gesture::Aim {
                        id,
                        point: origin,
                        start,
                    }) => {
                        let (id, origin, start) = (*id, *origin, *start);
                        let [right, up, _] = self.camera_axes();
                        let rotate = |vector, axis, angle: f32| {
                            let (sin, cos) = angle.sin_cos();
                            add(
                                add(mul(vector, cos), mul(cross(axis, vector), sin)),
                                mul(axis, dot(axis, vector) * (1. - cos)),
                            )
                        };
                        let direction = rotate(
                            rotate(start, up, (point[0] - origin[0]) * 0.014),
                            right,
                            (point[1] - origin[1]) * 0.014,
                        );
                        return Some(Action::Edit(ViewEdit::Direction(id, direction)));
                    }
                    Some(Gesture::Move {
                        id,
                        point: origin,
                        start,
                        axes,
                        screen,
                        single,
                        global,
                        parent_basis,
                    }) => {
                        let [dx, dy] = [point[0] - origin[0], point[1] - origin[1]];
                        let [[ax, ay], [bx, by]] = *screen;
                        let mut value = *start;
                        let (d0, d1) = if *single {
                            let norm = ax * ax + ay * ay;
                            if norm < 0.000001 {
                                return None;
                            }
                            ((dx * ax + dy * ay) / norm, 0.)
                        } else {
                            let det = ax * by - ay * bx;
                            if det.abs() < 0.000001 {
                                return None;
                            }
                            ((dx * by - dy * bx) / det, (ax * dy - ay * dx) / det)
                        };
                        if *global {
                            let world_delta = add(mul(AXES[axes[0]], d0), mul(AXES[axes[1]], d1));
                            for c in 0..3 {
                                let len_sq = dot(parent_basis[c], parent_basis[c]);
                                if len_sq > 0.000001 {
                                    value[c] += dot(world_delta, parent_basis[c]) / len_sq;
                                }
                            }
                        } else {
                            value[axes[0]] += d0;
                            if !*single {
                                value[axes[1]] += d1;
                            }
                        }
                        let (id, axes, single) = (*id, *axes, *single);
                        if self.snap_enabled {
                            match self.snap_mode {
                                SnapMode::Grid => {
                                    value[axes[0]] = snap_step(value[axes[0]], self.move_snap);
                                    if !single {
                                        value[axes[1]] = snap_step(value[axes[1]], self.move_snap);
                                    }
                                }
                                SnapMode::Surface => {
                                    if let Some(hit) = self.snap_surface_world(point, size, objects, id, draft) {
                                        if let Some(item) = self.model(objects, draft).into_iter().find(|i| i.object.id == id) {
                                            value = world_to_parent_local(hit, item.parent);
                                        }
                                    }
                                }
                                SnapMode::Vertex => {
                                    if let Some(hit) = self.snap_vertex_world(point, size, objects, id, draft) {
                                        if let Some(item) = self.model(objects, draft).into_iter().find(|i| i.object.id == id) {
                                            value = world_to_parent_local(hit, item.parent);
                                        }
                                    }
                                }
                            }
                        }
                        if value.iter().all(|v| v.abs() <= 1_000_000.) {
                            return Some(Action::Edit(ViewEdit::Position(id, value)));
                        }
                    }
                    Some(Gesture::Adjust {
                        id,
                        start,
                        axis,
                        point: origin,
                        screen: [x, y],
                        mode,
                    }) => {
                        let [dx, dy] = [point[0] - origin[0], point[1] - origin[1]];
                        let mut value = *start;
                        let edit = if *mode == Tool::Rotate {
                            let mut angle = (value[*axis] + (-dx * *y + dy * *x) / 1800.)
                                .clamp(-1_000_000., 1_000_000.);
                            if self.snap_enabled {
                                angle = snap_step(angle, self.rotate_snap.to_radians());
                            }
                            value[*axis] = angle;
                            ViewEdit::Rotation(*id, value)
                        } else if *axis == 3 {
                            let multiplier = ((dx - dy) / 180.).clamp(-20., 20.).exp();
                            for c in 0..3 {
                                let mut s = (value[c].abs() * multiplier)
                                    .clamp(0.001, 10000.)
                                    .copysign(value[c]);
                                if self.snap_enabled {
                                    s = snap_step(s, self.scale_snap).max(0.001).copysign(value[c]);
                                }
                                value[c] = s;
                            }
                            ViewEdit::Scale(*id, value)
                        } else if *axis == 4 {
                            let mx = (1. + (dx * *x) / 100.).clamp(0.05, 100.);
                            let my = (1. + (dy * *y) / 100.).clamp(0.05, 100.);
                            let mut sx = (value[0].abs() * mx).clamp(0.001, 10000.).copysign(value[0]);
                            let mut sy = (value[1].abs() * my).clamp(0.001, 10000.).copysign(value[1]);
                            if self.snap_enabled {
                                sx = snap_step(sx, self.scale_snap).max(0.001).copysign(value[0]);
                                sy = snap_step(sy, self.scale_snap).max(0.001).copysign(value[1]);
                            }
                            value[0] = sx;
                            value[1] = sy;
                            ViewEdit::Scale(*id, value)
                        } else {
                            let multiplier = ((dx * *x + dy * *y) / 2600.).clamp(-20., 20.).exp();
                            let mut s = (value[*axis].abs() * multiplier)
                                .clamp(0.001, 10000.)
                                .copysign(value[*axis]);
                            if self.snap_enabled {
                                s = snap_step(s, self.scale_snap).max(0.001).copysign(value[*axis]);
                            }
                            value[*axis] = s;
                            ViewEdit::Scale(*id, value)
                        };
                        return Some(Action::Edit(edit));
                    }
                    Some(Gesture::ResizeCollider {
                        id,
                        kind,
                        axis,
                        start,
                        point: origin,
                        screen: [sx, sy],
                    }) => {
                        let [dx, dy] = [point[0] - origin[0], point[1] - origin[1]];
                        let len = sx.hypot(*sy).max(1.0);
                        let delta = (dx * *sx + dy * *sy) / len / self.zoom.max(0.01);
                        let mut next = *start;
                        if kind == "sphere" {
                            let r = (start[0] + delta).clamp(0.05, 10000.0);
                            next = [r, r, r];
                        } else if kind == "capsule" {
                            if *axis == 1 {
                                next[1] = (start[1] + delta * 2.0).clamp(0.05, 10000.0);
                            } else {
                                let r = (start[0] + delta).clamp(0.05, 10000.0);
                                next[0] = r;
                                next[2] = r;
                            }
                        } else {
                            next[*axis] = (start[*axis] + delta * 2.0).clamp(0.05, 10000.0);
                        }
                        return Some(Action::Edit(ViewEdit::ColliderSize(*id, next)));
                    }
                    Some(Gesture::BoxSelect { current, .. }) => {
                        *current = point;
                        return Some(Action::Redraw);
                    }
                    None => {}
                }
            }
            WM_LBUTTONDOWN
                if self.preview_main_camera && objects.iter().any(|object| {
                    object.camera.is_some() && !self.hidden.contains(&object.id)
                }) =>
            {
                return None;
            }
            WM_LBUTTONDOWN | CTRL_LBUTTONDOWN => {
                let additive = message == CTRL_LBUTTONDOWN;
                self.last_pointer = Some(point);
                let model = self.model(objects, draft);
                let dist = |p: [f32; 2]| (point[0] - p[0]).hypot(point[1] - p[1]);
                let axis = if additive {
                    None
                } else {
                    model
                    .iter()
                    .find(|item| {
                        Some(item.object.id) == selected && self.tool.available(item.object)
                    })
                    .and_then(|item| {
                        if self.tool == Tool::Rect {
                            return None;
                        }
                        let [x, y] = self.project(self.handle_origin(item), size);
                        let [px, py] = [point[0] - x, point[1] - y];
                        self.handles(item)
                            .into_iter()
                            .enumerate()
                            .filter_map(|(axis, [dx, dy])| {
                                let length = dx.hypot(dy);
                                if length <= 1. {
                                    return None;
                                }
                                let t = if matches!(self.tool, Tool::Move | Tool::Transform) {
                                    ((px * dx + py * dy) / length.powi(2)).clamp(0.4, 1.)
                                } else {
                                    1.
                                };
                                let distance = dist([x + t * dx, y + t * dy]);
                                (distance <= 9.).then_some((axis, distance))
                            })
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .map(|(axis, _)| (item, axis))
                    })
                };
                if ready && !additive && axis.is_none() {
                    if let Some(item) = model
                        .iter()
                        .find(|item| Some(item.object.id) == selected && self.tool.available(item.object))
                    {
                        let [ox, oy] = self.project(self.handle_origin(item), size);
                        if self.tool == Tool::Rect {
                            let corners = self.rect_corners(item, size);
                            if item.object.scalable {
                                if let Some((ci, _)) = corners
                                    .iter()
                                    .enumerate()
                                    .find(|(_, c)| dist(**c) <= 9.)
                                {
                                    let sx = if ci == 0 || ci == 3 { -1. } else { 1. }
                                        * ((corners[1][0] - corners[0][0]).abs().max(24.) * 0.5);
                                    let sy = if ci == 0 || ci == 1 { -1. } else { 1. }
                                        * ((corners[2][1] - corners[0][1]).abs().max(24.) * 0.5);
                                    self.gesture = Some(Gesture::Adjust {
                                        id: item.object.id,
                                        start: item.object.scale,
                                        axis: 4,
                                        point,
                                        screen: [sx.recip() * 100., sy.recip() * 100.],
                                        mode: Tool::Scale,
                                    });
                                    return None;
                                }
                            }
                            if item.object.movable
                                && (corners[0][0]..=corners[1][0]).contains(&point[0])
                                && (corners[0][1]..=corners[2][1]).contains(&point[1])
                            {
                                let screen = std::array::from_fn::<_, 3, _>(|a| self.drag_axis(item, a, size));
                                self.gesture = Some(Gesture::Move {
                                    id: item.object.id,
                                    point,
                                    start: item.object.position,
                                    axes: [0, 1],
                                    screen: [screen[0], screen[1]],
                                    single: false,
                                    global: self.global_space,
                                    parent_basis: item.parent.basis,
                                });
                                return None;
                            }
                        }
                        if matches!(self.tool, Tool::Scale | Tool::Transform)
                            && item.object.scalable
                            && dist([ox, oy]) <= 9.
                        {
                            self.gesture = Some(Gesture::Adjust {
                                id: item.object.id,
                                start: item.object.scale,
                                axis: 3,
                                point,
                                screen: [1., -1.],
                                mode: Tool::Scale,
                            });
                            return None;
                        }
                        if matches!(self.tool, Tool::Move | Tool::Transform) && item.object.movable {
                            if let Some((_, axes)) = self
                                .plane_handles(item, size)
                                .into_iter()
                                .find(|(pos, _)| dist(*pos) <= 8.)
                            {
                                let screen = std::array::from_fn::<_, 3, _>(|a| self.drag_axis(item, a, size));
                                self.gesture = Some(Gesture::Move {
                                    id: item.object.id,
                                    point,
                                    start: item.object.position,
                                    axes,
                                    screen: axes.map(|a| screen[a]),
                                    single: false,
                                    global: self.global_space,
                                    parent_basis: item.parent.basis,
                                });
                                return None;
                            }
                        }
                        if matches!(self.tool, Tool::Rotate | Tool::Transform) && item.object.rotatable {
                            let ring_r = 48. / self.zoom.max(0.01);
                            let ring_hit = (0..3)
                                .filter_map(|axis| {
                                    let ring = self.rotation_ring(item, axis, size, ring_r);
                                    let d = ring
                                        .iter()
                                        .map(|p| dist(*p))
                                        .fold(f32::INFINITY, f32::min);
                                    (d <= 8.).then_some((axis, d))
                                })
                                .min_by(|a, b| a.1.total_cmp(&b.1));
                            if let Some((axis, _)) = ring_hit {
                                self.gesture = Some(Gesture::Adjust {
                                    id: item.object.id,
                                    start: item.object.rotation,
                                    axis,
                                    point,
                                    screen: [point[0] - ox, point[1] - oy],
                                    mode: Tool::Rotate,
                                });
                                return None;
                            }
                        }
                    }
                    if let Some(item) = model
                        .iter()
                        .find(|item| {
                            Some(item.object.id) == selected
                                && item.object.aimable
                                && self.gizmo_visible(item.object.id, GizmoKind::Light)
                        })
                    {
                        if let Some(direction) = item
                            .light
                            .and_then(|light| light.direction)
                            .and_then(normalized)
                        {
                            let [x, y] = self.project(self.handle_origin(item), size);
                            if self
                                .light_handle(direction)
                                .is_some_and(|[dx, dy]| dist([x + dx, y + dy]) <= 9.)
                            {
                                self.gesture = Some(Gesture::Aim {
                                    id: item.object.id,
                                    point,
                                    start: direction,
                                });
                                return None;
                            }
                        }
                    }
                    if self.tool == Tool::Scale && !self.preview_main_camera {
                        if let Some(item) = model.iter().find(|item| Some(item.object.id) == selected) {
                            if let Some(col) = item.object.collider.as_ref().filter(|col| self.collider_guide_visible(item.object.id, col)) {
                                let size_val = match draft {
                                    Some(ViewEdit::ColliderSize(id, v)) if id == item.object.id => v,
                                    _ => col.size,
                                };
                                let hx = size_val[0] * if col.kind == "box" { 0.5 } else { 1.0 };
                                let hy = size_val[1] * if col.kind == "sphere" { 1.0 } else { 0.5 };
                                let hz = if col.kind == "box" { size_val[2] * 0.5 } else { size_val[0] };
                                let center_p = self.project(item.world.point(col.offset), size);
                                let handle_pts = [
                                    self.project(item.world.point(add(col.offset, [hx, 0., 0.])), size),
                                    self.project(item.world.point(add(col.offset, [0., hy, 0.])), size),
                                    self.project(item.world.point(add(col.offset, [0., 0., hz])), size),
                                ];
                                if let Some(axis) = handle_pts.iter().position(|hp| dist(*hp) <= 10.) {
                                    let screen = [handle_pts[axis][0] - center_p[0], handle_pts[axis][1] - center_p[1]];
                                    self.gesture = Some(Gesture::ResizeCollider {
                                        id: item.object.id,
                                        kind: col.kind.clone(),
                                        axis,
                                        start: size_val,
                                        point,
                                        screen,
                                    });
                                    return None;
                                }
                            }
                        }
                    }
                }
                let pick_object = || {
                    let project = self.projector(size, 1.);
                    let near = self.near_plane(size);
                    let surface = model
                        .iter()
                        .filter(|item| !self.unpickable.contains(&item.object.id))
                        .filter_map(|item| {
                            Self::faces(item, &project, &[], near, self.far_plane(size))
                                .filter_map(|face| face.depth_at(point[0], point[1]))
                                .max_by(f32::total_cmp)
                                .map(|depth| (item, depth))
                        })
                        .max_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(item, _)| item);
                    let marker = model
                        .iter()
                        .filter(|item| {
                            item.object.faces.is_empty() && !self.unpickable.contains(&item.object.id)
                        })
                        .filter_map(|item| {
                            let d = dist(self.project(item.center, size));
                            if d <= 12. {
                                return Some((item, d));
                            }
                            if item.object.bounds.is_none() {
                                return None;
                            }
                            let corners = item.corners.map(|corner| self.project(corner, size));
                            let low = std::array::from_fn::<_, 2, _>(|i| {
                                corners.iter().map(|p| p[i]).fold(f32::INFINITY, f32::min)
                            });
                            let high = std::array::from_fn::<_, 2, _>(|i| {
                                corners
                                    .iter()
                                    .map(|p| p[i])
                                    .fold(f32::NEG_INFINITY, f32::max)
                            });
                            (0..2)
                                .all(|i| (low[i] - 4. ..=high[i] + 4.).contains(&point[i]))
                                .then_some((item, d + 20.))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(item, _)| item);
                    let marker_first = marker.filter(|item| {
                        item.object.light.is_some() && dist(self.project(item.center, size)) <= 9.
                    });
                    marker_first.or(surface).or(marker)
                };
                let Some(item) = axis.map(|(item, _)| item).or_else(pick_object) else {
                    self.gesture = Some(Gesture::BoxSelect {
                        start: point,
                        current: point,
                        additive,
                    });
                    return None;
                };
                if additive {
                    return Some(Action::SelectAdd(item.object.id));
                }
                if ready && matches!(self.tool, Tool::Move | Tool::Transform) && item.object.movable {
                    let screen =
                        std::array::from_fn::<_, 3, _>(|axis| self.drag_axis(item, axis, size));
                    let area = |a: usize, b: usize| {
                        (screen[a][0] * screen[b][1] - screen[a][1] * screen[b][0]).abs()
                    };
                    let axes = axis.map_or_else(
                        || {
                            let xy = area(0, 1);
                            let yz = area(1, 2);
                            if area(0, 2) >= xy.max(yz) * 0.12 {
                                [0, 2]
                            } else if xy >= yz {
                                [0, 1]
                            } else {
                                [1, 2]
                            }
                        },
                        |(_, axis)| [axis, axis],
                    );
                    self.gesture = Some(Gesture::Move {
                        id: item.object.id,
                        point,
                        start: item.object.position,
                        axes,
                        screen: axes.map(|axis| screen[axis]),
                        single: axis.is_some(),
                        global: self.global_space,
                        parent_basis: item.parent.basis,
                    });
                } else if ready {
                    if let Some((_, axis)) = axis {
                        self.gesture = Some(Gesture::Adjust {
                            id: item.object.id,
                            start: if self.tool == Tool::Rotate {
                                item.object.rotation
                            } else {
                                item.object.scale
                            },
                            axis,
                            point,
                            screen: self.handles(item)[axis],
                            mode: self.tool,
                        });
                    }
                }
                return Some(Action::Select(Some(item.object.id)));
            }
            _ => {}
        }
        (message == WM_KEYDOWN).then_some(Action::Redraw)
    }

    pub unsafe fn draw(
        &mut self,
        item: &DRAWITEMSTRUCT,
        font: HFONT,
        objects: &[Object],
        selected: Option<Id>,
        draft: Option<ViewEdit>,
        status_hint: Option<&str>,
    ) {
        let rect = item.rcItem;
        let size = SIZE {
            cx: rect.right - rect.left,
            cy: rect.bottom - rect.top,
        };
        if size.cx <= 0 || size.cy <= 0 {
            return;
        }
        if self
            .frame
            .as_ref()
            .is_none_or(|frame| frame.size.cx != size.cx || frame.size.cy != size.cy)
        {
            self.frame = FrameBuffer::new(item.hDC, size);
        }
        if let Some(dc) = self.frame.as_ref().map(|frame| frame.dc) {
            let frame_rect = RECT {
                left: 0,
                top: 0,
                right: size.cx,
                bottom: size.cy,
            };
            self.draw_frame(dc, frame_rect, font, objects, selected, draft, status_hint);
            BitBlt(
                item.hDC, rect.left, rect.top, size.cx, size.cy, dc, 0, 0, SRCCOPY,
            );
        } else {
            self.draw_frame(item.hDC, rect, font, objects, selected, draft, status_hint);
        }
    }

    unsafe fn draw_frame(
        &mut self,
        dc: HDC,
        rect: RECT,
        font: HFONT,
        objects: &[Object],
        selected: Option<Id>,
        draft: Option<ViewEdit>,
        status_hint: Option<&str>,
    ) {
        let size = [
            (rect.right - rect.left) as f32,
            (rect.bottom - rect.top) as f32,
        ];
        if size[0] <= 0. || size[1] <= 0. {
            return;
        }
        let model = self.model(objects, draft);
        if !self.fitted {
            self.fit(&model, size);
            self.snap_smoothing();
        }
        self.update_follow(&model, selected);
        let goal = (self.yaw, self.pitch, self.target, self.zoom);
        self.yaw = self.smooth_yaw;
        self.pitch = self.smooth_pitch;
        self.target = self.smooth_target;
        self.zoom = self.smooth_zoom;
        let old_font = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        let pixel = |value: f32| value.clamp(-1_000_000., 1_000_000.) as i32;
        let line = |a: [f32; 2], b: [f32; 2]| {
            MoveToEx(
                dc,
                rect.left + pixel(a[0]),
                rect.top + pixel(a[1]),
                null_mut(),
            );
            LineTo(dc, rect.left + pixel(b[0]), rect.top + pixel(b[1]));
        };
        let pen = |color, width| CreatePen(PS_SOLID, width, color);
        let normal = pen(0xab9580, 1);
        let highlight = pen(0xffc66b, 2);
        let light_pen = pen(0x63dcff, 2);
        let collider_pen = pen(0x8ae04c, 1);
        let trigger_pen = CreatePen(PS_DOT, 1, 0x66d1ff);
        let camera_pen = pen(0xffe87c, 1);
        let axes = [pen(0x6767ff, 2), pen(0x68ca71, 2), pen(0xffa562, 2)];
        let old_pen = SelectObject(dc, normal);
        let ratio = (1024. / size[0].max(size[1])).min(1.);
        let mut active_camera: Option<([Vec3; 3], Vec3, f32, f32, String)> = None;
        if let Some(cam_idx) = self.preview_camera_index(&model, selected) {
            let item = &model[cam_idx];
            if let Some(cam) = item.object.camera {
                let right = normalized(item.world.basis[0]).unwrap_or(AXES[0]);
                let up = normalized(item.world.basis[1]).unwrap_or(AXES[1]);
                let back = normalized(item.world.basis[2]).unwrap_or(AXES[2]);
                active_camera = Some(([right, up, back], item.world.origin, cam.fov, cam.near_clip.max(0.01), item.object.name.clone()));
            }
        }
        let ortho_project = self.projector(size, ratio);
        let project = |point: Vec3| -> Vec3 {
            if let Some(([right, up, back], eye, fov, near_clip, _)) = &active_camera {
                let p = sub(point, *eye);
                let depth = dot(p, *back);
                let focal = (size[1] * 0.5) / (fov.to_radians() * 0.5).tan().max(0.01);
                let factor = focal / (-depth).max(*near_clip);
                [
                    ratio * (size[0] * 0.5 + dot(p, *right) * factor),
                    ratio * (size[1] * 0.5 - dot(p, *up) * factor),
                    factor,
                ]
            } else {
                ortho_project(point)
            }
        };
        let near = if let Some(([_, _, back], eye, _, near_clip, _)) = &active_camera {
            Some((*back, dot(*eye, *back) - *near_clip))
        } else {
            self.near_plane(size)
        };
        let far = if active_camera.is_some() {
            None
        } else {
            self.far_plane(size)
        };
        let [gx, gy, gw, gh] = if self.game_view {
            self.game_view_rect(size)
        } else {
            [0., 0., size[0], size[1]]
        };
        let surface = &mut self.surface;
        surface.clear(size.map(|dimension| (dimension * ratio).ceil().max(1.) as usize));
        if self.game_view {
            surface.color.fill(0x0d0f14);
        } else if self.show_skybox {
            let [sw, sh] = surface.size;
            for row in 0..sh {
                let t = 1. - (row as f32 / sh.max(1) as f32);
                let r = (0x17 as f32 + 6. * t) as u32;
                let g = (0x1a as f32 + 10. * t) as u32;
                let b = (0x20 as f32 + 18. * t) as u32;
                let sky = (r << 16) | (g << 8) | b;
                let start = row * sw;
                surface.color[start..start + sw].fill(sky);
            }
        }
        let step = if self.grid_spacing > 0. {
            self.grid_spacing
        } else {
            10_f32.powf((30. / self.zoom).log10().floor())
        };
        let x = (self.target[0] / step).floor() * step;
        let y = (self.target[1] / step).floor() * step;
        let z = (self.target[2] / step).floor() * step;
        let plane = if self.mode_2d { GridPlane::XY } else { self.grid_plane };
        if active_camera.is_none() && !self.game_view && self.grid_opacity > 0.01 {
            let blend = |bg: u32, fg: u32, a: f32| {
                ((bg as f32 + (fg as f32 - bg as f32) * a).round() as u32).clamp(0, 255)
            };
            let a = self.grid_opacity.clamp(0., 1.);
            let grid_color = (blend(0x17, 0x2b, a) << 16)
                | (blend(0x1a, 0x30, a) << 8)
                | blend(0x20, 0x38, a);
            for i in -30..=30 {
                let offset = i as f32 * step;
                let lines = match plane {
                    GridPlane::XY => [
                        (
                            [x + offset, y - step * 30., 0.],
                            [x + offset, y + step * 30., 0.],
                        ),
                        (
                            [x - step * 30., y + offset, 0.],
                            [x + step * 30., y + offset, 0.],
                        ),
                    ],
                    GridPlane::YZ => [
                        (
                            [0., y + offset, z - step * 30.],
                            [0., y + offset, z + step * 30.],
                        ),
                        (
                            [0., y - step * 30., z + offset],
                            [0., y + step * 30., z + offset],
                        ),
                    ],
                    GridPlane::XZ => [
                        (
                            [x + offset, 0., z - step * 30.],
                            [x + offset, 0., z + step * 30.],
                        ),
                        (
                            [x - step * 30., 0., z + offset],
                            [x + step * 30., 0., z + offset],
                        ),
                    ],
                };
                for (start, end) in lines {
                    surface.grid_line(project(start), project(end), grid_color);
                }
            }
        }
        let mut lights = if self.scene_lighting {
            model
                .iter()
                .filter_map(|item| {
                    let light = item.light?;
                    (light.enabled
                        && light.intensity.is_finite()
                        && light.intensity > 0.
                        && light
                            .direction
                            .map_or(light.range.is_finite() && light.range > 0., |direction| {
                                normalized(direction).is_some()
                            }))
                    .then_some((light, item.world.origin))
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        lights.sort_by_key(|(light, _)| light.direction.is_none());
        lights.truncate(8);
        let mut tri_count = 0usize;
        for object in &model {
            for mut face in Self::faces_with_mode(object, &project, &lights, near, far, self.draw_mode) {
                tri_count += 1;
                if self.show_fog {
                    let fog = (1. - face.vertices[0][2].clamp(0.15, 1.0)).clamp(0., 0.75);
                    let mix = |c: u32, target: u32| {
                        ((c as f32 + (target as f32 - c as f32) * fog).round() as u32).clamp(0, 255)
                    };
                    let r = mix((face.color >> 16) & 0xff, 0x17);
                    let g = mix((face.color >> 8) & 0xff, 0x1a);
                    let b = mix(face.color & 0xff, 0x20);
                    face.color = (r << 16) | (g << 8) | b;
                }
                surface.triangle(face);
            }
        }
        let [width, height] = surface.size.map(|dimension| dimension as i32);
        let mut bitmap = BITMAPINFO::default();
        bitmap.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bitmap.bmiHeader.biWidth = width;
        bitmap.bmiHeader.biHeight = -height;
        bitmap.bmiHeader.biPlanes = 1;
        bitmap.bmiHeader.biBitCount = 32;
        if self.game_view && (gx > 0.5 || gy > 0.5) {
            let bg_brush = CreateSolidBrush(0x140f0d);
            FillRect(dc, &rect, bg_brush);
            DeleteObject(bg_brush);
        }
        StretchDIBits(
            dc,
            rect.left + pixel(gx),
            rect.top + pixel(gy),
            pixel(gw),
            pixel(gh),
            0,
            0,
            width,
            height,
            surface.color.as_ptr().cast(),
            &bitmap,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        for object in &model {
            if active_camera.is_some() || self.game_view {
                continue;
            }
            let active = Some(object.object.id) == selected;
            SelectObject(dc, if active { highlight } else { normal });
            let corners = object.corners.map(|point| self.project(point, size));
            let [x, y] = self.project(object.center, size);
            if object.object.bounds.is_some()
                && (active || object.object.faces.is_empty())
                && self.gizmo_visible(object.object.id, GizmoKind::Bounds)
            {
                for (a, b) in EDGES {
                    line(corners[a], corners[b]);
                }
            }
            if matches!(self.draw_mode, DrawMode::Wireframe | DrawMode::ShadedWireframe) {
                SelectObject(dc, if active { highlight } else { normal });
                for face in &object.object.faces {
                    let pts = face.vertices.map(|v| self.project(object.world.point(v), size));
                    for i in 0..3 {
                        line(pts[i], pts[(i + 1) % 3]);
                    }
                }
            }
            if let Some(col) = &object.object.collider {
                if self.collider_guide_visible(object.object.id, col) {
                    let size_val = match draft {
                        Some(ViewEdit::ColliderSize(id, v)) if id == object.object.id => v,
                        _ => col.size,
                    };
                    SelectObject(dc, if col.is_trigger { trigger_pen } else { collider_pen });
                    let local_pt = |lp: Vec3| self.project(object.world.point(add(col.offset, lp)), size);
                    if col.kind == "box" {
                        let [hx, hy, hz] = [size_val[0] * 0.5, size_val[1] * 0.5, size_val[2] * 0.5];
                        let c = [
                            local_pt([-hx, -hy, -hz]), local_pt([hx, -hy, -hz]),
                            local_pt([-hx, hy, -hz]), local_pt([hx, hy, -hz]),
                            local_pt([-hx, -hy, hz]), local_pt([hx, -hy, hz]),
                            local_pt([-hx, hy, hz]), local_pt([hx, hy, hz]),
                        ];
                        for (a, b) in EDGES { line(c[a], c[b]); }
                    } else if col.kind == "sphere" {
                        let r = size_val[0].max(0.01);
                        for plane in 0..3 {
                            let pt_at = |t: f32| {
                                let (s, c) = t.sin_cos();
                                match plane {
                                    0 => local_pt([r * c, r * s, 0.]),
                                    1 => local_pt([r * c, 0., r * s]),
                                    _ => local_pt([0., r * c, r * s]),
                                }
                            };
                            let mut prev = pt_at(0.);
                            for step in 1..=20 {
                                let next = pt_at(step as f32 * std::f32::consts::TAU / 20.);
                                line(prev, next);
                                prev = next;
                            }
                        }
                    } else {
                        let r = size_val[0].max(0.01);
                        let hh = (size_val[1] * 0.5 - r).max(0.0);
                        for sign in [-1.0f32, 1.0f32] {
                            let mut prev = local_pt([r, sign * hh, 0.]);
                            for step in 1..=16 {
                                let (s, c) = (step as f32 * std::f32::consts::TAU / 16.).sin_cos();
                                let next = local_pt([r * c, sign * hh, r * s]);
                                line(prev, next);
                                prev = next;
                            }
                        }
                        for (dx, dz) in [(r, 0.), (-r, 0.), (0., r), (0., -r)] {
                            line(local_pt([dx, -hh, dz]), local_pt([dx, hh, dz]));
                        }
                    }
                    if active && self.tool == Tool::Scale && status_hint.is_none() {
                        let hx = size_val[0] * if col.kind == "box" { 0.5 } else { 1.0 };
                        let hy = size_val[1] * if col.kind == "sphere" { 1.0 } else { 0.5 };
                        let hz = if col.kind == "box" { size_val[2] * 0.5 } else { size_val[0] };
                        let handle_pts = [
                            local_pt([hx, 0., 0.]),
                            local_pt([0., hy, 0.]),
                            local_pt([0., 0., hz]),
                        ];
                        let prev_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
                        for hp in handle_pts {
                            let px = rect.left + pixel(hp[0]);
                            let py = rect.top + pixel(hp[1]);
                            Rectangle(dc, px - 4, py - 4, px + 5, py + 5);
                        }
                        SelectObject(dc, prev_brush);
                    }
                }
            }
            if let Some(cam) = &object.object.camera {
                if self.gizmo_visible(object.object.id, GizmoKind::Camera) {
                    SelectObject(dc, if cam.primary { camera_pen } else { normal });
                let d = 1.2f32;
                let half_h = d * (cam.fov.to_radians() * 0.5).tan().clamp(0.1, 2.0);
                let half_w = half_h * (size[0] / size[1].max(1.0)).clamp(0.5, 2.5);
                let apex = self.project(object.world.origin, size);
                let f = [
                    self.project(object.world.point([-half_w, -half_h, -d]), size),
                    self.project(object.world.point([half_w, -half_h, -d]), size),
                    self.project(object.world.point([half_w, half_h, -d]), size),
                    self.project(object.world.point([-half_w, half_h, -d]), size),
                ];
                    for corner in f { line(apex, corner); }
                    for i in 0..4 { line(f[i], f[(i + 1) % 4]); }
                }
            }
            if let Some(light) = object.light {
                if self.gizmo_visible(object.object.id, GizmoKind::Light) {
                    SelectObject(dc, light_pen);
                let [x, y] = self.project(object.world.origin, size);
                for axis in [[1., 0.], [0., 1.], [0.707, 0.707], [-0.707, 0.707]] {
                    line(
                        [x - 6. * axis[0], y - 6. * axis[1]],
                        [x + 6. * axis[0], y + 6. * axis[1]],
                    );
                }
                if active {
                    if let Some([dx, dy]) = light
                        .direction
                        .and_then(|direction| self.light_handle(direction))
                    {
                        let length = dx.hypot(dy);
                        if length > 2. {
                            let [ux, uy] = [dx / length, dy / length];
                            let tip = [x + dx, y + dy];
                            line([x, y], tip);
                            for side in [-1., 1.] {
                                line(
                                    tip,
                                    [
                                        tip[0] - 9. * ux - side * 5. * uy,
                                        tip[1] - 9. * uy + side * 5. * ux,
                                    ],
                                );
                            }
                            if object.object.aimable {
                                SetTextColor(dc, 0x63dcff);
                                TextOutW(
                                    dc,
                                    rect.left + pixel(tip[0]) + 7,
                                    rect.top + pixel(tip[1]) - 7,
                                    wide("Aim").as_ptr(),
                                    3,
                                );
                            }
                        }
                    } else if light.range.is_finite()
                        && light.range > 0.
                        && light.range <= 1_000_000.
                    {
                        let mut previous =
                            self.project(add(object.world.origin, [light.range, 0., 0.]), size);
                        for i in 1..=36 {
                            let (sin, cos) = (i as f32 * std::f32::consts::TAU / 36.).sin_cos();
                            let next = self.project(
                                add(
                                    object.world.origin,
                                    [light.range * cos, 0., light.range * sin],
                                ),
                                size,
                            );
                            line(previous, next);
                            previous = next;
                        }
                    }
                }
                }
            } else if active || object.object.kind == "Camera 3D" {
                line([x - 4., y], [x + 5., y]);
                line([x, y - 4.], [x, y + 5.]);
            }
            let label = if active {
                object.object.name.as_str()
            } else if object.object.kind == "Camera 3D" {
                object.object.kind.as_str()
            } else {
                ""
            };
            if !label.is_empty() {
                let label = wide(label);
                SetTextColor(dc, if active { 0xffdca0 } else { 0xadabb0 });
                TextOutW(
                    dc,
                    rect.left + pixel(x) + 6,
                    rect.top + pixel(y) - 16,
                    label.as_ptr(),
                    (label.len() - 1) as i32,
                );
            }
            if active && status_hint.is_none() && self.tool.available(object.object) {
                let [x, y] = self.project(self.handle_origin(object), size);
                let previous = SelectObject(dc, GetStockObject(NULL_BRUSH));
                if self.tool == Tool::Rect {
                    let corners = self.rect_corners(object, size);
                    SelectObject(dc, highlight);
                    for i in 0..4 {
                        line(corners[i], corners[(i + 1) % 4]);
                    }
                    for c in corners {
                        let px = rect.left + pixel(c[0]);
                        let py = rect.top + pixel(c[1]);
                        Rectangle(dc, px - 4, py - 4, px + 5, py + 5);
                    }
                } else {
                    if matches!(self.tool, Tool::Rotate | Tool::Transform) && object.object.rotatable {
                        let ring_r = 48. / self.zoom.max(0.01);
                        for i in 0..3 {
                            SelectObject(dc, axes[i]);
                            let ring = self.rotation_ring(object, i, size, ring_r);
                            for step in 0..24 {
                                line(ring[step], ring[step + 1]);
                            }
                        }
                    }
                    if matches!(self.tool, Tool::Move | Tool::Transform) && object.object.movable {
                        for (pos, [a, _]) in self.plane_handles(object, size) {
                            SelectObject(dc, axes[a]);
                            let px = rect.left + pixel(pos[0]);
                            let py = rect.top + pixel(pos[1]);
                            Rectangle(dc, px - 4, py - 4, px + 5, py + 5);
                        }
                    }
                    if matches!(self.tool, Tool::Scale | Tool::Transform) && object.object.scalable {
                        SelectObject(dc, highlight);
                        let ox = rect.left + pixel(x);
                        let oy = rect.top + pixel(y);
                        Rectangle(dc, ox - 5, oy - 5, ox + 6, oy + 6);
                    }
                    for (i, [dx, dy]) in self.handles(object).into_iter().enumerate() {
                        SelectObject(dc, axes[i]);
                        line([x, y], [x + dx, y + dy]);
                        let [tx, ty] = [x + dx, y + dy];
                        let tip = [rect.left + pixel(tx), rect.top + pixel(ty)];
                        if matches!(self.tool, Tool::Rotate) {
                            Ellipse(dc, tip[0] - 4, tip[1] - 4, tip[0] + 5, tip[1] + 5);
                        } else if matches!(self.tool, Tool::Scale | Tool::Transform) {
                            Rectangle(dc, tip[0] - 4, tip[1] - 4, tip[0] + 5, tip[1] + 5);
                        }
                        let label = [b"XYZ"[i] as u16];
                        SetTextColor(dc, [0x6767ff, 0x68ca71, 0xffa562][i]);
                        TextOutW(dc, tip[0] + 5, tip[1] - 8, label.as_ptr(), 1);
                    }
                }
                SelectObject(dc, previous);
            }
        }
        if let Some((origin, handles)) = self.orientation_handles(size) {
            let previous_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
            SelectObject(dc, normal);
            Ellipse(
                dc,
                rect.left + pixel(origin[0]) - 6,
                rect.top + pixel(origin[1]) - 6,
                rect.left + pixel(origin[0]) + 7,
                rect.top + pixel(origin[1]) + 7,
            );
            for (axis, tip, _, _, positive) in handles {
                SelectObject(dc, axes[axis]);
                if positive {
                    line(origin, tip);
                } else {
                    let mid = [
                        origin[0] + (tip[0] - origin[0]) * 0.72,
                        origin[1] + (tip[1] - origin[1]) * 0.72,
                    ];
                    line(origin, mid);
                }
                let px = rect.left + pixel(tip[0]);
                let py = rect.top + pixel(tip[1]);
                let radius = if positive { 6 } else { 4 };
                Ellipse(dc, px - radius, py - radius, px + radius + 1, py + radius + 1);
                if positive {
                    SetTextColor(dc, [0x6767ff, 0x68ca71, 0xffa562][axis]);
                    TextOutW(
                        dc,
                        px + 7,
                        py - 7,
                        &[b"XYZ"[axis] as u16] as *const u16,
                        1,
                    );
                }
            }
            if let Some(buttons) = self.gizmo_buttons(size) {
                let labels = [
                    if self.perspective { "Persp" } else { "Ortho" },
                    "Reset",
                    if self.rotation_locked { "Locked" } else { "Lock" },
                ];
                for (r, label_text) in buttons.into_iter().zip(labels) {
                    SelectObject(dc, if label_text == "Locked" { highlight } else { normal });
                    let mut box_rect = RECT {
                        left: rect.left + pixel(r[0]),
                        top: rect.top + pixel(r[1]),
                        right: rect.left + pixel(r[2]),
                        bottom: rect.top + pixel(r[3]),
                    };
                    Rectangle(dc, box_rect.left, box_rect.top, box_rect.right, box_rect.bottom);
                    SetTextColor(dc, if label_text == "Locked" { 0xffdca0 } else { 0xd1c0b3 });
                    let text = wide(label_text);
                    DrawTextW(
                        dc,
                        text.as_ptr(),
                        -1,
                        &mut box_rect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                    );
                }
            }
            SelectObject(dc, previous_brush);
        }
        if let Some(Gesture::BoxSelect { start, current, .. }) = self.gesture {
            let previous = SelectObject(dc, GetStockObject(NULL_BRUSH));
            SelectObject(dc, highlight);
            let left = rect.left + pixel(start[0].min(current[0]));
            let top = rect.top + pixel(start[1].min(current[1]));
            let right = rect.left + pixel(start[0].max(current[0]));
            let bottom = rect.top + pixel(start[1].max(current[1]));
            Rectangle(dc, left, top, right, bottom);
            SelectObject(dc, previous);
        }
        SelectObject(dc, old_pen);
        for handle in [normal, highlight, light_pen, collider_pen, trigger_pen, camera_pen].into_iter().chain(axes) {
            DeleteObject(handle);
        }
        let preview_banner = if self.game_view {
            let [rw, rh] = self.game_view_resolution(size);
            let cam_name = active_camera.as_ref().map(|(_, _, _, _, n)| n.as_str()).unwrap_or("Editor Fallback");
            let stats = if self.game_settings.show_stats {
                format!(" | {} objs, {} tris", model.len(), tri_count)
            } else {
                String::new()
            };
            Some(format!("Game View · Display {} · {rw}x{rh} · {cam_name}{stats}", self.game_settings.target_display))
        } else {
            active_camera.as_ref().map(|(_, _, fov, _, name)| format!("Player Camera: {name} (FOV {fov:.0}°) | Right-drag to return to the editor view"))
        };
        let hint = wide(if let Some(status) = status_hint {
            status
        } else if let Some(banner) = preview_banner.as_deref() {
            banner
        } else if model.is_empty() {
            if objects.is_empty() {
                "No 3D objects in this scene."
            } else {
                "All objects hidden. Press J to show them."
            }
        } else if self.mode_2d {
            "2D Mode | Middle-drag pan | Scroll or Alt+right-drag zoom | Click 2D to exit"
        } else if self.follow_selection {
            "Following selection (Shift+F to stop) | Right-drag orbit | Ctrl+scroll zoom"
        } else if self.scroll_orbit && self.tool != Tool::Navigate {
            "Two-finger swipe or Alt+left-drag to orbit | Ctrl+scroll to zoom"
        } else {
            match self.tool {
                Tool::Move => "Move (W) | Drag axis or plane handle | Right-drag or Alt+left-drag orbit | Middle-drag pan",
                Tool::Rotate => "Rotate (E) | Drag rotation ring or axis handle | Right-drag or Alt+left-drag orbit",
                Tool::Scale => "Scale (R) | Drag center box (uniform) or axis handle | Right-drag or Alt+left-drag orbit",
                Tool::Rect => "Rect (T) | Drag inside to move XY or corner handle to resize | Right-drag orbit",
                Tool::Transform => "Transform (Y) | Move, Rotate rings, and Scale handles combined | Right-drag orbit",
                Tool::Navigate => "Navigate (Q) | Drag or two-finger swipe to orbit | Ctrl+scroll or Alt+right-drag zoom | Home fit",
            }
        });
        if self.overlay_visible && self.show_status_overlay {
            SetTextColor(dc, 0xd1c0b3);
            let mut label = match self.status_corner {
                OverlayCorner::TopLeft => RECT { left: rect.left + 10, top: rect.top + 7, ..rect },
                OverlayCorner::TopRight => RECT { left: rect.left + 10, top: rect.top + 7, right: rect.right - 10, ..rect },
                OverlayCorner::BottomLeft => RECT { left: rect.left + 10, top: rect.bottom - 24, ..rect },
                OverlayCorner::BottomRight => RECT { left: rect.left + 10, top: rect.bottom - 24, right: rect.right - 10, ..rect },
            };
            let align = if matches!(self.status_corner, OverlayCorner::TopRight | OverlayCorner::BottomRight) {
                DT_RIGHT
            } else {
                DT_LEFT
            };
            DrawTextW(
                dc,
                hint.as_ptr(),
                -1,
                &mut label,
                align | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
        }
        SelectObject(dc, old_font);
        (self.yaw, self.pitch, self.target, self.zoom) = goal;
    }
}

fn drag_message(msg: u32, w: WPARAM, shift: bool, alt: bool, ctrl: bool) -> u32 {
    if w & 4 != 0 || shift {
        WM_MBUTTONDOWN
    } else if msg == WM_LBUTTONDOWN && alt {
        WM_RBUTTONDOWN
    } else if msg == WM_RBUTTONDOWN && alt {
        ZOOM_DRAG
    } else if msg == WM_LBUTTONDOWN && (w & 8 != 0 || ctrl) {
        CTRL_LBUTTONDOWN
    } else {
        msg
    }
}

pub unsafe extern "system" fn mouse_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL;
    let parent = GetParent(hwnd);
    let tag = (id & 3) << 16;
    match msg {
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            SetFocus(hwnd);
            SetCapture(hwnd);
            let drag = drag_message(
                msg,
                w,
                GetKeyState(VK_SHIFT as i32) < 0,
                GetKeyState(VK_MENU as i32) < 0,
                GetKeyState(VK_CONTROL as i32) < 0,
            );
            SendMessageW(parent, MESSAGE, tag | drag as usize, l);
            0
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            if GetCapture() == hwnd {
                SendMessageW(parent, MESSAGE, tag | WM_MOUSEMOVE as usize, l);
                SendMessageW(parent, MESSAGE, tag | msg as usize, l);
                ReleaseCapture();
            }
            0
        }
        WM_MOUSEMOVE if GetCapture() == hwnd => SendMessageW(parent, MESSAGE, tag | msg as usize, l),
        WM_CAPTURECHANGED => SendMessageW(parent, MESSAGE, tag | msg as usize, l),
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            SendMessageW(parent, MESSAGE, tag | msg as usize, w as LPARAM);
            0
        }
        WM_KEYDOWN
            if [
                b'F' as usize,
                b'H' as usize,
                b'I' as usize,
                b'J' as usize,
                b'W' as usize,
                b'A' as usize,
                b'S' as usize,
                b'D' as usize,
                b'E' as usize,
                b'R' as usize,
                b'T' as usize,
                b'Y' as usize,
                b'Q' as usize,
                VK_HOME as usize,
                VK_UP as usize,
                VK_DOWN as usize,
                VK_LEFT as usize,
                VK_RIGHT as usize,
            ]
            .contains(&w) =>
        {
            let key = w | if GetKeyState(VK_SHIFT as i32) < 0 { KEY_SHIFT } else { 0 };
            SendMessageW(parent, MESSAGE, tag | msg as usize, key as isize)
        }
        _ => windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, msg, w, l),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cursor(x: f32, y: f32) -> LPARAM {
        ((x.round() as u16 as u32) | ((y.round() as u16 as u32) << 16)) as LPARAM
    }

    #[test]
    fn navigate_sends_camera_actions_for_drag_and_both_wheel_axes() {
        let mut viewport = Viewport::default();
        let size = [500., 400.];
        let wheel = (120 << 16) as LPARAM;
        let send = |viewport: &mut Viewport, message, data| {
            viewport.input(message, data, size, &[], Some((1, 1)), None, true)
        };
        send(&mut viewport, WM_KEYDOWN, b'Q' as LPARAM);
        assert_eq!(viewport.tool, Tool::Navigate);
        let zoom = viewport.zoom;
        let yaw = viewport.yaw;
        let pitch = viewport.pitch;
        assert!(send(&mut viewport, WM_LBUTTONDOWN, cursor(100., 100.)).is_none());
        assert!(matches!(
            send(&mut viewport, WM_MOUSEMOVE, cursor(120., 120.)),
            Some(Action::Redraw)
        ));
        send(&mut viewport, WM_LBUTTONUP, cursor(120., 120.));
        assert!(viewport.yaw > yaw && viewport.pitch > pitch);
        let yaw = viewport.yaw;
        let pitch = viewport.pitch;
        assert!(matches!(send(&mut viewport, WM_MOUSEHWHEEL, wheel), Some(Action::Redraw)));
        assert!(viewport.yaw > yaw);
        assert_eq!(viewport.pitch, pitch);
        assert!(matches!(send(&mut viewport, WM_MOUSEWHEEL, -wheel), Some(Action::Redraw)));
        assert!(viewport.pitch < pitch);
        assert_eq!(viewport.zoom, zoom);
        let yaw = viewport.yaw;
        send(&mut viewport, WM_MOUSEWHEEL, wheel | WHEEL_SHIFT as LPARAM);
        assert!(viewport.yaw > yaw);
        let angles = [viewport.yaw, viewport.pitch];
        send(&mut viewport, WM_MOUSEWHEEL, wheel | WHEEL_CTRL as LPARAM);
        assert_eq!([viewport.yaw, viewport.pitch], angles);
        assert!(viewport.zoom > zoom);
        send(&mut viewport, WM_KEYDOWN, b'W' as LPARAM);
        assert_eq!(viewport.tool, Tool::Move);
        let zoom = viewport.zoom;
        send(&mut viewport, WM_MOUSEWHEEL, wheel);
        assert!(viewport.zoom > zoom);
        assert_eq!([viewport.yaw, viewport.pitch], angles);
    }

    #[test]
    fn move_drag_ignores_an_overlapping_collider_handle_and_stationary_mouse() {
        let id = (1, 1);
        let objects = [Object {
            id,
            parent: (0, 0),
            position: [0.; 3],
            rotation: [0.; 3],
            scale: [1.; 3],
            bounds: None,
            faces: Vec::new(),
            light: None,
            collider: Some(Collider {
                kind: "box".into(),
                offset: [0.; 3],
                size: [1.; 3],
                is_trigger: false,
                enabled: true,
            }),
            camera: None,
            kind: String::new(),
            name: "Bridge deck".into(),
            movable: true,
            rotatable: false,
            scalable: true,
            aimable: false,
        }];
        let size = [400., 300.];
        let mut view = Viewport::default();
        view.show_colliders = true;
        view.set_camera(3, size, &objects, None, None); // The Z handle projects onto the center.
        let mut input = |message, x| {
            view.input(
                message,
                cursor(x, 150.),
                size,
                &objects,
                Some(id),
                None,
                true,
            )
        };
        assert!(matches!(
            input(WM_LBUTTONDOWN, 200.),
            Some(Action::Select(Some((1, 1))))
        ));
        assert!(input(WM_MOUSEMOVE, 200.).is_none());
        assert!(matches!(
            input(WM_MOUSEMOVE, 226.),
            Some(Action::Edit(ViewEdit::Position((1, 1), [1., 0., 0.])))
        ));
        assert!(input(WM_LBUTTONUP, 226.).is_none());
        assert!(input(WM_MOUSEMOVE, 252.).is_none());
    }

    #[test]
    fn perspective_scales_nearby_objects_and_top_view_looks_down() {
        let mut viewport = Viewport::default();
        let size = [400., 300.];
        let free_angles = [viewport.yaw, viewport.pitch];
        viewport.set_camera(3, size, &[], None, None);
        assert_eq!(
            viewport.project([1., 0., 3.], size),
            viewport.project([1., 0., -3.], size)
        );
        viewport.set_camera(0, size, &[], None, None);
        assert_eq!([viewport.yaw, viewport.pitch], free_angles);
        let [right, _, forward] = viewport.camera_axes();
        assert!(
            viewport.project(add(right, mul(forward, 3.)), size)[0]
                > viewport.project(sub(right, mul(forward, 3.)), size)[0]
        );
        viewport.set_camera(2, size, &[], None, None);
        assert!((viewport.camera_axes()[2][1] - 1.).abs() < 1e-6);
    }

    #[test]
    fn camera_orbit_and_presets_keep_the_edited_object_in_place_on_screen() {
        let id = (1, 1);
        let objects = [Object {
            id,
            parent: (0, 0),
            position: [4., 1., 0.],
            rotation: [0.; 3],
            scale: [1.; 3],
            bounds: Some([[0., -1., -1.], [2., 1., 1.]]),
            faces: Vec::new(),
            light: None,
            collider: None,
            camera: None,
            kind: "Mesh".into(),
            name: "Bridge".into(),
            movable: true,
            rotatable: true,
            scalable: true,
            aimable: false,
        }];
        let size = [500., 400.];
        let draft = Some(ViewEdit::Position(id, [3., 1., 0.]));
        let center = [4., 1., 0.];
        let mut viewport = Viewport::default();
        let anchor = viewport.project(center, size);
        let assert_anchor = |viewport: &Viewport| {
            let current = viewport.project(center, size);
            assert!((current[0] - anchor[0]).hypot(current[1] - anchor[1]) < 0.001);
        };
        viewport.set_camera(0, size, &objects, Some(id), draft);
        assert_anchor(&viewport);
        viewport.preview_main_camera = true;
        viewport.input(
            WM_RBUTTONDOWN,
            cursor(100., 100.),
            size,
            &objects,
            Some(id),
            draft,
            true,
        );
        let yaw = viewport.yaw;
        assert!(matches!(
            viewport.input(
                WM_MOUSEMOVE,
                cursor(170., 125.),
                size,
                &objects,
                Some(id),
                draft,
                true
            ),
            Some(Action::Redraw)
        ));
        assert_ne!(viewport.yaw, yaw);
        assert!(!viewport.preview_main_camera);
        assert_anchor(&viewport);
        let editor_angles = [viewport.yaw, viewport.pitch];
        for view in [2, 3, 4, 0] {
            viewport.set_camera(view, size, &objects, Some(id), draft);
            assert_anchor(&viewport);
        }
        assert_eq!([viewport.yaw, viewport.pitch], editor_angles);
    }

    #[test]
    fn near_mesh_faces_occlude_far_faces_regardless_of_draw_order() {
        let mut surface = Surface::default();
        surface.clear([12, 12]);
        for (depth, color) in [(3., 0x448822), (-1., 0x773333)] {
            let face =
                ScreenFace::new([[1., 1., depth], [10., 1., depth], [1., 10., depth]], color)
                    .unwrap();
            surface.triangle(face);
        }
        assert_eq!(surface.color[3 * 12 + 3], 0x448822);
        assert_eq!(surface.color[9 * 12 + 9], 0x171a20);
    }

    #[test]
    fn directional_light_uses_world_direction_and_color() {
        let mut sun = Light {
            color: [1., 0.5, 0.],
            intensity: 0.5,
            enabled: true,
            direction: Some([0., -2., 0.]),
            range: 0.,
        };
        let normal = [0., 1., 0.];
        assert_eq!(
            illuminate(normal, [2., 3., 4.], &[(sun, [0.; 3])]),
            [0.8, 0.55, 0.3]
        );
        sun.direction = Some([0., 2., 0.]);
        assert_eq!(
            illuminate(normal, [2., 3., 4.], &[(sun, [0.; 3])]),
            [0.30; 3]
        );
    }

    #[test]
    fn dragging_the_light_tip_changes_direction_without_moving_the_light() {
        let id = (1, 1);
        let direction = [0., -1., 0.];
        let sun = Object {
            id,
            parent: (0, 0),
            position: [0.; 3],
            rotation: [0.; 3],
            scale: [1.; 3],
            bounds: None,
            faces: Vec::new(),
            light: Some(Light {
                color: [1.; 3],
                intensity: 1.,
                enabled: true,
                direction: Some(direction),
                range: 0.,
            }),
            collider: None,
            camera: None,
            kind: "Directional Light".to_owned(),
            name: "Daylight".to_owned(),
            movable: true,
            rotatable: false,
            scalable: false,
            aimable: true,
        };
        let mut view = Viewport::default();
        let size = [400., 300.];
        let [dx, dy] = view.light_handle(direction).unwrap();
        let [x, y] = [200. + dx, 150. + dy];
        let objects = [sun];
        view.input(
            WM_LBUTTONDOWN,
            cursor(x, y),
            size,
            &objects,
            Some(id),
            None,
            true,
        );
        let Some(Action::Edit(ViewEdit::Direction(changed, vector))) = view.input(
            WM_MOUSEMOVE,
            cursor(x + 24., y - 18.),
            size,
            &objects,
            Some(id),
            None,
            true,
        ) else {
            panic!("Expected a direction edit");
        };
        assert_eq!(changed, id);
        assert_ne!(vector, direction);
        assert!((dot(vector, vector) - 1.).abs() < 0.00001);
    }

    #[test]
    fn drag_converts_screen_motion_to_local_coordinates_under_a_rotated_parent() {
        let object = |id, parent, position, rotation, scale| Object {
            id,
            parent,
            position,
            rotation,
            scale,
            bounds: None,
            faces: Vec::new(),
            light: None,
            collider: None,
            camera: None,
            aimable: false,
            kind: String::new(),
            name: String::new(),
            movable: true,
            rotatable: true,
            scalable: true,
        };
        let objects = [
            object(
                (1, 1),
                (0, 0),
                [2., 0., 3.],
                [0., std::f32::consts::FRAC_PI_2, 0.],
                [2., 1., 1.],
            ),
            object((2, 1), (1, 1), [1., 1., 0.], [0.; 3], [1.; 3]),
        ];
        let mut view = Viewport::default();
        let size = [400., 300.];
        let [x, y] = view.project([2., 1., 1.], size);
        let [dx, dy] = view.vector([0., 0., -2.]);
        assert!(matches!(
            view.input(
                WM_LBUTTONDOWN,
                cursor(x, y),
                size,
                &objects,
                None,
                None,
                true
            ),
            Some(Action::Select(Some((2, 1))))
        ));
        let Some(Action::Edit(ViewEdit::Position((2, 1), local))) = view.input(
            WM_MOUSEMOVE,
            cursor(x + dx, y + dy),
            size,
            &objects,
            Some((2, 1)),
            None,
            true,
        ) else {
            panic!("Drag must move the selected child");
        };
        assert!(
            (local[0] - 2.).abs() < 0.08 && local[1] == 1. && local[2].abs() < 0.08,
            "{local:?}"
        );
        let selected = Some((2, 1));
        for (key, mode) in [(b'E', Tool::Rotate), (b'R', Tool::Scale)] {
            view.input(
                WM_KEYDOWN,
                key as LPARAM,
                size,
                &objects,
                selected,
                None,
                true,
            );
            assert_eq!(view.tool, mode);
            let model = view.model(&objects, None);
            let item = model
                .iter()
                .find(|item| Some(item.object.id) == selected)
                .unwrap();
            let [dx, dy] = view.handles(item)[1];
            let (tx, ty) = (x + dx, y + dy);
            view.input(
                WM_LBUTTONDOWN,
                cursor(tx, ty),
                size,
                &objects,
                selected,
                None,
                true,
            );
            let (mx, my) = if mode == Tool::Rotate {
                (-dy, dx)
            } else {
                (dx, dy)
            };
            match view.input(
                WM_MOUSEMOVE,
                cursor(tx + mx, ty + my),
                size,
                &objects,
                selected,
                None,
                true,
            ) {
                Some(Action::Edit(ViewEdit::Rotation((2, 1), [0., y, 0.])))
                    if mode == Tool::Rotate =>
                {
                    assert!(y > 0.5)
                }
                Some(Action::Edit(ViewEdit::Scale((2, 1), [1., y, 1.]))) if mode == Tool::Scale => {
                    assert!(y > 1.4)
                }
                _ => panic!("Expected a {mode:?} edit on the Y axis"),
            }
        }
    }

    #[test]
    fn alt_left_drag_maps_to_orbit_and_uses_scene_or_selected_pivot() {
        assert_eq!(drag_message(WM_LBUTTONDOWN, 0, false, true, false), WM_RBUTTONDOWN);
        assert_eq!(drag_message(WM_LBUTTONDOWN, 0, true, true, false), WM_MBUTTONDOWN);
        assert_eq!(drag_message(WM_LBUTTONDOWN, 0, false, false, false), WM_LBUTTONDOWN);

        let id = (1, 1);
        let objects = [Object {
            id,
            parent: (0, 0),
            position: [4., 1., 0.],
            rotation: [0.; 3],
            scale: [1.; 3],
            bounds: None,
            faces: Vec::new(),
            light: None,
            collider: None,
            camera: None,
            kind: "Mesh".into(),
            name: "PivotTarget".into(),
            movable: true,
            rotatable: true,
            scalable: true,
            aimable: false,
        }];
        let size = [500., 400.];
        let mut viewport = Viewport::default();
        let object_anchor = viewport.project([4., 1., 0.], size);

        let start = drag_message(WM_LBUTTONDOWN, 0, false, true, false);
        viewport.input(start, cursor(100., 100.), size, &objects, Some(id), None, true);
        assert!(matches!(
            viewport.input(WM_MOUSEMOVE, cursor(140., 120.), size, &objects, Some(id), None, true),
            Some(Action::Redraw)
        ));
        viewport.input(WM_LBUTTONUP, cursor(140., 120.), size, &objects, Some(id), None, true);
        let moved_anchor = viewport.project([4., 1., 0.], size);
        assert!((moved_anchor[0] - object_anchor[0]).hypot(moved_anchor[1] - object_anchor[1]) < 0.001);

        viewport.input(WM_KEYDOWN, b'Q' as LPARAM, size, &objects, Some(id), None, true);
        assert_eq!(viewport.tool, Tool::Navigate);
        let target_anchor = viewport.project(viewport.target, size);
        let start = drag_message(WM_LBUTTONDOWN, 0, false, true, false);
        viewport.input(start, cursor(100., 100.), size, &objects, Some(id), None, true);
        assert!(matches!(
            viewport.input(WM_MOUSEMOVE, cursor(140., 120.), size, &objects, Some(id), None, true),
            Some(Action::Redraw)
        ));
        viewport.input(WM_LBUTTONUP, cursor(140., 120.), size, &objects, Some(id), None, true);
        let moved_target = viewport.project(viewport.target, size);
        assert!((moved_target[0] - target_anchor[0]).hypot(moved_target[1] - target_anchor[1]) < 0.001);

        viewport.tool = Tool::Move;
        viewport.scroll_orbit = true;
        let anchor = viewport.project(objects[0].position, size);
        let (yaw, pitch, zoom) = (viewport.yaw, viewport.pitch, viewport.zoom);
        let wheel = (30 << 16) as LPARAM; // High-resolution scroll, less than one wheel step.
        for message in [WM_MOUSEHWHEEL, WM_MOUSEWHEEL] {
            assert!(matches!(
                viewport.input(message, wheel, size, &objects, Some(id), None, true),
                Some(Action::Redraw)
            ));
        }
        let swiped_anchor = viewport.project(objects[0].position, size);
        assert!((swiped_anchor[0] - anchor[0]).hypot(swiped_anchor[1] - anchor[1]) < 0.001);
        assert_ne!(viewport.yaw, yaw);
        assert_ne!(viewport.pitch, pitch);
        assert_eq!(viewport.zoom, zoom);
        assert!(!viewport.editing_transform());

        let angles = [viewport.yaw, viewport.pitch];
        viewport.input(WM_MOUSEWHEEL, wheel | WHEEL_CTRL as LPARAM, size, &objects, Some(id), None, true);
        assert_eq!([viewport.yaw, viewport.pitch], angles);
        assert!(viewport.zoom > zoom);

        viewport.set_2d_mode(true, size, &objects, Some(id), None);
        let zoom = viewport.zoom;
        viewport.input(WM_MOUSEWHEEL, wheel, size, &objects, Some(id), None, true);
        assert_eq!([viewport.yaw, viewport.pitch], [0., 0.]);
        assert!(viewport.zoom > zoom);
    }

    #[test]
    fn alt_right_drag_zooms_in_and_out() {
        assert_eq!(drag_message(WM_RBUTTONDOWN, 0, false, true, false), ZOOM_DRAG);
        assert_eq!(drag_message(WM_RBUTTONDOWN, 0, true, true, false), WM_MBUTTONDOWN);
        assert_eq!(drag_message(WM_RBUTTONDOWN, 0, false, false, false), WM_RBUTTONDOWN);

        let size = [500., 400.];
        let mut viewport = Viewport::default();
        let initial_zoom = viewport.zoom;
        let start = drag_message(WM_RBUTTONDOWN, 0, false, true, false);
        viewport.input(start, cursor(100., 100.), size, &[], None, None, true);
        assert!(matches!(
            viewport.input(WM_MOUSEMOVE, cursor(140., 80.), size, &[], None, None, true),
            Some(Action::Redraw)
        ));
        assert!(viewport.zoom > initial_zoom);
        let zoomed_in = viewport.zoom;
        assert!(matches!(
            viewport.input(WM_MOUSEMOVE, cursor(80., 140.), size, &[], None, None, true),
            Some(Action::Redraw)
        ));
        assert!(viewport.zoom < zoomed_in);
        viewport.input(WM_RBUTTONUP, cursor(80., 140.), size, &[], None, None, true);
    }

    #[test]
    fn right_mouse_flythrough_moves_with_wasd_qe_and_shift_speed() {
        let size = [500., 400.];
        let mut viewport = Viewport::default();
        viewport.tool = Tool::Move;
        let [right, _, forward] = viewport.camera_axes();

        viewport.input(WM_RBUTTONDOWN, cursor(100., 100.), size, &[], None, None, true);
        let start = viewport.target;
        assert!(matches!(
            viewport.input(WM_KEYDOWN, b'W' as LPARAM, size, &[], None, None, true),
            Some(Action::Redraw)
        ));
        assert_eq!(viewport.tool, Tool::Move);
        let forward_step = sub(viewport.target, start);
        assert!(dot(forward_step, mul(forward, -1.)) > 0.1);

        let before_shift = viewport.target;
        assert!(matches!(
            viewport.input(
                WM_KEYDOWN,
                (b'W' as usize | KEY_SHIFT) as LPARAM,
                size,
                &[],
                None,
                None,
                true,
            ),
            Some(Action::Redraw)
        ));
        let fast_step = sub(viewport.target, before_shift);
        assert!(dot(fast_step, mul(forward, -1.)) > dot(forward_step, mul(forward, -1.)) * 2.5);

        let before_strafe = viewport.target;
        viewport.input(WM_KEYDOWN, b'D' as LPARAM, size, &[], None, None, true);
        assert!(dot(sub(viewport.target, before_strafe), right) > 0.1);
        viewport.input(WM_KEYDOWN, b'A' as LPARAM, size, &[], None, None, true);
        assert!((sub(viewport.target, before_strafe)[0]).abs() < 0.001);

        let before_vert = viewport.target;
        viewport.input(WM_KEYDOWN, b'E' as LPARAM, size, &[], None, None, true);
        assert!(viewport.target[1] > before_vert[1]);
        viewport.input(WM_KEYDOWN, b'Q' as LPARAM, size, &[], None, None, true);
        assert!((viewport.target[1] - before_vert[1]).abs() < 0.001);

        viewport.input(WM_RBUTTONUP, cursor(100., 100.), size, &[], None, None, true);
        viewport.input(WM_KEYDOWN, b'E' as LPARAM, size, &[], None, None, true);
        assert_eq!(viewport.tool, Tool::Rotate);
    }

    #[test]
    fn orientation_gizmo_switches_six_views_projection_reset_and_rotation_lock() {
        let size = [500., 400.];
        let mut viewport = Viewport::default();
        let expected = [
            (4, [std::f32::consts::FRAC_PI_2, 0.]),
            (7, [-std::f32::consts::FRAC_PI_2, 0.]),
            (2, [0., std::f32::consts::FRAC_PI_2]),
            (5, [0., -std::f32::consts::FRAC_PI_2]),
            (3, [0., 0.]),
            (6, [std::f32::consts::PI, 0.]),
        ];
        for (target_view, [eyaw, epitch]) in expected {
            viewport.reset_angle(size, &[], None, None);
            let (_, handles) = viewport.orientation_handles(size).unwrap();
            let (_, pos, _, _, _) = handles
                .into_iter()
                .find(|(_, _, _, view, _)| *view == target_view)
                .unwrap();
            assert!(matches!(
                viewport.input(WM_LBUTTONDOWN, cursor(pos[0], pos[1]), size, &[], None, None, true),
                Some(Action::Redraw)
            ));
            assert!((viewport.yaw - eyaw).abs() < 1e-5);
            assert!((viewport.pitch - epitch).abs() < 1e-5);
        }

        viewport.reset_angle(size, &[], None, None);
        let (origin, _) = viewport.orientation_handles(size).unwrap();
        let was_perspective = viewport.perspective;
        assert!(matches!(
            viewport.input(WM_LBUTTONDOWN, cursor(origin[0], origin[1]), size, &[], None, None, true),
            Some(Action::Redraw)
        ));
        assert_eq!(viewport.perspective, !was_perspective);

        let buttons = viewport.gizmo_buttons(size).unwrap();
        let center_of = |r: [f32; 4]| [(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5];
        let persp_btn = center_of(buttons[0]);
        assert!(matches!(
            viewport.input(WM_LBUTTONDOWN, cursor(persp_btn[0], persp_btn[1]), size, &[], None, None, true),
            Some(Action::Redraw)
        ));
        assert_eq!(viewport.perspective, was_perspective);

        let reset_btn = center_of(buttons[1]);
        assert!(matches!(
            viewport.input(WM_LBUTTONDOWN, cursor(reset_btn[0], reset_btn[1]), size, &[], None, None, true),
            Some(Action::Redraw)
        ));
        assert!((viewport.yaw - 0.7).abs() < 1e-5);
        assert!((viewport.pitch - 0.55).abs() < 1e-5);

        let lock_btn = center_of(buttons[2]);
        assert!(matches!(
            viewport.input(WM_LBUTTONDOWN, cursor(lock_btn[0], lock_btn[1]), size, &[], None, None, true),
            Some(Action::Redraw)
        ));
        assert!(viewport.rotation_locked);
        let locked_angles = [viewport.yaw, viewport.pitch];
        viewport.input(WM_RBUTTONDOWN, cursor(100., 100.), size, &[], None, None, true);
        viewport.input(WM_MOUSEMOVE, cursor(150., 130.), size, &[], None, None, true);
        viewport.input(WM_RBUTTONUP, cursor(150., 130.), size, &[], None, None, true);
        assert_eq!([viewport.yaw, viewport.pitch], locked_angles);
    }

    #[test]
    fn shift_f_toggles_follow_selection_and_tracks_moving_object() {
        let id = (1, 1);
        let mut objects = [Object {
            id,
            parent: (0, 0),
            position: [3., 1., -2.],
            rotation: [0.; 3],
            scale: [1.; 3],
            bounds: None,
            faces: Vec::new(),
            light: None,
            collider: None,
            camera: None,
            kind: "Mesh".into(),
            name: "Runner".into(),
            movable: true,
            rotatable: true,
            scalable: true,
            aimable: false,
        }];
        let size = [500., 400.];
        let mut viewport = Viewport::default();

        viewport.input(WM_KEYDOWN, b'F' as LPARAM, size, &objects, Some(id), None, true);
        assert!(!viewport.follow_selection);
        assert_eq!(viewport.target, [3., 1., -2.]);

        viewport.input(
            WM_KEYDOWN,
            (b'F' as usize | KEY_SHIFT) as LPARAM,
            size,
            &objects,
            Some(id),
            None,
            true,
        );
        assert!(viewport.follow_selection);

        objects[0].position = [12., 4., 8.];
        let model = viewport.model(&objects, None);
        viewport.update_follow(&model, Some(id));
        assert_eq!(viewport.target, [12., 4., 8.]);

        viewport.input(
            WM_KEYDOWN,
            (b'F' as usize | KEY_SHIFT) as LPARAM,
            size,
            &objects,
            Some(id),
            None,
            true,
        );
        assert!(!viewport.follow_selection);
        objects[0].position = [20., 0., 0.];
        let model = viewport.model(&objects, None);
        viewport.update_follow(&model, Some(id));
        assert_eq!(viewport.target, [12., 4., 8.]);
    }

    #[test]
    fn mode_2d_and_camera_settings_update_projection_clipping_and_speed() {
        let size = [500., 400.];
        let mut viewport = Viewport::default();
        viewport.set_camera(0, size, &[], None, None);
        assert!(viewport.perspective);

        viewport.set_2d_mode(true, size, &[], None, None);
        assert!(viewport.mode_2d);
        assert!(!viewport.perspective);
        assert!(viewport.rotation_locked);
        assert_eq!([viewport.yaw, viewport.pitch], [0., 0.]);

        viewport.set_2d_mode(false, size, &[], None, None);
        assert!(!viewport.mode_2d);
        assert!(viewport.perspective);
        assert!(!viewport.rotation_locked);
        assert!((viewport.yaw - 0.7).abs() < 1e-5);

        viewport.set_camera_settings(2.5, 90.0, 0.25, 250.0);
        assert_eq!(viewport.camera_speed, 2.5);
        assert_eq!(viewport.fov, 90.0);
        assert_eq!(viewport.near_clip, 0.25);
        assert_eq!(viewport.far_clip, 250.0);

        let narrow_dist = {
            let mut v = Viewport::default();
            v.set_camera_settings(1.0, 30.0, 0.1, 1000.0);
            v.camera_distance(size)
        };
        assert!(narrow_dist > viewport.camera_distance(size));

        viewport.input(WM_RBUTTONDOWN, cursor(100., 100.), size, &[], None, None, true);
        let start = viewport.target;
        viewport.input(WM_KEYDOWN, b'W' as LPARAM, size, &[], None, None, true);
        let fast_delta = sub(viewport.target, start);
        viewport.set_camera_settings(1.0, 90.0, 0.25, 250.0);
        let start_slow = viewport.target;
        viewport.input(WM_KEYDOWN, b'W' as LPARAM, size, &[], None, None, true);
        let slow_delta = sub(viewport.target, start_slow);
        assert!(fast_delta[2].abs() > slow_delta[2].abs() * 2.0);
        viewport.input(WM_RBUTTONUP, cursor(100., 100.), size, &[], None, None, true);
    }

    #[test]
    fn plane_move_rotation_ring_uniform_scale_rect_and_transform_tools_edit_object() {
        let id = (1, 1);
        let objects = [Object {
            id,
            parent: (0, 0),
            position: [0., 0., 0.],
            rotation: [0., 0., 0.],
            scale: [1., 1., 1.],
            bounds: Some([[-1., -1., -1.], [1., 1., 1.]]),
            faces: Vec::new(),
            light: None,
            collider: None,
            camera: None,
            kind: "Mesh".into(),
            name: "GizmoCube".into(),
            movable: true,
            rotatable: true,
            scalable: true,
            aimable: false,
        }];
        let size = [500., 400.];
        let mut viewport = Viewport::default();
        viewport.set_camera(3, size, &objects, Some(id), None);

        let model = viewport.model(&objects, None);
        let item = &model[0];
        let [ox, oy] = viewport.project(item.world.origin, size);

        // Plane move handle (XY plane)
        let (xy_pos, xy_axes) = viewport.plane_handles(item, size)[0];
        assert_eq!(xy_axes, [0, 1]);
        viewport.input(WM_LBUTTONDOWN, cursor(xy_pos[0], xy_pos[1]), size, &objects, Some(id), None, true);
        match viewport.input(WM_MOUSEMOVE, cursor(xy_pos[0] + 20., xy_pos[1] - 20.), size, &objects, Some(id), None, true) {
            Some(Action::Edit(ViewEdit::Position(_, p))) => assert!(p[0] > 0.1 && p[1] > 0.1),
            _ => panic!("Expected 2-axis plane move edit"),
        }
        viewport.input(WM_LBUTTONUP, cursor(xy_pos[0] + 20., xy_pos[1] - 20.), size, &objects, Some(id), None, true);

        // Rotation ring (Z ring)
        viewport.input(WM_KEYDOWN, b'E' as LPARAM, size, &objects, Some(id), None, true);
        assert_eq!(viewport.tool, Tool::Rotate);
        let ring = viewport.rotation_ring(item, 2, size, 48. / viewport.zoom.max(0.01));
        viewport.input(WM_LBUTTONDOWN, cursor(ring[3][0], ring[3][1]), size, &objects, Some(id), None, true);
        match viewport.input(WM_MOUSEMOVE, cursor(ring[3][0] - 20., ring[3][1] - 20.), size, &objects, Some(id), None, true) {
            Some(Action::Edit(ViewEdit::Rotation(_, r))) => assert!(r[2].abs() > 0.001),
            _ => panic!("Expected rotation ring edit"),
        }
        viewport.input(WM_LBUTTONUP, cursor(ring[3][0] - 20., ring[3][1] - 20.), size, &objects, Some(id), None, true);

        // Uniform scale via center box
        viewport.input(WM_KEYDOWN, b'R' as LPARAM, size, &objects, Some(id), None, true);
        assert_eq!(viewport.tool, Tool::Scale);
        viewport.input(WM_LBUTTONDOWN, cursor(ox, oy), size, &objects, Some(id), None, true);
        match viewport.input(WM_MOUSEMOVE, cursor(ox + 40., oy - 40.), size, &objects, Some(id), None, true) {
            Some(Action::Edit(ViewEdit::Scale(_, s))) => {
                assert!(s[0] > 1.2 && (s[0] - s[1]).abs() < 1e-5 && (s[1] - s[2]).abs() < 1e-5);
            }
            _ => panic!("Expected uniform scale edit"),
        }
        viewport.input(WM_LBUTTONUP, cursor(ox + 40., oy - 40.), size, &objects, Some(id), None, true);

        // Combined Transform tool (Y)
        viewport.input(WM_KEYDOWN, b'Y' as LPARAM, size, &objects, Some(id), None, true);
        assert_eq!(viewport.tool, Tool::Transform);
        viewport.input(WM_LBUTTONDOWN, cursor(ring[0][0], ring[0][1]), size, &objects, Some(id), None, true);
        assert!(matches!(
            viewport.input(WM_MOUSEMOVE, cursor(ring[0][0], ring[0][1] - 30.), size, &objects, Some(id), None, true),
            Some(Action::Edit(ViewEdit::Rotation(_, _)))
        ));
        viewport.input(WM_LBUTTONUP, cursor(ring[0][0], ring[0][1] - 30.), size, &objects, Some(id), None, true);

        // Rect tool (T)
        viewport.input(WM_KEYDOWN, b'T' as LPARAM, size, &objects, Some(id), None, true);
        assert_eq!(viewport.tool, Tool::Rect);
        let corners = viewport.rect_corners(item, size);
        viewport.input(WM_LBUTTONDOWN, cursor(corners[1][0], corners[1][1]), size, &objects, Some(id), None, true);
        match viewport.input(WM_MOUSEMOVE, cursor(corners[1][0] + 25., corners[1][1] - 25.), size, &objects, Some(id), None, true) {
            Some(Action::Edit(ViewEdit::Scale(_, s))) => assert!(s[0] > 1.0 && s[1] > 1.0 && (s[2] - 1.0).abs() < 1e-5),
            _ => panic!("Expected Rect corner XY scale edit"),
        }
        viewport.input(WM_LBUTTONUP, cursor(corners[1][0] + 25., corners[1][1] - 25.), size, &objects, Some(id), None, true);
    }

    #[test]
    fn pivot_center_and_local_global_space_control_handles_and_drag() {
        let parent_id = (1, 1);
        let child_id = (2, 1);
        let objects = [
            Object {
                id: parent_id,
                parent: (0, 0),
                position: [0., 0., 0.],
                rotation: [0., std::f32::consts::FRAC_PI_2, 0.],
                scale: [1., 1., 1.],
                bounds: None,
                faces: Vec::new(),
                light: None,
                collider: None,
                camera: None,
                kind: "Empty".into(),
                name: "Parent".into(),
                movable: true,
                rotatable: true,
                scalable: true,
                aimable: false,
            },
            Object {
                id: child_id,
                parent: parent_id,
                position: [0., 0., 0.],
                rotation: [0., 0., 0.],
                scale: [1., 1., 1.],
                bounds: Some([[0., 0., 0.], [4., 0., 0.]]),
                faces: Vec::new(),
                light: None,
                collider: None,
                camera: None,
                kind: "Mesh".into(),
                name: "Child".into(),
                movable: true,
                rotatable: true,
                scalable: true,
                aimable: false,
            },
        ];
        let size = [500., 400.];
        let mut viewport = Viewport::default();
        viewport.set_camera(3, size, &objects, Some(child_id), None);

        let model = viewport.model(&objects, None);
        let child = model.iter().find(|i| i.object.id == child_id).unwrap();
        assert_eq!(viewport.handle_origin(child), child.world.origin);

        viewport.center_pivot = true;
        assert_eq!(viewport.handle_origin(child), child.center);
        assert_ne!(child.center, child.world.origin);

        // Local space under 90-deg Y-rotated parent: local X points along world -Z
        assert!((viewport.handle_basis(child)[0][2] + 1.).abs() < 1e-5);

        // Global space: handle basis aligns to world AXES and dragging world +X updates parent-local Z
        viewport.global_space = true;
        assert_eq!(viewport.handle_basis(child), AXES);
        let [ox, oy] = viewport.project(viewport.handle_origin(child), size);
        let [hx, hy] = viewport.handles(child)[0];
        let (tx, ty) = (ox + hx, oy + hy);
        viewport.input(WM_LBUTTONDOWN, cursor(tx, ty), size, &objects, Some(child_id), None, true);
        match viewport.input(WM_MOUSEMOVE, cursor(tx + 30., ty), size, &objects, Some(child_id), None, true) {
            Some(Action::Edit(ViewEdit::Position(id, pos))) => {
                assert_eq!(id, child_id);
                assert!(pos[2].abs() > 0.2 && pos[0].abs() < 1e-4);
            }
            _ => panic!("Expected global-space X move to update parent-local Z"),
        }
        viewport.input(WM_LBUTTONUP, cursor(tx + 30., ty), size, &objects, Some(child_id), None, true);
    }

    #[test]
    fn grid_settings_and_move_rotate_scale_surface_vertex_snapping() {
        let floor_id = (1, 1);
        let prop_id = (2, 1);
        let objects = [
            Object {
                id: floor_id,
                parent: (0, 0),
                position: [0., 0., 0.],
                rotation: [0., 0., 0.],
                scale: [1., 1., 1.],
                bounds: Some([[-4., 0., -4.], [4., 0., 4.]]),
                faces: vec![Face {
                    vertices: [[-4., 2., -4.], [4., 2., -4.], [0., 2., 4.]],
                    color: [100., 100., 100.],
                }],
                light: None,
                collider: None,
                camera: None,
                kind: "Mesh".into(),
                name: "Floor".into(),
                movable: true,
                rotatable: true,
                scalable: true,
                aimable: false,
            },
            Object {
                id: prop_id,
                parent: (0, 0),
                position: [0., 0., 0.],
                rotation: [0., 0., 0.],
                scale: [1., 1., 1.],
                bounds: Some([[-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]]),
                faces: Vec::new(),
                light: None,
                collider: None,
                camera: None,
                kind: "Mesh".into(),
                name: "Prop".into(),
                movable: true,
                rotatable: true,
                scalable: true,
                aimable: false,
            },
        ];
        let size = [500., 400.];
        let mut viewport = Viewport::default();
        viewport.set_grid_and_snap(GridPlane::XY, 2.0, 0.5, 1.0, 45.0, 0.5);
        assert_eq!(viewport.grid_plane, GridPlane::XY);
        assert_eq!(viewport.grid_spacing, 2.0);
        assert_eq!(viewport.grid_opacity, 0.5);

        // Grid move snap (1.0 unit)
        viewport.snap_enabled = true;
        viewport.snap_mode = SnapMode::Grid;
        viewport.set_camera(3, size, &objects, Some(prop_id), None);
        let model = viewport.model(&objects, None);
        let prop = model.iter().find(|i| i.object.id == prop_id).unwrap();
        let [ox, oy] = viewport.project(prop.world.origin, size);
        let [hx, hy] = viewport.handles(prop)[0];
        viewport.input(WM_LBUTTONDOWN, cursor(ox + hx, oy + hy), size, &objects, Some(prop_id), None, true);
        match viewport.input(WM_MOUSEMOVE, cursor(ox + hx + 20., oy + hy), size, &objects, Some(prop_id), None, true) {
            Some(Action::Edit(ViewEdit::Position(_, p))) => {
                assert!((p[0] - p[0].round()).abs() < 1e-5);
            }
            _ => panic!("Expected snapped position"),
        }
        viewport.input(WM_LBUTTONUP, cursor(ox + hx + 20., oy + hy), size, &objects, Some(prop_id), None, true);

        // Rotate snap (45 deg)
        viewport.input(WM_KEYDOWN, b'E' as LPARAM, size, &objects, Some(prop_id), None, true);
        let ring = viewport.rotation_ring(prop, 2, size, 48. / viewport.zoom.max(0.01));
        viewport.input(WM_LBUTTONDOWN, cursor(ring[3][0], ring[3][1]), size, &objects, Some(prop_id), None, true);
        match viewport.input(WM_MOUSEMOVE, cursor(ring[3][0] - 40., ring[3][1] - 40.), size, &objects, Some(prop_id), None, true) {
            Some(Action::Edit(ViewEdit::Rotation(_, r))) => {
                let step = 45.0_f32.to_radians();
                assert!(((r[2] / step).round() * step - r[2]).abs() < 1e-5);
            }
            _ => panic!("Expected snapped rotation"),
        }
        viewport.input(WM_LBUTTONUP, cursor(ring[3][0] - 40., ring[3][1] - 40.), size, &objects, Some(prop_id), None, true);

        // Scale snap (0.5 increment)
        viewport.input(WM_KEYDOWN, b'R' as LPARAM, size, &objects, Some(prop_id), None, true);
        viewport.input(WM_LBUTTONDOWN, cursor(ox, oy), size, &objects, Some(prop_id), None, true);
        match viewport.input(WM_MOUSEMOVE, cursor(ox + 60., oy - 60.), size, &objects, Some(prop_id), None, true) {
            Some(Action::Edit(ViewEdit::Scale(_, s))) => {
                assert!(((s[0] / 0.5).round() * 0.5 - s[0]).abs() < 1e-5);
            }
            _ => panic!("Expected snapped scale"),
        }
        viewport.input(WM_LBUTTONUP, cursor(ox + 60., oy - 60.), size, &objects, Some(prop_id), None, true);

        // Surface snap (onto Floor triangle at y = 2.0)
        viewport.input(WM_KEYDOWN, b'W' as LPARAM, size, &objects, Some(prop_id), None, true);
        viewport.set_camera(0, size, &objects, Some(prop_id), None);
        viewport.snap_mode = SnapMode::Surface;
        let floor_pt = viewport.project([0., 2., 0.], size);
        viewport.input(WM_LBUTTONDOWN, cursor(ox, oy), size, &objects, Some(prop_id), None, true);
        match viewport.input(WM_MOUSEMOVE, cursor(floor_pt[0], floor_pt[1]), size, &objects, Some(prop_id), None, true) {
            Some(Action::Edit(ViewEdit::Position(_, p))) => assert!((p[1] - 2.0).abs() < 0.05),
            _ => panic!("Expected surface snap onto y=2.0"),
        }
        viewport.input(WM_LBUTTONUP, cursor(floor_pt[0], floor_pt[1]), size, &objects, Some(prop_id), None, true);

        // Vertex snap (onto Floor vertex [4., 2., -4.])
        viewport.snap_mode = SnapMode::Vertex;
        let vert_pt = viewport.project([4., 2., -4.], size);
        viewport.input(WM_LBUTTONDOWN, cursor(ox, oy), size, &objects, Some(prop_id), None, true);
        match viewport.input(WM_MOUSEMOVE, cursor(vert_pt[0], vert_pt[1]), size, &objects, Some(prop_id), None, true) {
            Some(Action::Edit(ViewEdit::Position(_, p))) => {
                assert!((p[0] - 4.0).abs() < 1e-4 && (p[1] - 2.0).abs() < 1e-4 && (p[2] + 4.0).abs() < 1e-4);
            }
            _ => panic!("Expected vertex snap onto [4, 2, -4]"),
        }
        viewport.input(WM_LBUTTONUP, cursor(vert_pt[0], vert_pt[1]), size, &objects, Some(prop_id), None, true);
    }

    #[test]
    fn additive_box_selection_and_unpickable_filtering() {
        assert_eq!(drag_message(WM_LBUTTONDOWN, 0, false, false, true), CTRL_LBUTTONDOWN);

        let floor_id = (1, 1);
        let box_a = (2, 1);
        let box_b = (3, 1);
        let objects = [
            Object {
                id: floor_id,
                parent: (0, 0),
                position: [0., 0., 0.],
                rotation: [0.; 3],
                scale: [1.; 3],
                bounds: Some([[-5., -0.5, -5.], [5., 0.5, 5.]]),
                faces: vec![Face {
                    vertices: [[-5., 0., -5.], [5., 0., -5.], [0., 0., 5.]],
                    color: [100., 100., 100.],
                }],
                light: None,
                collider: None,
                camera: None,
                kind: "Mesh".into(),
                name: "Floor".into(),
                movable: true,
                rotatable: true,
                scalable: true,
                aimable: false,
            },
            Object {
                id: box_a,
                parent: (0, 0),
                position: [-2., 1., 0.],
                rotation: [0.; 3],
                scale: [1.; 3],
                bounds: None,
                faces: Vec::new(),
                light: None,
                collider: None,
                camera: None,
                kind: "Empty".into(),
                name: "BoxA".into(),
                movable: true,
                rotatable: true,
                scalable: true,
                aimable: false,
            },
            Object {
                id: box_b,
                parent: (0, 0),
                position: [2., 1., 0.],
                rotation: [0.; 3],
                scale: [1.; 3],
                bounds: None,
                faces: Vec::new(),
                light: None,
                collider: None,
                camera: None,
                kind: "Empty".into(),
                name: "BoxB".into(),
                movable: true,
                rotatable: true,
                scalable: true,
                aimable: false,
            },
        ];
        let size = [500., 400.];
        let mut viewport = Viewport::default();
        viewport.set_camera(3, size, &objects, None, None);

        // Additive Ctrl+click on BoxA
        let pa = viewport.project([-2., 1., 0.], size);
        assert!(matches!(
            viewport.input(CTRL_LBUTTONDOWN, cursor(pa[0], pa[1]), size, &objects, None, None, true),
            Some(Action::SelectAdd(id)) if id == box_a
        ));

        // Unpickable Floor is skipped by single pick and box selection
        viewport.unpickable.insert(floor_id);
        let pf = viewport.project([0., 0., 0.], size);
        assert!(viewport.input(WM_LBUTTONDOWN, cursor(pf[0], pf[1]), size, &objects, None, None, true).is_none());
        assert!(matches!(
            viewport.input(WM_LBUTTONUP, cursor(pf[0], pf[1]), size, &objects, None, None, true),
            Some(Action::Select(None))
        ));

        // Box select across BoxA and BoxB
        let pb = viewport.project([2., 1., 0.], size);
        let min_x = pa[0].min(pb[0]) - 10.;
        let max_x = pa[0].max(pb[0]) + 10.;
        let min_y = pa[1].min(pb[1]) - 10.;
        let max_y = pa[1].max(pb[1]) + 10.;
        viewport.input(WM_LBUTTONDOWN, cursor(min_x, min_y), size, &objects, None, None, true);
        assert!(matches!(
            viewport.input(WM_MOUSEMOVE, cursor(max_x, max_y), size, &objects, None, None, true),
            Some(Action::Redraw)
        ));
        match viewport.input(WM_LBUTTONUP, cursor(max_x, max_y), size, &objects, None, None, true) {
            Some(Action::SelectBox(ids, false)) => {
                assert!(ids.contains(&box_a) && ids.contains(&box_b) && !ids.contains(&floor_id));
            }
            _ => panic!("Expected box selection containing BoxA and BoxB without Floor"),
        }
    }

    #[test]
    fn hide_children_isolate_and_visibility_restore_stack() {
        let parent = (1, 1);
        let child = (2, 1);
        let other = (3, 1);
        let mk = |id, p| Object {
            id,
            parent: p,
            position: [0.; 3],
            rotation: [0.; 3],
            scale: [1.; 3],
            bounds: None,
            faces: Vec::new(),
            light: None,
            collider: None,
            camera: None,
            kind: "Empty".into(),
            name: "Node".into(),
            movable: true,
            rotatable: true,
            scalable: true,
            aimable: false,
        };
        let objects = [mk(parent, (0, 0)), mk(child, parent), mk(other, (0, 0))];
        let size = [500., 400.];
        let mut viewport = Viewport::default();

        // Hiding parent hides parent and child, leaving only `other`
        viewport.input(WM_KEYDOWN, b'H' as LPARAM, size, &objects, Some(parent), None, true);
        let visible: Vec<_> = viewport.model(&objects, None).into_iter().map(|m| m.object.id).collect();
        assert_eq!(visible, vec![other]);

        // Isolate `child` while `parent`+`child` were hidden: only `child` is visible
        viewport.input(WM_KEYDOWN, b'I' as LPARAM, size, &objects, Some(child), None, true);
        assert!(viewport.isolated);
        let visible: Vec<_> = viewport.model(&objects, None).into_iter().map(|m| m.object.id).collect();
        assert_eq!(visible, vec![child]);

        // Toggle isolate off restores previous hidden set (only `other` visible)
        viewport.input(WM_KEYDOWN, b'I' as LPARAM, size, &objects, Some(child), None, true);
        assert!(!viewport.isolated);
        let visible: Vec<_> = viewport.model(&objects, None).into_iter().map(|m| m.object.id).collect();
        assert_eq!(visible, vec![other]);

        // Restore visibility again restores all 3 visible
        assert!(viewport.restore_visibility());
        assert_eq!(viewport.model(&objects, None).len(), 3);
    }

    #[test]
    fn camera_preview_selection_and_align_to_view_transform() {
        let cam_a = (1, 1);
        let cam_b = (2, 1);
        let mk_cam = |id, name: &str, primary| Object {
            id,
            parent: (0, 0),
            position: [0.; 3],
            rotation: [0.; 3],
            scale: [1.; 3],
            bounds: None,
            faces: Vec::new(),
            light: None,
            collider: None,
            camera: Some(CameraInfo {
                fov: 60.,
                near_clip: 0.1,
                far_clip: 100.,
                primary,
            }),
            kind: "Camera 3D".into(),
            name: name.into(),
            movable: true,
            rotatable: true,
            scalable: true,
            aimable: false,
        };
        let objects = [mk_cam(cam_a, "MainCam", true), mk_cam(cam_b, "SideCam", false)];
        let size = [500., 400.];
        let mut viewport = Viewport::default();
        viewport.set_camera(0, size, &objects, None, None);

        let model = viewport.model(&objects, None);
        viewport.preview_main_camera = true;
        assert_eq!(viewport.preview_camera_index(&model, None), Some(0));

        viewport.preview_camera_id = Some(cam_b);
        assert_eq!(viewport.preview_camera_index(&model, None), Some(1));

        let (pos, rot) = viewport.view_transform(size, &objects, cam_b, None);
        let [_, _, forward] = viewport.camera_axes();
        let expected_eye = add(viewport.target, mul(forward, viewport.camera_distance(size)));
        assert!((pos[0] - expected_eye[0]).abs() < 1e-4 && (pos[1] - expected_eye[1]).abs() < 1e-4 && (pos[2] - expected_eye[2]).abs() < 1e-4);
        assert!((rot[0] + viewport.pitch).abs() < 1e-5 && (rot[1] - viewport.yaw).abs() < 1e-5);
    }

    #[test]
    fn draw_modes_produce_unlit_wireframe_normals_depth_and_light_only_output() {
        let id = (1, 1);
        let objects = [Object {
            id,
            parent: (0, 0),
            position: [0.; 3],
            rotation: [0.; 3],
            scale: [1.; 3],
            bounds: Some([[-1., -1., 0.], [1., 1., 0.]]),
            faces: vec![Face {
                vertices: [[-1., -1., 0.], [1., -1., 0.], [0., 1., 0.]],
                color: [200., 100., 50.],
            }],
            light: None,
            collider: None,
            camera: None,
            kind: "Mesh".into(),
            name: "Tri".into(),
            movable: true,
            rotatable: true,
            scalable: true,
            aimable: false,
        }];
        let size = [200., 200.];
        let mut viewport = Viewport::default();
        viewport.set_camera(3, size, &objects, None, None);
        let model = viewport.model(&objects, None);
        let project = viewport.projector(size, 1.);

        let unlit: Vec<_> = Viewport::faces_with_mode(&model[0], &project, &[], None, None, DrawMode::Unlit).collect();
        assert_eq!(unlit.len(), 1);
        assert_eq!(unlit[0].color, (200 << 16) | (100 << 8) | 50);

        let wire: Vec<_> = Viewport::faces_with_mode(&model[0], &project, &[], None, None, DrawMode::Wireframe).collect();
        assert!(wire.is_empty());

        let shaded_wire: Vec<_> = Viewport::faces_with_mode(&model[0], &project, &[], None, None, DrawMode::ShadedWireframe).collect();
        assert_eq!(shaded_wire.len(), 1);

        let normals: Vec<_> = Viewport::faces_with_mode(&model[0], &project, &[], None, None, DrawMode::Normals).collect();
        assert_eq!(normals[0].color, (127 << 16) | (127 << 8) | 255);

        let depth: Vec<_> = Viewport::faces_with_mode(&model[0], &project, &[], None, None, DrawMode::Depth).collect();
        assert_eq!(depth.len(), 1);

        let light_only: Vec<_> = Viewport::faces_with_mode(&model[0], &project, &[], None, None, DrawMode::LightOnly).collect();
        let r = (light_only[0].color >> 16) & 0xff;
        let g = (light_only[0].color >> 8) & 0xff;
        let b = light_only[0].color & 0xff;
        assert_eq!(r, g);
        assert_eq!(g, b);
    }

    #[test]
    fn global_and_per_component_gizmo_visibility_controls_guides_and_handles() {
        let id = (1, 1);
        let objects = [Object {
            id,
            parent: (0, 0),
            position: [0.; 3],
            rotation: [0.; 3],
            scale: [1.; 3],
            bounds: Some([[-1., -1., -1.], [1., 1., 1.]]),
            faces: Vec::new(),
            light: Some(Light {
                color: [1., 1., 1.],
                intensity: 1.,
                enabled: true,
                direction: Some([1., 0., 0.]),
                range: 0.,
            }),
            collider: Some(Collider {
                kind: "box".into(),
                offset: [0.; 3],
                size: [2., 2., 2.],
                is_trigger: false,
                enabled: true,
            }),
            camera: Some(CameraInfo {
                fov: 60.,
                near_clip: 0.1,
                far_clip: 100.,
                primary: true,
            }),
            kind: "Mesh".into(),
            name: "Multi".into(),
            movable: true,
            rotatable: true,
            scalable: true,
            aimable: true,
        }];
        let size = [500., 400.];
        let mut viewport = Viewport::default();
        viewport.set_camera(3, size, &objects, Some(id), None);

        assert!(viewport.gizmo_visible(id, GizmoKind::Bounds));
        let collider = objects[0].collider.as_ref().unwrap();
        assert!(!viewport.collider_guide_visible(id, collider));
        assert!(viewport.gizmo_visible(id, GizmoKind::Camera));
        assert!(viewport.gizmo_visible(id, GizmoKind::Light));

        viewport.show_colliders = true;
        assert!(viewport.collider_guide_visible(id, collider));
        let disabled = Collider { enabled: false, ..collider.clone() };
        assert!(!viewport.collider_guide_visible(id, &disabled));
        assert!(viewport.gizmo_visible(id, GizmoKind::Light));

        viewport.toggle_component_gizmo(id, GizmoKind::Light);
        assert!(!viewport.gizmo_visible(id, GizmoKind::Light));

        // Hidden light guide cannot be grabbed by aim handle
        let [ox, oy] = viewport.project([0.; 3], size);
        let [dx, dy] = viewport.light_handle([1., 0., 0.]).unwrap();
        viewport.input(WM_LBUTTONDOWN, cursor(ox + dx, oy + dy), size, &objects, Some(id), None, true);
        assert!(!viewport.editing_transform());

        viewport.show_gizmos = false;
        assert!(!viewport.gizmo_visible(id, GizmoKind::Bounds));
        assert!(!viewport.gizmo_visible(id, GizmoKind::Camera));
    }

    #[test]
    fn effects_layers_and_configurable_overlays() {
        let mesh_id = (1, 1);
        let particle_id = (2, 1);
        let mk = |id, kind: &str| Object {
            id,
            parent: (0, 0),
            position: [0.; 3],
            rotation: [0.; 3],
            scale: [1.; 3],
            bounds: None,
            faces: Vec::new(),
            light: None,
            collider: None,
            camera: None,
            kind: kind.into(),
            name: kind.into(),
            movable: true,
            rotatable: true,
            scalable: true,
            aimable: false,
        };
        let objects = [mk(mesh_id, "Mesh"), mk(particle_id, "Particle Emitter")];
        let size = [500., 400.];
        let mut viewport = Viewport::default();

        assert_eq!(viewport.model(&objects, None).len(), 2);

        // Particle toggle hides Particle Emitter
        viewport.show_particles = false;
        let vis: Vec<_> = viewport.model(&objects, None).into_iter().map(|m| m.object.id).collect();
        assert_eq!(vis, vec![mesh_id]);
        viewport.show_particles = true;

        // Layer filtering hides "Mesh" layer
        viewport.hidden_layers.insert("Mesh".into());
        let vis: Vec<_> = viewport.model(&objects, None).into_iter().map(|m| m.object.id).collect();
        assert_eq!(vis, vec![particle_id]);

        // Overlay movement and hiding
        let (tr_origin, _) = viewport.orientation_handles(size).unwrap();
        assert!(tr_origin[0] > size[0] * 0.5 && tr_origin[1] < size[1] * 0.5);
        viewport.gizmo_corner = OverlayCorner::BottomLeft;
        let (bl_origin, _) = viewport.orientation_handles(size).unwrap();
        assert!(bl_origin[0] < size[0] * 0.5 && bl_origin[1] > size[1] * 0.5);

        viewport.overlay_visible = false;
        assert!(viewport.orientation_handles(size).is_none());
        assert!(viewport.gizmo_buttons(size).is_none());
    }

    #[test]
    fn game_view_aspect_resolution_display_stats_and_play_focus() {
        let cam1 = (1, 1);
        let cam2 = (2, 1);
        let mk_cam = |id, name: &str, primary| Object {
            id,
            parent: (0, 0),
            position: [0.; 3],
            rotation: [0.; 3],
            scale: [1.; 3],
            bounds: None,
            faces: Vec::new(),
            light: None,
            collider: None,
            camera: Some(CameraInfo {
                fov: 60.,
                near_clip: 0.1,
                far_clip: 100.,
                primary,
            }),
            kind: "Camera 3D".into(),
            name: name.into(),
            movable: true,
            rotatable: true,
            scalable: true,
            aimable: false,
        };
        let objects = [mk_cam(cam1, "Cam1", true), mk_cam(cam2, "Cam2", false)];
        let size = [800., 600.];
        let mut game = Viewport::default();
        game.game_view = true;
        game.game_settings.aspect = AspectPreset::Aspect16x9;
        game.game_settings.target_display = 2;
        game.game_settings.show_stats = true;
        game.game_settings.play_focus = PlayFocus::PlayUnfocused;

        // 16:9 inside 800x600 -> width 800, height 450, letterboxed vertically at y = 75
        let r = game.game_view_rect(size);
        assert!((r[0] - 0.).abs() < 1e-3 && (r[1] - 75.).abs() < 1e-3);
        assert!((r[2] - 800.).abs() < 1e-3 && (r[3] - 450.).abs() < 1e-3);
        assert_eq!(game.game_view_resolution(size), [800, 450]);

        game.game_settings.aspect = AspectPreset::Fixed1920x1080;
        assert_eq!(game.game_view_resolution(size), [1920, 1080]);

        // Display 2 selects second camera
        let model = game.model(&objects, None);
        assert_eq!(game.preview_camera_index(&model, None), Some(1));

        // Orientation gizmo is hidden in Game View
        assert!(game.orientation_handles(size).is_none());
    }

    #[test]
    fn arrow_keys_move_camera_and_hwheel_works_in_move_mode() {
        let size = [500., 400.];
        let mut viewport = Viewport::default();
        let [right, _, forward] = viewport.camera_axes();

        let start = viewport.target;
        assert!(matches!(
            viewport.input(WM_KEYDOWN, VK_UP as LPARAM, size, &[], None, None, true),
            Some(Action::Redraw)
        ));
        assert!(dot(sub(viewport.target, start), mul(forward, -1.)) > 0.1);

        let before_right = viewport.target;
        viewport.input(WM_KEYDOWN, VK_RIGHT as LPARAM, size, &[], None, None, true);
        assert!(dot(sub(viewport.target, before_right), right) > 0.1);

        let before_hwheel = viewport.target;
        let wheel = (120 << 16) as LPARAM;
        assert!(matches!(
            viewport.input(WM_MOUSEHWHEEL, wheel, size, &[], None, None, true),
            Some(Action::Redraw)
        ));
        assert!(dot(sub(viewport.target, before_hwheel), right) < -0.1);

        let before_ctrl_vwheel = viewport.target;
        let [_, up, _] = viewport.camera_axes();
        assert!(matches!(
            viewport.input(WM_MOUSEWHEEL, wheel | WHEEL_CTRL as LPARAM, size, &[], None, None, true),
            Some(Action::Redraw)
        ));
        assert!(dot(sub(viewport.target, before_ctrl_vwheel), up) > 0.1);
    }

    #[test]
    fn camera_smoothing_interpolates_and_settles_to_target() {
        let size = [500., 400.];
        let mut viewport = Viewport::default();
        viewport.snap_smoothing();
        viewport.set_camera(4, size, &[], None, None);
        assert!(viewport.tick_smoothing(0.016));
        assert!(viewport.smooth_yaw > 0.7 && viewport.smooth_yaw < std::f32::consts::FRAC_PI_2);
        for _ in 0..80 {
            viewport.tick_smoothing(0.016);
        }
        assert!(!viewport.tick_smoothing(0.016));
        assert!((viewport.smooth_yaw - viewport.yaw).abs() < 1e-4);
        assert!((viewport.smooth_pitch - viewport.pitch).abs() < 1e-4);
    }
}
