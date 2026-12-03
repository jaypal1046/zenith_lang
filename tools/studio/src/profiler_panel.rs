use crate::theme::{accent, accent_soft, edge, ids, ink, muted, panel};
use crate::win32::{control, fill_rect, read_text, set_text, wide};
use std::ptr::null;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, EM_SETMARGINS};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct FrameSample {
    pub total_ms: f32,
    pub update_ms: f32,
    pub physics_ms: f32,
    pub render_ms: f32,
    pub ui_ms: f32,
    pub entities: usize,
    pub colliders: usize,
}

impl FrameSample {
    pub fn hotspot(&self) -> (&'static str, f32) {
        let phases = [
            ("Scripts / Update", self.update_ms),
            ("Physics / Colliders", self.physics_ms),
            ("Scene Render", self.render_ms),
            ("UI / Overlay", self.ui_ms),
        ];
        phases
            .into_iter()
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap_or(("Scripts / Update", 0.0))
    }

    pub fn fps(&self) -> f32 {
        if self.total_ms > 0.001 {
            1000.0 / self.total_ms
        } else {
            0.0
        }
    }

    pub fn from_tsv(text: &str) -> Option<Self> {
        let mut p = text.trim().split('\t');
        Some(Self {
            total_ms: p.next()?.parse().ok()?,
            update_ms: p.next()?.parse().ok()?,
            physics_ms: p.next()?.parse().ok()?,
            render_ms: p.next()?.parse().ok()?,
            ui_ms: p.next()?.parse().ok()?,
            entities: p.next()?.parse().ok()?,
            colliders: p.next()?.parse().ok()?,
        })
    }
}

thread_local! {
    static PROFILER_SAMPLE: std::cell::RefCell<FrameSample> = std::cell::RefCell::new(FrameSample {
        total_ms: 4.2,
        update_ms: 1.1,
        physics_ms: 0.9,
        render_ms: 1.8,
        ui_ms: 0.4,
        entities: 0,
        colliders: 0,
    });
}

pub struct ProfilerPanel {
    header: HWND,
    colliders_btn: HWND,
    sample_btn: HWND,
    reset_btn: HWND,
    bars: HWND,
    details: HWND,
    pub samples: Vec<FrameSample>,
    show_colliders: bool,
}

impl ProfilerPanel {
    pub unsafe fn new(window: HWND, font: HFONT) -> Self {
        let header = control(window, "STATIC", "Debug Views & Frame Profiler", 0x4000, 0);
        let colliders_btn = control(window, "BUTTON", "Colliders: Off", WS_TABSTOP | BS_OWNERDRAW as u32, ids::PROFILER_COLLIDERS);
        let sample_btn = control(window, "BUTTON", "Sample Frame", WS_TABSTOP | BS_OWNERDRAW as u32, ids::PROFILER_SAMPLE);
        let reset_btn = control(window, "BUTTON", "Reset", WS_TABSTOP | BS_OWNERDRAW as u32, ids::PROFILER_RESET);
        let bars = control(window, "STATIC", "", 0x000d /* SS_OWNERDRAW */, ids::PROFILER_BARS);
        let details = control(
            window,
            "EDIT",
            "",
            ES_MULTILINE as u32 | ES_READONLY as u32 | ES_AUTOVSCROLL as u32 | WS_VSCROLL,
            0,
        );
        SendMessageW(details, EM_SETMARGINS, 3, 6 | (6 << 16));

        let obj = Self {
            header,
            colliders_btn,
            sample_btn,
            reset_btn,
            bars,
            details,
            samples: Vec::new(),
            show_colliders: false,
        };
        for c in obj.controls() {
            SendMessageW(c, WM_SETFONT, font as usize, 0);
        }
        obj.sync_ui();
        obj
    }

    pub fn controls(&self) -> impl Iterator<Item = HWND> + '_ {
        [
            self.header,
            self.colliders_btn,
            self.sample_btn,
            self.reset_btn,
            self.bars,
            self.details,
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
        let y = r.top + 6;
        move_ctl(self.header, r.left + 8, y + 3, 210, 20);
        move_ctl(self.colliders_btn, r.left + 224, y, 106, 23);
        move_ctl(self.sample_btn, r.left + 334, y, 104, 23);
        move_ctl(self.reset_btn, r.left + 442, y, 66, 23);

        let body_y = y + 30;
        let body_h = (r.bottom - body_y - 6).max(32);
        let bars_w = ((r.right - r.left) * 52 / 100).clamp(220, 520);
        move_ctl(self.bars, r.left + 8, body_y, bars_w, body_h);
        move_ctl(self.details, r.left + 16 + bars_w, body_y, (r.right - r.left - bars_w - 24).max(80), body_h);
    }

    pub fn record_sample(&mut self, sample: FrameSample) {
        if self.samples.len() >= 120 {
            self.samples.remove(0);
        }
        self.samples.push(sample);
        self.sync_ui();
    }

    pub fn latest(&self) -> FrameSample {
        self.samples.last().cloned().unwrap_or(FrameSample {
            total_ms: 4.2,
            update_ms: 1.1,
            physics_ms: 0.9,
            render_ms: 1.8,
            ui_ms: 0.4,
            entities: 0,
            colliders: 0,
        })
    }

