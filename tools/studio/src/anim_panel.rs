use crate::theme::{accent, accent_soft, edge, edge_bright, ids, muted, panel};
use crate::win32::{control, read_text, set_text, wide};
use std::path::{Path, PathBuf};
use std::ptr::null;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, EM_SETMARGINS};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const ANIM_FILE: &str = "zenith.animations.zen";
pub const TIMELINE_MESSAGE: u32 = WM_APP + 19;

#[derive(Clone, Debug, PartialEq)]
pub struct Keyframe {
    pub time: f32,
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: [f32; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimClip {
    pub target_id: String,
    pub target_name: String,
    pub duration: f32,
    pub loop_clip: bool,
    pub keyframes: Vec<Keyframe>,
}

impl AnimClip {
    pub fn sample(&self, time: f32) -> Option<Keyframe> {
        if self.keyframes.is_empty() {
            return None;
        }
        let t = if self.loop_clip && self.duration > 0.0 {
            time.rem_euclid(self.duration)
        } else {
            time.clamp(0.0, self.duration.max(0.001))
        };
        if self.keyframes.len() == 1 || t <= self.keyframes[0].time {
            return Some(self.keyframes[0].clone());
        }
        let last = self.keyframes.last().unwrap();
        if t >= last.time {
            return Some(last.clone());
        }
        for pair in self.keyframes.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if t >= a.time && t <= b.time {
                let span = (b.time - a.time).max(0.0001);
                let alpha = ((t - a.time) / span).clamp(0.0, 1.0);
                let lerp3 = |u: [f32; 3], v: [f32; 3]| -> [f32; 3] {
                    [
                        u[0] + (v[0] - u[0]) * alpha,
                        u[1] + (v[1] - u[1]) * alpha,
                        u[2] + (v[2] - u[2]) * alpha,
                    ]
                };
                return Some(Keyframe {
                    time: t,
                    position: lerp3(a.position, b.position),
                    rotation: lerp3(a.rotation, b.rotation),
                    scale: lerp3(a.scale, b.scale),
                });
            }
        }
        Some(last.clone())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimTransition {
    pub from_state: String,
    pub to_state: String,
    pub condition: String, // e.g. "speed > 0.1" or "speed <= 0.1"
    pub blend_secs: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CharacterStateMachine {
    pub idle_clip: String,
    pub walk_clip: String,
    pub run_clip: String,
    pub walk_threshold: f32,
    pub run_threshold: f32,
    pub transitions: Vec<AnimTransition>,
}

impl Default for CharacterStateMachine {
    fn default() -> Self {
        Self {
            idle_clip: "idle".into(),
            walk_clip: "walk".into(),
            run_clip: "run".into(),
            walk_threshold: 0.1,
            run_threshold: 3.5,
            transitions: vec![
                AnimTransition {
                    from_state: "idle".into(),
                    to_state: "walk".into(),
                    condition: "speed > 0.1".into(),
                    blend_secs: 0.2,
                },
                AnimTransition {
                    from_state: "walk".into(),
                    to_state: "run".into(),
                    condition: "speed > 3.5".into(),
                    blend_secs: 0.18,
                },
                AnimTransition {
                    from_state: "run".into(),
                    to_state: "walk".into(),
                    condition: "speed <= 3.5".into(),
                    blend_secs: 0.2,
                },
                AnimTransition {
                    from_state: "walk".into(),
                    to_state: "idle".into(),
                    condition: "speed <= 0.1".into(),
                    blend_secs: 0.25,
                },
            ],
        }
    }
}

impl CharacterStateMachine {
    pub fn evaluate_state(&self, current: &str, speed: f32) -> (&'static str, Option<&AnimTransition>) {
        let target = if speed > self.run_threshold {
            "run"
        } else if speed > self.walk_threshold {
            "walk"
        } else {
            "idle"
        };
        if target == current {
            return (target, None);
        }
        let tr = self
            .transitions
            .iter()
            .find(|t| t.from_state == current && t.to_state == target);
        (target, tr)
    }
}

thread_local! {
    static ANIM_TIME: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
    static ANIM_DURATION: std::cell::Cell<f32> = const { std::cell::Cell::new(2.0) };
    static ANIM_KEYS: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
    static ANIM_RECT: std::cell::Cell<[f32; 2]> = const { std::cell::Cell::new([0.0, 1.0]) };
}

pub struct AnimPanel {
    header: HWND,
    timeline: HWND,
    add_key_btn: HWND,
    del_key_btn: HWND,
    play_btn: HWND,
    speed_btn: HWND,
    add_tr_btn: HWND,
    save_btn: HWND,
    source_btn: HWND,
    info_edit: HWND,
    pub clips: Vec<AnimClip>,
    pub state_machine: CharacterStateMachine,
    pub active_clip: usize,
    pub time: f32,
    pub playing: bool,
    pub test_speed: f32,
    pub current_state: String,
    loaded_root: Option<PathBuf>,
}

impl AnimPanel {
    pub unsafe fn new(window: HWND, font: HFONT) -> Self {
        let header = control(window, "STATIC", "Animation Timeline & Transitions", 0x4000, 0);
        let timeline = control(window, "STATIC", "", WS_TABSTOP | 0x000d /* SS_OWNERDRAW */ | 0x0100 /* SS_NOTIFY */, ids::ANIM_TIMELINE);
        SetWindowSubclass(timeline, Some(timeline_proc), 1, 0);
        let add_key_btn = control(window, "BUTTON", "+ Keyframe", WS_TABSTOP | BS_OWNERDRAW as u32, ids::ANIM_ADD_KEY);
        let del_key_btn = control(window, "BUTTON", "- Keyframe", WS_TABSTOP | BS_OWNERDRAW as u32, ids::ANIM_DEL_KEY);
        let play_btn = control(window, "BUTTON", "Play", WS_TABSTOP | BS_OWNERDRAW as u32, ids::ANIM_PLAY);
        let speed_btn = control(window, "BUTTON", "Speed: 0.0 (Idle)", WS_TABSTOP | BS_OWNERDRAW as u32, ids::ANIM_TEST_SPEED);
        let add_tr_btn = control(window, "BUTTON", "Cycle Blend", WS_TABSTOP | BS_OWNERDRAW as u32, ids::ANIM_ADD_TRANSITION);
        let save_btn = control(window, "BUTTON", "Save Anim", WS_TABSTOP | BS_OWNERDRAW as u32, ids::ANIM_SAVE);
        let source_btn = control(window, "BUTTON", "Source", WS_TABSTOP | BS_OWNERDRAW as u32, ids::ANIM_SOURCE);
        let info_edit = control(
            window,
            "EDIT",
            "",
            ES_MULTILINE as u32 | ES_READONLY as u32 | ES_AUTOVSCROLL as u32 | WS_VSCROLL,
            0,
        );
        SendMessageW(info_edit, EM_SETMARGINS, 3, 6 | (6 << 16));

        let obj = Self {
            header,
            timeline,
            add_key_btn,
            del_key_btn,
            play_btn,
            speed_btn,
            add_tr_btn,
            save_btn,
            source_btn,
            info_edit,
            clips: Vec::new(),
            state_machine: CharacterStateMachine::default(),
            active_clip: 0,
            time: 0.0,
            playing: false,
            test_speed: 0.0,
            current_state: "idle".into(),
            loaded_root: None,
        };
        for c in obj.controls() {
            SendMessageW(c, WM_SETFONT, font as usize, 0);
        }
        obj
    }

    pub fn controls(&self) -> impl Iterator<Item = HWND> + '_ {
        [
            self.header,
            self.timeline,
            self.add_key_btn,
            self.del_key_btn,
            self.play_btn,
            self.speed_btn,
            self.add_tr_btn,
            self.save_btn,
            self.source_btn,
            self.info_edit,
        ]
        .into_iter()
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
        let mut x = r.left + 8;
        let y = r.top + 6;
        move_ctl(self.header, x, y + 3, 210, 20);
        x += 216;
        for (btn, w) in [
            (self.add_key_btn, 86),
            (self.del_key_btn, 86),
            (self.play_btn, 58),
            (self.speed_btn, 138),
            (self.add_tr_btn, 92),
            (self.save_btn, 82),
            (self.source_btn, 66),
        ] {
            move_ctl(btn, x, y, w, 23);
            x += w + 4;
        }
        move_ctl(self.timeline, r.left + 8, y + 29, (r.right - r.left - 16).max(40), 34);
        move_ctl(self.info_edit, r.left + 8, y + 67, (r.right - r.left - 16).max(40), (r.bottom - (y + 73)).max(20));
    }

    pub fn ensure_loaded(&mut self, root: &Path) {
        if self.loaded_root.as_deref() == Some(root) {
            return;
        }
        self.loaded_root = Some(root.to_path_buf());
        let file = root.join(ANIM_FILE);
        if file.is_file() {
            if let Ok((clips, sm)) = load_animations_file(&file) {
                self.clips = clips;
                self.state_machine = sm;
                self.sync_ui();
                return;
            }
        }
        self.clips.clear();
        self.state_machine = CharacterStateMachine::default();
        self.sync_ui();
    }

    pub fn reset(&mut self) {
        self.loaded_root = None;
        self.clips.clear();
        self.state_machine = CharacterStateMachine::default();
        self.time = 0.0;
        self.playing = false;
    }

    pub fn action(&mut self, id: usize, root: &Path, selected_entity: Option<(&str, &str, [f32; 3], [f32; 3], [f32; 3])>) -> crate::cli::Result<()> {
        match id {
            ids::ANIM_ADD_KEY => {
                let (tid, tname, pos, rot, scale) = selected_entity.unwrap_or(("door", "Door", [0., 0., 0.], [0., 0., 0.], [1., 1., 1.]));
                self.add_keyframe(tid, tname, self.time, pos, rot, scale);
            }
            ids::ANIM_DEL_KEY => self.delete_nearest_keyframe(),
            ids::ANIM_PLAY => {
                self.playing = !self.playing;
                set_text(self.play_btn, if self.playing { "Pause" } else { "Play" });
            }
            ids::ANIM_TEST_SPEED => {
                self.test_speed = if self.test_speed < 0.5 {
                    2.0
                } else if self.test_speed < 3.6 {
                    5.0
                } else {
                    0.0
                };
                let (next, _) = self.state_machine.evaluate_state(&self.current_state, self.test_speed);
                self.current_state = next.to_owned();
                set_text(self.speed_btn, format!("Speed: {:.1} ({})", self.test_speed, self.current_state));
            }
            ids::ANIM_ADD_TRANSITION => {
                for tr in &mut self.state_machine.transitions {
                    tr.blend_secs = if tr.blend_secs < 0.3 { 0.35 } else { 0.15 };
                }
            }
            ids::ANIM_SAVE => {
                save_animations_file(&root.join(ANIM_FILE), &self.clips, &self.state_machine)?;
            }
            _ => {}
        }
        self.sync_ui();
        Ok(())
    }

    pub fn add_keyframe(&mut self, target_id: &str, target_name: &str, time: f32, pos: [f32; 3], rot: [f32; 3], scale: [f32; 3]) {
        let clip_idx = if let Some(i) = self.clips.iter().position(|c| c.target_id == target_id) {
            i
        } else {
            self.clips.push(AnimClip {
                target_id: target_id.to_owned(),
                target_name: target_name.to_owned(),
                duration: 2.0,
                loop_clip: true,
                keyframes: Vec::new(),
            });
            self.clips.len() - 1
        };
        self.active_clip = clip_idx;
        let clip = &mut self.clips[clip_idx];
        let kf = Keyframe {
            time: (time * 20.0).round() / 20.0,
            position: pos,
            rotation: rot,
            scale,
        };
        if let Some(existing) = clip.keyframes.iter_mut().find(|k| (k.time - kf.time).abs() < 0.03) {
            *existing = kf;
        } else {
            clip.keyframes.push(kf);
            clip.keyframes.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));
        }
        if time > clip.duration {
            clip.duration = time.ceil();
        }
    }

    pub fn delete_nearest_keyframe(&mut self) {
        let Some(clip) = self.clips.get_mut(self.active_clip) else { return; };
        if let Some((idx, _)) = clip
            .keyframes
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| (a.time - self.time).abs().partial_cmp(&(b.time - self.time).abs()).unwrap_or(std::cmp::Ordering::Equal))
        {
            if (clip.keyframes[idx].time - self.time).abs() <= 0.15 {
                clip.keyframes.remove(idx);
            }
        }
    }

