use crate::win32::wide;
use std::collections::{HashMap, HashSet};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_HOME, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const MESSAGE: u32 = WM_APP + 14;
const WHEEL_SHIFT: usize = 0x0004;
const WHEEL_CTRL: usize = 0x0008;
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

    fn depth_at(&self, x: f32, y: f32) -> Option<f32> {
        let [ax, ay, az] = self.vertices[0];
        let [[bx, by, bz], [cx, cy, cz]] = self.edges;
        let [dx, dy] = [x - ax, y - ay];
        let u = (dx * cy - dy * cx) * self.inverse_area;
        let v = (bx * dy - by * dx) * self.inverse_area;
        (u >= 0. && v >= 0. && u + v <= 1.).then_some(az + u * bz + v * cz)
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

    fn grid_line(&mut self, a: Vec3, b: Vec3) {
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
            self.plot(x, y, p[2] - 0.001, 0x2b3038);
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
    },
    Pan {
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
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Move,
    Rotate,
    Scale,
    Navigate,
}

impl Tool {
    fn available(self, object: &Object) -> bool {
        match self {
            Self::Move => object.movable,
            Self::Rotate => object.rotatable,
            Self::Scale => object.scalable,
            Self::Navigate => false,
        }
    }
}

pub struct Viewport {
    yaw: f32,
    pitch: f32,
    target: Vec3,
    zoom: f32,
    fitted: bool,
    gesture: Option<Gesture>,
    hidden: HashSet<Id>,
    surface: Surface,
    frame: Option<FrameBuffer>,
    last_pointer: Option<[f32; 2]>,
    pub scene_lighting: bool,
    pub tool: Tool,
    perspective: bool,
    free_angles: [f32; 2],
    fixed_view: bool,
    pub preview_main_camera: bool,
    pub show_colliders: bool,
}

pub enum Action {
    Select(Option<Id>),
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
            fitted: false,
            gesture: None,
            hidden: HashSet::new(),
            surface: Surface::default(),
            frame: None,
            last_pointer: None,
            scene_lighting: true,
            tool: Tool::Move,
            perspective: false,
            free_angles: [0.7, 0.55],
            fixed_view: false,
            preview_main_camera: false,
            show_colliders: true,
        }
    }
}

impl Viewport {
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
        let scale_ratio = previous_scale / self.projection_scale(offset[2], size);
        self.anchor_camera(
            pivot,
            [offset[0] * scale_ratio, offset[1] * scale_ratio, offset[2]],
        );
        self.preview_main_camera = false;
        self.cancel_gesture();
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
            if self.hidden.contains(&object.id) {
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
        (size[1] * 0.95 / self.zoom).max(0.001)
    }

    fn near_plane(&self, size: [f32; 2]) -> Option<(Vec3, f32)> {
        let forward = self.camera_axes()[2];
        let distance = self.camera_distance(size);
        self.perspective
            .then_some((forward, dot(self.target, forward) + distance * 0.975))
    }

