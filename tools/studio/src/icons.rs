use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Code,
    Game,
    Rig,
    Split,
    Hierarchy,
    Logs,
    Search,
    Problems,
    Command,
    Play,
    Stop,
    Pause,
    Step,
    Save,
    OpenFolder,
    NewFile,
    NewFolder,
    Refresh,
    Format,
    Check,
    NextError,
    Clear,
    Close,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    More,
    FolderClosed,
    FolderOpen,
    FileZen,
    FileMesh,
    FileImage,
    FileCode,
    FileConfig,
    FileGeneric,
    GitBranch,
}

pub unsafe fn draw_icon(dc: HDC, icon: Icon, cx: i32, cy: i32, size: i32, color: u32) {
    let r = (size / 2).max(4);
    let pen = CreatePen(PS_SOLID as i32, 1, color);
    let brush = CreateSolidBrush(color);
    let null_brush = GetStockObject(NULL_BRUSH);
    let old_pen = SelectObject(dc, pen);
    let old_brush = SelectObject(dc, null_brush);

    let line = |x1: i32, y1: i32, x2: i32, y2: i32| {
        MoveToEx(dc, x1, y1, std::ptr::null_mut());
        LineTo(dc, x2, y2);
    };

    match icon {
        Icon::Code => {
            line(cx - 2, cy - 4, cx - 6, cy);
            line(cx - 6, cy, cx - 2, cy + 4);
            line(cx + 2, cy - 4, cx + 6, cy);
            line(cx + 6, cy, cx + 2, cy + 4);
            line(cx + 1, cy - 4, cx - 1, cy + 5);
        }
        Icon::Game => {
            // Gamepad outline + d-pad + buttons
            RoundRect(dc, cx - 7, cy - 4, cx + 8, cy + 5, 4, 4);
            line(cx - 4, cy - 2, cx - 4, cy + 3);
            line(cx - 6, cy, cx - 1, cy);
            SetPixel(dc, cx + 4, cy - 1, color);
            SetPixel(dc, cx + 3, cy + 1, color);
            SetPixel(dc, cx + 5, cy + 1, color);
        }
        Icon::Rig => {
            // 3D diamond / rig bone nodes
            let pts = [
                POINT { x: cx, y: cy - r },
                POINT { x: cx + r, y: cy },
                POINT { x: cx, y: cy + r },
                POINT { x: cx - r, y: cy },
            ];
            Polygon(dc, pts.as_ptr(), 4);
            line(cx, cy - r, cx, cy + r);
            line(cx - r, cy, cx + r, cy);
        }
        Icon::Split => {
            Rectangle(dc, cx - 6, cy - 5, cx + 7, cy + 6);
            line(cx, cy - 5, cx, cy + 6);
        }
        Icon::Hierarchy => {
            Rectangle(dc, cx - 4, cy - 6, cx + 5, cy - 1);
            line(cx, cy - 1, cx, cy + 2);
            line(cx - 5, cy + 2, cx + 6, cy + 2);
            Rectangle(dc, cx - 7, cy + 2, cx - 2, cy + 7);
            Rectangle(dc, cx + 3, cy + 2, cx + 8, cy + 7);
        }
        Icon::Logs => {
            // Terminal >_
            Rectangle(dc, cx - 7, cy - 5, cx + 7, cy + 6);
            line(cx - 4, cy - 2, cx - 1, cy + 1);
            line(cx - 1, cy + 1, cx - 4, cy + 3);
            line(cx + 1, cy + 3, cx + 5, cy + 3);
        }
        Icon::Search => {
            Ellipse(dc, cx - 5, cy - 5, cx + 3, cy + 3);
            line(cx + 2, cy + 2, cx + 6, cy + 6);
        }
        Icon::Problems => {
            // Warning triangle
            let pts = [
                POINT { x: cx, y: cy - 6 },
                POINT { x: cx + 6, y: cy + 5 },
                POINT { x: cx - 6, y: cy + 5 },
            ];
            Polygon(dc, pts.as_ptr(), 3);
            line(cx, cy - 2, cx, cy + 2);
            SetPixel(dc, cx, cy + 3, color);
        }
        Icon::Command => {
            // Command >_
            line(cx - 4, cy - 4, cx + 1, cy);
            line(cx + 1, cy, cx - 4, cy + 4);
            line(cx + 2, cy + 4, cx + 6, cy + 4);
        }
        Icon::Play => {
            SelectObject(dc, brush);
            let pts = [
                POINT { x: cx - 3, y: cy - 5 },
                POINT { x: cx + 5, y: cy },
                POINT { x: cx - 3, y: cy + 5 },
            ];
            Polygon(dc, pts.as_ptr(), 3);
        }
        Icon::Stop => {
            let rc = RECT {
                left: cx - 4,
                top: cy - 4,
                right: cx + 5,
                bottom: cy + 5,
            };
            FillRect(dc, &rc, brush);
        }
        Icon::Pause => {
            let r1 = RECT {
                left: cx - 4,
                top: cy - 5,
                right: cx - 1,
                bottom: cy + 5,
            };
            let r2 = RECT {
                left: cx + 2,
                top: cy - 5,
                right: cx + 5,
                bottom: cy + 5,
            };
            FillRect(dc, &r1, brush);
            FillRect(dc, &r2, brush);
        }
        Icon::Step => {
            SelectObject(dc, brush);
            let pts = [
                POINT { x: cx - 5, y: cy - 4 },
                POINT { x: cx + 1, y: cy },
                POINT { x: cx - 5, y: cy + 4 },
            ];
            Polygon(dc, pts.as_ptr(), 3);
            let bar = RECT {
                left: cx + 3,
                top: cy - 4,
                right: cx + 5,
                bottom: cy + 5,
            };
            FillRect(dc, &bar, brush);
        }
        Icon::Save => {
            // Floppy / disk outline
            Rectangle(dc, cx - 6, cy - 6, cx + 6, cy + 6);
            Rectangle(dc, cx - 3, cy - 6, cx + 3, cy - 1);
            Rectangle(dc, cx - 3, cy + 1, cx + 4, cy + 6);
        }
        Icon::OpenFolder | Icon::FolderOpen => {
            line(cx - 6, cy - 4, cx - 1, cy - 4);
            line(cx - 1, cy - 4, cx + 1, cy - 2);
            line(cx + 1, cy - 2, cx + 6, cy - 2);
            Rectangle(dc, cx - 6, cy - 2, cx + 7, cy + 5);
        }
        Icon::FolderClosed => {
            SelectObject(dc, brush);
            let tab = RECT {
                left: cx - 6,
                top: cy - 5,
                right: cx,
                bottom: cy - 2,
            };
            FillRect(dc, &tab, brush);
            SelectObject(dc, null_brush);
            Rectangle(dc, cx - 6, cy - 3, cx + 7, cy + 5);
        }
        Icon::NewFile => {
            Rectangle(dc, cx - 5, cy - 6, cx + 5, cy + 6);
            line(cx, cy - 2, cx, cy + 3);
            line(cx - 2, cy, cx + 3, cy);
        }
        Icon::NewFolder => {
            Rectangle(dc, cx - 6, cy - 3, cx + 7, cy + 5);
            line(cx - 6, cy - 5, cx - 1, cy - 5);
            line(cx, cy - 1, cx, cy + 4);
            line(cx - 2, cy + 1, cx + 3, cy + 1);
        }
        Icon::Refresh => {
            Arc(dc, cx - 5, cy - 5, cx + 6, cy + 6, cx + 4, cy - 3, cx + 5, cy + 2);
            line(cx + 2, cy - 5, cx + 5, cy - 2);
            line(cx + 5, cy - 2, cx + 1, cy - 1);
        }
        Icon::Format => {
            line(cx - 6, cy - 4, cx + 6, cy - 4);
            line(cx - 3, cy - 1, cx + 6, cy - 1);
            line(cx - 3, cy + 2, cx + 4, cy + 2);
            line(cx - 6, cy + 5, cx + 6, cy + 5);
        }
        Icon::Check => {
            line(cx - 4, cy, cx - 1, cy + 3);
            line(cx - 1, cy + 3, cx + 5, cy - 3);
        }
        Icon::NextError => {
            Ellipse(dc, cx - 5, cy - 5, cx + 6, cy + 6);
            line(cx, cy - 3, cx, cy + 1);
            SetPixel(dc, cx, cy + 3, color);
        }
        Icon::Clear => {
            Rectangle(dc, cx - 4, cy - 3, cx + 5, cy + 6);
            line(cx - 6, cy - 3, cx + 7, cy - 3);
            line(cx - 2, cy - 5, cx + 3, cy - 5);
        }
        Icon::Close => {
            line(cx - 4, cy - 4, cx + 5, cy + 5);
            line(cx + 4, cy - 4, cx - 4, cy + 5);
        }
        Icon::ChevronLeft => {
            line(cx + 2, cy - 4, cx - 2, cy);
            line(cx - 2, cy, cx + 2, cy + 4);
        }
        Icon::ChevronRight => {
            line(cx - 2, cy - 4, cx + 2, cy);
            line(cx + 2, cy, cx - 2, cy + 4);
        }
        Icon::ChevronDown => {
            line(cx - 4, cy - 2, cx, cy + 2);
            line(cx, cy + 2, cx + 4, cy - 2);
        }
        Icon::More => {
            for dx in [-4, 0, 4] {
                let rc = RECT {
                    left: cx + dx - 1,
                    top: cy - 1,
                    right: cx + dx + 1,
                    bottom: cy + 1,
                };
                FillRect(dc, &rc, brush);
            }
        }
        Icon::FileZen => {
            line(cx - 4, cy - 4, cx + 4, cy - 4);
            line(cx + 4, cy - 4, cx - 4, cy + 4);
            line(cx - 4, cy + 4, cx + 4, cy + 4);
        }
        Icon::FileMesh => {
            let pts = [
                POINT { x: cx, y: cy - 6 },
                POINT { x: cx + 5, y: cy - 2 },
                POINT { x: cx + 5, y: cy + 3 },
                POINT { x: cx, y: cy + 6 },
                POINT { x: cx - 5, y: cy + 3 },
                POINT { x: cx - 5, y: cy - 2 },
            ];
            Polygon(dc, pts.as_ptr(), 6);
            line(cx, cy, cx, cy + 6);
            line(cx, cy, cx + 5, cy - 2);
            line(cx, cy, cx - 5, cy - 2);
        }
        Icon::FileImage => {
            Rectangle(dc, cx - 6, cy - 5, cx + 6, cy + 5);
            line(cx - 4, cy + 3, cx - 1, cy);
            line(cx - 1, cy, cx + 1, cy + 2);
            line(cx + 1, cy + 2, cx + 4, cy - 1);
        }
        Icon::FileCode => {
            line(cx - 2, cy - 4, cx - 5, cy);
            line(cx - 5, cy, cx - 2, cy + 4);
            line(cx + 2, cy - 4, cx + 5, cy);
            line(cx + 5, cy, cx + 2, cy + 4);
        }
        Icon::FileConfig => {
            line(cx - 2, cy - 5, cx - 4, cy - 3);
            line(cx - 4, cy - 3, cx - 4, cy + 3);
            line(cx - 4, cy + 3, cx - 2, cy + 5);
            line(cx + 2, cy - 5, cx + 4, cy - 3);
            line(cx + 4, cy - 3, cx + 4, cy + 3);
            line(cx + 4, cy + 3, cx + 2, cy + 5);
        }
        Icon::FileGeneric => {
            Rectangle(dc, cx - 4, cy - 5, cx + 5, cy + 6);
            line(cx - 2, cy - 1, cx + 3, cy - 1);
            line(cx - 2, cy + 2, cx + 3, cy + 2);
        }
        Icon::GitBranch => {
            Ellipse(dc, cx - 5, cy - 5, cx - 1, cy - 1);
            Ellipse(dc, cx - 5, cy + 2, cx - 1, cy + 6);
            Ellipse(dc, cx + 2, cy - 3, cx + 6, cy + 1);
            line(cx - 3, cy - 1, cx - 3, cy + 2);
            line(cx - 3, cy + 2, cx + 4, cy);
        }
    }

    SelectObject(dc, old_brush);
    SelectObject(dc, old_pen);
    DeleteObject(pen);
    DeleteObject(brush);
}