    pub fn set_time(&mut self, t: f32) {
        let dur = self.clips.get(self.active_clip).map_or(2.0, |c| c.duration.max(0.1));
        self.time = t.clamp(0.0, dur);
        self.sync_ui();
    }

    pub fn current_pose(&self) -> Option<(String, Keyframe)> {
        let clip = self.clips.get(self.active_clip)?;
        let kf = clip.sample(self.time)?;
        Some((clip.target_id.clone(), kf))
    }

    pub fn tick(&mut self, dt: f32) -> Option<(String, Keyframe)> {
        if !self.playing {
            return None;
        }
        let clip = self.clips.get(self.active_clip)?;
        let dur = clip.duration.max(0.1);
        let mut next = self.time + dt;
        if clip.loop_clip {
            next = next.rem_euclid(dur);
        } else if next >= dur {
            next = dur;
            self.playing = false;
            set_text(self.play_btn, "Play");
        }
        self.time = next;
        self.sync_ui();
        self.current_pose()
    }

    pub fn sync_ui(&self) {
        let dur = self.clips.get(self.active_clip).map_or(2.0, |c| c.duration.max(0.1));
        ANIM_TIME.with(|t| t.set(self.time));
        ANIM_DURATION.with(|d| d.set(dur));
        ANIM_KEYS.with(|k| {
            let mut keys = k.borrow_mut();
            keys.clear();
            if let Some(clip) = self.clips.get(self.active_clip) {
                keys.extend(clip.keyframes.iter().map(|kf| kf.time));
            }
        });
        unsafe { InvalidateRect(self.timeline, null(), 0); }

        let mut summary = String::new();
        if let Some(clip) = self.clips.get(self.active_clip) {
            summary.push_str(&format!(
                "Clip: {} ({:.2}s / {:.2}s, {} keyframes)",
                clip.target_name,
                self.time,
                clip.duration,
                clip.keyframes.len()
            ));
            if let Some(s) = clip.sample(self.time) {
                summary.push_str(&format!(
                    "  |  Sample rot=({:.1}, {:.1}, {:.1}) pos=({:.1}, {:.1}, {:.1})",
                    s.rotation[0], s.rotation[1], s.rotation[2], s.position[0], s.position[1], s.position[2]
                ));
            }
        } else {
            summary.push_str("No clip keyframes yet. Select an entity (e.g. Door) and click + Keyframe.");
        }
        summary.push_str("\r\nCharacter State Machine: ");
        summary.push_str(&format!(
            "State={} (speed={:.1})  |  Clips: idle={}, walk={}, run={}\r\nTransitions: ",
            self.current_state,
            self.test_speed,
            self.state_machine.idle_clip,
            self.state_machine.walk_clip,
            self.state_machine.run_clip,
        ));
        for (i, tr) in self.state_machine.transitions.iter().enumerate() {
            if i > 0 { summary.push_str("  |  "); }
            summary.push_str(&format!("{}->{} ({}, {:.2}s)", tr.from_state, tr.to_state, tr.condition, tr.blend_secs));
        }
        if read_text(self.info_edit) != summary {
            set_text(self.info_edit, summary);
        }
    }

