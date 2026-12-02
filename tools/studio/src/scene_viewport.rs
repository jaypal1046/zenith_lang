use crate::win32::{fill_rect, wide};
use std::collections::HashMap;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, SetFocus,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const MESSAGE: u32 = WM_APP + 14;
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
    pub kind: String,
    pub name: String,
    pub movable: bool,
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

    fn child(self, object: &Object, position: Vec3) -> Self {
        let [(sx, cx), (sy, cy), (sz, cz)] = object.rotation.map(f32::sin_cos);
        let rotate = |[x, y, z]: Vec3| {
            let [x, y, z] = [x, y * cx - z * sx, y * sx + z * cx];
            let [x, y, z] = [x * cy + z * sy, y, -x * sy + z * cy];
            [x * cz - y * sz, x * sz + y * cz, z]
        };
        Self {
            origin: self.point(position),
            basis: std::array::from_fn(|i| self.vector(rotate(mul(AXES[i], object.scale[i])))),
        }
    }
}

struct Projected<'a> {
    object: &'a Object,
    parent: Transform,
    center: Vec3,
    corners: [Vec3; 8],
}

enum Gesture {
    Orbit {
        point: [f32; 2],
    },
    Move {
        id: Id,
        point: [f32; 2],
        start: Vec3,
        axes: [usize; 2],
        screen: [[f32; 2]; 2],
        single: bool,
    },
}

pub struct Viewport {
    yaw: f32,
    pitch: f32,
    target: Vec3,
    zoom: f32,
    fitted: bool,
    gesture: Option<Gesture>,
}

pub enum Action {
    Select(Option<Id>),
    Move(Id, Vec3),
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
        }
    }
}

