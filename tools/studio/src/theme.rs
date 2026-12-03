use crate::git::GitFileState;
use crate::icons::{draw_icon, Icon};
use crate::project::FileRow;
use crate::win32::{draw_round_box, fill_rect, read_text, wide};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::PathBuf;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

// Win32 COLORREF (0x00BBGGRR)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

thread_local! {
    static THEME: std::cell::Cell<Theme> = const { std::cell::Cell::new(Theme::Dark) };
}

pub fn set_theme(theme: Theme) {
    THEME.set(theme);
}

pub fn is_light() -> bool {
    THEME.get() == Theme::Light
}

macro_rules! theme_color {
    ($name:ident, $dark:expr, $light:expr) => {
        pub fn $name() -> u32 {
            if is_light() { $light } else { $dark }
        }
    };
}

theme_color!(bg, 0x231913, 0xfbf7f4);
theme_color!(editor_bg, 0x1f1610, 0xffffff);
theme_color!(gutter_bg, 0x271d15, 0xf6f2ee);
theme_color!(panel, 0x30221a, 0xf4ede8);
theme_color!(surface_alt, 0x3e2e24, 0xefe5dd);
theme_color!(surface_hover, 0x50392b, 0xe9dccc);
theme_color!(surface_pressed, 0x604637, 0xe1cdb8);
theme_color!(edge, 0x423328, 0xd8c9bd);
theme_color!(edge_bright, 0x5c4737, 0xbba893);
theme_color!(ink, 0xf5ece3, 0x39271d);
theme_color!(muted, 0xb6a594, 0x755f4d);
theme_color!(accent, 0xffdc9b, 0x824c17);
theme_color!(accent_pressed, 0xe9bc63, 0x603410);
theme_color!(accent_hover, 0xffe7b8, 0x784411);
theme_color!(accent_soft, 0x4a3825, 0xfde8d7);
theme_color!(danger, 0x7068ef, 0x27279b);
theme_color!(danger_bg, 0x38283e, 0xe4e4ff);
theme_color!(warning, 0x78c8f2, 0x0a5283);

pub const HEADER: i32 = 50;
pub const TAB_HEIGHT: i32 = 34;
pub const FIND_BAR_HEIGHT: i32 = 32;
pub const RAIL: i32 = 58;
pub const STATUS_HEIGHT: i32 = 28;
pub const GUTTER_WIDTH: i32 = 50;
pub const TAB_SLOTS: usize = 7;