    pub fn reset(&mut self) {
        self.samples.clear();
        self.sync_ui();
    }

    pub fn set_colliders_visible(&mut self, visible: bool) {
        if self.show_colliders == visible {
            return;
        }
        self.show_colliders = visible;
        set_text(self.colliders_btn, if visible { "Colliders: On" } else { "Colliders: Off" });
        self.sync_ui();
    }

    pub fn sync_ui(&self) {
        let cur = self.latest();
        PROFILER_SAMPLE.with(|s| *s.borrow_mut() = cur.clone());
        unsafe { InvalidateRect(self.bars, null(), 0); }
        let (hotspot, hotspot_ms) = cur.hotspot();
        let text = format!(
            "Frame: {:.2} ms ({:.0} FPS)  |  Samples: {}\r\nHotspot: {} ({:.2} ms)\r\nLive Entities: {}  |  Colliders ({}): {}\r\nBreakdown: Update {:.2}ms · Physics {:.2}ms · Render {:.2}ms · UI {:.2}ms",
            cur.total_ms,
            cur.fps(),
            self.samples.len(),
            hotspot,
            hotspot_ms,
            cur.entities,
            if self.show_colliders { "shown" } else { "hidden" },
            cur.colliders,
            cur.update_ms,
            cur.physics_ms,
            cur.render_ms,
            cur.ui_ms,
        );
        if read_text(self.details) != text {
            set_text(self.details, text);
        }
    }

    pub unsafe fn draw_bars(&self, item: &DRAWITEMSTRUCT, small_font: HFONT) {
        let r = item.rcItem;
        fill_rect(item.hDC, &r, panel());
        let border = CreatePen(PS_SOLID as i32, 1, edge());
        let old_pen = SelectObject(item.hDC, border);
        let old_brush = SelectObject(item.hDC, GetStockObject(NULL_BRUSH));
        Rectangle(item.hDC, r.left, r.top, r.right, r.bottom);

        let cur = PROFILER_SAMPLE.with(|s| s.borrow().clone());
        let denom = cur.total_ms.max(0.01);
        let phases = [
            ("Scripts / Update", cur.update_ms, 0x5ca4f2),
            ("Physics / Colliders", cur.physics_ms, 0x6cd47e),
            ("Scene Render", cur.render_ms, accent()),
            ("UI / Overlay", cur.ui_ms, accent_soft()),
        ];

        SelectObject(item.hDC, small_font);
        SetBkMode(item.hDC, TRANSPARENT as i32);
        let row_h = ((r.bottom - r.top - 12) / 4).max(16);
        let label_w = 128;
        let bar_max = (r.right - r.left - label_w - 64).max(20);
        for (i, (name, ms, color)) in phases.into_iter().enumerate() {
            let y = r.top + 6 + i as i32 * row_h;
            SetTextColor(item.hDC, ink());
            let mut lr = RECT { left: r.left + 8, top: y, right: r.left + label_w, bottom: y + row_h - 2 };
            DrawTextW(item.hDC, wide(name).as_ptr(), -1, &mut lr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

            let bw = ((ms / denom).clamp(0.02, 1.0) * bar_max as f32) as i32;
            let br = RECT { left: r.left + label_w + 4, top: y + 3, right: r.left + label_w + 4 + bw, bottom: y + row_h - 5 };
            fill_rect(item.hDC, &br, color);

            SetTextColor(item.hDC, muted());
            let mut vr = RECT { left: r.left + label_w + bar_max + 8, top: y, right: r.right - 6, bottom: y + row_h - 2 };
            DrawTextW(item.hDC, wide(&format!("{ms:.2} ms")).as_ptr(), -1, &mut vr, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        }

        SelectObject(item.hDC, old_brush);
        SelectObject(item.hDC, old_pen);
        DeleteObject(border);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_frame_samples_and_identifies_bottleneck() {
        let s1 = FrameSample {
            total_ms: 8.0,
            update_ms: 1.5,
            physics_ms: 4.5,
            render_ms: 1.5,
            ui_ms: 0.5,
            entities: 42,
            colliders: 18,
        };
        assert_eq!(s1.hotspot().0, "Physics / Colliders");
        assert!((s1.fps() - 125.0).abs() < 0.1);

        let s2 = FrameSample {
            total_ms: 16.0,
            update_ms: 9.0,
            physics_ms: 2.0,
            render_ms: 4.0,
            ui_ms: 1.0,
            entities: 64,
            colliders: 22,
        };
        assert_eq!(s2.hotspot().0, "Scripts / Update");
        assert!((s2.fps() - 62.5).abs() < 0.1);

        let parsed = FrameSample::from_tsv("22.40\t16.10\t2.10\t3.50\t0.70\t12\t4\n").unwrap();
        assert_eq!(parsed.hotspot().0, "Scripts / Update");
        assert!((parsed.total_ms - 22.40).abs() < 0.01);
        assert_eq!(parsed.entities, 12);
        assert_eq!(parsed.colliders, 4);
    }
}