impl Viewport {
    fn model<'a>(&self, objects: &'a [Object], draft: Option<(Id, Vec3)>) -> Vec<Projected<'a>> {
        let index: HashMap<_, _> = objects.iter().map(|object| (object.id, object)).collect();
        let mut resolved = HashMap::new();
        let mut result = Vec::with_capacity(objects.len());
        for object in objects {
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
                let position = draft
                    .filter(|(id, _)| *id == node.id)
                    .map_or(node.position, |(_, v)| v);
                parent = parent.child(node, position);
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
                    center,
                    corners,
                });
            }
        }
        result
    }

    fn vector(&self, v: Vec3) -> [f32; 2] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        [
            self.zoom * dot(v, [cy, 0., -sy]),
            -self.zoom * dot(v, [-sy * sp, cp, -cy * sp]),
        ]
    }

    fn project(&self, v: Vec3, size: [f32; 2]) -> [f32; 2] {
        let [x, y] = self.vector(sub(v, self.target));
        [size[0] / 2. + x, size[1] / 2. + y]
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
        item.parent.basis.map(|axis| {
            let [x, y] = self.vector(axis);
            let length = x.hypot(y).max(0.01);
            [x * 35. / length, y * 35. / length]
        })
    }

    pub fn input(
        &mut self,
        message: u32,
        data: LPARAM,
        size: [f32; 2],
        objects: &[Object],
        selected: Option<Id>,
        draft: Option<(Id, Vec3)>,
        ready: bool,
    ) -> Option<Action> {
        let point = [(data as i16) as f32, ((data >> 16) as i16) as f32];
        match message {
            WM_RBUTTONDOWN => self.gesture = Some(Gesture::Orbit { point }),
            WM_RBUTTONUP | WM_LBUTTONUP | WM_CAPTURECHANGED => self.gesture = None,
            WM_MOUSEWHEEL => {
                self.zoom =
                    (self.zoom * 1.18_f32.powf(data as i16 as f32 / 120.)).clamp(0.01, 300.);
            }
            WM_KEYDOWN if data == b'F' as LPARAM => self.fit(&self.model(objects, draft), size),
            WM_MOUSEMOVE => match self.gesture.as_mut() {
                Some(Gesture::Orbit { point: previous }) => {
                    self.yaw = (self.yaw + (point[0] - previous[0]) * 0.012)
                        .rem_euclid(std::f32::consts::TAU);
                    self.pitch = (self.pitch + (point[1] - previous[1]) * 0.010).clamp(0.18, 1.45);
                    *previous = point;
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
                        return Some(Action::Move(*id, value));
                    }
                }
                None => {}
            },
            WM_LBUTTONDOWN => {
                let model = self.model(objects, draft);
                let dist = |p: [f32; 2]| (point[0] - p[0]).hypot(point[1] - p[1]);
                let axis = model
                    .iter()
                    .find(|item| Some(item.object.id) == selected && item.object.movable)
                    .and_then(|item| {
                        let [x, y] = self.project(item.center, size);
                        self.handles(item)
                            .iter()
                            .position(|h| dist([x + h[0], y + h[1]]) <= 9.)
                            .map(|axis| (item, axis))
                    });
                let hit = model
                    .iter()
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
                let Some(item) = axis.map(|(item, _)| item).or(hit) else {
                    return Some(Action::Select(None));
                };
                if ready && item.object.movable {
                    let axes = axis.map_or([0, 2], |(_, axis)| [axis, axis]);
                    self.gesture = Some(Gesture::Move {
                        id: item.object.id,
                        point,
                        start: item.object.position,
                        axes,
                        screen: axes.map(|axis| self.vector(item.parent.basis[axis])),
                        single: axis.is_some(),
                    });
                }
                return Some(Action::Select(Some(item.object.id)));
            }
            _ => {}
        }
        None
    }

    pub unsafe fn draw(
        &mut self,
        item: &DRAWITEMSTRUCT,
        font: HFONT,
        objects: &[Object],
        selected: Option<Id>,
        draft: Option<(Id, Vec3)>,
    ) {
        let rect = item.rcItem;
        fill_rect(item.hDC, &rect, 0x201a17);
        let size = [
            (rect.right - rect.left) as f32,
            (rect.bottom - rect.top) as f32,
        ];
        let model = self.model(objects, draft);
        if !self.fitted {
            self.fit(&model, size);
        }
        let dc = item.hDC;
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
        let grid = pen(0x38302b, 1);
        let normal = pen(0xab9580, 1);
        let highlight = pen(0xffc66b, 2);
        let axes = [pen(0x6767ff, 2), pen(0x68ca71, 2), pen(0xffa562, 2)];
        let old_pen = SelectObject(dc, grid);
        let step = 10_f32.powf((30. / self.zoom).log10().floor());
        let x = (self.target[0] / step).floor() * step;
        let z = (self.target[2] / step).floor() * step;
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
                line(self.project(start, size), self.project(end, size));
            }
        }
        for object in &model {
            let active = Some(object.object.id) == selected;
            SelectObject(dc, if active { highlight } else { normal });
            let corners = object.corners.map(|point| self.project(point, size));
            let [x, y] = self.project(object.center, size);
            if object.object.bounds.is_some() {
                for (a, b) in EDGES {
                    line(corners[a], corners[b]);
                }
            }
            line([x - 4., y], [x + 5., y]);
            line([x, y - 4.], [x, y + 5.]);
            let label = if active {
                object.object.name.as_str()
            } else if object.object.bounds.is_none() {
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
            if active && object.object.movable {
                for (i, [dx, dy]) in self.handles(object).into_iter().enumerate() {
                    SelectObject(dc, axes[i]);
                    line([x, y], [x + dx, y + dy]);
                    let label = [b"XYZ"[i] as u16];
                    SetTextColor(dc, [0x6767ff, 0x68ca71, 0xffa562][i]);
                    TextOutW(
                        dc,
                        rect.left + pixel(x + dx),
                        rect.top + pixel(y + dy) - 7,
                        label.as_ptr(),
                        1,
                    );
                }
            }
        }
        SelectObject(dc, old_pen);
        for handle in [grid, normal, highlight].into_iter().chain(axes) {
            DeleteObject(handle);
        }
        let hint = wide(if model.is_empty() {
            "Run a 3D scene to populate the viewport."
        } else {
            "Drag to move | Right-drag to orbit | Scroll to zoom | F to fit"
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
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            SetFocus(hwnd);
            SetCapture(hwnd);
            SendMessageW(parent, MESSAGE, msg as usize, l);
            0
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            SendMessageW(parent, MESSAGE, msg as usize, l);
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
            0
        }
        WM_MOUSEMOVE if GetCapture() == hwnd => SendMessageW(parent, MESSAGE, msg as usize, l),
        WM_CAPTURECHANGED => SendMessageW(parent, MESSAGE, msg as usize, l),
        WM_MOUSEWHEEL => SendMessageW(parent, MESSAGE, msg as usize, ((w >> 16) as i16) as isize),
        WM_KEYDOWN if w == b'F' as usize => SendMessageW(parent, MESSAGE, msg as usize, w as isize),
        _ => windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, msg, w, l),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_converts_screen_motion_to_local_coordinates_under_a_rotated_parent() {
        let object = |id, parent, position, rotation, scale| Object {
            id,
            parent,
            position,
            rotation,
            scale,
            bounds: None,
            kind: String::new(),
            name: String::new(),
            movable: true,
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
        let pack = |x: f32, y: f32| {
            ((x.round() as u16 as u32) | ((y.round() as u16 as u32) << 16)) as LPARAM
        };
        assert!(matches!(
            view.input(WM_LBUTTONDOWN, pack(x, y), size, &objects, None, None, true),
            Some(Action::Select(Some((2, 1))))
        ));
        let Some(Action::Move((2, 1), local)) = view.input(
            WM_MOUSEMOVE,
            pack(x + dx, y + dy),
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
    }
}