pub mod ids {
    pub const RUN: usize = 101;
    pub const SAVE: usize = 102;
    pub const STOP: usize = 103;
    pub const PAUSE: usize = 104;
    pub const STEP: usize = 105;
    pub const TEST: usize = 106;
    pub const OPEN_RIG: usize = 107;
    pub const FILES: usize = 110;
    pub const EDITOR: usize = 111;
    pub const OUTPUT: usize = 112;
    pub const RIG: usize = 114;
    pub const STATUS: usize = 115;
    pub const SOURCE_LOCATION: usize = 116;
    pub const SHOW_GENERATED: usize = 117;
    pub const SEARCH: usize = 118;
    pub const CODE_VIEW: usize = 119;
    pub const RIG_VIEW: usize = 121;
    pub const SPLIT_VIEW: usize = 122;
    pub const TOGGLE_OUTPUT: usize = 123;
    pub const CLOSE_TAB: usize = 124;
    pub const MORE_TABS: usize = 125;
    pub const BRAND: usize = 126;
    pub const UI_VIEW: usize = 127;
    pub const GUTTER: usize = 130;
    pub const NEW_FILE: usize = 131;
    pub const NEW_FOLDER: usize = 132;
    pub const REFRESH_FILES: usize = 133;
    pub const FORMAT_CODE: usize = 134;
    pub const CLEAR_OUTPUT: usize = 135;
    pub const NEXT_ERROR: usize = 136;
    pub const FIND_INPUT: usize = 137;
    pub const FIND_NEXT: usize = 138;
    pub const FIND_PREV: usize = 139;
    pub const FIND_CLOSE: usize = 140;
    pub const FIND_STATUS: usize = 141;
    pub const OPEN_PROJECT: usize = 142;
    pub const LANG_BADGE: usize = 143;
    pub const REPLACE_INPUT: usize = 144;
    pub const REPLACE_ONE: usize = 145;
    pub const REPLACE_ALL: usize = 146;
    pub const CMD_PALETTE: usize = 147;
    pub const SEARCH_FILES: usize = 148;
    pub const GOTO_SYMBOL: usize = 149;
    pub const GOTO_DEF: usize = 150;
    pub const COMPLETE: usize = 151;
    pub const HOVER_INFO: usize = 152;
    pub const GOTO_LINE: usize = 153;
    pub const SAVE_ALL: usize = 154;
    pub const PROBLEMS: usize = 155;
    pub const OPEN_RECENT: usize = 156;
    pub const JUMP_BRACKET: usize = 157;
    pub const EXPLORER_NEW_FILE: usize = 158;
    pub const EXPLORER_NEW_FOLDER: usize = 159;
    pub const BOTTOM_OUTPUT: usize = 160;
    pub const BOTTOM_TERMINAL: usize = 161;
    pub const TERMINAL_OUT: usize = 162;
    pub const TERMINAL_IN: usize = 163;
    pub const GIT_BRANCH: usize = 164;
    pub const QUICK_OPEN: usize = 165;
    pub const BOTTOM_PROBLEMS: usize = 166;
    pub const PROBLEMS_LIST: usize = 167;
    pub const ERRORS_BADGE: usize = 168;
    pub const CLEAR_TERM: usize = 169;
    pub const RESTART_TERM: usize = 170;
    pub const WORD_WRAP: usize = 171;
    pub const EXPLORER_COLLAPSE: usize = 172;
    pub const BUILD_PROJECT: usize = 173;
    pub const EXPLORER_VIEW: usize = 174;
    pub const SCENE_VIEW: usize = 175;
    pub const SCENE_TITLE: usize = 176;
    pub const SCENE_SUMMARY: usize = 177;
    pub const SCENE_FILTER: usize = 178;
    pub const SCENE_LIST: usize = 179;
    pub const SCENE_INSPECTOR: usize = 180;
    pub const SCENE_DETAILS: usize = 181;
    pub const OPEN_FILE: usize = 182;
    pub const RELOAD_FILE: usize = 183;
    pub const EXIT: usize = 184;
    pub const UNDO: usize = 185;
    pub const REDO: usize = 186;
    pub const SELECT_ALL: usize = 187;
    pub const SHOW_REPLACE: usize = 188;
    pub const FOLD_BLOCK: usize = 189;
    pub const UNFOLD_BLOCK: usize = 190;
    pub const FOLD_ALL: usize = 191;
    pub const UNFOLD_ALL: usize = 192;
    pub const SET_ACTIVE_ENTRY: usize = 193;
    pub const THEME_DARK: usize = 194;
    pub const THEME_LIGHT: usize = 195;
    pub const LINE_NUMBERS: usize = 196;
    pub const ZOOM_IN: usize = 197;
    pub const ZOOM_OUT: usize = 198;
    pub const ZOOM_RESET: usize = 199;
    pub const TAB_START: usize = 200;
    pub const SAVE_AS: usize = 210;
    pub const NEW_PROJECT: usize = 211;
    pub const RUN_CONFIGURATION: usize = 212;
    pub const COMPARE_DISK: usize = 213;
    pub const PRIMARY_RUN: usize = 214;
    pub const RUN_DROPDOWN: usize = 215;
    pub const RESTART: usize = 216;
    pub const BUILD_ERROR: usize = 217;
    pub const TARGET_DESKTOP: usize = 218;
    pub const TARGET_WEB: usize = 219;
    pub const SCENE_POSITION: usize = 220;
    pub const SCENE_LIGHT: usize = 221;
    pub const SCENE_APPLY: usize = 222;
    pub const SCENE_REVERT: usize = 223;
    pub const SCENE_VIEWPORT: usize = 224;
    pub const BOTTOM_ASSETS: usize = 225;
    pub const SCENE_VIEWPORT_CAPTION: usize = 226;
    pub const SCENE_ROTATION: usize = 227;
    pub const SCENE_SCALE: usize = 228;
    pub const SCENE_LIGHT_DIRECTION: usize = 229;
    pub const SCENE_FRAME: usize = 230;
    pub const SCENE_FIT: usize = 231;
    pub const SCENE_HIDE: usize = 232;
    pub const SCENE_SHOW: usize = 233;
    pub const SCENE_LIGHTING: usize = 234;
    pub const SCENE_LIGHT_SETTINGS: usize = 235;
    pub const SCENE_MOVE_TOOL: usize = 236;
    pub const SCENE_ROTATE_TOOL: usize = 237;
    pub const SCENE_SCALE_TOOL: usize = 238;
    pub const SCENE_ADD_ENTITY: usize = 239;
    pub const SCENE_CHANGE_PARENT: usize = 240;
    pub const SCENE_UNDO: usize = 241;
    pub const SCENE_REDO: usize = 242;
    pub const SCENE_CAMERA_VIEW: usize = 243;
    pub const SCENE_SOURCE: usize = 244;
    pub const SCENE_RENAME_ENTITY: usize = 245;
    pub const SCENE_DUPLICATE_ENTITY: usize = 246;
    pub const SCENE_DELETE_ENTITY: usize = 247;
    pub const SCENE_SAVE_BRANCH: usize = 248;
    pub const SCENE_PLACE_SCENE: usize = 249;
    pub const SCENE_TAB_START: usize = 250;
    pub const SCENE_TAB_SLOTS: usize = 6;
    pub const SCENE_OPEN_LEVEL: usize = 258;
    pub const SCENE_CLOSE_TAB: usize = 259;
    pub const SCENE_ADD_COLLIDER: usize = 260;
    pub const SCENE_PLAYER_CAMERA: usize = 261;
    pub const SCENE_NAVIGATE_TOOL: usize = 262;
    pub const SCENE_2D_MODE: usize = 263;
    pub const SCENE_CAMERA_SETTINGS: usize = 264;
    pub const SCENE_VIEWPORT_2: usize = 265;
    pub const SCENE_VIEWPORT_3: usize = 266;
    pub const SCENE_VIEWPORT_4: usize = 267;
    pub const SCENE_VIEW_LAYOUT: usize = 268;
    pub const SCENE_TRANSFORM_TOOL: usize = 269;
    pub const SCENE_RECT_TOOL: usize = 270;
    pub const SCENE_PIVOT_MODE: usize = 271;
    pub const SCENE_SPACE_MODE: usize = 272;
    pub const SCENE_SNAP_MODE: usize = 273;
    pub const SCENE_GRID_SETTINGS: usize = 274;
    pub const SCENE_PICK_LOCK: usize = 275;
    pub const SCENE_ISOLATE: usize = 276;
    pub const SCENE_RESTORE_VIS: usize = 277;
    pub const SCENE_DRAW_MODE: usize = 279;
    pub const SCENE_GIZMOS: usize = 280;
    pub const SCENE_EFFECTS: usize = 281;
    pub const SCENE_OVERLAYS: usize = 282;
    pub const SCENE_GAME_VIEW: usize = 283;
    pub const SCENE_MORE_TOOLS: usize = 284;