    fn faces<'a>(
        item: &'a Projected,
        project: &'a impl Fn(Vec3) -> Vec3,
        lights: &'a [(Light, Vec3)],
        near: Option<(Vec3, f32)>,
    ) -> impl Iterator<Item = ScreenFace> + 'a {
        item.object.faces.iter().flat_map(move |face| {
            let vertices = face.vertices.map(|p| item.world.point(p));
            let Some(normal) = normalized(cross(
                sub(vertices[1], vertices[0]),
                sub(vertices[2], vertices[0]),
            )) else {
                return [None, None].into_iter().flatten();
            };
            let center = mul(add(add(vertices[0], vertices[1]), vertices[2]), 1. / 3.);
            let shade = illuminate(normal, center, lights);
            let [r, g, b] =
                std::array::from_fn(|axis| (shade[axis] * face.color[axis]).clamp(0., 255.) as u32);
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

    fn handles(&self, item: &Projected) -> [[f32; 2]; 3] {
        let basis = if self.tool == Tool::Scale {
            item.world.basis
        } else {
            item.parent.basis
        };
        basis.map(|axis| {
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
        let direction = item.parent.basis[axis];
        if !self.perspective {
            return self.vector(direction);
        }
        let [x, y] = self.project(item.world.origin, size);
        let [dx, dy] = self.project(add(item.world.origin, mul(direction, 0.01)), size);
        [(dx - x) * 100., (dy - y) * 100.]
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
                    }
                });
            }
            WM_RBUTTONUP | WM_LBUTTONUP | WM_MBUTTONUP | WM_CAPTURECHANGED => {
                self.cancel_gesture();
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let steps = ((data as usize >> 16) as i16) as f32 / 120.;
                let modifiers = data as usize & 0xffff;
                if steps == 0. {
                    return None;
                }
                if self.tool == Tool::Navigate && modifiers & WHEEL_CTRL == 0 {
                    let turn = steps * 0.18;
                    let [yaw, pitch] = if message == WM_MOUSEHWHEEL || modifiers & WHEEL_SHIFT != 0 {
                        [turn, 0.]
                    } else {
                        [0., turn]
                    };
                    self.orbit(self.target, yaw, pitch);
                } else if message == WM_MOUSEWHEEL {
                    self.zoom = (self.zoom * 1.18_f32.powf(steps)).clamp(0.01, 300.);
                    self.preview_main_camera = false;
                } else {
                    return None;
                }
                return Some(Action::Redraw);
            }
            WM_KEYDOWN if data == b'F' as LPARAM => {
                let mut model = self.model(objects, draft);
                if model.iter().any(|item| Some(item.object.id) == selected) {
                    model.retain(|item| Some(item.object.id) == selected);
                }
                self.fit(&model, size);
                self.preview_main_camera = false;
            }
            WM_KEYDOWN if data == VK_HOME as LPARAM => {
                self.fit(&self.model(objects, draft), size);
                self.preview_main_camera = false;
            }
            WM_KEYDOWN if data == b'H' as LPARAM => {
                if let Some(id) = selected {
                    self.hidden.insert(id);
                }
            }
            WM_KEYDOWN if data == b'J' as LPARAM => self.hidden.clear(),
            WM_KEYDOWN if data == b'L' as LPARAM => self.scene_lighting = !self.scene_lighting,
            WM_KEYDOWN if matches!(data as u8, b'W' | b'E' | b'R' | b'Q') => {
                self.tool = match data as u8 {
                    b'E' => Tool::Rotate,
                    b'R' => Tool::Scale,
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
                    }) => {
                        let [dx, dy] = [point[0] - origin[0], point[1] - origin[1]];
                        let [[ax, ay], [bx, by]] = *screen;
                        let mut value = *start;
                        if *single {
                            let norm = ax * ax + ay * ay;
                            if norm < 0.000001 {
                                return None;
                            }
                            value[axes[0]] += (dx * ax + dy * ay) / norm;
                        } else {
                            let det = ax * by - ay * bx;
                            if det.abs() < 0.000001 {
                                return None;
                            }
                            value[axes[0]] += (dx * by - dy * bx) / det;
                            value[axes[1]] += (ax * dy - ay * dx) / det;
                        }
                        if value.iter().all(|v| v.abs() <= 1_000_000.) {
                            return Some(Action::Edit(ViewEdit::Position(*id, value)));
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
                            value[*axis] = (value[*axis] + (-dx * *y + dy * *x) / 1800.)
                                .clamp(-1_000_000., 1_000_000.);
                            ViewEdit::Rotation(*id, value)
                        } else {
                            let multiplier = ((dx * *x + dy * *y) / 2600.).clamp(-20., 20.).exp();
                            value[*axis] = (value[*axis].abs() * multiplier)
                                .clamp(0.001, 10000.)
                                .copysign(value[*axis]);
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
            WM_LBUTTONDOWN => {
                self.last_pointer = Some(point);
                let model = self.model(objects, draft);
                let dist = |p: [f32; 2]| (point[0] - p[0]).hypot(point[1] - p[1]);
                let axis = model
                    .iter()
                    .find(|item| {
                        Some(item.object.id) == selected && self.tool.available(item.object)
                    })
                    .and_then(|item| {
                        let [x, y] = self.project(item.world.origin, size);
                        let [px, py] = [point[0] - x, point[1] - y];
                        self.handles(item)
                            .into_iter()
                            .enumerate()
                            .filter_map(|(axis, [dx, dy])| {
                                let length = dx.hypot(dy);
                                if length <= 1. {
                                    return None;
                                }
                                let t = if self.tool == Tool::Move {
                                    ((px * dx + py * dy) / length.powi(2)).clamp(0.4, 1.)
                                } else {
                                    1.
                                };
                                let distance = dist([x + t * dx, y + t * dy]);
                                (distance <= 9.).then_some((axis, distance))
                            })
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .map(|(axis, _)| (item, axis))
                    });
                if ready && axis.is_none() {
                    if let Some(item) = model
                        .iter()
                        .find(|item| Some(item.object.id) == selected && item.object.aimable)
                    {
                        if let Some(direction) = item
                            .light
                            .and_then(|light| light.direction)
                            .and_then(normalized)
                        {
                            let [x, y] = self.project(item.world.origin, size);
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
                            if let Some(col) = &item.object.collider {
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
                        .filter_map(|item| {
                            Self::faces(item, &project, &[], near)
                                .filter_map(|face| face.depth_at(point[0], point[1]))
                                .max_by(f32::total_cmp)
                                .map(|depth| (item, depth))
                        })
                        .max_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|(item, _)| item);
                    let marker = model
                        .iter()
                        .filter(|item| item.object.faces.is_empty())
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
                    return Some(Action::Select(None));
                };
                if ready && self.tool == Tool::Move && item.object.movable {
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
        }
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
        if self.preview_main_camera {
            let cam_item = model.iter()
                .find(|item| item.object.camera.is_some_and(|c| c.primary))
                .or_else(|| model.iter().find(|item| Some(item.object.id) == selected && item.object.camera.is_some()))
                .or_else(|| model.iter().find(|item| item.object.camera.is_some()));
            if let Some(item) = cam_item {
                if let Some(cam) = item.object.camera {
                    let right = normalized(item.world.basis[0]).unwrap_or(AXES[0]);
                    let up = normalized(item.world.basis[1]).unwrap_or(AXES[1]);
                    let back = normalized(item.world.basis[2]).unwrap_or(AXES[2]);
                    active_camera = Some(([right, up, back], item.world.origin, cam.fov, cam.near_clip.max(0.01), item.object.name.clone()));
                }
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
        let surface = &mut self.surface;
        surface.clear(size.map(|dimension| (dimension * ratio).ceil().max(1.) as usize));
        let step = 10_f32.powf((30. / self.zoom).log10().floor());
        let x = (self.target[0] / step).floor() * step;
        let z = (self.target[2] / step).floor() * step;
        if active_camera.is_none() {
            for i in -30..=30 {
                let offset = i as f32 * step;
                for (start, end) in [
                    (
                        [x + offset, 0., z - step * 30.],
                        [x + offset, 0., z + step * 30.],
                    ),
                    (
                        [x - step * 30., 0., z + offset],
                        [x + step * 30., 0., z + offset],
                    ),
                ] {
                    surface.grid_line(project(start), project(end));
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
        for object in &model {
            for face in Self::faces(object, &project, &lights, near) {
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
        StretchDIBits(
            dc,
            rect.left,
            rect.top,
            size[0] as i32,
            size[1] as i32,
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
            if active_camera.is_some() {
                continue;
            }
            let active = Some(object.object.id) == selected;
            SelectObject(dc, if active { highlight } else { normal });
            let corners = object.corners.map(|point| self.project(point, size));
            let [x, y] = self.project(object.center, size);
            if object.object.bounds.is_some() && (active || object.object.faces.is_empty()) {
                for (a, b) in EDGES {
                    line(corners[a], corners[b]);
                }
            }
            if let Some(col) = &object.object.collider {
                if self.tool != Tool::Navigate && ((self.show_colliders && col.enabled) || active) {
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
            if let Some(light) = object.light {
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
                let [x, y] = self.project(object.world.origin, size);
                for (i, [dx, dy]) in self.handles(object).into_iter().enumerate() {
                    SelectObject(dc, axes[i]);
                    line([x, y], [x + dx, y + dy]);
                    let [tx, ty] = [x + dx, y + dy];
                    let tip = [rect.left + pixel(tx), rect.top + pixel(ty)];
                    if self.tool != Tool::Move {
                        let previous = SelectObject(dc, GetStockObject(NULL_BRUSH));
                        if self.tool == Tool::Rotate {
                            Ellipse(dc, tip[0] - 4, tip[1] - 4, tip[0] + 5, tip[1] + 5);
                        } else {
                            Rectangle(dc, tip[0] - 4, tip[1] - 4, tip[0] + 5, tip[1] + 5);
                        }
                        SelectObject(dc, previous);
                    }
                    let label = [b"XYZ"[i] as u16];
                    SetTextColor(dc, [0x6767ff, 0x68ca71, 0xffa562][i]);
                    TextOutW(dc, tip[0] + 5, tip[1] - 8, label.as_ptr(), 1);
                }
            }
        }
        if size[0] >= 142. && size[1] >= 100. {
            let origin = [size[0] - 52., 53.];
            for (i, axis) in AXES.into_iter().enumerate() {
                let [dx, dy] = self.vector(axis).map(|v| v * 30. / self.zoom);
                let tip = [origin[0] + dx, origin[1] + dy];
                SelectObject(dc, axes[i]);
                line(origin, tip);
                SetTextColor(dc, [0x6767ff, 0x68ca71, 0xffa562][i]);
                TextOutW(
                    dc,
                    rect.left + pixel(tip[0]) + 3,
                    rect.top + pixel(tip[1]) - 7,
                    &[b"XYZ"[i] as u16] as *const u16,
                    1,
                );
            }
        }
        SelectObject(dc, old_pen);
        for handle in [normal, highlight, light_pen, collider_pen, trigger_pen, camera_pen].into_iter().chain(axes) {
            DeleteObject(handle);
        }
        let preview_banner = active_camera.as_ref().map(|(_, _, fov, _, name)| format!("Player Camera: {name} (FOV {fov:.0}°) | Right-drag to return to the editor view"));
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
        } else {
            match self.tool {
                Tool::Move => "Move (W) | Right-drag orbit | Middle-drag pan | Scroll zoom",
                Tool::Rotate => "Rotate object (E) | Drag an axis handle | Right-drag orbit",
                Tool::Scale => "Scale (R) | Drag an axis or collider handle | Right-drag orbit",
                Tool::Navigate => "Navigate (Q) | Drag or two-finger swipe to orbit | Ctrl+scroll zoom | Home fit",
            }
        });
        SetTextColor(dc, 0xd1c0b3);
        let mut label = RECT {
            left: rect.left + 10,
            top: rect.top + 7,
            ..rect
        };
        DrawTextW(
            dc,
            hint.as_ptr(),
            -1,
            &mut label,
            DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(dc, old_font);
    }
}

pub unsafe extern "system" fn mouse_proc(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let parent = GetParent(hwnd);
    match msg {
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            SetFocus(hwnd);
            SetCapture(hwnd);
            let drag = if w & 4 != 0 || GetKeyState(VK_SHIFT as i32) < 0 {
                WM_MBUTTONDOWN
            } else {
                msg
            };
            SendMessageW(parent, MESSAGE, drag as usize, l);
            0
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            if GetCapture() == hwnd {
                SendMessageW(parent, MESSAGE, WM_MOUSEMOVE as usize, l);
                SendMessageW(parent, MESSAGE, msg as usize, l);
                ReleaseCapture();
            }
            0
        }
        WM_MOUSEMOVE if GetCapture() == hwnd => SendMessageW(parent, MESSAGE, msg as usize, l),
        WM_CAPTURECHANGED => SendMessageW(parent, MESSAGE, msg as usize, l),
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => SendMessageW(parent, MESSAGE, msg as usize, w as LPARAM),
        WM_KEYDOWN
            if [
                b'F' as usize,
                b'H' as usize,
                b'J' as usize,
                b'W' as usize,
                b'E' as usize,
                b'R' as usize,
                b'Q' as usize,
                VK_HOME as usize,
            ]
            .contains(&w) =>
        {
            SendMessageW(parent, MESSAGE, msg as usize, w as isize)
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
}