    pub unsafe fn draw_timeline(&self, item: &DRAWITEMSTRUCT, small_font: HFONT) {
        let r = item.rcItem;
        let fill_rect = |rc: &RECT, col: u32| {
            let b = CreateSolidBrush(col);
            FillRect(item.hDC, rc, b);
            DeleteObject(b);
        };
        fill_rect(&r, panel());
        let left = (r.left + 12) as f32;
        let width = (r.right - r.left - 24).max(1) as f32;
        ANIM_RECT.with(|ar| ar.set([left, width]));

        let border = CreatePen(PS_SOLID as i32, 1, edge());
        let old_pen = SelectObject(item.hDC, border);
        let old_brush = SelectObject(item.hDC, GetStockObject(NULL_BRUSH));
        Rectangle(item.hDC, r.left, r.top, r.right, r.bottom);

        let dur = ANIM_DURATION.with(|d| d.get()).max(0.1);
        let time = ANIM_TIME.with(|t| t.get());
        let track_y = (r.top + r.bottom) / 2;
        let track_pen = CreatePen(PS_SOLID as i32, 2, edge_bright());
        SelectObject(item.hDC, track_pen);
        MoveToEx(item.hDC, left as i32, track_y, std::ptr::null_mut());
        LineTo(item.hDC, (left + width) as i32, track_y);
        DeleteObject(track_pen);

        ANIM_KEYS.with(|k| {
            for &kt in k.borrow().iter() {
                let kx = (left + (kt / dur).clamp(0.0, 1.0) * width) as i32;
                let kr = RECT { left: kx - 4, top: track_y - 4, right: kx + 5, bottom: track_y + 5 };
                fill_rect(&kr, accent_soft());
            }
        });

        let px = (left + (time / dur).clamp(0.0, 1.0) * width) as i32;
        let playhead_pen = CreatePen(PS_SOLID as i32, 2, accent());
        SelectObject(item.hDC, playhead_pen);
        MoveToEx(item.hDC, px, r.top + 3, std::ptr::null_mut());
        LineTo(item.hDC, px, r.bottom - 3);
        DeleteObject(playhead_pen);

        SelectObject(item.hDC, small_font);
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(item.hDC, muted());
        let mut tr = RECT { left: r.left + 14, top: r.top + 2, right: r.right - 14, bottom: r.top + 16 };
        DrawTextW(item.hDC, wide(&format!("{:.2}s / {:.2}s", time, dur)).as_ptr(), -1, &mut tr, DT_RIGHT | DT_TOP | DT_SINGLELINE);

        SelectObject(item.hDC, old_brush);
        SelectObject(item.hDC, old_pen);
        DeleteObject(border);
    }
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn save_animations_file(path: &Path, clips: &[AnimClip], sm: &CharacterStateMachine) -> std::io::Result<()> {
    let mut out = String::from("// ZENITH_ANIMATIONS_V1\n");
    out.push_str("Void stateMachine() {\n");
    out.push_str(&format!("    String idleClip = {};\n", quote(&sm.idle_clip)));
    out.push_str(&format!("    String walkClip = {};\n", quote(&sm.walk_clip)));
    out.push_str(&format!("    String runClip = {};\n", quote(&sm.run_clip)));
    out.push_str(&format!("    Float walkThreshold = {};\n", sm.walk_threshold));
    out.push_str(&format!("    Float runThreshold = {};\n", sm.run_threshold));
    out.push_str("}\n");
    for (i, tr) in sm.transitions.iter().enumerate() {
        out.push_str(&format!("Void transition{}() {{\n", i + 1));
        out.push_str(&format!("    String from = {};\n", quote(&tr.from_state)));
        out.push_str(&format!("    String to = {};\n", quote(&tr.to_state)));
        out.push_str(&format!("    String condition = {};\n", quote(&tr.condition)));
        out.push_str(&format!("    Float blend = {};\n", tr.blend_secs));
        out.push_str("}\n");
    }
    for (ci, clip) in clips.iter().enumerate() {
        for (ki, kf) in clip.keyframes.iter().enumerate() {
            out.push_str(&format!("Void keyframe{}_{}() {{\n", ci + 1, ki + 1));
            out.push_str(&format!("    String targetId = {};\n", quote(&clip.target_id)));
            out.push_str(&format!("    String targetName = {};\n", quote(&clip.target_name)));
            out.push_str(&format!("    Float duration = {};\n", clip.duration));
            out.push_str(&format!("    Bool loop = {};\n", if clip.loop_clip { "true" } else { "false" }));
            out.push_str(&format!("    Float time = {};\n", kf.time));
            out.push_str(&format!("    Vec3 position = Vec3({}, {}, {});\n", kf.position[0], kf.position[1], kf.position[2]));
            out.push_str(&format!("    Vec3 rotation = Vec3({}, {}, {});\n", kf.rotation[0], kf.rotation[1], kf.rotation[2]));
            out.push_str(&format!("    Vec3 scale = Vec3({}, {}, {});\n", kf.scale[0], kf.scale[1], kf.scale[2]));
            out.push_str("}\n");
        }
    }
    crate::session::write_atomic(path, out.as_bytes())
}

pub fn load_animations_file(path: &Path) -> crate::cli::Result<(Vec<AnimClip>, CharacterStateMachine)> {
    let text = std::fs::read_to_string(path)?;
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("// ZENITH_ANIMATIONS_V1") {
        return Err("Unsupported animation file header.".into());
    }
    let unquote = |s: &str| -> Option<String> {
        let s = s.strip_prefix('"')?.strip_suffix('"')?;
        Some(s.replace("\\\"", "\"").replace("\\\\", "\\"))
    };
    let parse_vec3 = |s: &str| -> Option<[f32; 3]> {
        let inner = s.strip_prefix("Vec3(")?.strip_suffix(')')?;
        let mut p = inner.split(',').map(|v| v.trim().parse::<f32>().ok());
        Some([p.next()??, p.next()??, p.next()??])
    };
    let mut sm = CharacterStateMachine { transitions: Vec::new(), ..Default::default() };
    let mut clips: Vec<AnimClip> = Vec::new();
    let mut block_kind = "";
    let mut tr_cur = AnimTransition { from_state: String::new(), to_state: String::new(), condition: String::new(), blend_secs: 0.2 };
    let mut kf_target_id = String::new();
    let mut kf_target_name = String::new();
    let mut kf_duration = 2.0f32;
    let mut kf_loop = true;
    let mut kf_cur = Keyframe { time: 0.0, position: [0., 0., 0.], rotation: [0., 0., 0.], scale: [1., 1., 1.] };

    for raw in lines {
        let t = raw.trim();
        if t.is_empty() || t.starts_with("//") { continue; }
        if block_kind.is_empty() {
            if t.starts_with("Void stateMachine") { block_kind = "sm"; }
            else if t.starts_with("Void transition") {
                block_kind = "tr";
                tr_cur = AnimTransition { from_state: String::new(), to_state: String::new(), condition: String::new(), blend_secs: 0.2 };
            } else if t.starts_with("Void keyframe") {
                block_kind = "kf";
                kf_target_id.clear();
                kf_target_name.clear();
                kf_duration = 2.0;
                kf_loop = true;
                kf_cur = Keyframe { time: 0.0, position: [0., 0., 0.], rotation: [0., 0., 0.], scale: [1., 1., 1.] };
            }
            continue;
        }
        if t == "}" {
            if block_kind == "tr" {
                sm.transitions.push(tr_cur.clone());
            } else if block_kind == "kf" && !kf_target_id.is_empty() {
                if let Some(clip) = clips.iter_mut().find(|c| c.target_id == kf_target_id) {
                    clip.keyframes.push(kf_cur.clone());
                } else {
                    clips.push(AnimClip {
                        target_id: kf_target_id.clone(),
                        target_name: kf_target_name.clone(),
                        duration: kf_duration,
                        loop_clip: kf_loop,
                        keyframes: vec![kf_cur.clone()],
                    });
                }
            }
            block_kind = "";
            continue;
        }
        let Some(stmt) = t.strip_suffix(';') else { continue; };
        let Some((lhs, rhs)) = stmt.split_once('=') else { continue; };
        let field = lhs.split_whitespace().nth(1).unwrap_or("");
        let rhs = rhs.trim();
        match (block_kind, field) {
            ("sm", "idleClip") => if let Some(v) = unquote(rhs) { sm.idle_clip = v; },
            ("sm", "walkClip") => if let Some(v) = unquote(rhs) { sm.walk_clip = v; },
            ("sm", "runClip") => if let Some(v) = unquote(rhs) { sm.run_clip = v; },
            ("sm", "walkThreshold") => if let Ok(v) = rhs.parse() { sm.walk_threshold = v; },
            ("sm", "runThreshold") => if let Ok(v) = rhs.parse() { sm.run_threshold = v; },
            ("tr", "from") => if let Some(v) = unquote(rhs) { tr_cur.from_state = v; },
            ("tr", "to") => if let Some(v) = unquote(rhs) { tr_cur.to_state = v; },
            ("tr", "condition") => if let Some(v) = unquote(rhs) { tr_cur.condition = v; },
            ("tr", "blend") => if let Ok(v) = rhs.parse() { tr_cur.blend_secs = v; },
            ("kf", "targetId") => if let Some(v) = unquote(rhs) { kf_target_id = v; },
            ("kf", "targetName") => if let Some(v) = unquote(rhs) { kf_target_name = v; },
            ("kf", "duration") => if let Ok(v) = rhs.parse() { kf_duration = v; },
            ("kf", "loop") => kf_loop = rhs == "true",
            ("kf", "time") => if let Ok(v) = rhs.parse() { kf_cur.time = v; },
            ("kf", "position") => if let Some(v) = parse_vec3(rhs) { kf_cur.position = v; },
            ("kf", "rotation") => if let Some(v) = parse_vec3(rhs) { kf_cur.rotation = v; },
            ("kf", "scale") => if let Some(v) = parse_vec3(rhs) { kf_cur.scale = v; },
            _ => {}
        }
    }
    for c in &mut clips {
        c.keyframes.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));
    }
    Ok((clips, sm))
}