    pub const UI_TITLE: usize = 650;
    pub const UI_SUMMARY: usize = 651;
    pub const UI_LIST: usize = 652;
    pub const UI_CANVAS: usize = 653;
    pub const UI_CAPTION: usize = 654;
    pub const UI_INSPECTOR: usize = 655;
    pub const UI_ADD_PANEL: usize = 656;
    pub const UI_ADD_LABEL: usize = 657;
    pub const UI_ADD_BUTTON: usize = 658;
    pub const UI_ADD_IMAGE: usize = 659;
    pub const UI_DUPLICATE: usize = 660;
    pub const UI_DELETE: usize = 661;
    pub const UI_UNDO: usize = 662;
    pub const UI_REDO: usize = 663;
    pub const UI_TOGGLE_VISIBLE: usize = 664;
    pub const UI_APPLY_FIELD: usize = 665;
    pub const UI_SAVE: usize = 666;
    pub const UI_SOURCE: usize = 667;
    pub const UI_SCREEN_PRESET: usize = 668;
    pub const UI_ANCHOR: usize = 669;
    pub const UI_FIELD_START: usize = 670;
    pub const UI_LAYOUT_MODE: usize = 680;
    pub const UI_PARENT: usize = 681;
    pub const UI_CONNECT_CLICK: usize = 682;

    pub const BOTTOM_ANIM: usize = 750;
    pub const ANIM_TIMELINE: usize = 751;
    pub const ANIM_ADD_KEY: usize = 752;
    pub const ANIM_DEL_KEY: usize = 753;
    pub const ANIM_PLAY: usize = 754;
    pub const ANIM_TEST_SPEED: usize = 755;
    pub const ANIM_ADD_TRANSITION: usize = 756;
    pub const ANIM_SAVE: usize = 757;
    pub const ANIM_SOURCE: usize = 758;

