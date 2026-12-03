use crate::cli::Result;
use crate::theme::ids;
use crate::win32::wide;
use std::io;
use std::ptr::null;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub unsafe fn install(window: HWND) -> Result<()> {
    let menus: &[(&str, &[(usize, &str)])] = &[
        (
            "&File",
            &[
                (ids::NEW_PROJECT, "New &Project…"),
                (ids::NEW_FILE, "&New File\tCtrl+N"),
                (ids::NEW_FOLDER, "New Fol&der"),
                (ids::OPEN_FILE, "&Open File…\tCtrl+O"),
                (ids::OPEN_PROJECT, "Open &Folder…\tCtrl+Alt+O"),
                (ids::OPEN_RECENT, "Open &Recent…"),
                (0, ""),
                (ids::SAVE, "&Save\tCtrl+S"),
                (ids::SAVE_AS, "Save &As…"),
                (ids::SAVE_ALL, "Sa&ve All\tCtrl+Shift+S"),
                (ids::RELOAD_FILE, "Reload from Dis&k"),
                (ids::COMPARE_DISK, "Compare with &Disk…"),
                (ids::CLOSE_TAB, "&Close Tab\tCtrl+W"),
                (0, ""),
                (ids::EXIT, "E&xit\tAlt+F4"),
            ],
        ),
        (
            "&Edit",
            &[
                (ids::UNDO, "&Undo\tCtrl+Z"),
                (ids::REDO, "&Redo\tCtrl+Y"),
                (0, ""),
                (ids::ED_CTX_CUT, "Cu&t\tCtrl+X"),
                (ids::ED_CTX_COPY, "&Copy\tCtrl+C"),
                (ids::ED_CTX_PASTE, "&Paste\tCtrl+V"),
                (ids::SELECT_ALL, "Select &All\tCtrl+A"),
                (0, ""),
                (ids::ED_CTX_FIND, "&Find…\tCtrl+F"),
                (ids::SHOW_REPLACE, "Rep&lace…\tCtrl+H"),
                (ids::SEARCH_FILES, "Find in &Files…\tCtrl+Shift+F"),
                (ids::GOTO_LINE, "&Go to Line…\tCtrl+G"),
                (ids::FORMAT_CODE, "Format &Document\tShift+Alt+F"),
                (ids::ED_CTX_COMMENT, "Toggle Line Co&mment\tCtrl+/"),
            ],
        ),
        (
            "&View",
            &[
                (ids::EXPLORER_VIEW, "&Explorer\tCtrl+B"),
                (ids::TOGGLE_OUTPUT, "Bottom &Panel\tCtrl+J"),
                (ids::BOTTOM_PROBLEMS, "&Problems\tCtrl+Shift+M"),
                (ids::CMD_PALETTE, "&Command Palette\tCtrl+Shift+P"),
                (0, ""),
                (ids::FOLD_BLOCK, "&Fold Block\tCtrl+Shift+["),
                (ids::UNFOLD_BLOCK, "&Unfold Block\tCtrl+Shift+]"),
                (ids::FOLD_ALL, "Fold All Blocks"),
                (ids::UNFOLD_ALL, "Unfold All Blocks"),
                (0, ""),
                (ids::CODE_VIEW, "C&ode\tCtrl+1"),
                (ids::SCENE_VIEW, "&Scene\tCtrl+2"),
                (ids::UI_VIEW, "&UI Canvas\tCtrl+5"),
                (ids::RIG_VIEW, "Character Pre&view\tCtrl+3"),
                (ids::SPLIT_VIEW, "&Split\tCtrl+4"),
            ],
        ),
        (
            "&Run",
            &[
                (ids::RUN, "&Run Project\tF5"),
                (ids::RESTART, "Rest&art\tCtrl+Shift+F5"),
                (ids::STOP, "&Stop\tShift+F5"),
                (ids::BUILD_PROJECT, "&Build Release\tCtrl+Shift+B"),
                (ids::EXPORT_PRESET, "&Export Windows Preset\tCtrl+Shift+E"),
                (ids::TEST, "Run &Tests\tF6"),
                (0, ""),
                (ids::SET_ACTIVE_ENTRY, "Set Active File as &Entry"),
                (ids::RUN_CONFIGURATION, "Run &Configuration…"),
                (ids::PAUSE, "&Pause / Resume Game"),
                (ids::STEP, "Step a &Frame"),
            ],
        ),
        (
            "&Terminal",
            &[
                (ids::BOTTOM_TERMINAL, "&Open Terminal\tCtrl+`"),
                (ids::RESTART_TERM, "&Restart Shell"),
                (ids::CLEAR_TERM, "&Clear Terminal"),
            ],
        ),
        (
            "&Settings",
            &[
                (ids::THEME_DARK, "&Dark Theme"),
                (ids::THEME_LIGHT, "&Light Theme"),
                (0, ""),
                (ids::WORD_WRAP, "&Word Wrap\tAlt+Z"),
                (ids::LINE_NUMBERS, "Show Line &Numbers"),
                (0, ""),
                (ids::ZOOM_IN, "&Increase Editor Text Size\tCtrl++"),
                (ids::ZOOM_OUT, "&Decrease Editor Text Size\tCtrl+-"),
                (ids::ZOOM_RESET, "&Reset Editor Text Size\tCtrl+0"),
            ],
        ),
    ];
    let root = CreateMenu();
    if root.is_null() {
        return Err(io::Error::last_os_error().into());
    }
    for &(label, items) in menus {
        let popup = CreatePopupMenu();
        if popup.is_null() || AppendMenuW(root, MF_POPUP, popup as usize, wide(label).as_ptr()) == 0
        {
            let error = io::Error::last_os_error();
            if !popup.is_null() {
                DestroyMenu(popup);
            }
            DestroyMenu(root);
            return Err(error.into());
        }
        for &(id, item) in items {
            let title = wide(item);
            if AppendMenuW(
                popup,
                if id == 0 { MF_SEPARATOR } else { MF_STRING },
                id,
                if id == 0 { null() } else { title.as_ptr() },
            ) == 0
            {
                let error = io::Error::last_os_error();
                DestroyMenu(root);
                return Err(error.into());
            }
        }
    }
    if SetMenu(window, root) == 0 {
        let error = io::Error::last_os_error();
        DestroyMenu(root);
        return Err(error.into());
    }
    Ok(())
}

pub fn check(window: HWND, id: usize, checked: bool) {
    unsafe {
        CheckMenuItem(
            GetMenu(window),
            id as u32,
            MF_BYCOMMAND | if checked { MF_CHECKED } else { MF_UNCHECKED },
        );
    }
}