unsafe extern "system" fn timeline_proc(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match message {
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            let mx = (l & 0xffff) as i16 as f32;
            let [left, width] = ANIM_RECT.with(|a| a.get());
            let dur = ANIM_DURATION.with(|d| d.get()).max(0.1);
            let t = ((mx - left) / width.max(1.0)).clamp(0.0, 1.0) * dur;
            PostMessageW(GetParent(hwnd), TIMELINE_MESSAGE, (t * 1000.0) as usize, 0);
            return 0;
        }
        WM_MOUSEMOVE if GetCapture() == hwnd => {
            let mx = (l & 0xffff) as i16 as f32;
            let [left, width] = ANIM_RECT.with(|a| a.get());
            let dur = ANIM_DURATION.with(|d| d.get()).max(0.1);
            let t = ((mx - left) / width.max(1.0)).clamp(0.0, 1.0) * dur;
            PostMessageW(GetParent(hwnd), TIMELINE_MESSAGE, (t * 1000.0) as usize, 0);
            return 0;
        }
        WM_LBUTTONUP if GetCapture() == hwnd => {
            ReleaseCapture();
            return 0;
        }
        _ => {}
    }
    DefSubclassProc(hwnd, message, w, l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyframes_door_and_evaluates_character_transitions() {
        let dir = std::env::temp_dir().join(format!("zenith_anim_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(ANIM_FILE);

        let mut clip = AnimClip {
            target_id: "door_1".into(),
            target_name: "Door".into(),
            duration: 2.0,
            loop_clip: false,
            keyframes: vec![
                Keyframe { time: 0.0, position: [0., 0., 0.], rotation: [0., 0., 0.], scale: [1., 1., 1.] },
                Keyframe { time: 1.5, position: [0., 0., 0.], rotation: [0., 90., 0.], scale: [1., 1., 1.] },
            ],
        };
        let mid = clip.sample(0.75).unwrap();
        assert!((mid.rotation[1] - 45.0).abs() < 0.01);

        let sm = CharacterStateMachine::default();
        assert_eq!(sm.evaluate_state("idle", 0.0).0, "idle");
        let (s1, tr1) = sm.evaluate_state("idle", 2.0);
        assert_eq!(s1, "walk");
        assert_eq!(tr1.unwrap().condition, "speed > 0.1");
        let (s2, tr2) = sm.evaluate_state("walk", 5.0);
        assert_eq!(s2, "run");
        assert_eq!(tr2.unwrap().condition, "speed > 3.5");
        let (s3, _) = sm.evaluate_state("run", 2.0);
        assert_eq!(s3, "walk");

        save_animations_file(&file, &[clip.clone()], &sm).unwrap();
        let (loaded_clips, loaded_sm) = load_animations_file(&file).unwrap();
        assert_eq!(loaded_clips.len(), 1);
        assert_eq!(loaded_clips[0].keyframes.len(), 2);
        assert_eq!(loaded_sm.transitions.len(), 4);
        clip.keyframes.clear();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