    pub const BOTTOM_INPUT: usize = 770;
    pub const INPUT_LIST: usize = 771;
    pub const INPUT_ADD: usize = 772;
    pub const INPUT_DELETE: usize = 773;
    pub const INPUT_APPLY: usize = 774;
    pub const INPUT_SAVE: usize = 775;
    pub const INPUT_SOURCE: usize = 776;
    pub const INPUT_FIELD_START: usize = 780;

    pub const BOTTOM_PROFILER: usize = 790;
    pub const PROFILER_COLLIDERS: usize = 791;
    pub const PROFILER_SAMPLE: usize = 792;
    pub const PROFILER_RESET: usize = 793;
    pub const PROFILER_BARS: usize = 794;
    pub const EXPORT_PRESET: usize = 795;
    pub const COPY_OUTPUT: usize = 796;
    pub const COPY_PROBLEMS: usize = 797;
    pub const COPY_TERM: usize = 798;

    pub const CTX_OPEN: usize = 300;
    pub const CTX_NEW_FILE: usize = 301;
    pub const CTX_NEW_FOLDER: usize = 302;
    pub const CTX_RENAME: usize = 303;
    pub const CTX_DELETE: usize = 304;
    pub const CTX_SET_ENTRY: usize = 305;
    pub const CTX_REFRESH: usize = 306;
    pub const CTX_REVEAL: usize = 307;
    pub const CTX_COPY_PATH: usize = 308;
    pub const CTX_COPY_REL: usize = 309;
    pub const CTX_COLLAPSE_ALL: usize = 310;

    pub const TAB_CTX_CLOSE: usize = 320;
    pub const TAB_CTX_CLOSE_OTHERS: usize = 321;
    pub const TAB_CTX_SAVE: usize = 322;
    pub const TAB_CTX_RELOAD: usize = 323;
    pub const TAB_CTX_REVEAL: usize = 324;

    pub const ED_CTX_DEF: usize = 330;
    pub const ED_CTX_COMMENT: usize = 331;
    pub const ED_CTX_FORMAT: usize = 332;
    pub const ED_CTX_FIND: usize = 333;
    pub const ED_CTX_WRAP: usize = 334;
    pub const ED_CTX_PALETTE: usize = 335;
    pub const ED_CTX_CUT: usize = 336;
    pub const ED_CTX_COPY: usize = 337;
    pub const ED_CTX_PASTE: usize = 338;
}

pub fn is_rail_id(id: usize) -> bool {
    matches!(
        id,
        ids::CODE_VIEW
            | ids::EXPLORER_VIEW
            | ids::SCENE_VIEW
            | ids::UI_VIEW
            | ids::RIG_VIEW
            | ids::SPLIT_VIEW
            | ids::TOGGLE_OUTPUT
            | ids::SEARCH_FILES
            | ids::PROBLEMS
            | ids::CMD_PALETTE
    )
}

fn button_icon(id: usize, paused: bool) -> Option<Icon> {
    match id {
        ids::CODE_VIEW => Some(Icon::Code),
        ids::RIG_VIEW => Some(Icon::Rig),
        ids::SPLIT_VIEW => Some(Icon::Split),
        ids::EXPLORER_VIEW => Some(Icon::FolderOpen),
        ids::SCENE_VIEW => Some(Icon::Hierarchy),
        ids::UI_VIEW => Some(Icon::Split),
        ids::TOGGLE_OUTPUT | ids::BOTTOM_TERMINAL => Some(Icon::Logs),
        ids::BOTTOM_OUTPUT => Some(Icon::Command),
        ids::BOTTOM_PROBLEMS => Some(Icon::Problems),
        ids::SEARCH_FILES => Some(Icon::Search),
        ids::PROBLEMS => Some(Icon::Problems),
        ids::CMD_PALETTE => Some(Icon::Command),
        ids::RUN | ids::PRIMARY_RUN => Some(Icon::Play),
        ids::RUN_DROPDOWN => Some(Icon::ChevronDown),
        ids::STOP => Some(Icon::Stop),
        ids::PAUSE => Some(if paused { Icon::Play } else { Icon::Pause }),
        ids::STEP => Some(Icon::Step),
        ids::SAVE => Some(Icon::Save),
        ids::OPEN_PROJECT => Some(Icon::OpenFolder),
        ids::OPEN_RIG => Some(Icon::Rig),
        ids::NEW_FILE | ids::EXPLORER_NEW_FILE => Some(Icon::NewFile),
        ids::NEW_FOLDER | ids::EXPLORER_NEW_FOLDER => Some(Icon::NewFolder),
        ids::REFRESH_FILES | ids::RESTART_TERM => Some(Icon::Refresh),
        ids::EXPLORER_COLLAPSE => Some(Icon::ChevronDown),
        ids::FORMAT_CODE => Some(Icon::Format),
        ids::BUILD_PROJECT => Some(Icon::Code),
        ids::TEST => Some(Icon::Check),
        ids::NEXT_ERROR => Some(Icon::NextError),
        ids::CLEAR_OUTPUT | ids::CLEAR_TERM => Some(Icon::Clear),
        ids::FIND_CLOSE | ids::CLOSE_TAB => Some(Icon::Close),
        ids::FIND_PREV => Some(Icon::ChevronLeft),
        ids::FIND_NEXT => Some(Icon::ChevronRight),
        ids::MORE_TABS => Some(Icon::More),
        _ => None,
    }
}

fn icon_only_button(id: usize) -> bool {
    matches!(
        id,
        ids::EXPLORER_NEW_FILE
            | ids::EXPLORER_NEW_FOLDER
            | ids::REFRESH_FILES
            | ids::EXPLORER_COLLAPSE
            | ids::FIND_CLOSE
            | ids::MORE_TABS
            | ids::CLOSE_TAB
    )
}

pub unsafe fn draw_button(
    item: &DRAWITEMSTRUCT,
    font: HFONT,
    small_font: HFONT,
    active: bool,
    hovered: bool,
    is_entry_highlight: bool,
    paused: bool,
) {
    let id = item.CtlID as usize;
    let primary = matches!(id, ids::RUN | ids::PRIMARY_RUN) && !is_entry_highlight;
    let danger_btn = matches!(id, ids::STOP | ids::PRIMARY_RUN) && is_entry_highlight;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let tab = (ids::TAB_START..ids::TAB_START + TAB_SLOTS).contains(&id)
        || (ids::SCENE_TAB_START..ids::SCENE_TAB_START + ids::SCENE_TAB_SLOTS).contains(&id);
    let rail = is_rail_id(id);

    // Clear cell background to surrounding surface first so rounded corners blend cleanly
    let parent_bg = if rail { bg() } else { panel() };
    fill_rect(item.hDC, &item.rcItem, parent_bg);

    if rail {
        let fill = if pressed {
            surface_pressed()
        } else if active {
            accent_soft()
        } else if hovered {
            surface_alt()
        } else {
            bg()
        };
        let border = if active {
            accent_soft()
        } else if hovered {
            edge_bright()
        } else {
            bg()
        };
        let mut pill = item.rcItem;
        InflateRect(&mut pill, -2, -1);
        draw_round_box(item.hDC, &pill, fill, border, 10);
        if active {
            let indicator = RECT {
                left: pill.left,
                top: pill.top + 8,
                right: pill.left + 3,
                bottom: pill.bottom - 8,
            };
            fill_rect(item.hDC, &indicator, accent());
        }
        let fg = if active {
            accent()
        } else if hovered {
            ink()
        } else {
            muted()
        };
        let cx = (pill.left + pill.right) / 2;
        let cy = pill.top + 15;
        if let Some(icon) = button_icon(id, paused) {
            draw_icon(item.hDC, icon, cx, cy, 14, fg);
        }
        let prev_font = SelectObject(item.hDC, small_font);
        SetTextColor(item.hDC, fg);
        SetBkMode(item.hDC, TRANSPARENT as i32);
        let label = wide(read_text(item.hwndItem));
        let mut text_rect = RECT {
            left: pill.left + 2,
            top: pill.top + 24,
            right: pill.right - 2,
            bottom: pill.bottom - 3,
        };
        DrawTextW(
            item.hDC,
            label.as_ptr(),
            -1,
            &mut text_rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(item.hDC, prev_font);
        return;
    }

    if tab {
        let fill = if pressed {
            surface_pressed()
        } else if active {
            editor_bg()
        } else if hovered {
            surface_alt()
        } else {
            panel()
        };
        fill_rect(item.hDC, &item.rcItem, fill);
        if active {
            let indicator = RECT {
                left: item.rcItem.left,
                top: item.rcItem.top,
                right: item.rcItem.right,
                bottom: item.rcItem.top + 2,
            };
            fill_rect(item.hDC, &indicator, accent());
        } else {
            let sep = RECT {
                left: item.rcItem.right - 1,
                top: item.rcItem.top + 6,
                right: item.rcItem.right,
                bottom: item.rcItem.bottom - 6,
            };
            fill_rect(item.hDC, &sep, edge());
        }
        let label_str = read_text(item.hwndItem);
        let dirty = label_str.starts_with("* ");
        let dot_color = if dirty {
            warning()
        } else if active {
            accent()
        } else {
            muted()
        };
        let cy = (item.rcItem.top + item.rcItem.bottom) / 2;
        let dot_rect = RECT {
            left: item.rcItem.left + 10,
            top: cy - 3,
            right: item.rcItem.left + 16,
            bottom: cy + 3,
        };
        draw_round_box(item.hDC, &dot_rect, dot_color, dot_color, 6);

        let prev_font = SelectObject(item.hDC, font);
        SetTextColor(item.hDC, if active { ink() } else { muted() });
        SetBkMode(item.hDC, TRANSPARENT as i32);
        let mut area = item.rcItem;
        area.left += 22;
        area.right -= 24;
        DrawTextW(
            item.hDC,
            wide(label_str).as_ptr(),
            -1,
            &mut area,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        if active || hovered {
            let close_color = if hovered { ink() } else { muted() };
            draw_icon(item.hDC, Icon::Close, item.rcItem.right - 13, cy, 8, close_color);
        }
        SelectObject(item.hDC, prev_font);
        return;
    }

    let fill = match (primary, danger_btn, pressed, active, hovered) {
        (true, _, true, _, _) => accent_pressed(),
        (true, _, false, _, true) => accent_hover(),
        (true, _, false, _, false) => accent(),
        (false, true, true, _, _) => surface_pressed(),
        (false, true, false, _, true) => 0x46304e,
        (false, true, false, _, false) => danger_bg(),
        (false, false, true, _, _) => surface_pressed(),
        (false, false, false, true, _) => accent_soft(),
        (false, false, false, false, true) => surface_hover(),
        (false, false, false, false, false) => surface_alt(),
    };
    let border = if primary {
        accent()
    } else if danger_btn {
        danger()
    } else if active {
        accent()
    } else if hovered {
        edge_bright()
    } else {
        edge()
    };
    draw_round_box(item.hDC, &item.rcItem, fill, border, 5);

    let fg = if primary {
        bg()
    } else if danger_btn {
        danger()
    } else if active {
        accent()
    } else {
        ink()
    };

    let icon = if danger_btn { Some(Icon::Stop) } else { button_icon(id, paused) };
    let label_str = read_text(item.hwndItem);
    let only_icon = icon_only_button(id);

    if let Some(ic) = icon {
        if only_icon {
            let cx = (item.rcItem.left + item.rcItem.right) / 2;
            let cy = (item.rcItem.top + item.rcItem.bottom) / 2;
            draw_icon(item.hDC, ic, cx, cy, 12, fg);
        } else {
            let icon_x = item.rcItem.left + 12;
            let icon_y = (item.rcItem.top + item.rcItem.bottom) / 2;
            draw_icon(item.hDC, ic, icon_x, icon_y, 11, fg);
        }
    }

    if !only_icon {
        let prev_font = SelectObject(item.hDC, font);
        SetTextColor(item.hDC, fg);
        SetBkMode(item.hDC, TRANSPARENT as i32);
        let mut area = item.rcItem;
        if icon.is_some() {
            area.left += 22;
            area.right -= 4;
        }
        DrawTextW(
            item.hDC,
            wide(label_str).as_ptr(),
            -1,
            &mut area,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(item.hDC, prev_font);
    }

    if item.itemState & ODS_FOCUS != 0 {
        let mut focus_area = item.rcItem;
        InflateRect(&mut focus_area, -3, -3);
        DrawFocusRect(item.hDC, &focus_area);
    }
}

pub unsafe fn draw_file(
    item: &DRAWITEMSTRUCT,
    rows: &[FileRow],
    font: HFONT,
    active_entry: &std::path::Path,
    git_files: &HashMap<PathBuf, GitFileState>,
) {
    let selected = item.itemState & ODS_SELECTED != 0;
    fill_rect(
        item.hDC,
        &item.rcItem,
        if selected { surface_hover() } else { bg() },
    );
    if selected {
        let bar = RECT {
            left: item.rcItem.left,
            top: item.rcItem.top + 3,
            right: item.rcItem.left + 3,
            bottom: item.rcItem.bottom - 3,
        };
        fill_rect(item.hDC, &bar, accent());
    }
    let Some(row) = rows.get(item.itemID as usize) else {
        return;
    };
    let previous_font = SelectObject(item.hDC, font);
    SetBkMode(item.hDC, TRANSPARENT as i32);
    let mut area = item.rcItem;
    let indent = 10 + row.depth.min(8) as i32 * 14;
    let cy = (area.top + area.bottom) / 2;
    let is_entry = !row.folder && row.path == active_entry;

    if row.folder {
        let chevron = if row.expanded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        draw_icon(item.hDC, chevron, area.left + indent, cy, 10, muted());
        let folder_icon = if row.expanded {
            Icon::FolderOpen
        } else {
            Icon::FolderClosed
        };
        draw_icon(
            item.hDC,
            folder_icon,
            area.left + indent + 15,
            cy,
            12,
            0x80caef,
        );
        area.left += indent + 28;
    } else {
        let (icon, color) = match row.path.extension().and_then(OsStr::to_str) {
            Some("zen") => (Icon::FileZen, accent()),
            Some("obj" | "glb" | "gltf" | "zanim") => (Icon::FileMesh, 0xe9aeba),
            Some("bmp" | "png" | "jpg" | "jpeg" | "webp") => (Icon::FileImage, 0x9fd8eb),
            Some("cpp" | "cc" | "h" | "hpp" | "rs" | "py") => (Icon::FileCode, 0xf2b880),
            Some("json" | "yaml" | "yml" | "toml") => (Icon::FileConfig, 0xd4c4a8),
            _ => (Icon::FileGeneric, muted()),
        };
        draw_icon(item.hDC, icon, area.left + indent + 8, cy, 12, color);
        area.left += indent + 22;
    }

    let git_state = if !row.folder {
        git_files.get(&row.path).copied()
    } else {
        None
    };
    area.right -= if is_entry || git_state.is_some() { 26 } else { 6 };
    let name_color = if is_entry {
        accent()
    } else {
        match git_state {
            Some(GitFileState::Modified) => warning(),
            Some(GitFileState::Added | GitFileState::Untracked) => accent(),
            Some(GitFileState::Deleted) => danger(),
            None => ink(),
        }
    };
    SetTextColor(item.hDC, name_color);
    if let Some(file_name) = row.path.file_name() {
        DrawTextW(
            item.hDC,
            wide(file_name).as_ptr(),
            -1,
            &mut area,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }
    if is_entry {
        draw_icon(item.hDC, Icon::Play, item.rcItem.right - 13, cy, 10, accent());
    } else if let Some(gs) = git_state {
        let (badge, color) = match gs {
            GitFileState::Modified => ("M", warning()),
            GitFileState::Added => ("A", accent()),
            GitFileState::Untracked => ("U", accent()),
            GitFileState::Deleted => ("D", danger()),
        };
        let mut badge_rc = RECT {
            left: item.rcItem.right - 22,
            top: item.rcItem.top,
            right: item.rcItem.right - 6,
            bottom: item.rcItem.bottom,
        };
        SetTextColor(item.hDC, color);
        DrawTextW(
            item.hDC,
            wide(badge).as_ptr(),
            -1,
            &mut badge_rc,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );
    }
    SelectObject(item.hDC, previous_font);
}

pub unsafe fn paint_gutter(
    hwnd: windows_sys::Win32::Foundation::HWND,
    font: HFONT,
    current_line: i32,
    error_lines: &[i32],
    step: i32,
    line_numbers: bool,
    row_at: impl Fn(i32) -> Option<(i32, Option<bool>)>,
) {
    let mut paint = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut paint);
    let mut rect = RECT::default();
    GetClientRect(hwnd, &mut rect);
    fill_rect(dc, &rect, gutter_bg());
    fill_rect(
        dc,
        &RECT {
            left: rect.right - 1,
            top: 0,
            right: rect.right,
            bottom: rect.bottom,
        },
        edge(),
    );
    let prev_font = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);

    let max_rows = (rect.bottom / step) + 2;
    let top_padding = 2;
    let mut previous = 0;
    for row in 0..max_rows {
        let Some((line_no, fold)) = row_at(row) else { break; };
        if previous == line_no { continue; }
        previous = line_no;
        let y = top_padding + row * step;
        let line_rect = RECT {
            left: 16,
            top: y,
            right: rect.right - 8,
            bottom: y + step,
        };
        if error_lines.contains(&line_no) {
            fill_rect(
                dc,
                &RECT {
                    left: 0,
                    top: y,
                    right: 3,
                    bottom: y + step,
                },
                danger(),
            );
            SetTextColor(dc, danger());
        } else if line_no == current_line {
            fill_rect(
                dc,
                &RECT {
                    left: 0,
                    top: y,
                    right: rect.right - 1,
                    bottom: y + step,
                },
                surface_alt(),
            );
            SetTextColor(dc, accent());
        } else {
            SetTextColor(dc, muted());
        }
        if line_numbers {
            let label = wide(line_no.to_string());
            let mut draw_rect = line_rect;
            DrawTextW(dc, label.as_ptr(), -1, &mut draw_rect, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        }
        if let Some(collapsed) = fold {
            let icon = if collapsed { Icon::ChevronRight } else { Icon::ChevronDown };
            draw_icon(dc, icon, 9, y + step / 2, 9, accent());
        }
    }

    SelectObject(dc, prev_font);
    EndPaint(hwnd, &paint);
}

pub unsafe fn draw_diagnostic_row(
    item: &DRAWITEMSTRUCT,
    entries: &[(String, String)],
    font: HFONT,
    small_font: HFONT,
) {
    let selected = item.itemState & ODS_SELECTED != 0;
    fill_rect(item.hDC, &item.rcItem, if selected { surface_hover() } else { bg() });
    if selected {
        fill_rect(
            item.hDC,
            &RECT {
                left: item.rcItem.left,
                top: item.rcItem.top + 3,
                right: item.rcItem.left + 3,
                bottom: item.rcItem.bottom - 3,
            },
            danger(),
        );
    }
    let Some((location, message)) = entries.get(item.itemID as usize) else {
        return;
    };
    let cy = (item.rcItem.top + item.rcItem.bottom) / 2;
    draw_icon(item.hDC, Icon::Problems, item.rcItem.left + 14, cy, 12, danger());

    let prev = SelectObject(item.hDC, font);
    SetBkMode(item.hDC, TRANSPARENT as i32);
    SetTextColor(item.hDC, ink());
    let mut msg_rc = item.rcItem;
    msg_rc.left += 28;
    msg_rc.right = (item.rcItem.right - 210).max(msg_rc.left + 80);
    DrawTextW(
        item.hDC,
        wide(message).as_ptr(),
        -1,
        &mut msg_rc,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );

    SelectObject(item.hDC, small_font);
    SetTextColor(item.hDC, muted());
    let mut loc_rc = item.rcItem;
    loc_rc.left = msg_rc.right + 8;
    loc_rc.right -= 12;
    DrawTextW(
        item.hDC,
        wide(location).as_ptr(),
        -1,
        &mut loc_rc,
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    SelectObject(item.hDC, prev);
}

pub unsafe fn paint_character_preview(
    hwnd: HWND,
    font: HFONT,
    small_font: HFONT,
    headline: &str,
    hint: &str,
) {
    let mut paint = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut paint);
    let mut rc = RECT::default();
    GetClientRect(hwnd, &mut rc);
    fill_rect(dc, &rc, editor_bg());

    let card_w = (rc.right - 36).clamp(180, 360);
    let card_h = (rc.bottom - 24).clamp(96, 140);
    let left = (rc.right - card_w) / 2;
    let top = (rc.bottom - card_h) / 2;
    let card = RECT {
        left,
        top,
        right: left + card_w,
        bottom: top + card_h,
    };
    draw_round_box(dc, &card, panel(), edge_bright(), 12);

    let cx = (card.left + card.right) / 2;
    draw_icon(
        dc,
        Icon::Rig,
        cx,
        card.top + 30,
        18,
        accent(),
    );

    let prev = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, ink());
    let mut title_rc = RECT {
        left: card.left + 14,
        top: card.top + 48,
        right: card.right - 14,
        bottom: card.top + 76,
    };
    DrawTextW(
        dc,
        wide(headline).as_ptr(),
        -1,
        &mut title_rc,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );

    SelectObject(dc, small_font);
    SetTextColor(dc, muted());
    let mut hint_rc = RECT {
        left: card.left + 14,
        top: card.top + 76,
        right: card.right - 14,
        bottom: card.bottom - 12,
    };
    DrawTextW(
        dc,
        wide(hint).as_ptr(),
        -1,
        &mut hint_rc,
        DT_CENTER | DT_VCENTER | DT_WORDBREAK | DT_NOPREFIX,
    );
    SelectObject(dc, prev);
    EndPaint(hwnd, &paint);
}
