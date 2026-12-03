use crate::anim_panel::{AnimPanel, ANIM_FILE};
use crate::input_panel::{InputPanel, INPUT_FILE};
use crate::export_presets::{load_or_create_windows_preset, package_export_dir, ExportPreset, ExportTarget};
use crate::profiler_panel::{FrameSample, ProfilerPanel};
use crate::cli::{workspace_entry, Options, Result};
use crate::diagnostics::{parse_diagnostic_line, Diagnostic};
use crate::document::{normalized, Document};
use crate::editor::{
    create_editor, EditorView, WM_EDITOR_CONTEXTMENU, WM_EDITOR_DOT_COMPLETE, WM_EDITOR_MOUSE_HOVER,
};
use crate::git::{GitPoller, GitSnapshot};
use crate::lsp_client::{CompletionItem, LspClient, LspEvent};
use crate::palette::{
    enclosing_symbol_at_line, extract_symbols, show_picker, PickerAction, PickerEntry,
};
use crate::process::Process;
use crate::project::{
    create_project_file, create_project_folder, load_recent_projects, project_files,
    record_recent_project, rename_project_entry, FileRow, FileTree, ProjectFiles,
};
use crate::run_profile::{RunProfile, Target};
use crate::recovery::Recovery;
use crate::scene_panel::{ScenePanel, SCENE_EDITS_FILE, SCENE_FILE};
use crate::ui_panel::{UiPanel, UI_FILE};
use crate::session::{load_workspace_session, save_workspace_session, Layout, WorkspaceSession};
use crate::settings::Settings;
use crate::terminal::TerminalSession;
use crate::theme::{
    self, ids, paint_gutter, accent, accent_soft, bg, danger, edge, edge_bright,
    FIND_BAR_HEIGHT, GUTTER_WIDTH, HEADER, ink, muted, panel, RAIL, STATUS_HEIGHT, surface_alt,
    TAB_HEIGHT, TAB_SLOTS, warning,
};
use crate::watcher::{DirectoryWatcher, SourceWatch, WM_PROJECT_FILES_CHANGED};
use crate::workspace_dialog::{self, Field};
use crate::win32::{
    apply_dark_scrollbars, choose_file, choose_folder, choose_save_path, client_point, confirm_yes_no, control,
    copy_to_clipboard, draw_round_box, enable_dark_mode_app, enable_dark_title_bar, fill_rect,
    open_in_chrome, prompt_text, read_text, reveal_in_explorer, set_text, wide,
};
use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::{fs, io};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_LIMITTEXT, EM_SETMODIFY, EM_SETREADONLY, EM_SETSEL,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VK_CONTROL, VK_F1, VK_F12, VK_F3, VK_F4, VK_F5, VK_F6, VK_F8, VK_MENU,
    VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const EM_REPLACESEL_MSG: u32 = 0x00C2;
const EM_LINEFROMCHAR_MSG: u32 = 0x00C9;
const EM_LINEINDEX_MSG: u32 = 0x00BB;
const EM_GETLINE_MSG: u32 = 0x00C4;
const EM_LINELENGTH_MSG: u32 = 0x00C1;
const LB_ITEMFROMPOINT_MSG: u32 = 0x01A9;

static mut ORIG_OUTPUT_PROC: WNDPROC = None;
static mut ORIG_BUTTON_PROC: WNDPROC = None;
static mut ORIG_VIEWPORT_PROC: WNDPROC = None;

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn publish_output(candidate: &Path, destination: &Path, backup: &Path) -> Result<()> {
    const MARKER: &str = ".zenith-studio-output";
    fs::write(candidate.join(MARKER), [])?;
    if backup.exists() {
        if destination.exists() {
            remove_if_present(backup)?;
        } else {
            fs::rename(backup, destination)?;
        }
    }
    if destination.exists() && !destination.join(MARKER).is_file() {
        return Err(format!("Studio cannot replace an existing folder it does not manage: {}", destination.display()).into());
    }
    let had_previous = match fs::rename(destination, backup) {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error.into()),
    };
    if let Err(error) = fs::rename(candidate, destination) {
        if had_previous {
            fs::rename(backup, destination)?;
        }
        return Err(error.into());
    }
    if had_previous {
        let _ = remove_if_present(backup);
    }
    Ok(())
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn scene_workspace_rects(width: i32, bottom: i32) -> [RECT; 3] {
    let left = RAIL + 10;
    let right = width - 12;
    let available = (right - left).max(1);
    let hierarchy_end = left + (available / 5).clamp(140, 240).min(available / 3);
    let inspector_start = right - (available / 4).clamp(168, 300).min(available / 3);
    let pane = |left, right| RECT { left, right, top: HEADER + TAB_HEIGHT + 4, bottom: bottom - 8 };
    [pane(left, hierarchy_end), pane(hierarchy_end + 14, inspector_start - 14), pane(inspector_start, right)]
}

#[derive(Clone, Copy)]
enum Divider {
    Sidebar,
    Editor,
    Viewports,
    Output,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BottomTab {
    Assets,
    Output,
    Terminal,
    Problems,
    Anim,
    Input,
    Profiler,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BuildMode {
    Build,
    Run,
    Preview,
}

pub struct App {
    options: Options,
    settings: Settings,
    window: HWND,
    labels: [HWND; 3],
    run_button: HWND,
    run_dropdown: HWND,
    pause_button: HWND,
    step_button: HWND,
    rig_button: HWND,
    explorer_actions: [HWND; 4], // +File, +Dir, Refresh, Collapse
    output_actions: [HWND; 4],   // Next Err, Copy, Clear, Copy Error
    term_actions: [HWND; 3],     // Copy, Clear Term, Restart Shell
    bottom_tabs: [HWND; 7],      // Output, Terminal, Problems, Assets, Animation, Input, Profiler
    rail: [HWND; 10],
    scene: ScenePanel,
    ui: UiPanel,
    anim: AnimPanel,
    input: InputPanel,
    profiler: ProfilerPanel,
    scene_tab_buttons: [HWND; ids::SCENE_TAB_SLOTS],
    scene_open_button: HWND,
    scene_close_button: HWND,
    scene_tabs: Vec<PathBuf>,
    active_scene_tab: Option<usize>,
    tab_buttons: [HWND; TAB_SLOTS],
    more_tabs: HWND,
    close_tab: HWND,
    brand: HWND,
    status: HWND,
    errors_badge: HWND,
    git_badge: HWND,
    lang_badge: HWND,
    source_location: HWND,
    generated_button: HWND,
    search: HWND,
    files: HWND,
    gutter: HWND,
    editor: EditorView,
    editor_path: Option<PathBuf>,
    parked_editors: std::collections::HashMap<PathBuf, EditorView>,
    recovery: Option<Recovery>,
    recovery_error: Option<String>,
    find_input: HWND,
    find_prev: HWND,
    find_next: HWND,
    find_close: HWND,
    find_status: HWND,
    replace_input: HWND,
    replace_one: HWND,
    replace_all: HWND,
    find_visible: bool,
    replace_visible: bool,
    output: HWND,
    terminal_out: HWND,
    terminal_in: HWND,
    problems_list: HWND,
    problems_cache: Vec<(String, String, PathBuf, usize, Option<usize>)>,
    term_history: Vec<String>,
    term_hist_idx: usize,
    bottom_tab: BottomTab,
    terminal: TerminalSession,
    git_poller: GitPoller,
    git: GitSnapshot,
    watcher: DirectoryWatcher,
    build_error: HWND,
    rig_view: HWND,
    font: HFONT,
    small_font: HFONT,
    mono: HFONT,
    hovered_button: Option<HWND>,
    paths: ProjectFiles,
    rows: Vec<FileRow>,
    expanded: HashSet<PathBuf>,
    tree_selection: Option<PathBuf>,
    show_generated: bool,
    documents: Vec<Document>,
    active: Option<usize>,
    tab_offset: usize,
    tab_count: usize,
    log_tail: String,
    output_flushed_len: usize,
    output_dirty: bool,
    output_reset: bool,
    game_output_partial: bool,
    session: PathBuf,
    build: Option<Process>,
    build_mode: BuildMode,
    build_entry: PathBuf,
    pending_export: Option<ExportPreset>,
    run_profile: RunProfile,
    build_profile: RunProfile,
    create: Option<Process>,
    new_project: Option<(PathBuf, PathBuf)>,
    game: Option<Process>,
    scene_preview: Option<Process>,
    preview_watch: Option<SourceWatch>,
    rig: Option<Process>,
    test: Option<Process>,
    test_entry: Option<PathBuf>,
    runtime_slot: Option<bool>,
    queued: bool,
    source_watch: Option<SourceWatch>,
    open_web: bool,
    build_failed: bool,
    build_error_detail: Option<String>,
    paused: bool,
    layout: Layout,
    explorer_visible: bool,
    output_visible: bool,
    sidebar_width: Option<i32>,
    split_width: Option<i32>,
    scene_height: Option<i32>,
    output_height: Option<i32>,
    drag: Option<Divider>,
    diagnostics: Vec<Diagnostic>,
    lsp_diagnostics: std::collections::HashMap<PathBuf, Vec<Diagnostic>>,
    diag_index: usize,
    highlight_deadline: Option<Instant>,
    lsp_sync_deadline: Option<Instant>,
    lsp: Option<LspClient>,
    pending_completions: Vec<CompletionItem>,
    build_started: Option<Instant>,
    next_disk_check: Instant,
    last_cursor_diag_line: Option<i32>,
    hover_popup: HWND,
    hover_screen_pt: Option<POINT>,
}

impl App {
    fn create_build_session(root: &Path) -> Result<PathBuf> {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let session = root
            .join("build/zenith-studio")
            .join(format!("{}-{unique}", std::process::id()));
        Ok(session)
    }

    unsafe fn new(window: HWND, mut options: Options, settings: Settings) -> Result<Self> {
        let session = Self::create_build_session(&options.root)?;

        let button = |id, label| {
            let hwnd = control(
                window,
                "BUTTON",
                label,
                WS_TABSTOP | BS_OWNERDRAW as u32,
                id,
            );
            let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, button_proc as *const () as isize);
            ORIG_BUTTON_PROC = std::mem::transmute(prev);
            hwnd
        };

        let run_button = button(ids::PRIMARY_RUN, "Run  F5");
        let run_dropdown = button(ids::RUN_DROPDOWN, "Desktop");
        let pause_button = button(ids::PAUSE, "Pause");
        let step_button = button(ids::STEP, "Step");
        let rig_button = button(ids::OPEN_RIG, "Open Character");
        let explorer_actions = [
            button(ids::EXPLORER_NEW_FILE, "New File"),
            button(ids::EXPLORER_NEW_FOLDER, "New Folder"),
            button(ids::REFRESH_FILES, "Refresh"),
            button(ids::EXPLORER_COLLAPSE, "Collapse"),
        ];
        let output_actions = [
            button(ids::NEXT_ERROR, "Next Err"),
            button(ids::COPY_OUTPUT, "Copy"),
            button(ids::CLEAR_OUTPUT, "Clear"),
            button(ids::COPY_PROBLEMS, "Copy Error"),
        ];
        let term_actions = [
            button(ids::COPY_TERM, "Copy"),
            button(ids::CLEAR_TERM, "Clear"),
            button(ids::RESTART_TERM, "Restart"),
        ];
        let bottom_tabs = [
            button(ids::BOTTOM_OUTPUT, "Output"),
            button(ids::BOTTOM_TERMINAL, "Terminal"),
            button(ids::BOTTOM_PROBLEMS, "Problems (0)"),
            button(ids::BOTTOM_ASSETS, "Assets"),
            button(ids::BOTTOM_ANIM, "Animation"),
            button(ids::BOTTOM_INPUT, "Input"),
            button(ids::BOTTOM_PROFILER, "Profiler"),
        ];

        let rail = [
            (ids::EXPLORER_VIEW, "Files"),
            (ids::CODE_VIEW, "Code"),
            (ids::SCENE_VIEW, "Scene"),
            (ids::UI_VIEW, "UI"),
            (ids::RIG_VIEW, "Rig"),
            (ids::SPLIT_VIEW, "Split"),
            (ids::SEARCH_FILES, "Search"),
            (ids::PROBLEMS, "Issues"),
            (ids::CMD_PALETTE, "Cmd"),
            (ids::TOGGLE_OUTPUT, "Panel"),
        ]
        .map(|(id, label)| button(id, label));
        let tab_buttons = std::array::from_fn(|i| button(ids::TAB_START + i, ""));
        let scene_tab_buttons = std::array::from_fn(|i| button(ids::SCENE_TAB_START + i, ""));
        let scene_open_button = button(ids::SCENE_OPEN_LEVEL, "+ Level");
        let scene_close_button = button(ids::SCENE_CLOSE_TAB, "×");
        let close_tab = button(ids::CLOSE_TAB, "Close tab");
        let more_tabs = button(ids::MORE_TABS, "…");
        let brand = control(
            window,
            "STATIC",
            &Self::brand_text(&options.root),
            0x4000,
            ids::BRAND,
        );
        let status = control(window, "STATIC", "Ready · Game stopped", 0x4000, ids::STATUS);
        let errors_badge = control(
            window,
            "STATIC",
            "0 err",
            0x0100 | 0x0001 | 0x4000,
            ids::ERRORS_BADGE,
        );
        let git_badge = control(window, "STATIC", "", 0x0001 | 0x4000, ids::GIT_BRANCH);
        let lang_badge = control(window, "STATIC", "ZEN", 0x0001, ids::LANG_BADGE);
        let source_location = control(
            window,
            "STATIC",
            "",
            0x0100 | 0x0002,
            ids::SOURCE_LOCATION,
        );
        let generated_button = button(ids::SHOW_GENERATED, "Show generated");
        let labels = [
            control(window, "STATIC", "Project", 0x4000, 0),
            control(window, "STATIC", "SOURCE", 0x0100 | 0x4000, ids::GOTO_SYMBOL),
            control(window, "STATIC", "Character Preview", 0x4000, 0),
        ];

        let search = control(
            window,
            "EDIT",
            "",
            ES_AUTOHSCROLL as u32 | WS_TABSTOP,
            ids::SEARCH,
        );
        SendMessageW(
            search,
            0x1501,
            0,
            wide("Filter files").as_ptr() as isize,
        );

        let files = control(
            window,
            "LISTBOX",
            "",
            WS_VSCROLL
                | WS_TABSTOP
                | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32,
            ids::FILES,
        );
        windows_sys::Win32::UI::Shell::SetWindowSubclass(files, Some(assets_list_proc), 1, 0);

        let font = CreateFontW(
            -16,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            wide("Segoe UI").as_ptr(),
        );
        let small_font = CreateFontW(
            -12,
            0,
            0,
            0,
            FW_MEDIUM as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            wide("Segoe UI").as_ptr(),
        );
        let mono = CreateFontW(
            -16,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            wide("Consolas").as_ptr(),
        );

        let gutter = control(window, "ZenithStudioGutter", "", 0, ids::GUTTER);
        let mut editor = create_editor(window, mono);
        editor.set_word_wrap(settings.word_wrap);
        editor.set_zoom(settings.zoom);

        let find_input = control(
            window,
            "EDIT",
            "",
            ES_AUTOHSCROLL as u32 | WS_TABSTOP,
            ids::FIND_INPUT,
        );
        SendMessageW(
            find_input,
            0x1501,
            0,
            wide("Find in file (Enter = next, Esc = close)").as_ptr() as isize,
        );
        let find_prev = button(ids::FIND_PREV, "Prev");
        let find_next = button(ids::FIND_NEXT, "Next");
        let find_close = button(ids::FIND_CLOSE, "×");
        let find_status = control(window, "STATIC", "", 0x0002, ids::FIND_STATUS);
        let replace_input = control(
            window,
            "EDIT",
            "",
            ES_AUTOHSCROLL as u32 | WS_TABSTOP,
            ids::REPLACE_INPUT,
        );
        SendMessageW(
            replace_input,
            0x1501,
            0,
            wide("Replace with…").as_ptr() as isize,
        );
        let replace_one = button(ids::REPLACE_ONE, "Replace");
        let replace_all = button(ids::REPLACE_ALL, "All");

        let output = control(
            window,
            "EDIT",
            "",
            WS_VSCROLL | WS_HSCROLL | ES_MULTILINE as u32 | ES_AUTOHSCROLL as u32 | ES_READONLY as u32,
            ids::OUTPUT,
        );
        let terminal_out = control(
            window,
            "EDIT",
            "",
            WS_VSCROLL | WS_HSCROLL | ES_MULTILINE as u32 | ES_AUTOHSCROLL as u32 | ES_READONLY as u32,
            ids::TERMINAL_OUT,
        );
        let terminal_in = control(
            window,
            "EDIT",
            "",
            ES_AUTOHSCROLL as u32 | WS_TABSTOP,
            ids::TERMINAL_IN,
        );
        SendMessageW(
            terminal_in,
            0x1501,
            0,
            wide("Run shell command (Enter to run, Up/Down history, cls to clear)…")
                .as_ptr() as isize,
        );
        let problems_list = control(
            window,
            "LISTBOX",
            "",
            WS_VSCROLL
                | WS_TABSTOP
                | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS) as u32,
            ids::PROBLEMS_LIST,
        );
        let build_error = control(window, "STATIC", "", 0x00000200 | 0x00004000, ids::BUILD_ERROR);
        let rig_view = control(
            window,
            "STATIC",
            "Open a .zmodel or an OBJ and .zanim rig.",
            WS_CLIPCHILDREN | 0x0001 | 0x0200,
            ids::RIG,
        );
        let prev_vp = SetWindowLongPtrW(rig_view, GWLP_WNDPROC, viewport_proc as *const () as isize);
        ORIG_VIEWPORT_PROC = std::mem::transmute(prev_vp);
        let scene = ScenePanel::new(window, font);
        let ui = UiPanel::new(window, font);
        let anim = AnimPanel::new(window, font);
        let input = InputPanel::new(window, font);
        let profiler = ProfilerPanel::new(window, font);

        for child in labels
            .into_iter()
            .chain([run_button, run_dropdown, pause_button, step_button, rig_button])
            .chain(explorer_actions)
            .chain(output_actions)
            .chain(term_actions)
            .chain(bottom_tabs)
            .chain([
                status,
                errors_badge,
                git_badge,
                lang_badge,
                source_location,
                generated_button,
                files,
                search,
                find_input,
                find_prev,
                find_next,
                find_close,
                find_status,
                replace_input,
                replace_one,
                replace_all,
                problems_list,
                build_error,
                rig_view,
                brand,
                close_tab,
                more_tabs,
            ])
            .chain(rail)
            .chain(tab_buttons)
            .chain(scene_tab_buttons)
            .chain([scene_open_button, scene_close_button])
        {
            SendMessageW(child, WM_SETFONT, font as usize, 0);
        }
        SendMessageW(files, LB_SETITEMHEIGHT, 0, 25);
        apply_dark_scrollbars(files);
        SendMessageW(problems_list, LB_SETITEMHEIGHT, 0, 26);
        apply_dark_scrollbars(problems_list);
        SendMessageW(search, 0x00d3, 3, 6 | (6 << 16));
        SendMessageW(find_input, 0x00d3, 3, 8 | (6 << 16));
        SendMessageW(replace_input, 0x00d3, 3, 8 | (6 << 16));
        SendMessageW(output, WM_SETFONT, mono as usize, 0);
        SendMessageW(output, EM_LIMITTEXT, 2 * 1024 * 1024, 0);
        SendMessageW(output, 0x00d3, 3, 10 | (10 << 16));
        apply_dark_scrollbars(output);
        SendMessageW(terminal_out, WM_SETFONT, mono as usize, 0);
        SendMessageW(terminal_out, EM_LIMITTEXT, 2 * 1024 * 1024, 0);
        SendMessageW(terminal_out, 0x00d3, 3, 10 | (10 << 16));
        apply_dark_scrollbars(terminal_out);
        SendMessageW(terminal_in, WM_SETFONT, mono as usize, 0);
        SendMessageW(terminal_in, 0x00d3, 3, 8 | (6 << 16));
        let prev_out = SetWindowLongPtrW(output, GWLP_WNDPROC, output_proc as *const () as isize);
        ORIG_OUTPUT_PROC = std::mem::transmute(prev_out);

        let expanded = options
            .entry
            .parent()
            .unwrap_or(&options.root)
            .ancestors()
            .take_while(|path| *path != options.root)
            .map(Path::to_path_buf)
            .collect();

        let saved_session = load_workspace_session(&options.root);
        let lsp = LspClient::start(&options.compiler, &options.root);
        let terminal = TerminalSession::start(&options.root, &options.compiler);
        let mut git_poller = GitPoller::new();
        git_poller.refresh(&options.root);
        let watcher = DirectoryWatcher::start(&options.root, window);
        record_recent_project(&options.root);
        let run_profile = RunProfile::load(&options.root)?;
        if let Some(entry) = &run_profile.entry {
            options.entry = entry.clone();
        }
        let mut app = Self {
            options,
            settings,
            window,
            labels,
            run_button,
            run_dropdown,
            pause_button,
            step_button,
            rig_button,
            explorer_actions,
            output_actions,
            term_actions,
            bottom_tabs,
            rail,
            scene,
            ui,
            anim,
            input,
            profiler,
            scene_tab_buttons,
            scene_open_button,
            scene_close_button,
            scene_tabs: Vec::new(),
            active_scene_tab: None,
            tab_buttons,
            close_tab,
            more_tabs,
            brand,
            status,
            errors_badge,
            git_badge,
            lang_badge,
            source_location,
            generated_button,
            search,
            files,
            gutter,
            editor,
            editor_path: None,
            parked_editors: std::collections::HashMap::new(),
            recovery: None,
            recovery_error: None,
            find_input,
            find_prev,
            find_next,
            find_close,
            find_status,
            replace_input,
            replace_one,
            replace_all,
            find_visible: false,
            replace_visible: false,
            output,
            terminal_out,
            terminal_in,
            problems_list,
            problems_cache: Vec::new(),
            term_history: Vec::new(),
            term_hist_idx: 0,
            bottom_tab: BottomTab::Output,
            terminal,
            git_poller,
            git: GitSnapshot::default(),
            watcher,
            build_error,
            rig_view,
            font,
            small_font,
            mono,
            hovered_button: None,
            paths: ProjectFiles::default(),
            rows: Vec::new(),
            expanded,
            tree_selection: None,
            show_generated: false,
            session,
            documents: Vec::new(),
            active: None,
            tab_offset: 0,
            tab_count: 1,
            log_tail: String::new(),
            output_flushed_len: 0,
            output_dirty: false,
            output_reset: false,
            game_output_partial: false,
            build: None,
            build_mode: BuildMode::Build,
            build_entry: PathBuf::new(),
            pending_export: None,
            run_profile,
            build_profile: RunProfile::default(),
            create: None,
            new_project: None,
            game: None,
            rig: None,
            test: None,
            test_entry: None,
            runtime_slot: None,
            scene_preview: None,
            preview_watch: None,
            queued: false,
            source_watch: None,
            open_web: false,
            build_failed: false,
            build_error_detail: None,
            paused: false,
            layout: Layout::Rig,
            explorer_visible: true,
            output_visible: true,
            sidebar_width: None,
            split_width: None,
            scene_height: None,
            output_height: None,
            drag: None,
            diagnostics: Vec::new(),
            lsp_diagnostics: std::collections::HashMap::new(),
            diag_index: 0,
            highlight_deadline: None,
            lsp_sync_deadline: None,
            lsp,
            pending_completions: Vec::new(),
            build_started: None,
            next_disk_check: Instant::now(),
            last_cursor_diag_line: None,
            hover_popup: null_mut(),
            hover_screen_pt: None,
        };
        app.restore_workspace(saved_session)?;
        app.restore_drafts();
        if let Some(path) = app.options.initial_file.take() {
            app.open(path)?;
        }
        app.refresh_project_files();
        app.scene.reset("Run a scene to inspect its entities.");
        Ok(app)
    }

    fn brand_text(root: &Path) -> String {
        format!(
            "ZENITH STUDIO  /  {}",
            root.file_name()
                .unwrap_or(OsStr::new("Project"))
                .to_string_lossy()
        )
    }

    fn place(&mut self) {
        unsafe {
            let mut rect = RECT::default();
            GetClientRect(self.window, &mut rect);
            let (w, h) = (rect.right, rect.bottom);
            let move_to = |child, x, y, width: i32, height: i32| {
                MoveWindow(child, x, y, width.max(1), height.max(1), 0)
            };

            let bar_x = w - 218;
            move_to(self.brand, 16, 13, (bar_x - 172).max(120), 25);
            move_to(self.pause_button, bar_x - 146, 9, 76, 32);
            move_to(self.step_button, bar_x - 66, 9, 60, 32);
            move_to(self.run_dropdown, bar_x, 9, 100, 32);
            move_to(self.run_button, bar_x + 104, 9, 102, 32);
            self.refresh_run_control();

            let step = 46;
            for (index, child) in self.rail.into_iter().enumerate() {
                let y = if index >= self.rail.len() - 2 {
                    h - STATUS_HEIGHT - (self.rail.len() - index) as i32 * step
                } else {
                    HEADER + 6 + index as i32 * step
                };
                move_to(child, 4, y, RAIL - 8, 43);
            }

            // Status bar: clean right-to-left pill layout so labels never collide
            let loc_w = 148;
            let loc_x = w - loc_w - 10;
            let lang_w = 50;
            let lang_x = loc_x - lang_w - 6;
            let git_w = if self.git.branch.is_some() { 104 } else { 0 };
            let git_x = if git_w > 0 { lang_x - git_w - 6 } else { lang_x };
            let err_w = 72;
            let err_x = if git_w > 0 { git_x - err_w - 20 } else { lang_x - err_w - 8 };
            move_to(self.source_location, loc_x, h - 21, loc_w, 20);
            move_to(self.lang_badge, lang_x, h - 22, lang_w, 21);
            if git_w > 0 {
                move_to(self.git_badge, git_x, h - 22, git_w, 21);
            }
            ShowWindow(
                self.git_badge,
                if git_w > 0 { SW_SHOWNA } else { SW_HIDE },
            );
            move_to(self.errors_badge, err_x, h - 22, err_w, 21);
            move_to(self.status, 28, h - 21, (err_x - 42).max(80), 20);

            let (sidebar, code, scene_height) = self.splits(w, h);
            let editor_x = RAIL + sidebar + 14;
            let right = editor_x + code + 10;
            let dock_width = self.scene_dock_width(w);
            let view_width = w - right - 10 - dock_width;
            let view_right = right + view_width;
            let bottom = self.content_bottom(h);
            let scene_workspace = self.layout == Layout::Scene;
            let ui_workspace = self.layout == Layout::Ui;
            let full_workspace = scene_workspace || ui_workspace;
            let assets_visible = scene_workspace && self.output_visible && self.bottom_tab == BottomTab::Assets;
            let [hierarchy, viewport, mut inspector] = scene_workspace_rects(w, bottom);
            let output_right = if full_workspace { inspector.left - 10 } else { w };

            // Explorer sidebar
            move_to(self.labels[0], RAIL + 10, HEADER + 8, (sidebar - 115).max(30), 22);
            move_to(self.explorer_actions[0], RAIL + sidebar - 110, HEADER + 5, 26, 24);
            move_to(self.explorer_actions[1], RAIL + sidebar - 82, HEADER + 5, 26, 24);
            move_to(self.explorer_actions[2], RAIL + sidebar - 54, HEADER + 5, 26, 24);
            move_to(self.explorer_actions[3], RAIL + sidebar - 26, HEADER + 5, 26, 24);
            move_to(self.search, RAIL + 9, HEADER + 36, sidebar - 9, 20);
            move_to(
                self.files,
                RAIL + 6,
                HEADER + 65,
                sidebar - 3,
                bottom - HEADER - 99,
            );
            move_to(self.generated_button, RAIL + 5, bottom - 29, sidebar - 1, 26);
            if assets_visible {
                let top = bottom + if self.build_failed { 28 } else { 0 } + 34;
                move_to(self.labels[0], RAIL + 12, top, 95, 23);
                move_to(self.search, RAIL + 112, top, (output_right - RAIL - 380).max(100), 22);
                for (i, child) in self.explorer_actions.into_iter().enumerate() {
                    move_to(child, output_right - 260 + i as i32 * 28, top, 26, 23);
                }
                move_to(self.generated_button, output_right - 140, top, 126, 23);
                move_to(self.files, RAIL + 8, top + 27, output_right - RAIL - 11,
                        h - STATUS_HEIGHT - top - 32);
            }
            for child in self.explorer_actions.into_iter().chain([
                self.labels[0], self.search, self.files, self.generated_button,
            ]) {
                ShowWindow(child, if assets_visible || (!full_workspace && self.explorer_visible) { SW_SHOWNA } else { SW_HIDE });
            }

            // Editor + Find/Replace bar + Gutter
            let source_label_y = HEADER + TAB_HEIGHT + 4;
            let find_y = HEADER + TAB_HEIGHT + 27;
            let replace_y = find_y + FIND_BAR_HEIGHT - 2;
            let editor_top = if self.find_visible && self.replace_visible {
                replace_y + FIND_BAR_HEIGHT + 2
            } else if self.find_visible {
                find_y + FIND_BAR_HEIGHT + 4
            } else {
                HEADER + TAB_HEIGHT + 27
            };
            move_to(self.labels[1], editor_x + 7, source_label_y, code - 12, 22);

            if self.find_visible {
                let status_w = 56;
                let btn_w = 46;
                let close_w = 26;
                let input_w = (code - status_w - btn_w * 2 - close_w - 20).max(80);
                move_to(self.find_input, editor_x, find_y, input_w, 26);
                move_to(self.find_status, editor_x + input_w + 4, find_y + 4, status_w, 20);
                move_to(self.find_prev, editor_x + input_w + status_w + 8, find_y, btn_w, 26);
                move_to(
                    self.find_next,
                    editor_x + input_w + status_w + btn_w + 12,
                    find_y,
                    btn_w,
                    26,
                );
                move_to(
                    self.find_close,
                    editor_x + input_w + status_w + btn_w * 2 + 16,
                    find_y,
                    close_w,
                    26,
                );
                if self.replace_visible {
                    let r_btn_w = 64;
                    let a_btn_w = 40;
                    let r_input_w = (code - r_btn_w - a_btn_w - 12).max(80);
                    move_to(self.replace_input, editor_x, replace_y, r_input_w, 26);
                    move_to(
                        self.replace_one,
                        editor_x + r_input_w + 4,
                        replace_y,
                        r_btn_w,
                        26,
                    );
                    move_to(
                        self.replace_all,
                        editor_x + r_input_w + r_btn_w + 8,
                        replace_y,
                        a_btn_w,
                        26,
                    );
                }
            }
            for ctrl in [
                self.find_input,
                self.find_status,
                self.find_prev,
                self.find_next,
                self.find_close,
            ] {
                ShowWindow(ctrl, if self.find_visible && !full_workspace { SW_SHOWNA } else { SW_HIDE });
            }
            for ctrl in [self.replace_input, self.replace_one, self.replace_all] {
                ShowWindow(
                    ctrl,
                    if self.find_visible && self.replace_visible && !full_workspace {
                        SW_SHOWNA
                    } else {
                        SW_HIDE
                    },
                );
            }

            let gutter_w = if self.settings.line_numbers { GUTTER_WIDTH + 10 } else { 20 };
            move_to(self.gutter, editor_x, editor_top, gutter_w, bottom - editor_top);
            move_to(
                self.editor.hwnd,
                editor_x + gutter_w,
                editor_top,
                (code - gutter_w).max(60),
                bottom - editor_top,
            );

            // Bottom Panel (Output / Terminal / Problems tabs + actions)
            let output_top = bottom + if self.build_failed { 28 } else { 0 };
            move_to(self.build_error, RAIL + 8, bottom + 2, output_right - RAIL - 18, 24);
            ShowWindow(self.build_error, if self.build_failed { SW_SHOWNA } else { SW_HIDE });
            let tab_inset = if scene_workspace { 84 } else { 0 };
            move_to(self.bottom_tabs[3], RAIL + 8, output_top + 5, 80, 23);
            move_to(self.bottom_tabs[0], RAIL + 8 + tab_inset, output_top + 5, 80, 23);
            move_to(self.bottom_tabs[1], RAIL + 92 + tab_inset, output_top + 5, 88, 23);
            move_to(self.bottom_tabs[2], RAIL + 184 + tab_inset, output_top + 5, 114, 23);
            move_to(self.bottom_tabs[4], RAIL + 302 + tab_inset, output_top + 5, 92, 23);
            move_to(self.bottom_tabs[5], RAIL + 398 + tab_inset, output_top + 5, 68, 23);
            move_to(self.bottom_tabs[6], RAIL + 470 + tab_inset, output_top + 5, 76, 23);
            ShowWindow(self.bottom_tabs[3], if scene_workspace && self.output_visible { SW_SHOWNA } else { SW_HIDE });
            ShowWindow(self.bottom_tabs[4], if scene_workspace && self.output_visible { SW_SHOWNA } else { SW_HIDE });
            ShowWindow(self.bottom_tabs[5], if scene_workspace && self.output_visible { SW_SHOWNA } else { SW_HIDE });
            ShowWindow(self.bottom_tabs[6], if scene_workspace && self.output_visible { SW_SHOWNA } else { SW_HIDE });
            move_to(self.output_actions[0], output_right - 252, output_top + 5, 90, 23);
            move_to(self.output_actions[1], output_right - 158, output_top + 5, 70, 23);
            move_to(self.output_actions[2], output_right - 82, output_top + 5, 72, 23);
            move_to(self.output_actions[3], output_right - 158, output_top + 5, 148, 23);
            move_to(self.term_actions[0], output_right - 240, output_top + 5, 70, 23);
            move_to(self.term_actions[1], output_right - 166, output_top + 5, 76, 23);
            move_to(self.term_actions[2], output_right - 84, output_top + 5, 84, 23);
            let bottom_body_h = (h - STATUS_HEIGHT - output_top - 39).max(32);
            move_to(
                self.output,
                RAIL + 6,
                output_top + 32,
                output_right - RAIL - 18,
                bottom_body_h,
            );
            move_to(
                self.problems_list,
                RAIL + 6,
                output_top + 32,
                output_right - RAIL - 18,
                bottom_body_h,
            );
            move_to(
                self.terminal_out,
                RAIL + 6,
                output_top + 32,
                output_right - RAIL - 18,
                (bottom_body_h - 30).max(20),
            );
            move_to(
                self.terminal_in,
                RAIL + 8,
                h - STATUS_HEIGHT - 30,
                output_right - RAIL - 22,
                22,
            );

            // Tabs (inline close x in each tab + compact overflow / close buttons)
            self.tab_count = ((code - 68) / 118).clamp(1, TAB_SLOTS as i32) as usize;
            let tab_width = ((code - 68) / self.tab_count as i32).clamp(86, 176);
            for (slot, child) in self.tab_buttons.into_iter().enumerate() {
                move_to(
                    child,
                    editor_x + slot as i32 * tab_width,
                    HEADER + 1,
                    tab_width - 2,
                    TAB_HEIGHT - 3,
                );
            }
            move_to(self.more_tabs, editor_x + code - 62, HEADER + 1, 28, TAB_HEIGHT - 3);
            move_to(self.close_tab, editor_x + code - 30, HEADER + 1, 28, TAB_HEIGHT - 3);
            self.refresh_tabs();
            for control in [self.editor.hwnd, self.gutter, self.labels[1]] {
                ShowWindow(control, if full_workspace { SW_HIDE } else { SW_SHOWNA });
            }

            // Character preview and scene inspector
            let view_top = HEADER + 36;
            let stacked = self.layout == Layout::Split && dock_width == 0;
            let scene_bottom = if stacked { HEADER + 9 + scene_height } else { bottom };
            let rig_top = if stacked { scene_bottom + 32 } else { view_top };
            let rig_title_y = rig_top - 29;
            move_to(
                self.labels[2],
                right + 7,
                rig_title_y,
                (view_width - 148).max(55),
                24,
            );
            move_to(self.rig_view, right, rig_top, view_width, bottom - rig_top);
            move_to(self.rig_button, view_right - 136, rig_title_y - 3, 136, 27);
            if scene_workspace {
                let s_left = RAIL + 10;
                let s_avail = (w - 12 - s_left - 110).max(120);
                let s_tab_w = (s_avail / ids::SCENE_TAB_SLOTS as i32).clamp(90, 176);
                for (slot, child) in self.scene_tab_buttons.into_iter().enumerate() {
                    move_to(child, s_left + slot as i32 * s_tab_w, HEADER + 1, s_tab_w - 2, TAB_HEIGHT - 3);
                }
                move_to(self.scene_open_button, w - 116, HEADER + 1, 74, TAB_HEIGHT - 3);
                move_to(self.scene_close_button, w - 38, HEADER + 1, 26, TAB_HEIGHT - 3);
            }
            self.refresh_scene_tabs();
            if scene_workspace {
                inspector.bottom = h - STATUS_HEIGHT - 8;
                self.scene.refresh_script_properties(&self.options.root);
                self.scene.place_workspace(hierarchy, viewport, inspector, self.font);
                self.ui.hide();
            } else if ui_workspace {
                self.scene.place(None);
                inspector.bottom = h - STATUS_HEIGHT - 8;
                let ui_top = HEADER + 12;
                let ui_h = RECT { top: ui_top, ..hierarchy };
                let ui_v = RECT { top: ui_top, ..viewport };
                let ui_i = RECT { top: ui_top, ..inspector };
                self.ui.place_workspace(ui_h, ui_v, ui_i);
            } else {
                self.ui.hide();
                self.scene.place((self.layout == Layout::Split).then_some(RECT {
                    left: if dock_width == 0 { right } else { view_right + 12 },
                    top: HEADER + 9,
                    right: w - 10,
                    bottom: scene_bottom,
                }));
            }

            for (visible, children) in [
                (
                    matches!(self.layout, Layout::Rig | Layout::Split),
                    [self.labels[2], self.rig_view, self.rig_button].as_slice(),
                ),
                (
                    self.output_visible,
                    [
                        self.bottom_tabs[0],
                        self.bottom_tabs[1],
                        self.bottom_tabs[2],
                    ]
                    .as_slice(),
                ),
                (
                    self.output_visible && self.bottom_tab == BottomTab::Output,
                    [self.output, self.output_actions[0], self.output_actions[1], self.output_actions[2]].as_slice(),
                ),
                (
                    self.output_visible && self.bottom_tab == BottomTab::Terminal,
                    [
                        self.terminal_out,
                        self.terminal_in,
                        self.term_actions[0],
                        self.term_actions[1],
                        self.term_actions[2],
                    ]
                    .as_slice(),
                ),
                (
                    self.output_visible && self.bottom_tab == BottomTab::Problems,
                    [self.problems_list, self.output_actions[0], self.output_actions[3]].as_slice(),
                ),
            ] {
                for &child in children {
                    ShowWindow(child, if visible { SW_SHOWNA } else { SW_HIDE });
                }
            }
            self.anim.place((scene_workspace && self.output_visible && self.bottom_tab == BottomTab::Anim).then_some(RECT {
                left: RAIL + 6,
                top: output_top + 32,
                right: output_right - 12,
                bottom: output_top + 32 + bottom_body_h,
            }));
            self.input.place((scene_workspace && self.output_visible && self.bottom_tab == BottomTab::Input).then_some(RECT {
                left: RAIL + 6,
                top: output_top + 32,
                right: output_right - 12,
                bottom: output_top + 32 + bottom_body_h,
            }));
            self.profiler.place((scene_workspace && self.output_visible && self.bottom_tab == BottomTab::Profiler).then_some(RECT {
                left: RAIL + 6,
                top: output_top + 32,
                right: output_right - 12,
                bottom: output_top + 32 + bottom_body_h,
            }));
            RedrawWindow(
                self.window,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
    }

    fn splits(&self, width: i32, height: i32) -> (i32, i32, i32) {
        let sidebar = if self.explorer_visible {
            self.sidebar_width.unwrap_or((width / 6).clamp(182, 252))
                .clamp(150, (width / 3).max(180))
        } else {
            0
        };
        let available = width - RAIL - sidebar - 22 - self.scene_dock_width(width);
        let minimum_view = if self.layout == Layout::Scene { 260 } else { 532 };
        let editor = if self.layout == Layout::Code {
            available
        } else {
            self.split_width
                .unwrap_or((available * 45) / 100)
                .clamp(230, (available - minimum_view).max(230))
        };
        let content = self.content_bottom(height) - HEADER - 9;
        let scene = self
            .scene_height
            .unwrap_or((content * 47) / 100)
            .clamp(135, (content - 128).max(135));
        (sidebar, editor, scene)
    }

    fn scene_is_visible(&self) -> bool {
        matches!(self.layout, Layout::Scene | Layout::Split)
    }

    fn scene_dock_width(&self, width: i32) -> i32 {
        if self.layout == Layout::Split && width >= 1220 { (width / 5).clamp(240, 310) } else { 0 }
    }

    fn content_bottom(&self, height: i32) -> i32 {
        let bottom_h = if self.output_visible {
            let minimum = if self.layout == Layout::Scene && self.bottom_tab == BottomTab::Assets { 153 } else { 96 };
            self.output_height
                .unwrap_or(144)
                .clamp(minimum, (height - HEADER - 180).max(minimum))
        } else {
            if self.build_failed { 36 } else { 8 }
        };
        height - STATUS_HEIGHT - bottom_h
    }

    fn divider_at(&self, x: i32, y: i32) -> Option<Divider> {
        let mut rect = RECT::default();
        unsafe {
            GetClientRect(self.window, &mut rect);
        }
        let (sidebar, code, scene) = self.splits(rect.right, rect.bottom);
        let bottom = self.content_bottom(rect.bottom);
        let sidebar_edge = RAIL + sidebar + 8;
        let right = RAIL + sidebar + code + 24;
        if self.layout != Layout::Scene && self.explorer_visible && (sidebar_edge - 4..sidebar_edge + 5).contains(&x) && (HEADER..bottom).contains(&y) {
            Some(Divider::Sidebar)
        } else if matches!(self.layout, Layout::Rig | Layout::Split)
            && (right - 8..right).contains(&x)
            && (HEADER..bottom).contains(&y)
        {
            Some(Divider::Editor)
        } else if self.layout == Layout::Split
            && self.scene_dock_width(rect.right) == 0
            && x >= right
            && (HEADER + 7 + scene..HEADER + 12 + scene).contains(&y)
        {
            Some(Divider::Viewports)
        } else if self.output_visible && x >= RAIL
            && (self.layout != Layout::Scene || x < scene_workspace_rects(rect.right, bottom)[2].left - 10)
            && (bottom - 2..bottom + 7).contains(&y) {
            Some(Divider::Output)
        } else {
            None
        }
    }

    fn drag_divider(&mut self, x: i32, y: i32) {
        let mut rect = RECT::default();
        unsafe {
            GetClientRect(self.window, &mut rect);
        }
        match self.drag {
            Some(Divider::Sidebar) => self.sidebar_width = Some(x - RAIL - 6),
            Some(Divider::Editor) => {
                self.split_width = Some(x - self.splits(rect.right, rect.bottom).0 - RAIL - 16)
            }
            Some(Divider::Viewports) => self.scene_height = Some(y - HEADER - 9),
            Some(Divider::Output) => {
                self.output_height = Some(rect.bottom - STATUS_HEIGHT - y);
            }
            None => return,
        }
        self.place();
    }

    fn update_location(&self) {
        let active_doc = self.active.and_then(|index| self.documents.get(index));
        let (label, badge) = match active_doc {
            Some(document) if document.disk.is_some() => {
                let (line, col) = self.editor.cursor_line_col();
                let (s, e) = self.editor.selection();
                let sel_len = e.saturating_sub(s);
                let wrap_flag = if self.editor.word_wrap { " · Wrap" } else { "" };
                let loc = if sel_len > 0 {
                    format!("Ln {line}, Col {col} ({sel_len} sel){wrap_flag}")
                } else {
                    format!("Ln {line}, Col {col}{wrap_flag}")
                };
                (loc, document.language_label().to_string())
            }
            Some(doc) => ("Read only".into(), doc.language_label().to_string()),
            None => (String::new(), String::new()),
        };
        if label != read_text(self.source_location) {
            set_text(self.source_location, label);
        }
        if badge != read_text(self.lang_badge) {
            set_text(self.lang_badge, badge);
        }
        // Live Breadcrumb Header: relative_path  >  EnclosingSymbol  [ENTRY]
        if let Some(doc) = active_doc {
            let rel = doc
                .path
                .strip_prefix(&self.options.root)
                .unwrap_or(&doc.path)
                .to_string_lossy()
                .replace('\\', "  ›  ");
            let sym = if doc.disk.is_some() {
                let (cur_line, _) = self.editor.cursor_line_col();
                let src = self.editor.source_text();
                enclosing_symbol_at_line(&src, self.active_ext(), cur_line.max(1) as usize)
            } else {
                None
            };
            let entry_tag = if doc.path == self.options.entry {
                "   [ENTRY]"
            } else {
                ""
            };
            let mut breadcrumb = match sym {
                Some(s) => format!("{rel}  ›  {s}{entry_tag}"),
                None => format!("{rel}{entry_tag}"),
            };
            if doc.changed_on_disk {
                breadcrumb.push_str("  [Changed on disk]");
            }
            if breadcrumb != read_text(self.labels[1]) {
                set_text(self.labels[1], breadcrumb);
            }
        }
    }

    fn refresh_problems(&mut self) {
        let all = self.collect_all_diagnostics();
        let count = all.len();
        let err_label = format!("{count} err");
        if err_label != read_text(self.errors_badge) {
            set_text(self.errors_badge, err_label);
            unsafe {
                InvalidateRect(self.errors_badge, null(), 1);
            }
        }
        let tab_label = format!("Problems ({count})");
        if tab_label != read_text(self.bottom_tabs[2]) {
            set_text(self.bottom_tabs[2], tab_label);
            unsafe {
                InvalidateRect(self.bottom_tabs[2], null(), 0);
            }
        }
        self.problems_cache.clear();
        for d in all {
            let path = d.file.clone().unwrap_or_else(|| self.options.entry.clone());
            let rel = path
                .strip_prefix(&self.options.root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            let loc = format!("{rel}:{}", d.line);
            self.problems_cache
                .push((loc, d.message, path, d.line, d.col));
        }
        unsafe {
            SendMessageW(self.problems_list, WM_SETREDRAW, 0, 0);
            SendMessageW(self.problems_list, LB_RESETCONTENT, 0, 0);
            for (loc, msg, _, _, _) in &self.problems_cache {
                let row_str = format!("{loc}  {msg}");
                SendMessageW(
                    self.problems_list,
                    LB_ADDSTRING,
                    0,
                    wide(row_str).as_ptr() as isize,
                );
            }
            SendMessageW(self.problems_list, WM_SETREDRAW, 1, 0);
            InvalidateRect(self.problems_list, null(), 1);
        }
    }

    fn active_ext(&self) -> &str {
        self.active
            .and_then(|i| self.documents.get(i))
            .and_then(|d| d.path.extension())
            .and_then(OsStr::to_str)
            .unwrap_or("")
    }

    fn active_error_lines(&self) -> Vec<i32> {
        let Some(active_path) = self.active.and_then(|i| self.documents.get(i)).map(|d| &d.path)
        else {
            return Vec::new();
        };
        let mut lines: Vec<i32> = self
            .diagnostics
            .iter()
            .filter(|d| d.file.as_ref() == Some(active_path))
            .map(|d| d.line as i32)
            .collect();
        if let Some(lsp_items) = self.lsp_diagnostics.get(active_path) {
            for item in lsp_items {
                let line = item.line as i32;
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
        }
        lines
    }

    fn diagnostic_on_line(&self, line: i32) -> Option<&Diagnostic> {
        let active_path = self.active.and_then(|i| self.documents.get(i)).map(|d| &d.path)?;
        self.diagnostics
            .iter()
            .find(|d| d.file.as_ref() == Some(active_path) && d.line as i32 == line)
            .or_else(|| {
                self.lsp_diagnostics
                    .get(active_path)
                    .and_then(|items| items.iter().find(|d| d.line as i32 == line))
            })
    }

    fn collect_all_diagnostics(&self) -> Vec<Diagnostic> {
        if !self.diagnostics.is_empty() {
            return self.diagnostics.clone();
        }
        let mut all = Vec::new();
        if let Some(active_path) = self.active.and_then(|i| self.documents.get(i)).map(|d| &d.path) {
            if let Some(items) = self.lsp_diagnostics.get(active_path) {
                all.extend(items.iter().cloned());
            }
        }
        for (path, items) in &self.lsp_diagnostics {
            if self.active.and_then(|i| self.documents.get(i)).is_some_and(|d| &d.path == path) {
                continue;
            }
            all.extend(items.iter().cloned());
        }
        all
    }

    fn refresh_project_files(&mut self) {
        self.paths = project_files(&self.options.root, self.show_generated);
        self.refresh_tree();
    }

    fn refresh_open_files(&mut self) {
        self.capture_editor();
        let mut updated = false;
        for (index, document) in self.documents.iter_mut().enumerate() {
            if document.refresh_from_disk(&self.options.root).unwrap_or(false) {
                if self.active == Some(index) {
                    updated = true;
                } else if document.disk.is_some() {
                    if let Some(lsp) = self.lsp.as_mut() {
                        lsp.sync_document(&document.path, &document.text);
                    }
                }
            }
        }
        if updated {
            self.display_tab();
        }
    }

    fn refresh_tree(&mut self) {
        let search = read_text(self.search).trim().to_lowercase();
        self.rows = FileTree::rows(&self.paths, &self.options.root, &self.expanded, &search);
        unsafe {
            let top = SendMessageW(self.files, LB_GETTOPINDEX, 0, 0);
            SendMessageW(self.files, WM_SETREDRAW, 0, 0);
            SendMessageW(self.files, LB_RESETCONTENT, 0, 0);
            for row in &self.rows {
                let label = wide(
                    row.path
                        .strip_prefix(&self.options.root)
                        .unwrap_or(&row.path),
                );
                SendMessageW(self.files, LB_ADDSTRING, 0, label.as_ptr() as isize);
            }
            self.select_tree_row();
            SendMessageW(self.files, LB_SETTOPINDEX, top.max(0) as usize, 0);
            SendMessageW(self.files, WM_SETREDRAW, 1, 0);
            InvalidateRect(self.files, null(), 1);
        }
    }

    fn select_tree_row(&self) {
        let index = self
            .tree_selection
            .as_ref()
            .and_then(|path| self.rows.iter().position(|row| row.path == *path));
        unsafe {
            SendMessageW(self.files, LB_SETCURSEL, index.unwrap_or(usize::MAX), 0);
        }
    }

    fn expand_ancestors(&mut self, path: &Path) -> bool {
        let Some(parent) = path.parent().filter(|parent| parent.starts_with(&self.options.root)) else {
            return false;
        };
        let mut expanded = false;
        for ancestor in parent.ancestors().take_while(|p| *p != self.options.root) {
            expanded |= self.expanded.insert(ancestor.to_path_buf());
        }
        expanded
    }

    fn open(&mut self, path: PathBuf) -> Result<()> {
        let index = if let Some(index) = self
            .documents
            .iter()
            .position(|document| document.path == path)
        {
            index
        } else {
            self.documents
                .push(Document::load(path.clone(), &self.options.root)?);
            self.documents.len() - 1
        };
        if self.expand_ancestors(&path) {
            self.refresh_tree();
        }
        if self.active == Some(index) {
            self.tree_selection = Some(self.documents[index].path.clone());
            self.select_tree_row();
        } else {
            self.switch_tab(index);
        }
        Ok(())
    }

    fn capture_editor(&mut self) {
        let Some(document) = self.active.and_then(|i| self.documents.get_mut(i)) else {
            return;
        };
        if document.disk.is_some() {
            document.text = self.editor.source_text();
        }
        document.selection = self.editor.selection();
        document.first_line = self.editor.first_visible_line();
    }

    fn switch_tab(&mut self, index: usize) {
        if self.active != Some(index) {
            self.capture_editor();
            self.active = Some(index);
            self.display_tab();
        }
    }

    fn display_tab(&mut self) {
        let path = self.active.map(|index| self.documents[index].path.clone());
        let previous_editor = self.editor.hwnd;
        let mut switched = false;
        if self.editor_path != path {
            switched = true;
            let previous_path = std::mem::replace(&mut self.editor_path, path.clone());
            let previous_stays_open = previous_path.as_ref().is_some_and(|path| self.documents.iter().any(|doc| &doc.path == path));
            let parked = path.as_ref().and_then(|path| self.parked_editors.remove(path));
            if previous_stays_open || parked.is_some() {
                unsafe {
                    ShowWindow(previous_editor, SW_HIDE);
                    SetWindowLongPtrW(previous_editor, GWLP_ID, 0);
                }
                let next = parked.unwrap_or_else(|| unsafe { create_editor(self.window, self.mono) });
                let previous = std::mem::replace(&mut self.editor, next);
                if previous_stays_open {
                    self.parked_editors.insert(previous_path.unwrap(), previous);
                }
                unsafe { SetWindowLongPtrW(self.editor.hwnd, GWLP_ID, ids::EDITOR as isize); }
            }
        }
        self.parked_editors.retain(|path, _| self.documents.iter().any(|document| &document.path == path));
        let document = self.active.and_then(|index| self.documents.get(index));
        let mut location = OsString::new();
        let mut selection = (0, 0);
        let mut first_line = 0;
        let mut text = "Open a file from Explorer.".to_owned();
        let mut ext = String::new();
        let mut dirty = false;
        if let Some(document) = document {
            location = document
                .path
                .strip_prefix(&self.options.root)
                .unwrap_or(&document.path)
                .into();
            text = document.text.clone();
            selection = document.selection;
            first_line = document.first_line;
            ext = document
                .path
                .extension()
                .and_then(OsStr::to_str)
                .unwrap_or("")
                .to_string();
            dirty = document.dirty();
        }
        unsafe {
            let readonly = document.is_none_or(|doc| doc.disk.is_none());
            SendMessageW(self.editor.hwnd, EM_SETREADONLY, usize::from(readonly), 0);
        }
        let error_lines = self.active_error_lines();
        if self.editor.source_text() != text {
            self.editor.set_text_and_highlight_with_errors(&text, &ext, selection, first_line, dirty, &error_lines);
        } else {
            self.editor.refresh_theme(&ext, &error_lines);
        }
        if switched {
            if self.editor.zoom_percent != self.settings.zoom { self.editor.set_zoom(self.settings.zoom); }
            if self.editor.word_wrap != self.settings.word_wrap { self.editor.set_word_wrap(self.settings.word_wrap); }
            apply_dark_scrollbars(self.editor.hwnd);
        }
        let source_header = if document.is_some_and(|d| d.path == self.options.entry) {
            format!("{}  [ENTRY]", location.to_string_lossy())
        } else {
            location.to_string_lossy().into_owned()
        };
        set_text(self.labels[1], source_header);
        self.tree_selection = document.map(|doc| doc.path.clone());
        self.select_tree_row();
        self.refresh_tabs();
        self.update_location();
        self.highlight_deadline = None;
        self.lsp_sync_deadline = None;
        if let (Some(lsp), Some(doc)) = (self.lsp.as_mut(), self.active.and_then(|i| self.documents.get(i))) {
            if doc.disk.is_some() {
                lsp.sync_document(&doc.path, &doc.text);
            }
        }
        unsafe {
            InvalidateRect(self.gutter, null(), 0);
        }
        if previous_editor != self.editor.hwnd {
            self.place();
            if !matches!(self.layout, Layout::Scene | Layout::Ui) {
                unsafe { SetFocus(self.editor.hwnd); }
            }
        }
    }

    fn refresh_tabs(&mut self) {
        self.tab_offset = self
            .tab_offset
            .min(self.documents.len().saturating_sub(self.tab_count));
        if let Some(index) = self.active {
            if index < self.tab_offset {
                self.tab_offset = index;
            }
            if index >= self.tab_offset + self.tab_count {
                self.tab_offset = index + 1 - self.tab_count;
            }
        }
        for (slot, child) in self.tab_buttons.into_iter().enumerate() {
            let index = self.tab_offset + slot;
            let document = self.documents.get(index).filter(|_| slot < self.tab_count);
            unsafe {
                ShowWindow(
                    child,
                    if document.is_some() && !matches!(self.layout, Layout::Scene | Layout::Ui) { SW_SHOWNA } else { SW_HIDE },
                );
            }
            if let Some(document) = document {
                let name = document.path.file_name().unwrap().to_string_lossy();
                let dirty = if self.active == Some(index) {
                    document.disk.is_some() && self.editor.source_text() != document.original
                } else {
                    document.dirty()
                };
                let label = if dirty {
                    format!("* {name}")
                } else {
                    name.into_owned()
                };
                if read_text(child) != label {
                    set_text(child, label);
                }
                unsafe {
                    InvalidateRect(child, null(), 0);
                }
            }
        }
        unsafe {
            ShowWindow(
                self.close_tab,
                if self.active.is_some() && self.layout != Layout::Scene { SW_SHOWNA } else { SW_HIDE },
            );
            ShowWindow(
                self.more_tabs,
                if self.documents.len() > self.tab_count && self.layout != Layout::Scene {
                    SW_SHOWNA
                } else {
                    SW_HIDE
                },
            );
        }
    }

    fn refresh_scene_tabs(&self) {
        let show = self.layout == Layout::Scene;
        for (slot, child) in self.scene_tab_buttons.into_iter().enumerate() {
            let tab = self.scene_tabs.get(slot).filter(|_| show);
            unsafe { ShowWindow(child, if tab.is_some() { SW_SHOWNA } else { SW_HIDE }); }
            if let Some(path) = tab {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                if read_text(child) != name {
                    set_text(child, name);
                }
                unsafe { InvalidateRect(child, null(), 0); }
            }
        }
        unsafe {
            ShowWindow(self.scene_open_button, if show { SW_SHOWNA } else { SW_HIDE });
            ShowWindow(self.scene_close_button, if show && self.scene_tabs.len() > 1 { SW_SHOWNA } else { SW_HIDE });
        }
    }

    fn preview_entry(&self) -> PathBuf {
        self.active_scene_tab
            .and_then(|i| self.scene_tabs.get(i))
            .filter(|p| !p.to_string_lossy().to_ascii_lowercase().ends_with(".zscene.zen"))
            .cloned()
            .unwrap_or_else(|| self.options.entry.clone())
    }

    fn preview_cache_dir(&self, entry: &Path) -> Option<PathBuf> {
        use std::hash::{Hash, Hasher};
        let mut key = std::collections::hash_map::DefaultHasher::new();
        entry.hash(&mut key);
        self.run_profile.working_dir.hash(&mut key);
        self.run_profile.arguments.hash(&mut key);
        Some(self.session.join("preview-cache").join(format!("{:016x}", key.finish())))
    }

    fn preview_cache_fresh(&self, entry: &Path, dir: &Path) -> bool {
        let Some(stem) = entry.file_stem() else { return false; };
        let mut exe = stem.to_os_string();
        exe.push(".exe");
        let exe_path = dir.join(&exe);
        let Ok(exe_meta) = fs::metadata(&exe_path) else { return false; };
        let Ok(exe_time) = exe_meta.modified() else { return false; };
        let scene_edits = self.options.root.join(SCENE_EDITS_FILE);
        for path in crate::project::project_files(&self.options.root, false).files {
            let is_reusable = path.file_name().and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().ends_with(".zscene.zen"));
            if path == scene_edits || is_reusable || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zen")) {
                continue;
            }
            if let Ok(meta) = fs::metadata(&path) {
                if meta.modified().is_ok_and(|t| t > exe_time) {
                    return false;
                }
            }
        }
        true
    }

    fn open_scene_tab(&mut self, path: PathBuf) -> Result<()> {
        if let Some(existing) = self.scene_tabs.iter().position(|p| p == &path) {
            return self.switch_scene_tab(existing);
        }
        if self.scene_tabs.len() >= ids::SCENE_TAB_SLOTS {
            self.scene_tabs.pop();
        }
        self.scene_tabs.push(path);
        let index = self.scene_tabs.len() - 1;
        self.switch_scene_tab(index)
    }

    fn switch_scene_tab(&mut self, index: usize) -> Result<()> {
        let Some(path) = self.scene_tabs.get(index).cloned() else { return Ok(()); };
        self.active_scene_tab = Some(index);
        self.refresh_scene_tabs();
        let is_reusable = path.to_string_lossy().to_ascii_lowercase().ends_with(".zscene.zen");
        if is_reusable {
            if self.scene_preview.is_some() {
                self.stop_runtime();
            }
            self.preview_watch = None;
            self.scene.open_reusable_scene(&path)?;
            set_text(self.status, "Reusable scene loaded directly.");
            return Ok(());
        }
        self.scene.clear_direct_scene();
        if let Some(cache) = self.scene_cache_path() {
            self.scene.show_cached_for(&cache);
        }
        if self.game.is_none() && self.build.is_none() {
            if let Some(dir) = self.preview_cache_dir(&path) {
                if self.preview_cache_fresh(&path, &dir) {
                    if let Some(stem) = path.file_stem() {
                        let mut artifact = stem.to_os_string();
                        artifact.push(".exe");
                        if self.launch_scene_process(&dir, &artifact, true).is_ok() {
                            self.preview_watch = Some(SourceWatch::new(&self.options.root, &path));
                            set_text(self.status, "Loading cached scene preview");
                            return Ok(());
                        }
                    }
                }
            }
            self.preview_watch = None;
        }
        Ok(())
    }

    fn close_scene_tab(&mut self) -> Result<()> {
        let Some(active) = self.active_scene_tab else { return Ok(()); };
        if self.scene_tabs.len() <= 1 { return Ok(()); };
        self.scene_tabs.remove(active);
        let next = active.min(self.scene_tabs.len() - 1);
        self.switch_scene_tab(next)
    }

    fn close_tab_at(&mut self, index: usize) -> Result<()> {
        if index >= self.documents.len() {
            return Ok(());
        }
        self.capture_editor();
        if self.documents[index].dirty() {
            let name = self.documents[index]
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            match self.confirm_save(&format!("Save changes to {name}?")) {
                IDNO => {}
                IDYES => {
                    if let Some(path) = self.save_document(index)? {
                        self.reload_saved_rig(&[path])?;
                    }
                }
                _ => return Ok(()),
            }
        }
        self.documents.remove(index);
        self.active = match self.active {
            None => None,
            Some(act) if act == index => self
                .documents
                .len()
                .checked_sub(1)
                .map(|last| index.min(last)),
            Some(act) if act > index => Some(act - 1),
            Some(act) => Some(act),
        };
        self.display_tab();
        self.checkpoint_drafts();
        Ok(())
    }

    fn close_tab(&mut self) -> Result<()> {
        let Some(index) = self.active else {
            return Ok(());
        };
        self.close_tab_at(index)
    }

    fn close_other_tabs(&mut self, keep_index: usize) -> Result<()> {
        self.capture_editor();
        for i in (0..self.documents.len()).rev() {
            if i != keep_index {
                self.close_tab_at(i)?;
            }
        }
        Ok(())
    }

    fn confirm_save(&self, question: &str) -> i32 {
        unsafe {
            MessageBoxW(
                self.window,
                wide(question).as_ptr(),
                wide("Unsaved changes").as_ptr(),
                MB_YESNOCANCEL | MB_ICONQUESTION,
            )
        }
    }

    fn more_tabs(&mut self) {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            for (index, document) in self.documents.iter().enumerate() {
                let path = document
                    .path
                    .strip_prefix(&self.options.root)
                    .unwrap_or(&document.path);
                AppendMenuW(
                    menu,
                    if self.active == Some(index) {
                        MF_CHECKED
                    } else {
                        MF_STRING
                    },
                    index + 1,
                    wide(path).as_ptr(),
                );
            }
            let mut rect = RECT::default();
            GetWindowRect(self.more_tabs, &mut rect);
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY,
                rect.left,
                rect.bottom,
                0,
                self.window,
                null(),
            );
            DestroyMenu(menu);
            if choice > 0 {
                self.switch_tab(choice as usize - 1);
            }
        }
    }

    fn confirm(&mut self) -> Result<bool> {
        self.capture_editor();
        if !self.documents.iter().any(Document::dirty) {
            return Ok(true);
        }
        match self.confirm_save("Save changes in the open tabs before continuing?") {
            IDYES => {
                self.save_all()?;
                Ok(true)
            }
            IDNO => Ok(true),
            _ => Ok(false),
        }
    }

    fn save(&mut self) -> Result<Option<PathBuf>> {
        self.capture_editor();
        let Some(index) = self.active else {
            return Ok(None);
        };
        self.save_document(index)
    }

    fn save_as(&mut self) -> Result<()> {
        self.capture_editor();
        let Some(index) = self.active else { return Ok(()); };
        let document = &self.documents[index];
        if document.disk.is_none() { return Err("This tab has no editable text.".into()); }
        let Some(path) = choose_save_path(self.window, &document.path) else { return Ok(()); };
        let canonical = fs::canonicalize(&path).ok();
        let matches_path = |current: &Path| path == current || canonical.as_ref().is_some_and(|path| {
            fs::canonicalize(current).is_ok_and(|current| current == *path)
        });
        if matches_path(&document.path) { return self.click(ids::SAVE); }
        if self.documents.iter().any(|doc| matches_path(&doc.path)) {
            return Err("Close the destination tab before saving over it.".into());
        }
        self.documents[index] = document.save_as(path.clone(), &self.options.root)?;
        self.expand_ancestors(&path);
        self.refresh_project_files();
        self.display_tab();
        self.log("Editor", &format!("Saved {}", path.display()));
        self.git_poller.refresh(&self.options.root);
        self.checkpoint_drafts();
        Ok(())
    }

    fn save_document(&mut self, index: usize) -> Result<Option<PathBuf>> {
        let document = &mut self.documents[index];
        if !document.save()? {
            return Ok(None);
        }
        let path = document.path.clone();
        let saved_text = document.text.clone();
        if self.active == Some(index) {
            unsafe {
                SendMessageW(self.editor.hwnd, EM_SETMODIFY, 0, 0);
            }
        }
        if let Some(lsp) = self.lsp.as_mut() {
            lsp.did_save(&path, &saved_text);
        }
        self.refresh_tabs();
        self.git_poller.refresh(&self.options.root);
        self.log("Editor", &format!("Saved {}", path.display()));
        Ok(Some(path))
    }

    fn save_all(&mut self) -> Result<Vec<PathBuf>> {
        self.capture_editor();
        let mut saved = Vec::new();
        for index in 0..self.documents.len() {
            if let Some(path) = self.save_document(index)? {
                saved.push(path);
            }
        }
        Ok(saved)
    }

    fn reload_saved_rig(&mut self, saved: &[PathBuf]) -> Result<()> {
        if self.options.assets.as_ref().is_some_and(|(mesh, rig)| {
            saved.contains(mesh) || rig.as_ref().is_some_and(|rig| saved.contains(rig))
        }) {
            self.start_rig()?;
        }
        Ok(())
    }

    fn reload_active_tab(&mut self) -> Result<()> {
        let Some(index) = self.active else {
            return Ok(());
        };
        self.capture_editor();
        if self.documents[index].dirty()
            && !confirm_yes_no(
                self.window,
                "Reload from disk",
                "Discard unsaved edits in this tab and reload from disk?",
            )
        {
            return Ok(());
        }
        self.documents[index].reload(&self.options.root)?;
        self.display_tab();
        self.checkpoint_drafts();
        Ok(())
    }

    fn compare_with_disk(&mut self) -> Result<()> {
        self.capture_editor();
        let Some(document) = self.active.and_then(|index| self.documents.get(index)) else {
            return Ok(());
        };
        if document.disk.is_none() { return Err("Open an editable text file to compare it with disk.".into()); }
        let (disk, description) = match Document::load(document.path.clone(), &self.options.root) {
            Ok(version) if version.disk.is_some() => (version.text, ""),
            Ok(_) => ("The disk version is outside Studio's editable text formats.".to_owned(), "Disk version unavailable for text comparison"),
            Err(error) if error.downcast_ref::<std::io::Error>().is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) => {
                ("The file was removed from disk.".to_owned(), "File missing on disk")
            }
            Err(error) => return Err(error),
        };
        let first = disk.split('\n').zip(document.text.split('\n')).take_while(|(disk, local)| disk == local).count();
        let description = if !description.is_empty() {
            description.to_owned()
        } else if disk == document.text {
            "Both versions match".to_owned()
        } else {
            format!("First differing line   {}", first + 1)
        };
        let name = document.path.file_name().unwrap_or_default().to_string_lossy();
        workspace_dialog::compare(self.window, &format!("{name}   ·   {description}"), &disk, &document.text,
            if disk == document.text { 0 } else { first.saturating_sub(3) as i32 }, self.font, self.mono);
        Ok(())
    }

    fn restore_drafts(&mut self) -> usize {
        match self.load_drafts() {
            Ok(count) => count,
            Err(error) => {
                self.log("Recovery", &format!("Could not restore unsaved work. {error}"));
                0
            }
        }
    }

    fn load_drafts(&mut self) -> Result<usize> {
        self.recovery = Recovery::open(&self.options.root)?;
        self.recovery_error = None;
        let Some(recovery) = self.recovery.as_ref() else { return Ok(0); };
        let mut recovered = recovery.recover()?;
        let mut count = 0;
        let mut newest_tab = None;
        for draft in std::mem::take(&mut recovered.drafts) {
            if let Some(document) = Document::restore_draft(draft, &self.options.root) {
                let path = document.path.clone();
                if let Some(index) = self.documents.iter().position(|doc| doc.path == path) {
                    self.documents[index] = document;
                    newest_tab = Some(index);
                } else {
                    newest_tab = Some(self.documents.len());
                    self.documents.push(document);
                }
                self.expand_ancestors(&path);
                count += 1;
            }
        }
        if count > 0 {
            if let Some(index) = newest_tab {
                self.active = Some(index);
                self.display_tab();
            }
            let summary = format!("Recovered {count} unsaved draft(s)");
            set_text(self.status, &summary);
            self.log("Recovery", &summary);
        }
        self.recovery.as_mut().unwrap().checkpoint(&self.documents)?;
        for backup in recovered.finish()? {
            self.log("Recovery", &format!("An alternate draft was preserved at {}", backup.display()));
        }
        Ok(count)
    }

    fn checkpoint_drafts(&mut self) {
        let Some(recovery) = self.recovery.as_mut() else { return; };
        match recovery.checkpoint(&self.documents) {
            Ok(()) => self.recovery_error = None,
            Err(error) => {
                let message = error.to_string();
                if self.recovery_error.as_ref() != Some(&message) {
                    self.log("Recovery", &format!("Could not back up unsaved work. {message}"));
                    self.recovery_error = Some(message);
                }
            }
        }
    }

    fn format_active_document(&mut self) -> Result<()> {
        let Some(index) = self.active else {
            return Ok(());
        };
        self.capture_editor();
        let doc = &self.documents[index];
        if doc.disk.is_none() {
            return Ok(());
        }
        if doc.path.extension().and_then(OsStr::to_str) != Some("zen") {
            self.log("Format", "Formatter supports .zen source files.");
            return Ok(());
        }
        let temp_file = self.session.join("format_tmp.zen");
        fs::create_dir_all(&self.session)?;
        fs::write(&temp_file, &doc.text)?;
        let out = self
            .command()
            .arg("format")
            .arg(&temp_file)
            .creation_flags(CREATE_NO_WINDOW)
            .output()?;
        let _ = fs::remove_file(&temp_file);
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            set_text(self.status, "Format failed · check syntax");
            if !err.is_empty() {
                self.log("Format", &err);
            }
            return Ok(());
        }
        let formatted = normalized(&String::from_utf8_lossy(&out.stdout));
        if formatted != doc.text && !formatted.is_empty() {
            self.editor.replace_all_preserving_cursor(&formatted, "zen");
            self.capture_editor();
            self.refresh_tabs();
            set_text(self.status, "Formatted active .zen buffer");
        } else {
            set_text(self.status, "Already formatted");
        }
        Ok(())
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.options.compiler);
        command.current_dir(&self.options.root);
        command
    }

    fn start_build(&mut self, mode: BuildMode) {
        if self.build.is_some() && self.build_mode == BuildMode::Preview && mode != BuildMode::Preview {
            self.cancel_build();
            self.preview_watch = None;
        }
        if self.build.is_some() {
            if mode == BuildMode::Run {
                self.queued = true;
            } else {
                self.log("Studio", "A build is already in progress.");
            }
            return;
        }
        self.diagnostics.clear();
        self.build_error_detail = None;
        self.diag_index = 0;
        self.refresh_problems();
        if let Err(error) = self.begin_build(mode) {
            if mode == BuildMode::Preview && self.scene_preview.is_none() {
                self.scene.disconnect("Scene preview could not start. See Output or Problems.");
            }
            self.show_build_error(&error.to_string());
        }
    }

    fn begin_build(&mut self, mode: BuildMode) -> Result<()> {
        let export_preset = (mode == BuildMode::Build).then(|| self.pending_export.as_ref()).flatten();
        let entry = if mode == BuildMode::Preview {
            self.preview_entry()
        } else if let Some(p) = export_preset.filter(|p| !p.entry.is_empty()) {
            self.options.root.join(&p.entry)
        } else {
            self.options.entry.clone()
        };
        if entry.as_os_str().is_empty() {
            return Err("Open a Zenith source file, then choose Run > Set Active File as Entry.".into());
        }
        let candidate = self.session.join("candidate");
        remove_if_present(&candidate)?;
        let mut profile = self.run_profile.clone();
        if mode == BuildMode::Preview {
            profile.target = Target::Desktop;
        } else if let Some(p) = export_preset {
            profile.target = match p.target {
                ExportTarget::WindowsDesktop => Target::Desktop,
                ExportTarget::Web => Target::Web,
            };
        }
        profile.validate(&self.options.root)?;
        let configuration = if mode == BuildMode::Build && export_preset.is_none_or(|p| p.release_mode) {
            "release"
        } else {
            "dev"
        };
        let mut command = self.command();
        command.arg("build").arg(&entry)
            .args(["--device", profile.target.name(), "--profile", configuration])
            .arg("--output-dir").arg(candidate);
        self.build = Some(Process::start(&mut command)?);
        self.build_mode = mode;
        self.build_entry = entry;
        self.build_profile = profile;
        self.log("Studio", &format!("Compiler {}", self.options.compiler.display()));
        self.build_started = Some(Instant::now());
        set_text(self.status, match mode {
            BuildMode::Run => "Building game",
            BuildMode::Build => "Building release",
            BuildMode::Preview => "Building Scene preview",
        });
        unsafe {
            InvalidateRect(self.run_button, null(), 0);
            InvalidateRect(self.gutter, null(), 0);
        }
        Ok(())
    }

    fn start_rig(&mut self) -> Result<()> {
        if let Some((mesh, rig)) = &self.options.assets {
            if let Some(mut process) = self.rig.take() {
                process.stop();
            }
            set_text(self.rig_view, "Loading character preview…");
            let mut command = self.command();
            command.args(["devtools", "rig"]).arg(mesh);
            command.args(rig.iter());
            self.rig = Some(Process::start_embedded(&mut command, self.rig_view)?);
        }
        Ok(())
    }

    fn stop_runtime(&mut self) {
        if let Some(mut game) = self.game.take() {
            game.stop();
            let _ = Process::poll(&mut Some(game), |chunk| self.append_game_output(&chunk));
        }
        if let Some(slot) = self.runtime_slot.take() {
            let runtime = self.runtime_path(slot);
            if let Some(mut preview) = self.scene_preview.take() {
                if fs::write(runtime.join("preview-stop"), []).is_ok() {
                    preview.wait_for_exit(Duration::from_millis(150));
                }
                preview.stop();
            }
            let _ = remove_if_present(&runtime);
        }
        self.end_game_output();
        self.paused = false;
        self.scene.disconnect("Refreshing the scene preview...");
        set_text(self.pause_button, "Pause");
        unsafe {
            InvalidateRect(self.run_button, null(), 0);
        }
    }

    fn cancel_build(&mut self) {
        self.queued = false;
        self.build_started = None;
        if let Some(mut build) = self.build.take() {
            build.stop();
            let _ = remove_if_present(&self.session.join("candidate"));
        }
    }

    fn stop_project_tasks(&mut self) {
        self.source_watch = None;
        self.preview_watch = None;
        self.open_web = false;
        self.cancel_build();
        self.stop_runtime();
        self.clear_build_error();
        if let Some(mut test) = self.test.take() {
            test.stop();
        }
        self.test_entry = None;
    }

    fn build_done(&mut self, status: ExitStatus) {
        let elapsed_note = self.build_started.take()
            .map(|t| format!(" in {:.1}s", t.elapsed().as_secs_f32()))
            .unwrap_or_default();
        let candidate = self.session.join("candidate");
        if !status.success() {
            if self.build_mode == BuildMode::Preview && self.scene_preview.is_none() {
                self.scene.disconnect("Scene preview build failed. See Output or Problems.");
            }
            self.show_build_error(&format!("Compiler {status}{elapsed_note}"));
        } else if self.build_mode == BuildMode::Build || !self.queued {
            if let Err(error) = self.publish_build(&candidate, &elapsed_note) {
                if self.build_mode == BuildMode::Preview && self.scene_preview.is_none() {
                    self.scene.disconnect("Scene preview launch failed. See Output or Problems.");
                }
                self.show_build_error(&error.to_string());
            }
        }
        let _ = remove_if_present(&candidate);
        if std::mem::take(&mut self.queued) {
            self.start_build(BuildMode::Run);
        }
    }

    fn show_build_error(&mut self, message: &str) {
        self.log("Studio", &format!("Build failed. {message}"));
        let detail = self.diagnostics.iter()
            .find(|diag| diag.message.to_ascii_lowercase().contains("error"))
            .map(|diag| diag.message.as_str())
            .or(self.build_error_detail.as_deref())
            .unwrap_or(message);
        set_text(self.build_error, format!("  Build failed  ·  {detail}"));
        self.build_failed = true;
        set_text(self.status, if self.game.is_some() {
            "Build failed. Previous game still running."
        } else {
            "Build failed. See Output or Problems."
        });
        self.bottom_tab = if self.diagnostics.is_empty() { BottomTab::Output } else { BottomTab::Problems };
        self.output_visible = true;
        self.place();
        let ext = self.active_ext().to_string();
        let errs = self.active_error_lines();
        self.editor.rehighlight(&ext, &errs);
        self.refresh_problems();
        unsafe {
            InvalidateRect(self.gutter, null(), 0);
        }
    }

    fn clear_build_error(&mut self) {
        if std::mem::take(&mut self.build_failed) {
            self.place();
        }
    }

    fn runtime_path(&self, slot: bool) -> PathBuf {
        self.session.join(if slot { "runtime-b" } else { "runtime-a" })
    }

    fn scene_cache_path(&self) -> Option<PathBuf> {
        use std::hash::{Hash, Hasher};
        let mut key = std::collections::hash_map::DefaultHasher::new();
        self.preview_entry().hash(&mut key);
        self.run_profile.working_dir.hash(&mut key);
        self.run_profile.arguments.hash(&mut key);
        crate::session::workspace_storage(&self.options.root, "scene-previews", &format!("{:016x}.tsv", key.finish()))
    }

    fn stop_play(&mut self) {
        // Reuse the running binary for the editing preview. It loads the authored scene and saved edits again.
        if self.scene_is_visible() && self.game.is_some() && self.build.is_none()
            && !self.build_failed && self.test.is_none()
        {
            if let (Some(slot), Some(stem)) = (self.runtime_slot, self.options.entry.file_stem()) {
                let mut artifact = stem.to_os_string();
                artifact.push(".exe");
                match self.launch_scene_process(&self.runtime_path(slot), &artifact, true) {
                    Ok(()) => {
                        self.preview_watch = self.source_watch.take();
                        set_text(self.status, "Loading scene preview");
                        return;
                    }
                    Err(error) => self.log("Scene Preview", &error.to_string()),
                }
            }
        }
        self.stop_project_tasks();
        set_text(self.status, "Stopped");
    }

    fn publish_build(&mut self, candidate: &Path, elapsed_note: &str) -> Result<()> {
        let configuration = if self.build_mode == BuildMode::Build && self.pending_export.as_ref().is_none_or(|p| p.release_mode) {
            "release"
        } else {
            "dev"
        };
        let destination = self.options.root.join("build").join(configuration);
        let artifact = if self.build_profile.target == Target::Web {
            OsString::from("index.html")
        } else {
            let mut name = self.build_entry.file_stem().ok_or("Invalid build entry name")?.to_os_string();
            name.push(".exe");
            name
        };
        if !candidate.join(&artifact).is_file() {
            return Err(format!("Compiler output is missing: {}", artifact.to_string_lossy()).into());
        }

        if self.build_mode == BuildMode::Preview {
            if let Some(cache_dir) = self.preview_cache_dir(&self.build_entry) {
                let _ = remove_if_present(&cache_dir);
                if fs::create_dir_all(&cache_dir).is_ok() {
                    if let Ok(entries) = fs::read_dir(candidate) {
                        for entry in entries.flatten() {
                            if entry.file_type().is_ok_and(|t| t.is_file()) {
                                let _ = fs::copy(entry.path(), cache_dir.join(entry.file_name()));
                            }
                        }
                    }
                }
            }
            self.launch_scene_process(candidate, &artifact, true)?;
            self.clear_build_error();
            set_text(self.status, "Loading scene preview");
            return Ok(());
        }

        // The running executable is a private copy, so Windows can replace the published output.
        publish_output(candidate, &destination, &self.session.join("previous-output"))?;
        self.log("Studio", &format!("Build output {}", destination.display()));
        if self.build_mode == BuildMode::Build {
            self.clear_build_error();
            if let Some(preset) = self.pending_export.take() {
                let exported = package_export_dir(&self.options.root, &destination, &preset)?;
                self.log("Export", &format!("Packaged {} to {}", preset.name, exported.display()));
                set_text(self.status, format!("Exported {} to {}.", preset.name, preset.output_dir));
            } else {
                set_text(self.status, format!("Build succeeded{elapsed_note}. Output in build/release."));
            }
            self.refresh_problems();
            return Ok(());
        }
        if self.build_profile.target == Target::Web {
            if self.open_web {
                open_in_chrome(&destination.join(&artifact))?;
                self.open_web = false;
                set_text(self.status, "Opened game in Chrome. Watching for changes.");
            } else {
                set_text(self.status, "Web build updated. Refresh the game in Chrome.");
            }
            self.clear_build_error();
            return Ok(());
        }

        self.launch_scene_process(&destination, &artifact, false)?;
        self.clear_build_error();
        set_text(self.status, format!("Desktop game launched{elapsed_note}. Watching for changes."));
        self.refresh_problems();
        Ok(())
    }

    fn launch_scene_process(&mut self, source: &Path, artifact: &OsStr, preview: bool) -> Result<()> {
        let slot = !self.runtime_slot.unwrap_or(true);
        let runtime = self.runtime_path(slot);
        remove_if_present(&runtime)?;
        fs::create_dir(&runtime)?;
        let executable = runtime.join(artifact);
        fs::copy(source.join(artifact), &executable)?;
        for file in fs::read_dir(source)? {
            let file = file?;
            if file.path().extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
                && file.file_type()?.is_file()
            {
                fs::copy(file.path(), runtime.join(file.file_name()))?;
            }
        }
        let mut command = self.build_profile.launch(&executable, &self.options.root)?;
        command.env("ZENITH_STUDIO_SCENE", runtime.join(SCENE_FILE));
        command.env("ZENITH_SCENE_EDITS", self.options.root.join(SCENE_EDITS_FILE));
        command.env_remove("ZENITH_STUDIO_PREVIEW");
        let process = if preview {
            command.env("ZENITH_STUDIO_PREVIEW", runtime.join("preview-stop"));
            Process::start(&mut command)
        } else {
            Process::start_game(&mut command)
        };
        let process = match process {
            Ok(game) => game,
            Err(error) => {
                let _ = remove_if_present(&runtime);
                return Err(error.into());
            }
        };
        self.stop_runtime();
        self.runtime_slot = Some(slot);
        if preview { self.scene_preview = Some(process); }
        else { self.game = Some(process); }
        self.scene.connect(preview);
        unsafe {
            InvalidateRect(self.run_button, null(), 0);
        }
        Ok(())
    }

    fn pause(&mut self, paused: bool) {
        if self.game.as_ref().is_some_and(|game| game.send_window_message(WM_APP + 1, usize::from(paused))) {
            self.paused = paused;
            set_text(self.pause_button, if paused { "Resume" } else { "Pause" });
            set_text(self.status, if paused { "Game paused" } else { "Desktop game running" });
        }
    }

    fn jump_to_next_diagnostic(&mut self) -> Result<()> {
        let all = self.collect_all_diagnostics();
        if all.is_empty() {
            set_text(self.status, "No diagnostics to jump to");
            return Ok(());
        }
        let diag = all[self.diag_index % all.len()].clone();
        self.diag_index = (self.diag_index + 1) % all.len();
        if let Some(file) = diag.file {
            if file.is_file() {
                self.open(file)?;
            }
        }
        self.editor.goto_line(diag.line, diag.col);
        unsafe {
            SetFocus(self.editor.hwnd);
            InvalidateRect(self.gutter, null(), 0);
        }
        set_text(self.status, diag.message);
        Ok(())
    }

    fn selected_base_dir(&self) -> PathBuf {
        if let Some(sel) = &self.tree_selection {
            if sel.is_dir() {
                return sel.clone();
            }
            if let Some(parent) = sel.parent() {
                return parent.to_path_buf();
            }
        }
        self.options.root.clone()
    }

    fn action_new_file(&mut self) -> Result<()> {
        let base = self.selected_base_dir();
        let rel_hint = base
            .strip_prefix(&self.options.root)
            .ok()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| format!("{}/", p.to_string_lossy().replace('\\', "/")))
            .unwrap_or_default();
        let initial = format!("{rel_hint}untitled.zen");
        let Some(input) = prompt_text(
            self.window,
            "New File",
            "Enter file path relative to project root:",
            &initial,
            self.font,
        ) else {
            return Ok(());
        };
        let created = create_project_file(&self.options.root, &self.options.root, &input)?;
        self.refresh_project_files();
        self.open(created)?;
        unsafe {
            SetFocus(self.editor.hwnd);
        }
        Ok(())
    }

    fn action_new_folder(&mut self) -> Result<()> {
        let base = self.selected_base_dir();
        let rel_hint = base
            .strip_prefix(&self.options.root)
            .ok()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| format!("{}/", p.to_string_lossy().replace('\\', "/")))
            .unwrap_or_default();
        let Some(input) = prompt_text(
            self.window,
            "New Folder",
            "Enter folder path relative to project root:",
            &format!("{rel_hint}new_folder"),
            self.font,
        ) else {
            return Ok(());
        };
        let created = create_project_folder(&self.options.root, &self.options.root, &input)?;
        self.expand_ancestors(&created);
        self.expanded.insert(created.clone());
        self.tree_selection = Some(created);
        self.refresh_project_files();
        Ok(())
    }

    fn action_rename_entry(&mut self, target: PathBuf) -> Result<()> {
        let old_name = target
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let Some(new_name) = prompt_text(
            self.window,
            "Rename",
            &format!("Rename {old_name} to:"),
            &old_name,
            self.font,
        ) else {
            return Ok(());
        };
        self.capture_editor();
        let renamed = rename_project_entry(&self.options.root, &target, &new_name)?;
        let remap = |path: &Path| {
            path.strip_prefix(&target).ok().map(|relative| {
                if relative.as_os_str().is_empty() {
                    renamed.clone()
                } else {
                    renamed.join(relative)
                }
            })
        };
        if let Some(entry) = remap(&self.options.entry) {
            self.cancel_build();
            self.options.entry = entry;
        }
        let mut changed_profile = false;
        if let Some(entry) = self.run_profile.entry.as_deref().and_then(remap) {
            self.run_profile.entry = Some(entry);
            changed_profile = true;
        }
        if let Some(directory) = self.run_profile.working_dir.as_deref().and_then(remap) {
            self.run_profile.working_dir = Some(directory);
            changed_profile = true;
        }
        if let Some(path) = self.editor_path.as_deref().and_then(remap) {
            self.editor_path = Some(path);
        }
        self.parked_editors = std::mem::take(&mut self.parked_editors).into_iter()
            .map(|(path, editor)| (remap(&path).unwrap_or(path), editor)).collect();
        for doc in &mut self.documents {
            if let Some(path) = remap(&doc.path) {
                self.lsp_diagnostics.remove(&doc.path);
                doc.path = path;
            }
        }
        self.expanded = self.expanded.drain().map(|path| remap(&path).unwrap_or(path)).collect();
        self.paths = project_files(&self.options.root, self.show_generated);
        self.display_tab();
        self.expand_ancestors(&renamed);
        self.tree_selection = Some(renamed);
        self.refresh_tree();
        self.refresh_problems();
        self.checkpoint_drafts();
        if changed_profile { self.run_profile.save(&self.options.root)?; }
        Ok(())
    }

    fn action_delete_entry(&mut self, target: PathBuf) -> Result<()> {
        if self.options.entry.starts_with(&target) {
            return Err("Cannot delete the active run entry file. Switch entry first.".into());
        }
        self.capture_editor();
        if self.documents.iter().any(|doc| doc.path.starts_with(&target) && doc.dirty()) {
            return Err("Save or close the unsaved tabs under this path before deleting it.".into());
        }
        let label = target
            .strip_prefix(&self.options.root)
            .unwrap_or(&target)
            .display();
        if !confirm_yes_no(
            self.window,
            "Delete",
            &format!("Permanently delete '{label}'?"),
        ) {
            return Ok(());
        }
        if target.is_dir() {
            fs::remove_dir_all(&target)?;
        } else {
            fs::remove_file(&target)?;
        }
        for idx in (0..self.documents.len()).rev() {
            if self.documents[idx].path.starts_with(&target) {
                self.lsp_diagnostics.remove(&self.documents[idx].path);
                self.documents.remove(idx);
                if self.active == Some(idx) {
                    self.active = self.documents.len().checked_sub(1).map(|l| idx.min(l));
                } else if let Some(act) = self.active.as_mut() {
                    if *act > idx {
                        *act -= 1;
                    }
                }
            }
        }
        self.refresh_project_files();
        self.display_tab();
        self.refresh_problems();
        Ok(())
    }

    fn action_open_project(&mut self) -> Result<()> {
        if let Some(folder) = choose_folder(self.window, "Open Folder") {
            let entry = workspace_entry(&folder);
            self.switch_project(folder, entry)?;
        }
        Ok(())
    }

    fn action_new_project(&mut self) -> Result<()> {
        if self.create.is_some() { return Ok(()); }
        let parent = self.options.root.parent().unwrap_or(&self.options.root).display().to_string();
        let fields = [
            Field { label: "Project name", value: "my_game", choices: &[] },
            Field { label: "Parent folder", value: &parent, choices: &[] },
            Field { label: "Template", value: "game", choices: &["game", "package", "app"] },
        ];
        let platforms = [
            ("Windows", "windows"), ("Linux", "linux"), ("macOS", "mac"),
            ("Android", "android"), ("iOS", "ios"), ("Web", "web"),
        ];
        let labels = platforms.map(|(label, _)| label);
        let Some((values, checked)) = workspace_dialog::form(
            self.window, "New Zenith Project", "Choose the platforms to include in your project.",
            &fields, &labels, self.font,
        ) else {
            return Ok(());
        };
        let platforms = platforms.into_iter().zip(checked)
            .filter_map(|((_, platform), checked)| checked.then_some(platform))
            .collect::<Vec<_>>().join(",");
        let name = values[0].trim();
        let parent = values[1].trim();
        if name.is_empty() || parent.is_empty() || Path::new(name).components().count() != 1 {
            return Err("Enter a project folder name and an existing parent folder.".into());
        }
        let parent = std::path::absolute(parent)?;
        if !parent.is_dir() { return Err("The parent folder does not exist.".into()); }
        let project = crate::project::resolve_safe_child(&parent, &parent, name)?;
        fs::create_dir(&project).map_err(|error| format!("Could not create {}. {error}", project.display()))?;
        let mut command = self.command();
        command.current_dir(&project).args(["create", ".", "--template", &values[2], "--platforms", &platforms]);
        self.create = match Process::start(&mut command) {
            Ok(process) => Some(process),
            Err(error) => {
                let _ = fs::remove_dir(&project);
                return Err(error.into());
            }
        };
        self.new_project = Some((self.options.root.clone(), project));
        self.bottom_tab = BottomTab::Output;
        self.output_visible = true;
        self.place();
        set_text(self.status, "Creating Zenith project");
        Ok(())
    }

    fn configure_run(&mut self) -> Result<()> {
        let relative = |path: &Path| path.strip_prefix(&self.options.root).unwrap_or(path).display().to_string();
        let entry = relative(&self.options.entry);
        let directory = self.run_profile.working_dir.as_deref().map(relative).filter(|path| !path.is_empty()).unwrap_or_else(|| ".".to_owned());
        let fields = [
            Field { label: "Entry file", value: &entry, choices: &[] },
            Field { label: "Working directory (desktop)", value: &directory, choices: &[] },
            Field { label: "Program arguments (desktop)", value: &self.run_profile.arguments, choices: &[] },
            Field { label: "Target", value: self.run_profile.target.name(), choices: &["desktop", "web"] },
        ];
        let note = format!("Compiler   {}", self.options.compiler.display());
        let Some((values, _)) = workspace_dialog::form(self.window, "Run Configuration", &note, &fields, &[], self.font) else {
            return Ok(());
        };
        let path_field = |text: &str| (!text.trim().is_empty()).then(|| self.options.root.join(text.trim()));
        let profile = RunProfile {
            entry: path_field(&values[0]),
            working_dir: if values[1].trim() == "." { None } else { path_field(&values[1]) },
            arguments: values[2].trim().to_owned(),
            target: if values[3] == "web" { Target::Web } else { Target::Desktop },
        };
        profile.validate(&self.options.root)?;
        let entry = profile.entry.clone().unwrap_or_else(|| workspace_entry(&self.options.root));
        self.apply_run_profile(profile, entry)?;
        set_text(self.status, "Run configuration saved");
        Ok(())
    }

    fn apply_run_profile(&mut self, profile: RunProfile, entry: PathBuf) -> Result<()> {
        profile.save(&self.options.root)?;
        if self.run_profile != profile || self.options.entry != entry {
            self.cancel_build();
            self.source_watch = None;
            self.open_web = false;
            self.stop_runtime();
            self.preview_watch = None;
            self.scene.reset("Opening Scene loads a preview of your project.");
            self.ui.reset();
            self.anim.reset();
            self.input.reset();
            self.profiler.reset();
            self.clear_build_error();
        }
        self.run_profile = profile;
        self.options.entry = entry;
        self.update_location();
        self.refresh_tree();
        Ok(())
    }

    fn action_open_file(&mut self) -> Result<()> {
        if let Some(path) = choose_file(self.window, &self.options.root, "Open File", "All files", "*") {
            self.open(path)?;
            unsafe { SetFocus(self.editor.hwnd); }
        }
        Ok(())
    }

    fn set_run_entry(&mut self, path: PathBuf) -> Result<()> {
        if !path.is_file() || !path.extension().is_some_and(|ext| ext == "zen") {
            return Err("Choose an existing .zen source file as the run entry.".into());
        }
        let mut profile = self.run_profile.clone();
        profile.entry = Some(path.clone());
        self.apply_run_profile(profile, path.clone())?;
        self.open(path.clone())?;
        self.update_location();
        self.refresh_tree();
        set_text(self.status, format!("Entry set to {}", path.strip_prefix(&self.options.root).unwrap_or(&path).display()));
        Ok(())
    }

    fn refresh_settings_menu(&self) {
        use crate::menu::check;
        check(self.window, ids::THEME_DARK, self.settings.theme == theme::Theme::Dark);
        check(self.window, ids::THEME_LIGHT, self.settings.theme == theme::Theme::Light);
        check(self.window, ids::WORD_WRAP, self.settings.word_wrap);
        check(self.window, ids::LINE_NUMBERS, self.settings.line_numbers);
    }

    fn settings_changed(&self) -> Result<()> {
        self.refresh_settings_menu();
        unsafe { InvalidateRect(self.gutter, null(), 0); }
        self.settings.save()?;
        Ok(())
    }

    fn change_theme(&mut self, theme: theme::Theme) -> Result<()> {
        self.settings.theme = theme;
        theme::set_theme(theme);
        enable_dark_mode_app();
        enable_dark_title_bar(self.window);
        for hwnd in [self.window, self.editor.hwnd, self.files, self.output, self.terminal_out, self.problems_list] {
            apply_dark_scrollbars(hwnd);
        }
        self.editor.refresh_theme(self.active_ext(), &self.active_error_lines());
        self.place();
        unsafe { DrawMenuBar(self.window); }
        self.settings_changed()
    }

    fn editor_changed(&mut self) {
        self.editor.source_changed();
        self.refresh_tabs();
        self.highlight_deadline = Some(Instant::now() + Duration::from_millis(90));
        self.lsp_sync_deadline = Some(Instant::now() + Duration::from_millis(240));
        unsafe { InvalidateRect(self.gutter, null(), 0); }
    }

    fn save_current_session(&self) {
        let session = WorkspaceSession {
            sidebar_width: self.sidebar_width,
            split_width: self.split_width,
            scene_height: self.scene_height,
            output_height: self.output_height,
            output_visible: Some(self.output_visible),
            layout: Some(self.layout),
            explorer_visible: Some(self.explorer_visible),
            open_tabs: self.documents.iter().map(|d| d.path.clone()).collect(),
            active_tab: self.active.and_then(|i| self.documents.get(i)).map(|d| d.path.clone()),
        };
        save_workspace_session(&self.options.root, &session);
    }

    fn restore_workspace(&mut self, session: WorkspaceSession) -> Result<()> {
        self.layout = session.layout.unwrap_or(self.layout);
        if self.layout == Layout::Scene { self.bottom_tab = BottomTab::Assets; }
        self.explorer_visible = session.explorer_visible.unwrap_or(true);
        self.sidebar_width = session.sidebar_width;
        self.split_width = session.split_width;
        self.scene_height = session.scene_height;
        self.output_height = session.output_height;
        self.output_visible = session.output_visible.unwrap_or(true);
        if self.options.entry.is_file() {
            self.open(self.options.entry.clone())?;
        } else {
            self.display_tab();
        }
        for path in session.open_tabs {
            let _ = self.open(path);
        }
        if let Some(path) = session.active_tab {
            let _ = self.open(path);
        }
        Ok(())
    }

    fn switch_project(&mut self, root: PathBuf, entry: PathBuf) -> Result<()> {
        if root == self.options.root {
            return if entry.is_file() { self.open(entry) } else { Ok(()) };
        }
        if !self.confirm()? {
            return Ok(());
        }
        let session = Self::create_build_session(&root)?;
        let profile = RunProfile::load(&root)?;
        if let Some(recovery) = self.recovery.as_ref() { recovery.clear()?; }
        self.save_current_session();
        self.stop_project_tasks();
        self.scene.reset("Opening Scene loads a preview of your project.");
        if let Some(mut rig) = self.rig.take() {
            rig.stop();
        }
        let _ = fs::remove_dir_all(std::mem::replace(&mut self.session, session));
        self.dismiss_hover_popup();
        self.options.root = root.clone();
        self.options.entry = profile.entry.clone().unwrap_or(entry);
        self.run_profile = profile;
        self.options.assets = None;
        self.scene.clear_filter();
        set_text(self.rig_view, "Open a .zmodel or an OBJ and .zanim rig.");
        self.layout = Layout::Code;
        self.documents.clear();
        self.parked_editors.clear();
        self.active = None;
        self.expanded.clear();
        self.paths = ProjectFiles::default();
        self.tree_selection = None;
        self.tab_offset = 0;
        self.find_visible = false;
        self.replace_visible = false;
        set_text(self.search, "");
        set_text(self.find_input, "");
        set_text(self.replace_input, "");
        self.diagnostics.clear();
        self.lsp_diagnostics.clear();
        self.diag_index = 0;
        self.pending_completions.clear();
        self.last_cursor_diag_line = None;
        self.log_tail.clear();
        self.output_reset = true;
        self.output_dirty = true;
        self.bottom_tab = BottomTab::Output;
        self.lsp = LspClient::start(&self.options.compiler, &root);
        self.terminal = TerminalSession::start(&root, &self.options.compiler);
        self.term_history.clear();
        self.term_hist_idx = 0;
        set_text(self.terminal_out, "");
        set_text(self.terminal_in, "");
        self.watcher = DirectoryWatcher::start(&root, self.window);
        self.git = GitSnapshot::default();
        self.git_poller = GitPoller::new();
        self.git_poller.refresh(&root);
        record_recent_project(&root);
        set_text(self.brand, Self::brand_text(&root));
        set_text(
            self.window,
            format!(
                "Zenith Studio | {}",
                root.file_name().unwrap_or(OsStr::new("Project")).to_string_lossy()
            ),
        );
        self.restore_workspace(load_workspace_session(&root))?;
        self.refresh_project_files();
        self.refresh_problems();
        if self.restore_drafts() == 0 {
            set_text(self.status, "Project opened");
        }
        self.place();
        Ok(())
    }

    fn toggle_find_bar(&mut self, show: bool, with_replace: bool) {
        self.find_visible = show;
        self.replace_visible = show && with_replace;
        self.place();
        unsafe {
            if show {
                let target = if with_replace && !read_text(self.find_input).is_empty() {
                    self.replace_input
                } else {
                    self.find_input
                };
                SetFocus(target);
                SendMessageW(target, EM_SETSEL, 0, -1);
                self.update_find_status(None);
            } else {
                SetFocus(self.editor.hwnd);
            }
        }
    }

    fn open_command_palette(&mut self) -> Result<()> {
        let commands = [
            ("Quick Open File…", "Ctrl+P", ids::QUICK_OPEN),
            ("Run Project", "F5", ids::RUN),
            ("Restart", "Ctrl+Shift+F5", ids::RESTART),
            ("Build Release", "Ctrl+Shift+B", ids::BUILD_PROJECT),
            ("Export Windows Preset", "Ctrl+Shift+E", ids::EXPORT_PRESET),
            ("Stop Build, Game, or Test", "Shift+F5", ids::STOP),
            ("Run Tests", "F6", ids::TEST),
            ("Save File", "Ctrl+S", ids::SAVE),
            ("Save File As", "", ids::SAVE_AS),
            ("Save All Files", "Ctrl+Shift+S", ids::SAVE_ALL),
            ("Format Document (.zen)", "Shift+Alt+F", ids::FORMAT_CODE),
            ("Toggle Line Comment", "Ctrl+/", ids::ED_CTX_COMMENT),
            ("Toggle Word Wrap", "Alt+Z", ids::WORD_WRAP),
            ("Find in File", "Ctrl+F", ids::FIND_INPUT),
            ("Find and Replace", "Ctrl+H", ids::REPLACE_INPUT),
            ("Find in Files (Project)", "Ctrl+Shift+F", ids::SEARCH_FILES),
            ("Go to Symbol in File", "Ctrl+Shift+O", ids::GOTO_SYMBOL),
            ("Go to Line", "Ctrl+G", ids::GOTO_LINE),
            ("Go to Definition (LSP)", "F12", ids::GOTO_DEF),
            ("Autocomplete (LSP)", "Ctrl+Space", ids::COMPLETE),
            ("Hover Type / Signature (LSP)", "F1", ids::HOVER_INFO),
            ("Problems: Focus Bottom Panel", "Ctrl+Shift+M", ids::BOTTOM_PROBLEMS),
            ("Copy Output Console", "", ids::COPY_OUTPUT),
            ("Copy Error / Problems", "", ids::COPY_PROBLEMS),
            ("Copy Terminal Console", "", ids::COPY_TERM),
            ("Problems: Quick Modal", "", ids::PROBLEMS),
            ("Next Error / Diagnostic", "F8", ids::NEXT_ERROR),
            ("Jump to Matching Bracket", "Ctrl+Shift+\\", ids::JUMP_BRACKET),
            ("New File", "Ctrl+N", ids::NEW_FILE),
            ("New Folder", "", ids::NEW_FOLDER),
            ("Open File", "Ctrl+O", ids::OPEN_FILE),
            ("Fold Block", "Ctrl+Shift+[", ids::FOLD_BLOCK),
            ("Unfold Block", "Ctrl+Shift+]", ids::UNFOLD_BLOCK),
            ("Fold All Blocks", "", ids::FOLD_ALL),
            ("Unfold All Blocks", "", ids::UNFOLD_ALL),
            ("Collapse All Folders", "", ids::EXPLORER_COLLAPSE),
            ("Open Folder", "Ctrl+Alt+O", ids::OPEN_PROJECT),
            ("Open Recent Project…", "", ids::OPEN_RECENT),
            ("View: Code", "Ctrl+1", ids::CODE_VIEW),
            ("View: Scene Hierarchy and Inspector", "Ctrl+2", ids::SCENE_VIEW),
            ("View: Rig", "Ctrl+3", ids::RIG_VIEW),
            ("View: Split", "Ctrl+4", ids::SPLIT_VIEW),
            ("Toggle Project Files", "Ctrl+B", ids::EXPLORER_VIEW),
            ("Open Character Preview", "", ids::OPEN_RIG),
            ("Toggle Output Logs", "Ctrl+J", ids::TOGGLE_OUTPUT),
            ("Focus Integrated Terminal", "Ctrl+`", ids::BOTTOM_TERMINAL),
            ("Close Tab", "Ctrl+W", ids::CLOSE_TAB),
        ];
        let entries: Vec<PickerEntry> = commands
            .into_iter()
            .map(|(label, shortcut, id)| PickerEntry {
                label: label.to_string(),
                detail: shortcut.to_string(),
                action: PickerAction::Command(id),
            })
            .collect();
        if let Some(action) = show_picker(
            self.window,
            "Command Palette",
            "Type a command name…",
            entries,
            None,
            self.font,
        ) {
            self.execute_picker_action(action)?;
        }
        Ok(())
    }

    fn open_quick_open(&mut self) -> Result<()> {
        let mut entries: Vec<PickerEntry> = self
            .paths
            .files
            .iter()
            .map(|p| {
                let name = p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let rel = p
                    .strip_prefix(&self.options.root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .replace('\\', "/");
                let ext = p
                    .extension()
                    .and_then(OsStr::to_str)
                    .unwrap_or("")
                    .to_uppercase();
                PickerEntry {
                    label: rel,
                    detail: if ext.is_empty() { name } else { ext },
                    action: PickerAction::OpenAt {
                        path: p.clone(),
                        line: 1,
                    },
                }
            })
            .collect();
        if entries.is_empty() {
            self.refresh_project_files();
            entries = self
                .paths
                .files
                .iter()
                .map(|p| PickerEntry {
                    label: p
                        .strip_prefix(&self.options.root)
                        .unwrap_or(p)
                        .to_string_lossy()
                        .replace('\\', "/"),
                    detail: String::new(),
                    action: PickerAction::OpenAt {
                        path: p.clone(),
                        line: 1,
                    },
                })
                .collect();
        }
        if let Some(action) = show_picker(
            self.window,
            "Quick Open File",
            "Type file path to open (Ctrl+P)…",
            entries,
            None,
            self.font,
        ) {
            self.execute_picker_action(action)?;
        }
        Ok(())
    }

    fn open_symbol_outline(&mut self) -> Result<()> {
        let Some(doc) = self.active.and_then(|i| self.documents.get(i)) else {
            return Ok(());
        };
        let text = if doc.disk.is_some() {
            self.editor.source_text()
        } else {
            return Ok(());
        };
        let ext = self.active_ext().to_string();
        let symbols = extract_symbols(&text, &ext);
        let entries: Vec<PickerEntry> = symbols
            .into_iter()
            .map(|s| PickerEntry {
                label: s.name,
                detail: format!("{} · line {}", s.kind, s.line),
                action: PickerAction::JumpLine(s.line),
            })
            .collect();
        if entries.is_empty() {
            set_text(self.status, "No symbols found in active file");
            return Ok(());
        }
        if let Some(action) = show_picker(
            self.window,
            "Go to Symbol",
            "Filter symbols in current file…",
            entries,
            None,
            self.font,
        ) {
            self.execute_picker_action(action)?;
        }
        Ok(())
    }

    fn open_search_in_files(&mut self) -> Result<()> {
        let paths = self.paths.files.clone();
        let root = self.options.root.clone();
        if let Some(action) = show_picker(
            self.window,
            "Find in Files",
            "Type at least 2 characters to search project files…",
            Vec::new(),
            Some((paths, root)),
            self.font,
        ) {
            self.execute_picker_action(action)?;
        }
        Ok(())
    }

    fn open_problems_view(&mut self) -> Result<()> {
        let all = self.collect_all_diagnostics();
        if all.is_empty() {
            set_text(self.status, "No problems detected");
            return Ok(());
        }
        let entries: Vec<PickerEntry> = all
            .into_iter()
            .map(|d| {
                let path = d.file.clone().unwrap_or_else(|| self.options.entry.clone());
                let rel = path
                    .strip_prefix(&self.options.root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                PickerEntry {
                    label: format!("{rel}:{}", d.line),
                    detail: d.message,
                    action: PickerAction::OpenAt { path, line: d.line },
                }
            })
            .collect();
        if let Some(action) = show_picker(
            self.window,
            "Problems",
            "Filter build and LSP diagnostics…",
            entries,
            None,
            self.font,
        ) {
            self.execute_picker_action(action)?;
        }
        Ok(())
    }

    fn open_recent_projects(&mut self) -> Result<()> {
        let recents = load_recent_projects();
        if recents.is_empty() {
            set_text(self.status, "No recent projects recorded yet");
            return Ok(());
        }
        let entries: Vec<PickerEntry> = recents
            .into_iter()
            .map(|root| {
                let entry = workspace_entry(&root);
                let name = root
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                PickerEntry {
                    label: name,
                    detail: root.display().to_string(),
                    action: PickerAction::OpenProject { root, entry },
                }
            })
            .collect();
        if entries.is_empty() {
            set_text(self.status, "No recent projects with valid entry files");
            return Ok(());
        }
        if let Some(action) = show_picker(
            self.window,
            "Open Recent Project",
            "Filter recent projects…",
            entries,
            None,
            self.font,
        ) {
            self.execute_picker_action(action)?;
        }
        Ok(())
    }

    fn jump_to_output_line_at_caret(&mut self) -> Result<()> {
        unsafe {
            let line_idx = SendMessageW(self.output, EM_LINEFROMCHAR_MSG, usize::MAX, 0);
            if line_idx < 0 {
                return Ok(());
            }
            let char_idx = SendMessageW(self.output, EM_LINEINDEX_MSG, line_idx as usize, 0);
            if char_idx < 0 {
                return Ok(());
            }
            let line_len = SendMessageW(self.output, EM_LINELENGTH_MSG, char_idx as usize, 0) as usize;
            if line_len == 0 {
                return Ok(());
            }
            let mut buf = vec![0u16; line_len + 2];
            buf[0] = line_len.min(u16::MAX as usize) as u16;
            let copied = SendMessageW(
                self.output,
                EM_GETLINE_MSG,
                line_idx as usize,
                buf.as_mut_ptr() as isize,
            ) as usize;
            let line_text = String::from_utf16_lossy(&buf[..copied.min(buf.len())]);
            if let Some(diag) =
                parse_diagnostic_line(&line_text, &self.options.root, &self.options.entry)
            {
                if let Some(file) = diag.file {
                    if file.is_file() {
                        self.open(file)?;
                    }
                }
                self.editor.goto_line(diag.line, diag.col);
                SetFocus(self.editor.hwnd);
                InvalidateRect(self.gutter, null(), 0);
                set_text(self.status, diag.message);
            }
        }
        Ok(())
    }

    fn execute_picker_action(&mut self, action: PickerAction) -> Result<()> {
        match action {
            PickerAction::Command(ids::FIND_INPUT) => self.toggle_find_bar(true, false),
            PickerAction::Command(ids::REPLACE_INPUT) => self.toggle_find_bar(true, true),
            PickerAction::Command(id) => self.click(id)?,
            PickerAction::OpenProject { root, entry } => self.switch_project(root, entry)?,
            PickerAction::JumpLine(line) => {
                self.editor.goto_line(line, None);
                unsafe {
                    SetFocus(self.editor.hwnd);
                    InvalidateRect(self.gutter, null(), 0);
                }
                self.update_location();
            }
            PickerAction::OpenAt { path, line } => {
                self.open(path)?;
                self.editor.goto_line(line, None);
                unsafe {
                    SetFocus(self.editor.hwnd);
                    InvalidateRect(self.gutter, null(), 0);
                }
                self.update_location();
            }
        }
        Ok(())
    }

    fn request_lsp_at_caret(&mut self, kind: usize) {
        self.capture_editor();
        let Some(doc) = self.active.and_then(|i| self.documents.get(i)) else {
            return;
        };
        if doc.disk.is_none() || doc.path.extension().and_then(OsStr::to_str) != Some("zen") {
            return;
        }
        let path = doc.path.clone();
        let text = doc.text.clone();
        let (line, col) = self.editor.cursor_line_col();
        let line_0 = (line as usize).saturating_sub(1);
        let col_0 = (col as usize).saturating_sub(1);
        if let Some(lsp) = self.lsp.as_mut() {
            lsp.sync_document(&path, &text);
            match kind {
                ids::GOTO_DEF => lsp.request_definition(&path, line_0, col_0),
                ids::HOVER_INFO => lsp.request_hover(&path, line_0, col_0),
                ids::COMPLETE => lsp.request_completion(&path, line_0, col_0),
                _ => {}
            }
        }
    }

    fn show_completion_popup(&mut self, items: Vec<CompletionItem>) {
        let (_, _, prefix) = self.editor.word_prefix_at_caret();
        let lower_prefix = prefix.to_lowercase();
        let mut filtered: Vec<CompletionItem> = items
            .into_iter()
            .filter(|item| {
                lower_prefix.is_empty() || item.label.to_lowercase().starts_with(&lower_prefix)
            })
            .collect();
        if filtered.is_empty() {
            set_text(self.status, "No completions at cursor");
            return;
        }
        filtered.truncate(24);
        self.pending_completions = filtered.clone();
        let entries: Vec<PickerEntry> = filtered
            .into_iter()
            .enumerate()
            .map(|(idx, item)| PickerEntry {
                label: item.label,
                detail: item.detail,
                action: PickerAction::Command(idx),
            })
            .collect();
        if let Some(PickerAction::Command(idx)) = show_picker(
            self.window,
            "Autocomplete",
            if prefix.is_empty() {
                "Filter completions…"
            } else {
                &prefix
            },
            entries,
            None,
            self.font,
        ) {
            if let Some(item) = self.pending_completions.get(idx) {
                let (start, end, _) = self.editor.word_prefix_at_caret();
                self.editor
                    .replace_range_undoable(start, end, &item.insert_text);
                unsafe {
                    SetFocus(self.editor.hwnd);
                }
            }
        }
    }

    fn apply_lsp_events(&mut self) -> Result<()> {
        let Some(events) = self.lsp.as_ref().map(LspClient::poll_events) else {
            return Ok(());
        };
        let mut diag_changed = false;
        for event in events {
            match event {
                LspEvent::Diagnostics { path, items } => {
                    diag_changed = true;
                    if items.is_empty() {
                        self.lsp_diagnostics.remove(&path);
                    } else {
                        self.lsp_diagnostics.insert(path.clone(), items);
                    }
                    if self
                        .active
                        .and_then(|i| self.documents.get(i))
                        .is_some_and(|d| d.path == path)
                    {
                        let ext = self.active_ext().to_string();
                        let errs = self.active_error_lines();
                        self.editor.rehighlight(&ext, &errs);
                        unsafe {
                            InvalidateRect(self.gutter, null(), 0);
                        }
                    }
                }
                LspEvent::Hover { text } => {
                    set_text(self.status, &text);
                    if let Some(pt) = self.hover_screen_pt.take() {
                        self.show_hover_popup(&text, pt);
                    }
                }
                LspEvent::Definition { path, line, col } => {
                    if path.is_file() {
                        self.open(path)?;
                    }
                    self.editor.goto_line(line, Some(col));
                    unsafe {
                        SetFocus(self.editor.hwnd);
                        InvalidateRect(self.gutter, null(), 0);
                    }
                    self.update_location();
                }
                LspEvent::Completion { items } => {
                    self.show_completion_popup(items);
                }
            }
        }
        if diag_changed {
            self.refresh_problems();
        }
        Ok(())
    }

    fn update_find_status(&self, matched: Option<(usize, usize)>) {
        let query = read_text(self.find_input);
        let label = if query.is_empty() {
            String::new()
        } else if let Some((idx, total)) = matched {
            format!("{idx}/{total}")
        } else {
            let count = self.editor.count_matches(&query);
            if count == 0 {
                "0/0".into()
            } else {
                format!("{count} found")
            }
        };
        set_text(self.find_status, label);
    }

    fn action_goto_line(&self) {
        let total = self.editor.line_count();
        let (cur_line, _) = self.editor.cursor_line_col();
        let Some(input) = prompt_text(
            self.window,
            "Go to Line",
            &format!("Enter line number (1..{total}):"),
            &cur_line.to_string(),
            self.font,
        ) else {
            return;
        };
        if let Ok(line) = input.trim().parse::<usize>() {
            self.editor.goto_line(line.clamp(1, total as usize), None);
            unsafe {
                SetFocus(self.editor.hwnd);
                InvalidateRect(self.gutter, null(), 0);
            }
            self.update_location();
        }
    }

    fn explorer_context_menu(&mut self, x: i32, y: i32) -> Result<()> {
        unsafe {
            let mut pt = POINT { x, y };
            ScreenToClient(self.files, &mut pt);
            let packed = ((pt.y as u16 as usize) << 16) | (pt.x as u16 as usize);
            let hit = SendMessageW(self.files, LB_ITEMFROMPOINT_MSG, 0, packed as isize) as usize;
            let outside = (hit >> 16) != 0;
            let row_idx = hit & 0xffff;
            let target = if !outside {
                SendMessageW(self.files, LB_SETCURSEL, row_idx, 0);
                self.rows.get(row_idx).map(|r| (r.path.clone(), r.folder))
            } else {
                None
            };
            if let Some((ref path, _)) = target {
                self.tree_selection = Some(path.clone());
            }

            let menu = CreatePopupMenu();
            if menu.is_null() {
                return Ok(());
            }
            if let Some((ref path, is_folder)) = target {
                AppendMenuW(
                    menu,
                    MF_STRING,
                    ids::CTX_OPEN,
                    wide(if is_folder { "Toggle Folder" } else { "Open" }).as_ptr(),
                );
                if !is_folder && path.extension().and_then(OsStr::to_str) == Some("zen") {
                    AppendMenuW(
                        menu,
                        MF_STRING,
                        ids::CTX_SET_ENTRY,
                        wide("Set as Run Entry").as_ptr(),
                    );
                }
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            }
            AppendMenuW(menu, MF_STRING, ids::CTX_NEW_FILE, wide("New File…").as_ptr());
            AppendMenuW(menu, MF_STRING, ids::CTX_NEW_FOLDER, wide("New Folder…").as_ptr());
            if target.is_some() {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                AppendMenuW(menu, MF_STRING, ids::CTX_RENAME, wide("Rename…").as_ptr());
                AppendMenuW(menu, MF_STRING, ids::CTX_DELETE, wide("Delete…").as_ptr());
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                AppendMenuW(menu, MF_STRING, ids::CTX_COPY_REL, wide("Copy Relative Path").as_ptr());
                AppendMenuW(menu, MF_STRING, ids::CTX_COPY_PATH, wide("Copy Full Path").as_ptr());
                AppendMenuW(menu, MF_STRING, ids::CTX_REVEAL, wide("Reveal in File Explorer").as_ptr());
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, ids::CTX_COLLAPSE_ALL, wide("Collapse All Folders").as_ptr());
            AppendMenuW(menu, MF_STRING, ids::CTX_REFRESH, wide("Refresh Explorer").as_ptr());

            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY,
                x,
                y,
                0,
                self.window,
                null(),
            ) as usize;
            DestroyMenu(menu);

            match choice {
                ids::CTX_OPEN => {
                    if let Some((path, is_folder)) = target {
                        if is_folder {
                            if !self.expanded.remove(&path) {
                                self.expanded.insert(path);
                            }
                            self.refresh_tree();
                        } else {
                            self.open(path)?;
                        }
                    }
                }
                ids::CTX_SET_ENTRY => {
                    if let Some((path, false)) = target {
                        self.set_run_entry(path)?;
                    }
                }
                ids::CTX_NEW_FILE => self.action_new_file()?,
                ids::CTX_NEW_FOLDER => self.action_new_folder()?,
                ids::CTX_RENAME => {
                    if let Some((path, _)) = target {
                        self.action_rename_entry(path)?;
                    }
                }
                ids::CTX_DELETE => {
                    if let Some((path, _)) = target {
                        self.action_delete_entry(path)?;
                    }
                }
                ids::CTX_COPY_REL => {
                    if let Some((path, _)) = target {
                        let rel = path
                            .strip_prefix(&self.options.root)
                            .unwrap_or(&path)
                            .to_string_lossy()
                            .replace('\\', "/");
                        copy_to_clipboard(self.window, &rel);
                        set_text(self.status, format!("Copied {rel}"));
                    }
                }
                ids::CTX_COPY_PATH => {
                    if let Some((path, _)) = target {
                        let full = path.to_string_lossy().into_owned();
                        copy_to_clipboard(self.window, &full);
                        set_text(self.status, "Copied full path to clipboard");
                    }
                }
                ids::CTX_REVEAL => {
                    if let Some((path, _)) = target {
                        reveal_in_explorer(&path);
                    }
                }
                ids::CTX_COLLAPSE_ALL => {
                    self.expanded.clear();
                    self.refresh_tree();
                }
                ids::CTX_REFRESH => self.refresh_project_files(),
                _ => {}
            }
        }
        Ok(())
    }

    fn editor_context_menu(&mut self, x: i32, y: i32) -> Result<()> {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return Ok(());
            }
            let (sx, sy) = if x == -1 && y == -1 {
                let pt = self.editor.caret_screen_point();
                (pt.x, pt.y)
            } else {
                (x, y)
            };
            AppendMenuW(menu, MF_STRING, ids::ED_CTX_DEF, wide("Go to Definition\tF12").as_ptr());
            AppendMenuW(menu, MF_STRING, ids::GOTO_SYMBOL, wide("Go to Symbol…\tCtrl+Shift+O").as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, ids::ED_CTX_COMMENT, wide("Toggle Line Comment\tCtrl+/").as_ptr());
            AppendMenuW(menu, MF_STRING, ids::ED_CTX_FORMAT, wide("Format Document\tShift+Alt+F").as_ptr());
            AppendMenuW(menu, MF_STRING, ids::ED_CTX_FIND, wide("Find in File\tCtrl+F").as_ptr());
            AppendMenuW(
                menu,
                if self.editor.word_wrap { MF_CHECKED } else { MF_STRING },
                ids::ED_CTX_WRAP,
                wide("Word Wrap\tAlt+Z").as_ptr(),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, ids::ED_CTX_CUT, wide("Cut\tCtrl+X").as_ptr());
            AppendMenuW(menu, MF_STRING, ids::ED_CTX_COPY, wide("Copy\tCtrl+C").as_ptr());
            AppendMenuW(menu, MF_STRING, ids::ED_CTX_PASTE, wide("Paste\tCtrl+V").as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, ids::ED_CTX_PALETTE, wide("Command Palette…\tCtrl+Shift+P").as_ptr());

            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY,
                sx,
                sy,
                0,
                self.window,
                null(),
            ) as usize;
            DestroyMenu(menu);
            if choice != 0 {
                self.click(choice)?;
            }
        }
        Ok(())
    }

    fn tab_context_menu(&mut self, slot: usize, x: i32, y: i32) -> Result<()> {
        let index = self.tab_offset + slot;
        if index >= self.documents.len() {
            return Ok(());
        }
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return Ok(());
            }
            AppendMenuW(menu, MF_STRING, ids::TAB_CTX_CLOSE, wide("Close").as_ptr());
            AppendMenuW(
                menu,
                MF_STRING,
                ids::TAB_CTX_CLOSE_OTHERS,
                wide("Close Others").as_ptr(),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, ids::TAB_CTX_SAVE, wide("Save").as_ptr());
            AppendMenuW(
                menu,
                MF_STRING,
                ids::TAB_CTX_RELOAD,
                wide("Reload from Disk").as_ptr(),
            );
            AppendMenuW(menu, MF_STRING, ids::COMPARE_DISK, wide("Compare with Disk").as_ptr());
            AppendMenuW(
                menu,
                MF_STRING,
                ids::TAB_CTX_REVEAL,
                wide("Reveal in Explorer").as_ptr(),
            );
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY,
                x,
                y,
                0,
                self.window,
                null(),
            ) as usize;
            DestroyMenu(menu);

            match choice {
                ids::TAB_CTX_CLOSE => self.close_tab_at(index)?,
                ids::TAB_CTX_CLOSE_OTHERS => self.close_other_tabs(index)?,
                ids::TAB_CTX_SAVE => {
                    self.switch_tab(index);
                    self.click(ids::SAVE)?;
                }
                ids::TAB_CTX_RELOAD => {
                    self.switch_tab(index);
                    self.reload_active_tab()?;
                }
                ids::COMPARE_DISK => {
                    self.switch_tab(index);
                    self.compare_with_disk()?;
                }
                ids::TAB_CTX_REVEAL => {
                    let path = self.documents[index].path.clone();
                    self.expand_ancestors(&path);
                    self.tree_selection = Some(path);
                    self.refresh_tree();
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn click(&mut self, id: usize) -> Result<()> {
        match id {
            ids::PRIMARY_RUN => {
                self.click(if self.run_busy() { ids::STOP } else { ids::RUN })?;
                self.refresh_run_control();
            }
            ids::RUN_DROPDOWN => self.show_run_actions()?,
            ids::FILES => {
                let index = unsafe { SendMessageW(self.files, LB_GETCURSEL, 0, 0) } as usize;
                if let Some(row) = self.rows.get(index) {
                    let path = row.path.clone();
                    if row.folder {
                        if read_text(self.search).trim().is_empty() {
                            if !self.expanded.remove(&path) {
                                self.expanded.insert(path.clone());
                            }
                            self.tree_selection = Some(path);
                            self.refresh_tree();
                        }
                    } else {
                        if self.layout == Layout::Scene { self.set_layout(Layout::Code); }
                        self.open(path)?;
                    }
                }
            }
            ids::SEARCH => self.refresh_tree(),
            ids::EDITOR => self.editor_changed(),
            ids::SHOW_GENERATED => {
                self.show_generated = !self.show_generated;
                set_text(
                    self.generated_button,
                    if self.show_generated {
                        "Hide generated"
                    } else {
                        "Show generated"
                    },
                );
                self.refresh_project_files();
            }
            ids::OPEN_PROJECT => self.action_open_project()?,
            ids::NEW_PROJECT => self.action_new_project()?,
            ids::RUN_CONFIGURATION => self.configure_run()?,
            ids::OPEN_FILE => self.action_open_file()?,
            ids::SAVE_AS => self.save_as()?,
            ids::RELOAD_FILE => self.reload_active_tab()?,
            ids::COMPARE_DISK => self.compare_with_disk()?,
            ids::EXIT => unsafe { PostMessageW(self.window, WM_CLOSE, 0, 0); },
            ids::NEW_FILE | ids::EXPLORER_NEW_FILE => self.action_new_file()?,
            ids::NEW_FOLDER | ids::EXPLORER_NEW_FOLDER => self.action_new_folder()?,
            ids::REFRESH_FILES => self.refresh_project_files(),
            ids::EXPLORER_COLLAPSE => {
                self.expanded.clear();
                self.refresh_tree();
            }
            ids::FORMAT_CODE | ids::ED_CTX_FORMAT => self.format_active_document()?,
            ids::WORD_WRAP | ids::ED_CTX_WRAP => {
                let wrap = self.editor.toggle_word_wrap();
                self.settings.word_wrap = wrap;
                self.settings_changed()?;
                set_text(self.status, if wrap { "Word wrap enabled" } else { "Word wrap disabled" });
                self.update_location();
            }
            ids::LINE_NUMBERS => {
                self.settings.line_numbers = !self.settings.line_numbers;
                self.place();
                self.settings_changed()?;
            }
            ids::THEME_DARK => self.change_theme(theme::Theme::Dark)?,
            ids::THEME_LIGHT => self.change_theme(theme::Theme::Light)?,
            ids::ZOOM_IN | ids::ZOOM_OUT | ids::ZOOM_RESET => {
                self.editor.apply_zoom(if id == ids::ZOOM_IN { 10 } else if id == ids::ZOOM_OUT { -10 } else { 0 });
                self.settings.zoom = self.editor.zoom_percent;
                self.settings_changed()?;
            }
            ids::SET_ACTIVE_ENTRY => {
                let path = self.active.and_then(|index| self.documents.get(index)).ok_or("Open a .zen file first.")?.path.clone();
                self.set_run_entry(path)?;
            }
            ids::FOLD_BLOCK | ids::UNFOLD_BLOCK | ids::FOLD_ALL | ids::UNFOLD_ALL => {
                match id {
                    ids::FOLD_ALL => self.editor.fold_all(),
                    ids::UNFOLD_ALL => self.editor.unfold_all(),
                    _ => self.editor.fold_at_cursor(id == ids::FOLD_BLOCK),
                }
                unsafe { SetFocus(self.editor.hwnd); InvalidateRect(self.gutter, null(), 0); }
            }
            ids::UNDO | ids::REDO => {
                if self.layout == Layout::Scene { self.scene.request_history(id == ids::REDO); }
                else { self.editor.undo(id == ids::REDO); }
                self.editor_changed();
            }
            ids::SELECT_ALL => self.editor.select_all(),
            ids::SHOW_REPLACE => self.toggle_find_bar(true, true),
            ids::CLEAR_OUTPUT => {
                self.log_tail.clear();
                self.game_output_partial = false;
                self.output_flushed_len = 0;
                self.output_reset = true;
                self.output_dirty = true;
            }
            ids::COPY_OUTPUT => {
                let text = read_text(self.output);
                if text.is_empty() {
                    set_text(self.status, "Output console is empty.");
                } else {
                    copy_to_clipboard(self.window, &text);
                    set_text(self.status, "Copied Output console to clipboard");
                }
            }
            ids::COPY_PROBLEMS => {
                let mut lines = Vec::new();
                let banner = read_text(self.build_error);
                if !banner.trim().is_empty() {
                    lines.push(banner);
                }
                for (loc, msg, _, _, _) in &self.problems_cache {
                    if loc.is_empty() { lines.push(msg.clone()); }
                    else { lines.push(format!("{loc}: {msg}")); }
                }
                let text = if lines.is_empty() {
                    read_text(self.output)
                } else {
                    lines.join("\r\n")
                };
                if text.trim().is_empty() {
                    set_text(self.status, "No errors or problems to copy.");
                } else {
                    copy_to_clipboard(self.window, &text);
                    set_text(self.status, "Copied error(s) to clipboard");
                }
            }
            ids::COPY_TERM => {
                let text = read_text(self.terminal_out);
                if text.is_empty() {
                    set_text(self.status, "Terminal console is empty.");
                } else {
                    copy_to_clipboard(self.window, &text);
                    set_text(self.status, "Copied Terminal console to clipboard");
                }
            }
            ids::CLEAR_TERM => set_text(self.terminal_out, ""),
            ids::RESTART_TERM => {
                set_text(self.terminal_out, "");
                self.terminal.restart();
            }
            ids::NEXT_ERROR => self.jump_to_next_diagnostic()?,
            ids::FIND_INPUT => self.update_find_status(None),
            ids::FIND_NEXT => {
                let query = read_text(self.find_input);
                let found = self.editor.find_next(&query, false);
                self.update_find_status(found);
            }
            ids::FIND_PREV => {
                let query = read_text(self.find_input);
                let found = self.editor.find_next(&query, true);
                self.update_find_status(found);
            }
            ids::FIND_CLOSE => self.toggle_find_bar(false, false),
            ids::ED_CTX_FIND => self.toggle_find_bar(true, false),
            ids::ED_CTX_COMMENT => {
                self.editor.unfold_all();
                self.editor.toggle_comment();
                self.editor_changed();
            }
            ids::ED_CTX_CUT => {
                self.editor.unfold_all();
                self.editor.cut();
                self.editor_changed();
            }
            ids::ED_CTX_COPY => self.editor.copy(),
            ids::ED_CTX_PASTE => {
                self.editor.unfold_all();
                self.editor.paste();
                self.editor_changed();
            }
            ids::REPLACE_ONE => {
                self.editor.unfold_all();
                let query = read_text(self.find_input);
                let replacement = read_text(self.replace_input);
                let found = self.editor.replace_current(&query, &replacement);
                self.update_find_status(found);
                self.editor_changed();
            }
            ids::REPLACE_ALL => {
                self.editor.unfold_all();
                let query = read_text(self.find_input);
                let replacement = read_text(self.replace_input);
                let count = self.editor.replace_all(&query, &replacement);
                set_text(self.status, format!("Replaced {count} occurrence(s)"));
                self.update_find_status(None);
                self.editor_changed();
            }
            ids::QUICK_OPEN => self.open_quick_open()?,
            ids::CMD_PALETTE | ids::ED_CTX_PALETTE => self.open_command_palette()?,
            ids::SEARCH_FILES => self.open_search_in_files()?,
            ids::GOTO_SYMBOL => self.open_symbol_outline()?,
            ids::PROBLEMS => self.open_problems_view()?,
            ids::OPEN_RECENT => self.open_recent_projects()?,
            ids::JUMP_BRACKET => {
                if !self.editor.jump_matching_bracket() {
                    set_text(self.status, "Place cursor on a bracket to jump");
                }
            }
            ids::GOTO_LINE | ids::SOURCE_LOCATION => self.action_goto_line(),
            ids::SAVE_ALL => {
                let saved = self.save_all()?;
                self.reload_saved_rig(&saved)?;
            }
            ids::GOTO_DEF | ids::ED_CTX_DEF => {
                self.request_lsp_at_caret(ids::GOTO_DEF);
            }
            ids::COMPLETE | ids::HOVER_INFO => {
                self.request_lsp_at_caret(id);
            }
            ids::TARGET_DESKTOP | ids::TARGET_WEB => {
                let mut profile = self.run_profile.clone();
                profile.target = if id == ids::TARGET_WEB { Target::Web } else { Target::Desktop };
                if self.run_profile.target != profile.target {
                    self.apply_run_profile(profile, self.options.entry.clone())?;
                    self.place();
                    set_text(self.status, "Run target changed. Press F5 to run.");
                }
            }
            ids::RUN | ids::RESTART => {
                let saved = self.save_all()?;
                self.reload_saved_rig(&saved)?;
                if self.source_watch.is_none() && self.run_profile.entry.is_none()
                    && !self.options.entry.is_file()
                {
                    self.options.entry = workspace_entry(&self.options.root);
                }
                self.open_web = self.run_profile.target == Target::Web;
                self.source_watch = Some(SourceWatch::new(&self.options.root, &self.options.entry));
                if self.layout != Layout::Scene || self.bottom_tab != BottomTab::Assets {
                    self.bottom_tab = BottomTab::Output;
                }
                self.output_visible = true;
                self.place();
                self.start_build(BuildMode::Run);
            }
            ids::BUILD_PROJECT => {
                let saved = self.save_all()?;
                self.reload_saved_rig(&saved)?;
                self.bottom_tab = BottomTab::Output;
                self.output_visible = true;
                self.place();
                self.pending_export = None;
                self.start_build(BuildMode::Build);
            }
            ids::EXPORT_PRESET => {
                let saved = self.save_all()?;
                self.reload_saved_rig(&saved)?;
                let preset = load_or_create_windows_preset(&self.options.root, &self.options.entry)?;
                self.run_profile.target = Target::Desktop;
                self.pending_export = Some(preset);
                self.bottom_tab = BottomTab::Output;
                self.output_visible = true;
                self.place();
                self.start_build(BuildMode::Build);
            }
            ids::SAVE => {
                if let Some(path) = self.save()? {
                    self.reload_saved_rig(&[path])?;
                }
            }
            ids::STOP => {
                self.stop_play();
            }
            ids::PAUSE => self.pause(!self.paused),
            ids::STEP => {
                if !self.paused {
                    self.pause(true);
                }
                if let Some(game) = self.game.as_ref().filter(|_| self.paused) {
                    game.send_window_message(WM_APP + 2, 0);
                }
            }
            ids::OPEN_RIG => {
                if let Some(mesh) = choose_file(
                    self.window,
                    &self.options.root,
                    "Open model",
                    "Zenith character or Wavefront OBJ",
                    "zmodel;*.obj",
                ) {
                    let rig = if mesh.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zmodel")) {
                        None
                    } else {
                        let Some(rig) = choose_file(
                            self.window, mesh.parent().unwrap_or(&self.options.root),
                            "Open animation rig", "Zenith animation", "zanim",
                        ) else { return Ok(()); };
                        Some(rig)
                    };
                    self.options.assets = Some((mesh, rig));
                    if self.layout == Layout::Scene {
                        self.set_layout(Layout::Split);
                    } else if self.layout == Layout::Code {
                        self.set_layout(Layout::Rig);
                    }
                    self.start_rig()?;
                }
            }
            ids::TEST if self.test.is_none() => {
                let saved = self.save_all()?;
                self.reload_saved_rig(&saved)?;
                let mut command = self.command();
                command.arg("test");
                let mut test_entry = None;
                if !self
                    .options
                    .root
                    .join("tests/gameplay_harness.cpp")
                    .is_file()
                {
                    let Some(path) = choose_file(
                        self.window,
                        &self.options.root,
                        "Open a Zenith test file",
                        "Zenith source",
                        "zen",
                    ) else {
                        return Ok(());
                    };
                    command.arg(&path);
                    test_entry = Some(path);
                }
                self.test = Some(Process::start(&mut command)?);
                self.test_entry = test_entry;
                unsafe { InvalidateRect(self.run_button, null(), 0); }
                self.bottom_tab = BottomTab::Output;
                self.output_visible = true;
                self.place();
                set_text(self.status, "Running tests…");
            }
            ids::CODE_VIEW => self.set_layout(Layout::Code),
            ids::SCENE_VIEW => self.set_layout(Layout::Scene),
            ids::UI_VIEW => self.set_layout(Layout::Ui),
            ids::RIG_VIEW => self.set_layout(Layout::Rig),
            ids::SPLIT_VIEW => self.set_layout(Layout::Split),
            ids::UI_ADD_PANEL..=ids::UI_SAVE
            | ids::UI_SCREEN_PRESET
            | ids::UI_ANCHOR
            | ids::UI_LAYOUT_MODE
            | ids::UI_PARENT => self.ui.action(id, &self.options.root)?,
            ids::UI_CONNECT_CLICK => {
                let entry = self.options.entry.clone();
                if let Some((target, line)) = self.ui.connect_click(&self.options.root, Some(entry.as_path()))? {
                    self.open(target)?;
                    self.set_layout(Layout::Code);
                    self.editor.goto_line(line, Some(1));
                    unsafe { SetFocus(self.editor.hwnd); }
                }
            }
            ids::UI_SOURCE => {
                let source = self.options.root.join(UI_FILE);
                if source.is_file() {
                    self.open(source)?;
                    self.set_layout(Layout::Code);
                    unsafe { SetFocus(self.editor.hwnd); }
                } else {
                    set_text(self.status, "Use Save UI to write zenith.ui.zen first.");
                }
            }
            ids::EXPLORER_VIEW => {
                if self.layout == Layout::Scene {
                    self.bottom_tab = BottomTab::Assets;
                    self.output_visible = true;
                    self.place();
                    unsafe { SetFocus(self.search); }
                    return Ok(());
                }
                self.explorer_visible = !self.explorer_visible;
                self.place();
                unsafe { SetFocus(if self.explorer_visible { self.files } else { self.editor.hwnd }); }
            }
            ids::SCENE_FILTER => self.scene.refresh(),
            ids::SCENE_UNDO | ids::SCENE_REDO => self.scene.request_history(id == ids::SCENE_REDO),
            ids::SCENE_CAMERA_VIEW => {
                self.scene.choose_camera(self.window, self.font);
                self.place();
            }
            ids::SCENE_SOURCE => {
                let source = self.scene.source_path().unwrap_or_else(|| self.options.root.join(SCENE_EDITS_FILE));
                if source.is_file() {
                    self.open(source)?;
                    self.set_layout(Layout::Code);
                    unsafe { SetFocus(self.editor.hwnd); }
                } else {
                    set_text(self.status, "Use Apply to Scene to save the scene source first.");
                }
            }
            id if (ids::SCENE_TAB_START..ids::SCENE_TAB_START + ids::SCENE_TAB_SLOTS).contains(&id) => {
                self.switch_scene_tab(id - ids::SCENE_TAB_START)?;
            }
            ids::SCENE_OPEN_LEVEL => {
                let scene_edits = self.options.root.join(SCENE_EDITS_FILE);
                let paths = crate::project::project_files(&self.options.root, false).files;
                let levels: Vec<PathBuf> = paths.into_iter().filter(|p| {
                    p != &scene_edits && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zen"))
                }).collect();
                let entries: Vec<PickerEntry> = levels.iter().enumerate().map(|(i, p)| {
                    let rel = p.strip_prefix(&self.options.root).unwrap_or(p).to_string_lossy().replace('\\', "/");
                    let detail = if rel.to_ascii_lowercase().ends_with(".zscene.zen") { "Reusable Scene (Direct)" } else { "Zenith Level" };
                    PickerEntry { label: rel, detail: detail.into(), action: PickerAction::Command(i) }
                }).collect();
                if let Some(PickerAction::Command(i)) = show_picker(self.window, "Open Level", "Filter levels and reusable scenes", entries, None, self.font) {
                    self.open_scene_tab(levels[i].clone())?;
                }
            }
            ids::SCENE_CLOSE_TAB => self.close_scene_tab()?,
            ids::SCENE_ADD_ENTITY | ids::SCENE_RENAME_ENTITY | ids::SCENE_DUPLICATE_ENTITY |
            ids::SCENE_DELETE_ENTITY | ids::SCENE_CHANGE_PARENT | ids::SCENE_SAVE_BRANCH |
            ids::SCENE_PLACE_SCENE | ids::SCENE_ADD_COLLIDER => {
                if let Some(folder) = self.runtime_slot.map(|slot| self.runtime_path(slot)).or_else(|| self.scene.is_direct_scene().then(|| self.session.clone())) {
                    self.scene.edit_hierarchy(id, &folder, &self.options.root, self.window, self.font)?;
                }
            }
            ids::SCENE_FRAME | ids::SCENE_FIT | ids::SCENE_HIDE | ids::SCENE_SHOW | ids::SCENE_LIGHTING |
            ids::SCENE_MOVE_TOOL | ids::SCENE_ROTATE_TOOL | ids::SCENE_SCALE_TOOL
            | ids::SCENE_RECT_TOOL | ids::SCENE_TRANSFORM_TOOL | ids::SCENE_NAVIGATE_TOOL => {
                self.scene.viewport_tool(id);
            }
            ids::SCENE_PLAYER_CAMERA => {
                let folder = self.runtime_slot.map(|slot| self.runtime_path(slot)).or_else(|| self.scene.is_direct_scene().then(|| self.session.clone()));
                self.scene.choose_player_camera(self.window, self.font, folder.as_deref())?;
            }
            ids::SCENE_2D_MODE => self.scene.toggle_2d_mode(),
            ids::SCENE_CAMERA_SETTINGS => self.scene.edit_camera_settings(self.window, self.font)?,
            ids::SCENE_VIEW_LAYOUT => {
                self.scene.cycle_view_layout();
                self.place();
            }
            ids::SCENE_MORE_TOOLS => {
                if let Some(tool) = self.scene.choose_more_tools(self.window, self.font) {
                    self.click(tool)?;
                }
            }
            ids::SCENE_PIVOT_MODE => self.scene.toggle_pivot_mode(),
            ids::SCENE_SPACE_MODE => self.scene.toggle_space_mode(),
            ids::SCENE_SNAP_MODE => self.scene.cycle_snap_mode(),
            ids::SCENE_GRID_SETTINGS => self.scene.edit_grid_and_snap(self.window, self.font)?,
            ids::SCENE_PICK_LOCK => self.scene.toggle_pick_lock(),
            ids::SCENE_ISOLATE => self.scene.toggle_isolate(),
            ids::SCENE_RESTORE_VIS => self.scene.restore_visibility(),
            ids::SCENE_DRAW_MODE => self.scene.choose_draw_mode(self.window, self.font),
            ids::SCENE_GIZMOS => {
                self.scene.choose_gizmos(self.window, self.font);
                self.profiler.set_colliders_visible(self.scene.show_colliders());
            }
            ids::SCENE_EFFECTS => self.scene.choose_effects(self.window, self.font),
            ids::SCENE_OVERLAYS => self.scene.choose_overlays(self.window, self.font),
            ids::SCENE_GAME_VIEW => {
                self.scene.choose_game_view(self.window, self.font);
                self.place();
            }
            ids::SCENE_POSITION | ids::SCENE_LIGHT | ids::SCENE_APPLY | ids::SCENE_REVERT |
            ids::SCENE_ROTATION | ids::SCENE_SCALE | ids::SCENE_LIGHT_DIRECTION | ids::SCENE_LIGHT_SETTINGS => {
                if let Some(folder) = self.runtime_slot.map(|slot| self.runtime_path(slot)).or_else(|| self.scene.is_direct_scene().then(|| self.session.clone())) {
                    self.scene.edit(id, &folder, self.window, self.font)?;
                }
            }
            ids::TOGGLE_OUTPUT => {
                self.output_visible = !self.output_visible;
                self.place();
            }
            ids::BOTTOM_OUTPUT => {
                self.bottom_tab = BottomTab::Output;
                self.output_visible = true;
                self.place();
            }
            ids::BOTTOM_ASSETS if self.layout == Layout::Scene => {
                self.bottom_tab = BottomTab::Assets;
                self.output_visible = true;
                self.place();
            }
            ids::BOTTOM_ANIM if self.layout == Layout::Scene => {
                self.anim.ensure_loaded(&self.options.root);
                self.bottom_tab = BottomTab::Anim;
                self.output_visible = true;
                self.place();
            }
            ids::BOTTOM_INPUT if self.layout == Layout::Scene => {
                self.input.ensure_loaded(&self.options.root);
                self.bottom_tab = BottomTab::Input;
                self.output_visible = true;
                self.place();
            }
            ids::BOTTOM_PROFILER if self.layout == Layout::Scene => {
                self.record_live_profiler_sample();
                self.bottom_tab = BottomTab::Profiler;
                self.output_visible = true;
                self.place();
            }
            ids::PROFILER_COLLIDERS => {
                let next = !self.scene.show_colliders();
                self.scene.set_show_colliders(next);
                self.profiler.set_colliders_visible(next);
            }
            ids::PROFILER_SAMPLE => {
                self.record_live_profiler_sample();
            }
            ids::PROFILER_RESET => {
                self.profiler.reset();
            }
            ids::INPUT_ADD..=ids::INPUT_SAVE => {
                self.input.action(id, &self.options.root)?;
            }
            ids::INPUT_SOURCE => {
                let source = self.options.root.join(INPUT_FILE);
                if source.is_file() {
                    self.open(source)?;
                    self.set_layout(Layout::Code);
                    unsafe { SetFocus(self.editor.hwnd); }
                } else {
                    set_text(self.status, "Use Save Input to write zenith.input.zen first.");
                }
            }
            ids::ANIM_ADD_KEY..=ids::ANIM_SAVE => {
                let sel = self.scene.selected_transform_for_anim().map(|(id, n, p, r, s)| (id.to_owned(), n.to_owned(), p, r, s));
                let sel_ref = sel.as_ref().map(|(id, n, p, r, s)| (id.as_str(), n.as_str(), *p, *r, *s));
                self.anim.action(id, &self.options.root, sel_ref)?;
            }
            ids::ANIM_SOURCE => {
                let source = self.options.root.join(ANIM_FILE);
                if source.is_file() {
                    self.open(source)?;
                    self.set_layout(Layout::Code);
                    unsafe { SetFocus(self.editor.hwnd); }
                } else {
                    set_text(self.status, "Use Save Anim to write zenith.animations.zen first.");
                }
            }
            ids::BOTTOM_TERMINAL => {
                self.bottom_tab = BottomTab::Terminal;
                self.output_visible = true;
                self.place();
                unsafe {
                    SetFocus(self.terminal_in);
                }
            }
            ids::BOTTOM_PROBLEMS | ids::ERRORS_BADGE => {
                self.bottom_tab = BottomTab::Problems;
                self.output_visible = true;
                self.refresh_problems();
                self.place();
                unsafe {
                    SetFocus(self.problems_list);
                }
            }
            ids::PROBLEMS_LIST => {
                let sel = unsafe { SendMessageW(self.problems_list, LB_GETCURSEL, 0, 0) };
                if sel >= 0 {
                    if let Some((_, msg, path, line, col)) = self.problems_cache.get(sel as usize).cloned() {
                        if path.is_file() {
                            self.open(path)?;
                        }
                        self.editor.goto_line(line, col);
                        unsafe {
                            InvalidateRect(self.gutter, null(), 0);
                        }
                        set_text(self.status, msg);
                    }
                }
            }
            ids::CLOSE_TAB => self.close_tab()?,
            ids::MORE_TABS => self.more_tabs(),
            id if (ids::TAB_START..ids::TAB_START + TAB_SLOTS).contains(&id) => {
                let index = self.tab_offset + id - ids::TAB_START;
                if index < self.documents.len() {
                    self.switch_tab(index);
                    unsafe {
                        SetFocus(self.editor.hwnd);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn set_layout(&mut self, layout: Layout) {
        if layout == Layout::Ui {
            self.ui.ensure_loaded(&self.options.root);
        }
        if layout == Layout::Scene && self.layout != Layout::Scene {
            if self.scene_preview.is_none() && self.game.is_none() && self.build.is_none() {
                self.preview_watch = None;
            }
            self.bottom_tab = BottomTab::Assets;
            self.output_visible = true;
        } else if layout != Layout::Scene && self.bottom_tab == BottomTab::Assets {
            self.bottom_tab = BottomTab::Output;
        }
        self.layout = layout;
        self.place();
    }

    fn log(&mut self, label: &str, line: &str) {
        self.end_game_output();
        self.output_dirty = true;
        if label == "Build" && self.build_error_detail.is_none()
            && line.to_ascii_lowercase().contains("error:")
        {
            self.build_error_detail = Some(line.trim().to_owned());
        }
        if matches!(label, "Build" | "Test") {
            let entry = if label == "Build" {
                &self.build_entry
            } else {
                self.test_entry.as_ref().unwrap_or(&self.options.entry)
            };
            if let Some(diag) = parse_diagnostic_line(line, &self.options.root, entry)
            {
                self.diagnostics.push(diag);
            }
        }
        self.log_tail.push_str(&format!("[{label}] {line}\r\n"));
        self.limit_log();
    }

    fn append_game_output(&mut self, chunk: &str) {
        let chunk = chunk.replace('\r', "");
        for part in chunk.split_inclusive('\n') {
            if !self.game_output_partial {
                self.log_tail.push_str("[Game] ");
            }
            if let Some(line) = part.strip_suffix('\n') {
                self.log_tail.push_str(line);
                self.log_tail.push_str("\r\n");
                self.game_output_partial = false;
            } else {
                self.log_tail.push_str(part);
                self.game_output_partial = true;
            }
            self.output_dirty = true;
        }
        self.limit_log();
    }

    fn end_game_output(&mut self) {
        if std::mem::take(&mut self.game_output_partial) {
            self.log_tail.push_str("\r\n");
            self.output_dirty = true;
        }
    }

    fn limit_log(&mut self) {
        if self.log_tail.len() > 64_000 {
            if let Some(index) = self
                .log_tail
                .bytes()
                .skip(12_000)
                .position(|byte| byte == b'\n')
            {
                self.log_tail.drain(..12_001 + index);
                self.output_reset = true;
            } else if let Some((index, _)) = self.log_tail.char_indices().find(|(i, _)| *i >= 12_000) {
                self.log_tail.drain(..index);
                self.output_reset = true;
            }
        }
    }

    fn flush_output(&mut self) {
        if !self.output_dirty {
            return;
        }
        self.output_dirty = false;
        unsafe {
            if self.output_reset || self.output_flushed_len > self.log_tail.len() {
                self.output_reset = false;
                set_text(self.output, &self.log_tail);
                self.output_flushed_len = self.log_tail.len();
            } else if self.output_flushed_len < self.log_tail.len() {
                let slice = &self.log_tail[self.output_flushed_len..];
                let end = GetWindowTextLengthW(self.output);
                SendMessageW(self.output, EM_SETSEL, end as usize, end as isize);
                SendMessageW(self.output, EM_REPLACESEL_MSG, 0, wide(slice).as_ptr() as isize);
                self.output_flushed_len = self.log_tail.len();
            }
            let end = GetWindowTextLengthW(self.output);
            SendMessageW(self.output, EM_SETSEL, end as usize, end as isize);
            SendMessageW(self.output, 0x00B7 /* EM_SCROLLCARET */, 0, 0);
        }
    }

    fn poll(&mut self) -> Result<()> {
        if self.scene_is_visible() && self.scene_tabs.is_empty() && self.options.entry.is_file() {
            self.scene_tabs.push(self.options.entry.clone());
            self.active_scene_tab = Some(0);
            self.refresh_scene_tabs();
        }
        if self.scene_is_visible() && self.scene.needs_cache() && !self.scene.is_direct_scene() {
            if let Some(path) = self.scene_cache_path() { self.scene.show_cached(&path); }
        }
        if self.scene.is_direct_scene() {
            self.scene.flush_viewport_edit(&self.session)?;
        } else if let Some(slot) = self.runtime_slot.filter(|_| self.scene_is_visible() || self.scene.viewport_edit_pending()) {
            let folder = self.runtime_path(slot);
            let connected = self.scene.is_connected();
            if self.scene.poll(&folder.join(SCENE_FILE)) && self.scene_preview.is_some() {
                if let Some(path) = self.scene_cache_path() {
                    if let Err(error) = self.scene.cache_snapshot(&path) { self.log("Scene Preview", &error.to_string()); }
                }
            }
            if !connected && self.scene.is_connected() && self.scene_preview.is_some() && self.build.is_none() {
                set_text(self.status, "Scene preview ready. Game stopped.");
            }
            self.scene.flush_viewport_edit(&folder)?;
        }
        if self.source_watch.as_mut().is_some_and(|watch| watch.poll(&self.options.root, &self.options.entry)) {
            self.start_build(BuildMode::Run);
        }
        let preview_entry = self.preview_entry();
        if self.scene_is_visible() && !self.scene.is_direct_scene() && self.game.is_none() && self.build.is_none() && self.test.is_none()
            && preview_entry.is_file()
        {
            let refresh = self.preview_watch.as_mut().is_none_or(|watch| watch.poll(&self.options.root, &preview_entry));
            if refresh {
                self.preview_watch = Some(SourceWatch::new(&self.options.root, &preview_entry));
                if let Some(dir) = self.preview_cache_dir(&preview_entry) {
                    if self.scene_preview.is_none() && self.preview_cache_fresh(&preview_entry, &dir) {
                        if let Some(stem) = preview_entry.file_stem() {
                            let mut artifact = stem.to_os_string();
                            artifact.push(".exe");
                            if self.launch_scene_process(&dir, &artifact, true).is_ok() {
                                set_text(self.status, "Loading cached scene preview");
                                return Ok(());
                            }
                        }
                    }
                }
                if self.scene_preview.is_none() && !self.scene.has_snapshot() {
                    self.scene.disconnect("Building the scene preview...");
                }
                self.start_build(BuildMode::Preview);
            }
        }
        if Instant::now() >= self.next_disk_check {
            self.next_disk_check = Instant::now() + Duration::from_millis(750);
            self.refresh_open_files();
            self.checkpoint_drafts();
        }
        self.update_location();
        if self.build.is_none() && self.game.is_none() && self.test.is_none() {
            let (cur_line, _) = self.editor.cursor_line_col();
            if self.last_cursor_diag_line != Some(cur_line) {
                self.last_cursor_diag_line = Some(cur_line);
                if let Some(diag) = self.diagnostic_on_line(cur_line) {
                    set_text(self.status, diag.message.clone());
                }
            }
        }
        if let Some(deadline) = self.highlight_deadline {
            if Instant::now() >= deadline {
                self.highlight_deadline = None;
                let ext = self.active_ext().to_string();
                let errs = self.active_error_lines();
                self.editor.rehighlight(&ext, &errs);
                unsafe {
                    InvalidateRect(self.gutter, null(), 0);
                }
            }
        }
        if let Some((target_id, kf)) = self.anim.tick(0.055) {
            self.scene.preview_anim_pose(&target_id, kf.position, kf.rotation, kf.scale);
        }
        if self.bottom_tab == BottomTab::Profiler && self.output_visible {
            self.record_live_profiler_sample();
        }
        if let Some(snap) = self.git_poller.try_take() {
            let badge_visibility_changed = self.git.branch.is_some() != snap.branch.is_some();
            let branch_label = snap
                .branch
                .as_ref()
                .map(|b| format!("git: {b}"))
                .unwrap_or_default();
            if branch_label != read_text(self.git_badge) {
                set_text(self.git_badge, branch_label);
            }
            self.git = snap;
            if badge_visibility_changed {
                self.place();
            }
            unsafe {
                InvalidateRect(self.files, null(), 0);
            }
        }
        if let Some(chunk) = self.terminal.drain_output(64) {
            unsafe {
                let end = GetWindowTextLengthW(self.terminal_out);
                SendMessageW(self.terminal_out, EM_SETSEL, end as usize, end as isize);
                SendMessageW(
                    self.terminal_out,
                    EM_REPLACESEL_MSG,
                    0,
                    wide(chunk).as_ptr() as isize,
                );
                let new_end = GetWindowTextLengthW(self.terminal_out);
                SendMessageW(self.terminal_out, EM_SETSEL, new_end as usize, new_end as isize);
                SendMessageW(self.terminal_out, 0x00B7, 0, 0);
            }
        }
        if let Some(deadline) = self.lsp_sync_deadline {
            if Instant::now() >= deadline {
                self.lsp_sync_deadline = None;
                self.capture_editor();
                if let (Some(lsp), Some(doc)) = (
                    self.lsp.as_mut(),
                    self.active.and_then(|i| self.documents.get(i)),
                ) {
                    if doc.disk.is_some() {
                        lsp.sync_document(&doc.path, &doc.text);
                    }
                }
            }
        }
        self.apply_lsp_events()?;
        let mut logs = Vec::new();
        let create_status = Process::poll(&mut self.create, |line| logs.push(("Create", line)))?;
        let build_status = Process::poll(&mut self.build, |line| logs.push(("Build", line)))?;
        let game_status = Process::poll(&mut self.game, |line| logs.push(("Game", line)))?;
        let preview_status = Process::poll(&mut self.scene_preview, |line| logs.push(("Scene Preview", line)))?;
        let rig_status = Process::poll(&mut self.rig, |line| logs.push(("Rig", line)))?;
        let test_status = Process::poll(&mut self.test, |line| logs.push(("Test", line)))?;
        let previous_diagnostic_count = self.diagnostics.len();
        for (label, line) in logs {
            if label == "Game" {
                self.append_game_output(&line);
            } else {
                self.log(label, &line);
            }
        }
        if let Some(status) = create_status {
            if let Some((original, project)) = self.new_project.take() {
                if status.success() {
                    if original == self.options.root {
                        let entry = workspace_entry(&project);
                        self.switch_project(project, entry)?;
                    } else {
                        self.log("Create", &format!("Project created at {}", project.display()));
                    }
                } else {
                    set_text(self.status, "Project creation failed. See Output.");
                }
            }
        }
        if previous_diagnostic_count != self.diagnostics.len() {
            self.refresh_problems();
        }
        if let Some(status) = game_status {
            self.stop_runtime();
            self.preview_watch = None;
            if !self.build_failed && self.build.is_none() && build_status.is_none() {
                set_text(self.status, format!("Program {status}. Watching for changes."));
            }
            self.log("Game", &status.to_string());
            unsafe {
                InvalidateRect(self.run_button, null(), 0);
            }
        }
        if let Some(status) = preview_status {
            self.stop_runtime();
            self.log("Scene Preview", &status.to_string());
            if status.success() {
                self.scene.disconnect("The project entry did not open a Zenith Scene.");
                if self.build.is_none() { set_text(self.status, "No scene preview for this entry"); }
            } else {
                self.scene.disconnect("Scene preview exited. See Output for details.");
                if self.build.is_none() { set_text(self.status, "Scene preview exited. See Output."); }
            }
        }
        if let Some(status) = rig_status {
            set_text(self.rig_view, if status.success() {
                "Open a .zmodel or an OBJ and .zanim rig."
            } else {
                "Model import failed. See Output."
            });
            if !status.success() {
                self.bottom_tab = BottomTab::Output;
                self.output_visible = true;
                self.place();
            }
            self.log("Rig", &status.to_string());
            unsafe {
                InvalidateRect(self.rig_view, null(), 1);
            }
        }
        if let Some(status) = test_status {
            set_text(
                self.status,
                if status.success() {
                    "Tests passed"
                } else {
                    "Tests failed · see Output"
                },
            );
            self.log("Test", &status.to_string());
            self.test_entry = None;
            self.refresh_problems();
        }
        if let Some(status) = build_status {
            self.build_done(status);
        }
        if build_status.is_some() || test_status.is_some() {
            unsafe { InvalidateRect(self.run_button, null(), 0); }
        }
        self.refresh_run_control();
        self.flush_output();
        Ok(())
    }

    fn record_live_profiler_sample(&mut self) {
        let folder = self.runtime_slot.map(|slot| self.runtime_path(slot)).unwrap_or_else(|| self.session.clone());
        let prof_path = folder.join("scene-profiler.tsv");
        if let Ok(text) = fs::read_to_string(&prof_path) {
            if let Some(sample) = FrameSample::from_tsv(&text) {
                self.profiler.record_sample(sample);
                return;
            }
        }
        let (entities, colliders) = self.scene.profiler_counts();
        self.profiler.record_sample(FrameSample {
            total_ms: 0.0,
            update_ms: 0.0,
            physics_ms: 0.0,
            render_ms: 0.0,
            ui_ms: 0.0,
            entities,
            colliders,
        });
    }

    fn active_button(&self, id: usize) -> bool {
        match id {
            ids::CODE_VIEW => self.layout == Layout::Code,
            ids::SCENE_VIEW => self.layout == Layout::Scene,
            ids::UI_VIEW => self.layout == Layout::Ui,
            ids::SCENE_MOVE_TOOL | ids::SCENE_ROTATE_TOOL | ids::SCENE_SCALE_TOOL
            | ids::SCENE_RECT_TOOL | ids::SCENE_TRANSFORM_TOOL | ids::SCENE_NAVIGATE_TOOL => self.scene.transform_tool_active(id),
            ids::SCENE_PLAYER_CAMERA => self.scene.player_camera_active(),
            ids::SCENE_2D_MODE => self.scene.is_2d_mode(),
            ids::SCENE_PIVOT_MODE => self.scene.is_center_pivot(),
            ids::SCENE_SPACE_MODE => self.scene.is_global_space(),
            ids::SCENE_SNAP_MODE => self.scene.is_snap_enabled(),
            ids::SCENE_GAME_VIEW => self.scene.game_view_active(),
            ids::SCENE_PICK_LOCK => self.scene.has_unpickable(),
            ids::SCENE_ISOLATE => self.scene.is_isolated(),
            ids::RIG_VIEW => self.layout == Layout::Rig,
            ids::SPLIT_VIEW => self.layout == Layout::Split,
            ids::EXPLORER_VIEW => {
                if self.layout == Layout::Scene {
                    self.output_visible && self.bottom_tab == BottomTab::Assets
                } else { self.explorer_visible }
            }
            ids::TOGGLE_OUTPUT => self.output_visible,
            ids::BOTTOM_OUTPUT => self.bottom_tab == BottomTab::Output,
            ids::BOTTOM_ASSETS => self.bottom_tab == BottomTab::Assets,
            ids::BOTTOM_ANIM => self.bottom_tab == BottomTab::Anim,
            ids::BOTTOM_INPUT => self.bottom_tab == BottomTab::Input,
            ids::BOTTOM_PROFILER => self.bottom_tab == BottomTab::Profiler,
            ids::PROFILER_COLLIDERS => self.scene.show_colliders(),
            ids::BOTTOM_TERMINAL => self.bottom_tab == BottomTab::Terminal,
            ids::BOTTOM_PROBLEMS => self.bottom_tab == BottomTab::Problems,
            ids::PAUSE => self.paused,
            id if (ids::TAB_START..ids::TAB_START + TAB_SLOTS).contains(&id) => {
                self.active == Some(self.tab_offset + id - ids::TAB_START)
            }
            id if (ids::SCENE_TAB_START..ids::SCENE_TAB_START + ids::SCENE_TAB_SLOTS).contains(&id) => {
                self.active_scene_tab == Some(id - ids::SCENE_TAB_START)
            }
            _ => false,
        }
    }

    fn run_busy(&self) -> bool {
        self.source_watch.is_some() || (self.build.is_some() && self.build_mode != BuildMode::Preview) || self.test.is_some()
    }

    fn refresh_run_control(&self) {
        let label = if self.run_busy() { "Stop" } else { "Run  F5" };
        if read_text(self.run_button) != label {
            set_text(self.run_button, label);
        }
        let target = match self.run_profile.target {
            Target::Desktop => "Desktop",
            Target::Web => "Web",
        };
        if read_text(self.run_dropdown) != target {
            set_text(self.run_dropdown, target);
        }
    }

    fn show_run_actions(&mut self) -> Result<()> {
        let choice = unsafe {
            let popup = CreatePopupMenu();
            if popup.is_null() { return Err(std::io::Error::last_os_error().into()); }
            for (target, id, title) in [
                (Target::Desktop, ids::TARGET_DESKTOP, "Desktop"),
                (Target::Web, ids::TARGET_WEB, "Web (Google Chrome)"),
            ] {
                let checked = if self.run_profile.target == target { MF_CHECKED } else { MF_UNCHECKED };
                AppendMenuW(popup, MF_STRING | checked, id, wide(title).as_ptr());
            }
            AppendMenuW(popup, MF_SEPARATOR, 0, null());
            for (id, title) in [
                (ids::RUN, "Run Project\tF5"),
                (ids::RESTART, "Restart\tCtrl+Shift+F5"),
                (ids::STOP, "Stop\tShift+F5"),
                (ids::BUILD_PROJECT, "Build Release\tCtrl+Shift+B"),
                (ids::EXPORT_PRESET, "Export Windows Preset\tCtrl+Shift+E"),
                (ids::TEST, "Run Tests\tF6"),
                (ids::RUN_CONFIGURATION, "Run Configuration…"),
            ] {
                let state = if id == ids::STOP && !self.run_busy() { MF_GRAYED } else { MF_ENABLED };
                AppendMenuW(popup, MF_STRING | state, id, wide(title).as_ptr());
            }
            let mut anchor = RECT::default();
            GetWindowRect(self.run_dropdown, &mut anchor);
            let choice = TrackPopupMenu(popup, TPM_RETURNCMD | TPM_NONOTIFY,
                anchor.left, anchor.bottom, 0, self.window, null());
            DestroyMenu(popup);
            choice
        };
        if choice != 0 { self.click(choice as usize)?; }
        self.refresh_run_control();
        Ok(())
    }

    fn cycle_tab(&mut self, backwards: bool) {
        if let Some(index) = self.active {
            let count = self.documents.len();
            if count > 1 {
                self.switch_tab((index + if backwards { count - 1 } else { 1 }) % count);
            }
        }
    }

    fn dismiss_hover_popup(&mut self) {
        if !self.hover_popup.is_null() {
            unsafe {
                DestroyWindow(self.hover_popup);
            }
            self.hover_popup = null_mut();
        }
    }

    fn show_hover_popup(&mut self, text: &str, pt: POINT) {
        self.dismiss_hover_popup();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        unsafe {
            let instance = GetModuleHandleW(null());
            let max_line = trimmed.lines().map(str::len).max().unwrap_or(10) as i32;
            let w = (max_line * 8 + 32).clamp(210, 560);
            let lines = trimmed.lines().count().max(1) as i32;
            let h = (lines * 20 + 28).clamp(44, 210);
            let popup = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                wide("ZenithHoverCard").as_ptr(),
                wide(trimmed).as_ptr(),
                WS_POPUP | WS_VISIBLE,
                pt.x + 12,
                pt.y + 18,
                w,
                h,
                self.window,
                null_mut(),
                instance,
                null(),
            );
            if !popup.is_null() {
                SendMessageW(popup, WM_SETFONT, self.mono as usize, 0);
                InvalidateRect(popup, null(), 1);
                self.hover_popup = popup;
            }
        }
    }

    fn close(&mut self) {
        self.dismiss_hover_popup();
        self.save_current_session();
        if let Some(recovery) = self.recovery.as_ref() { let _ = recovery.clear(); }
        self.lsp = None;
        self.terminal.stop();
        self.stop_project_tasks();
        if let Some(mut process) = self.create.take() {
            process.stop();
        }
        if let Some(mut process) = self.rig.take() {
            process.stop();
        }
        let _ = fs::remove_dir_all(&self.session);
    }
}

impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            for object in [self.font, self.small_font, self.mono] {
                DeleteObject(object);
            }
        }
    }
}

unsafe extern "system" fn gutter_proc(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    if message == WM_PAINT {
        let painted = APP.with(|slot| {
            let Ok(borrow) = slot.try_borrow() else {
                return false;
            };
            let Some(app) = borrow.as_ref() else {
                return false;
            };
            let (cur, _) = app.editor.cursor_line_col();
            let errs = app.active_error_lines();
            paint_gutter(
                hwnd,
                app.mono,
                cur,
                &errs,
                app.editor.gutter_step(),
                app.settings.line_numbers,
                |row| {
                    let line = app.editor.source_line_at_row(row)?;
                    Some((line as i32, app.editor.fold_marker(line)))
                },
            );
            true
        });
        if painted {
            return 0;
        }
    } else if message == WM_LBUTTONDOWN {
        let (x, y) = client_point(l);
        APP.with(|slot| {
            if let Ok(borrow) = slot.try_borrow() {
                if let Some(app) = borrow.as_ref() {
                    let row = (y - 2).max(0) / app.editor.gutter_step();
                    if let Some(line) = app.editor.source_line_at_row(row) {
                        if x >= 16 || !app.editor.toggle_line_fold(line) {
                            app.editor.goto_line(line, None);
                        }
                    }
                    SetFocus(app.editor.hwnd);
                    InvalidateRect(hwnd, null(), 0);
                    app.update_location();
                }
            }
        });
        return 0;
    }
    DefWindowProcW(hwnd, message, w, l)
}

unsafe extern "system" fn output_proc(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    let res = if let Some(orig) = ORIG_OUTPUT_PROC {
        orig(hwnd, message, w, l)
    } else {
        DefWindowProcW(hwnd, message, w, l)
    };
    if message == WM_LBUTTONDBLCLK {
        APP.with(|slot| {
            if let Ok(mut borrow) = slot.try_borrow_mut() {
                if let Some(app) = borrow.as_mut() {
                    let _ = app.jump_to_output_line_at_caret();
                }
            }
        });
    }
    res
}

unsafe extern "system" fn button_proc(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    if message == WM_MOUSEMOVE {
        let changed = APP.with(|slot| {
            let Ok(mut borrow) = slot.try_borrow_mut() else {
                return None;
            };
            let app = borrow.as_mut()?;
            if app.hovered_button != Some(hwnd) {
                let prev = app.hovered_button.replace(hwnd);
                return Some(prev);
            }
            None
        });
        if let Some(prev) = changed {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut tme);
            InvalidateRect(hwnd, null(), 0);
            if let Some(old) = prev {
                InvalidateRect(old, null(), 0);
            }
        }
    } else if message == 0x02A3 /* WM_MOUSELEAVE */ {
        let cleared = APP.with(|slot| {
            let Ok(mut borrow) = slot.try_borrow_mut() else {
                return false;
            };
            if let Some(app) = borrow.as_mut() {
                if app.hovered_button == Some(hwnd) {
                    app.hovered_button = None;
                    return true;
                }
            }
            false
        });
        if cleared {
            InvalidateRect(hwnd, null(), 0);
        }
    } else if message == WM_LBUTTONUP {
        let id = GetDlgCtrlID(hwnd) as usize;
        if (ids::TAB_START..ids::TAB_START + TAB_SLOTS).contains(&id) {
            let (x, _) = client_point(l);
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc);
            if rc.right >= 54 && x >= rc.right - 22 {
                APP.with(|slot| {
                    if let Ok(mut borrow) = slot.try_borrow_mut() {
                        if let Some(app) = borrow.as_mut() {
                            let idx = app.tab_offset + id - ids::TAB_START;
                            let _ = app.close_tab_at(idx);
                        }
                    }
                });
                return 0;
            }
        }
    } else if message == WM_MBUTTONUP {
        let id = GetDlgCtrlID(hwnd) as usize;
        if (ids::TAB_START..ids::TAB_START + TAB_SLOTS).contains(&id) {
            APP.with(|slot| {
                if let Ok(mut borrow) = slot.try_borrow_mut() {
                    if let Some(app) = borrow.as_mut() {
                        let idx = app.tab_offset + id - ids::TAB_START;
                        let _ = app.close_tab_at(idx);
                    }
                }
            });
            return 0;
        }
    }
    if let Some(orig) = ORIG_BUTTON_PROC {
        orig(hwnd, message, w, l)
    } else {
        DefWindowProcW(hwnd, message, w, l)
    }
}

unsafe extern "system" fn viewport_proc(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    if message == WM_PAINT {
        let child = FindWindowExW(hwnd, null_mut(), wide("ZenithWindowClass").as_ptr(), null());
        if child.is_null() {
            let painted = APP.with(|slot| {
                let Ok(borrow) = slot.try_borrow() else {
                    return false;
                };
                let Some(app) = borrow.as_ref() else {
                    return false;
                };
                let (headline, hint) = if app.rig.is_some() {
                    ("Loading Character Rig", "Preparing interactive 3D rig viewport.")
                } else {
                    ("Character Preview", "Open a .zmodel or an OBJ and .zanim pair to test clips and movement.")
                };
                theme::paint_character_preview(hwnd, app.font, app.small_font, headline, hint);
                true
            });
            if painted {
                return 0;
            }
        }
    } else if message == WM_ERASEBKGND {
        return 1;
    }
    if let Some(orig) = ORIG_VIEWPORT_PROC {
        orig(hwnd, message, w, l)
    } else {
        DefWindowProcW(hwnd, message, w, l)
    }
}

unsafe extern "system" fn hover_proc(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    if message == WM_PAINT {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut paint);
        let mut rect = RECT::default();
        GetClientRect(hwnd, &mut rect);
        draw_round_box(dc, &rect, panel(), edge_bright(), 8);
        let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HFONT;
        let prev = if !font.is_null() { SelectObject(dc, font) } else { null_mut() };
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, ink());
        let mut body = RECT {
            left: 12,
            top: 10,
            right: rect.right - 12,
            bottom: rect.bottom - 10,
        };
        let label = wide(read_text(hwnd));
        DrawTextW(
            dc,
            label.as_ptr(),
            -1,
            &mut body,
            DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
        );
        if !prev.is_null() {
            SelectObject(dc, prev);
        }
        EndPaint(hwnd, &paint);
        return 0;
    }
    DefWindowProcW(hwnd, message, w, l)
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    if message == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    if message == WM_GETMINMAXINFO {
        let info = &mut *(l as *mut MINMAXINFO);
        info.ptMinTrackSize.x = 920;
        info.ptMinTrackSize.y = 610;
        return 0;
    }
    if matches!(
        message,
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX
    ) {
        let dc = w as HDC;
        let id = GetDlgCtrlID(l as HWND) as usize;
        let has_errs = id == ids::ERRORS_BADGE && !read_text(l as HWND).starts_with("0 ");
        let background = if id == ids::BUILD_ERROR {
            theme::danger_bg()
        } else if matches!(id, ids::LANG_BADGE | ids::GIT_BRANCH) {
            accent_soft()
        } else if id == ids::ERRORS_BADGE {
            if has_errs { theme::danger_bg() } else { surface_alt() }
        } else if id == crate::scene_inspector::FILTER
            || (crate::scene_inspector::FIELD_START..crate::scene_inspector::FIELD_END).contains(&id)
            || (ids::FILES..=ids::RIG).contains(&id)
            || matches!(
                id,
                ids::SEARCH
                    | ids::FIND_INPUT
                    | ids::REPLACE_INPUT
                    | ids::TERMINAL_OUT
                    | ids::TERMINAL_IN
                    | ids::PROBLEMS_LIST
                    | ids::SCENE_FILTER
                    | ids::SCENE_LIST
                    | ids::SCENE_DETAILS
            )
        {
            bg()
        } else {
            panel()
        };
        SetTextColor(
            dc,
            if id == ids::BUILD_ERROR {
                danger()
            } else if id == ids::ERRORS_BADGE {
                if has_errs { danger() } else { muted() }
            } else if matches!(id, ids::STATUS | ids::BRAND | ids::LANG_BADGE | ids::GIT_BRANCH) {
                accent()
            } else if matches!(
                id,
                ids::SOURCE_LOCATION | ids::FIND_STATUS | ids::SCENE_SUMMARY
            ) {
                muted()
            } else {
                ink()
            },
        );
        SetBkColor(dc, background);
        SetDCBrushColor(dc, background);
        return GetStockObject(DC_BRUSH) as LRESULT;
    }
    let handled = APP.with(|slot| {
        let Ok(mut borrow) = slot.try_borrow_mut() else {
            return None;
        };
        let app = borrow.as_mut()?;
        let result = match message {
            WM_SIZE => {
                app.place();
                Ok(())
            }
            WM_TIMER if w == 2 => {
                if app.scene_is_visible() {
                    app.scene.tick_smoothing(0.016);
                }
                Ok(())
            }
            WM_TIMER => app.poll(),
            WM_DRAWITEM => {
                let item = &*(l as *const DRAWITEMSTRUCT);
                if item.CtlID as usize == ids::FILES {
                    theme::draw_file(
                        item,
                        &app.rows,
                        app.font,
                        &app.options.entry,
                        &app.git.files,
                    );
                } else if item.CtlID as usize == ids::SCENE_LIST {
                    app.scene.draw_row(item, app.font, app.small_font);
                } else if let Some(index) = app.scene.viewport_index_for_ctl(item.CtlID as usize) {
                    app.scene.draw_viewport_at(index, item, app.small_font);
                } else if item.CtlID as usize == ids::UI_LIST {
                    app.ui.draw_row(item, app.font, app.small_font);
                } else if item.CtlID as usize == ids::UI_CANVAS {
                    app.ui.draw_canvas(item, app.font, app.small_font);
                } else if item.CtlID as usize == ids::ANIM_TIMELINE {
                    app.anim.draw_timeline(item, app.small_font);
                } else if item.CtlID as usize == ids::INPUT_LIST {
                    app.input.draw_row(item, app.font, app.small_font);
                } else if item.CtlID as usize == ids::PROFILER_BARS {
                    app.profiler.draw_bars(item, app.small_font);
                } else if item.CtlID as usize == ids::PROBLEMS_LIST {
                    let display: Vec<(String, String)> = app
                        .problems_cache
                        .iter()
                        .map(|(loc, msg, _, _, _)| (loc.clone(), msg.clone()))
                        .collect();
                    theme::draw_diagnostic_row(item, &display, app.font, app.small_font);
                } else {
                    let is_running_stop = matches!(item.CtlID as usize, ids::STOP | ids::PRIMARY_RUN)
                        && app.run_busy();
                    let hovered = app.hovered_button == Some(item.hwndItem);
                    theme::draw_button(
                        item,
                        app.font,
                        app.small_font,
                        app.active_button(item.CtlID as usize),
                        hovered,
                        is_running_stop,
                        app.paused,
                    );
                }
                return Some(1);
            }
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(window, &mut paint);
                let mut rect = RECT::default();
                GetClientRect(window, &mut rect);
                fill_rect(dc, &rect, panel());
                fill_rect(
                    dc,
                    &RECT {
                        left: 0,
                        top: HEADER,
                        right: RAIL,
                        bottom: rect.bottom - STATUS_HEIGHT,
                    },
                    bg(),
                );
                // Vertical divider between Activity Rail and Explorer
                fill_rect(
                    dc,
                    &RECT {
                        left: RAIL,
                        top: HEADER,
                        right: RAIL + 1,
                        bottom: rect.bottom - STATUS_HEIGHT,
                    },
                    edge(),
                );
                for (top, bottom) in [
                    (HEADER - 1, HEADER),
                    (rect.bottom - STATUS_HEIGHT, rect.bottom - STATUS_HEIGHT + 1),
                ] {
                    fill_rect(
                        dc,
                        &RECT {
                            left: 0,
                            top,
                            right: rect.right,
                            bottom,
                        },
                        edge(),
                    );
                }
                // Live Status indicator dot
                let dot_color = if !app.diagnostics.is_empty() && app.build.is_none() && app.game.is_none() {
                    danger()
                } else if app.build.is_some() || app.paused {
                    warning()
                } else if app.game.is_some() {
                    accent()
                } else {
                    muted()
                };
                let dot_rect = RECT {
                    left: 11,
                    top: rect.bottom - STATUS_HEIGHT + 9,
                    right: 21,
                    bottom: rect.bottom - STATUS_HEIGHT + 19,
                };
                draw_round_box(dc, &dot_rect, dot_color, dot_color, 10);
                if app.git.branch.is_some() {
                    crate::icons::draw_icon(
                        dc,
                        crate::icons::Icon::GitBranch,
                        rect.right - 331,
                        rect.bottom - STATUS_HEIGHT + 14,
                        11,
                        accent(),
                    );
                }

                let (sidebar, code, scene_height) = app.splits(rect.right, rect.bottom);
                let bottom = app.content_bottom(rect.bottom);
                if app.layout == Layout::Scene {
                    let [hierarchy, viewport, mut inspector] = scene_workspace_rects(rect.right, bottom);
                    inspector.bottom = rect.bottom - STATUS_HEIGHT - 8;
                    for pane in [hierarchy, viewport, inspector] {
                        let frame = RECT {
                            left: pane.left - 4, top: pane.top - 4,
                            right: pane.right + 4, bottom: pane.bottom + 4,
                        };
                        draw_round_box(dc, &frame, bg(), edge(), 6);
                    }
                }
                if app.explorer_visible && app.layout != Layout::Scene {
                    draw_round_box(dc, &RECT {
                        left: RAIL + 6, top: HEADER + 33,
                        right: RAIL + sidebar + 4, bottom: HEADER + 59,
                    }, bg(), edge_bright(), 6);
                    draw_round_box(dc, &RECT {
                        left: RAIL + 5, top: HEADER + 64,
                        right: RAIL + sidebar + 4, bottom: bottom - 33,
                    }, bg(), edge(), 4);
                }
                if app.output_visible {
                    let output_right = if app.layout == Layout::Scene {
                        scene_workspace_rects(rect.right, bottom)[2].left - 10
                    } else { rect.right };
                    draw_round_box(
                        dc,
                        &RECT {
                            left: RAIL + 5,
                            top: bottom + 31,
                            right: output_right - 11,
                            bottom: rect.bottom - STATUS_HEIGHT - 5,
                        },
                        bg(),
                        edge(),
                        4,
                    );
                    if app.bottom_tab == BottomTab::Terminal {
                        draw_round_box(
                            dc,
                            &RECT {
                                left: RAIL + 6,
                                top: rect.bottom - STATUS_HEIGHT - 32,
                                right: output_right - 12,
                                bottom: rect.bottom - STATUS_HEIGHT - 7,
                            },
                            bg(),
                            edge_bright(),
                            4,
                        );
                    }
                }

                // Subtle splitter indicator & tactile dots between Editor and Viewports
                if matches!(app.layout, Layout::Rig | Layout::Split) {
                    let right = RAIL + sidebar + code + 18;
                    let dock_width = app.scene_dock_width(rect.right);
                    let view_right = rect.right - 10 - dock_width;
                    if dock_width != 0 {
                        let edge = view_right + 5;
                        fill_rect(dc, &RECT {
                            left: edge, top: HEADER, right: edge + 1, bottom,
                        }, edge_bright());
                    }
                    fill_rect(
                        dc,
                        &RECT {
                            left: right,
                            top: HEADER + 6,
                            right: right + 2,
                            bottom: bottom - 6,
                        },
                        edge(),
                    );
                    let mid_y = (HEADER + bottom) / 2;
                    for dy in [-6, 0, 6] {
                        fill_rect(
                            dc,
                            &RECT {
                                left: right - 1,
                                top: mid_y + dy - 1,
                                right: right + 3,
                                bottom: mid_y + dy + 2,
                            },
                            edge_bright(),
                        );
                    }
                    if app.layout == Layout::Split && dock_width == 0 {
                        let split_y = HEADER + 9 + scene_height;
                        fill_rect(
                            dc,
                            &RECT {
                                left: right + 6,
                                top: split_y,
                                right: view_right,
                                bottom: split_y + 2,
                            },
                            edge(),
                        );
                        let mid_x = (right + 6 + view_right) / 2;
                        for dx in [-6, 0, 6] {
                            fill_rect(
                                dc,
                                &RECT {
                                    left: mid_x + dx - 1,
                                    top: split_y - 1,
                                    right: mid_x + dx + 2,
                                    bottom: split_y + 3,
                                },
                                edge_bright(),
                            );
                        }
                    }
                }
                if app.output_visible {
                    let top = bottom + 3;
                    let right = if app.layout == Layout::Scene {
                        scene_workspace_rects(rect.right, bottom)[2].left - 10
                    } else { rect.right };
                    fill_rect(
                        dc,
                        &RECT {
                            left: RAIL,
                            top,
                            right,
                            bottom: top + 1,
                        },
                        edge(),
                    );
                }
                EndPaint(window, &paint);
                return Some(0);
            }
            WM_CONTEXTMENU => {
                let target = w as HWND;
                let (x, y) = client_point(l);
                if target == app.files {
                    app.explorer_context_menu(x, y)
                } else if let Some(slot) = app.tab_buttons.iter().position(|&h| h == target) {
                    app.tab_context_menu(slot, x, y)
                } else {
                    Ok(())
                }
            }
            WM_LBUTTONDOWN => {
                let (x, y) = client_point(l);
                app.drag = app.divider_at(x, y);
                if app.drag.is_some() {
                    SetCapture(window);
                }
                Ok(())
            }
            WM_MOUSEMOVE => {
                app.dismiss_hover_popup();
                let (x, y) = client_point(l);
                app.drag_divider(x, y);
                if let Some(divider) = app.drag.or_else(|| app.divider_at(x, y)) {
                    let cursor = match divider {
                        Divider::Sidebar | Divider::Editor => IDC_SIZEWE,
                        Divider::Viewports | Divider::Output => IDC_SIZENS,
                    };
                    SetCursor(LoadCursorW(null_mut(), cursor));
                }
                Ok(())
            }
            WM_PROJECT_FILES_CHANGED => {
                let paths = project_files(&app.options.root, app.show_generated);
                if paths != app.paths {
                    app.paths = paths;
                    app.refresh_tree();
                    app.git_poller.refresh(&app.options.root);
                }
                Ok(())
            }
            WM_EDITOR_DOT_COMPLETE => {
                app.dismiss_hover_popup();
                app.request_lsp_at_caret(ids::COMPLETE);
                Ok(())
            }
            WM_EDITOR_MOUSE_HOVER => {
                let line_0 = (w & 0xffff) as usize;
                let col_0 = ((w >> 16) & 0xffff) as usize;
                let sx = (l & 0xffff) as i16 as i32;
                let sy = ((l >> 16) & 0xffff) as i16 as i32;
                app.hover_screen_pt = Some(POINT { x: sx, y: sy });
                if let Some(doc) = app.active.and_then(|i| app.documents.get(i)) {
                    if let Some(lsp) = app.lsp.as_mut() {
                        lsp.request_hover(&doc.path, line_0, col_0);
                    }
                }
                Ok(())
            }
            WM_EDITOR_CONTEXTMENU => {
                let (x, y) = client_point(l);
                app.editor_context_menu(x, y)
            }
            crate::scene_viewport::MESSAGE => {
                app.scene.viewport_input_at(w >> 16, (w & 0xffff) as u32, l);
                Ok(())
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL if app.scene_is_visible() => {
                let (x, y) = client_point(l);
                let Some(index) = app.scene.viewport_at_screen_point(x, y) else {
                    return None;
                };
                app.scene.viewport_input_at(index, message, w as LPARAM);
                Ok(())
            }
            crate::scene_inspector::MESSAGE => {
                if let Some(property) = crate::scene_inspector::Property::from_button(w) {
                    let folder = app.runtime_slot.map(|slot| app.runtime_path(slot)).or_else(|| app.scene.is_direct_scene().then(|| app.session.clone()));
                    app.scene.edit_field(property, l != 0, folder.as_deref())
                } else if let Some(idx) = crate::scene_inspector::script_index_from_button(w) {
                    app.scene.edit_script_property(idx, l != 0)
                } else { Ok(()) }
            }
            WM_COMMAND if w >> 16 == 0 && crate::scene_inspector::script_index_from_button(w & 0xffff).is_some() => {
                let idx = crate::scene_inspector::script_index_from_button(w & 0xffff).unwrap();
                app.scene.edit_script_property(idx, false)
            }
            WM_COMMAND if w >> 16 == 0 && crate::scene_inspector::Property::from_button(w & 0xffff).is_some() => {
                let property = crate::scene_inspector::Property::from_button(w & 0xffff).unwrap();
                let folder = app.runtime_slot.map(|slot| app.runtime_path(slot)).or_else(|| app.scene.is_direct_scene().then(|| app.session.clone()));
                if property.is_picker() {
                    app.scene.pick_asset_property(property, folder.as_deref(), &app.options.root, app.window, app.font)
                } else {
                    app.scene.edit_field(property, false, folder.as_deref())
                }
            }
            ASSET_DROP_MESSAGE => {
                let mut res = Ok(());
                if app.layout == Layout::Scene {
                    if let Some(row) = app.rows.get(w) {
                        if let Ok(rel) = row.path.strip_prefix(&app.options.root) {
                            let rel_str = rel.to_string_lossy().replace('\\', "/");
                            let lower = rel_str.to_ascii_lowercase();
                            if lower.ends_with(".obj") || lower.ends_with(".zmodel") {
                                if let Some(folder) = app.runtime_slot.map(|slot| app.runtime_path(slot)).or_else(|| app.scene.is_direct_scene().then(|| app.session.clone())) {
                                    res = app.scene.drop_mesh_asset(&rel_str, &folder);
                                }
                            } else if lower.ends_with(".zscene.zen") {
                                if let Some(folder) = app.runtime_slot.map(|slot| app.runtime_path(slot)).or_else(|| app.scene.is_direct_scene().then(|| app.session.clone())) {
                                    res = app.scene.drop_reusable_scene(&rel_str, &folder);
                                }
                            }
                        }
                    }
                }
                res
            }
            WM_COMMAND if w & 0xffff == crate::scene_inspector::FILTER && w >> 16 == EN_CHANGE as usize => {
                app.scene.filter_fields();
                Ok(())
            }
            WM_COMMAND if w >> 16 == 0 && (crate::scene_inspector::GROUP_START..crate::scene_inspector::GROUP_END).contains(&(w & 0xffff)) => {
                app.scene.toggle_field_group(w & 0xffff);
                Ok(())
            }
            crate::scene_panel::HIERARCHY_DROP_MESSAGE => {
                if let Some(folder) = app.runtime_slot.map(|slot| app.runtime_path(slot)).or_else(|| app.scene.is_direct_scene().then(|| app.session.clone())) {
                    app.scene.finish_hierarchy_drag(w, &folder)
                } else { Ok(()) }
            }
            crate::ui_panel::CANVAS_MESSAGE => {
                app.ui.handle_canvas_message(w, l);
                Ok(())
            }
            crate::anim_panel::TIMELINE_MESSAGE => {
                app.anim.set_time(w as f32 / 1000.0);
                if let Some((target_id, kf)) = app.anim.current_pose() {
                    app.scene.preview_anim_pose(&target_id, kf.position, kf.rotation, kf.scale);
                }
                Ok(())
            }
            WM_COMMAND if w & 0xffff == ids::UI_LIST && w >> 16 == LBN_SELCHANGE as usize => {
                app.ui.select_list();
                Ok(())
            }
            WM_COMMAND if w & 0xffff == ids::INPUT_LIST && w >> 16 == LBN_SELCHANGE as usize => {
                app.input.select_list();
                Ok(())
            }
            WM_COMMAND if w & 0xffff == ids::SCENE_LIST
                && matches!((w >> 16) as u32, LBN_SELCHANGE | LBN_DBLCLK) => {
                app.scene.select(w >> 16 == LBN_DBLCLK as usize);
                Ok(())
            }
            WM_COMMAND if w & 0xffff == ids::FILES && app.layout == Layout::Scene
                && w >> 16 == LBN_SELCHANGE as usize => {
                let index = SendMessageW(app.files, LB_GETCURSEL, 0, 0) as usize;
                app.tree_selection = app.rows.get(index).map(|row| row.path.clone());
                Ok(())
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                if app.drag.take().is_some() && GetCapture() == window {
                    ReleaseCapture();
                }
                Ok(())
            }
            WM_COMMAND
                if w >> 16 == 0
                    || (w & 0xffff == ids::FILES &&
                        (w >> 16 == LBN_SELCHANGE as usize ||
                         (app.layout == Layout::Scene && w >> 16 == LBN_DBLCLK as usize)))
                    || (w & 0xffff == ids::PROBLEMS_LIST && w >> 16 == LBN_DBLCLK as usize)
                    || (matches!(w & 0xffff, ids::SEARCH | ids::EDITOR | ids::FIND_INPUT | ids::SCENE_FILTER)
                        && w >> 16 == EN_CHANGE as usize) =>
            {
                app.click(w & 0xffff)
            }
            WM_CLOSE => match app.confirm() {
                Ok(true) => {
                    app.close();
                    DestroyWindow(window);
                    Ok(())
                }
                Ok(false) => Ok(()),
                Err(error) => Err(error),
            },
            _ => return None,
        };
        if let Err(error) = result {
            set_text(app.status, "See Output");
            if !app.output_visible || app.bottom_tab != BottomTab::Output {
                app.bottom_tab = BottomTab::Output;
                app.output_visible = true;
                app.place();
            }
            app.log("Studio", &error.to_string());
            app.flush_output();
        }
        Some(0)
    });
    handled.unwrap_or_else(|| DefWindowProcW(window, message, w, l))
}

pub fn run() -> Result<()> {
    let settings = Settings::load();
    theme::set_theme(settings.theme);
    enable_dark_mode_app();
    let options = Options::parse()?;
    unsafe {
        let instance = GetModuleHandleW(null());
        let name = wide("ZenithStudioWorkspace");
        let gutter_name = wide("ZenithStudioGutter");
        let hover_name = wide("ZenithHoverCard");
        let brush = CreateSolidBrush(panel());
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            lpfnWndProc: Some(window_proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: brush,
            ..Default::default()
        };
        let gutter_class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: gutter_name.as_ptr(),
            lpfnWndProc: Some(gutter_proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: brush,
            ..Default::default()
        };
        let hover_class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: hover_name.as_ptr(),
            lpfnWndProc: Some(hover_proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: brush,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0
            || RegisterClassW(&gutter_class) == 0
            || RegisterClassW(&hover_class) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        let title = wide(format!(
            "Zenith Studio | {}",
            options
                .root
                .file_name()
                .unwrap_or(OsStr::new("Project"))
                .to_string_lossy()
        ));
        let window = CreateWindowExW(
            0,
            name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1450,
            860,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        crate::menu::install(window)?;
        let mut app = App::new(window, options, settings)?;
        app.refresh_settings_menu();
        if let Err(error) = app.start_rig() {
            app.log("Rig", &error.to_string());
        }
        APP.with(|slot| slot.replace(Some(app)));
        enable_dark_title_bar(window);
        apply_dark_scrollbars(window);
        ShowWindow(window, SW_MAXIMIZE);
        SetTimer(window, 1, 55, None);
        SetTimer(window, 2, 16, None);

        let mut message = MSG::default();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            if matches!(message.message, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
                let (x, y) = client_point(message.lParam);
                let handled = APP.with(|slot| {
                    if let Ok(mut borrow) = slot.try_borrow_mut() {
                        if let Some(app) = borrow.as_mut() {
                            if app.scene_is_visible() {
                                if let Some(index) = app.scene.viewport_at_screen_point(x, y) {
                                    app.scene.viewport_input_at(index, message.message, message.wParam as LPARAM);
                                    return true;
                                }
                            }
                        }
                    }
                    false
                });
                if handled { continue; }
            }
            if message.message == WM_SYSKEYDOWN && GetKeyState(VK_MENU as i32) < 0 {
                let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                let shift = GetKeyState(VK_SHIFT as i32) < 0;
                let command = match (message.wParam as u8, ctrl, shift) {
                    (b'Z', false, false) => Some(ids::WORD_WRAP),
                    (b'F', false, true) => Some(ids::FORMAT_CODE),
                    (b'O', true, false) => Some(ids::OPEN_PROJECT),
                    _ => None,
                };
                if let Some(id) = command {
                    SendMessageW(window, WM_COMMAND, id, 0);
                    continue;
                }
            }
            let editor = GetDlgItem(window, ids::EDITOR as i32);
            if message.hwnd == editor && matches!(message.message, WM_CHAR | WM_CUT | WM_PASTE | WM_CLEAR) {
                APP.with(|slot| {
                    if let Some(app) = slot.borrow().as_ref() { app.editor.unfold_all(); }
                });
            }
            if message.message == WM_KEYDOWN {
                APP.with(|slot| {
                    if let Ok(mut borrow) = slot.try_borrow_mut() {
                        if let Some(app) = borrow.as_mut() {
                            app.dismiss_hover_popup();
                        }
                    }
                });
                let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                let shift = GetKeyState(VK_SHIFT as i32) < 0;
                let alt = GetKeyState(VK_MENU as i32) < 0;
                let key = message.wParam as u16;

                if !ctrl && !shift && !alt && key == 0x2e {
                    let id = GetDlgCtrlID(message.hwnd) as usize;
                    let scene = APP.with(|slot| slot.borrow().as_ref().is_some_and(|app| app.layout == Layout::Scene));
                    if scene && matches!(id, ids::SCENE_LIST | ids::SCENE_VIEWPORT) {
                        SendMessageW(window, WM_COMMAND, ids::SCENE_DELETE_ENTITY, 0);
                        continue;
                    }
                }
                if ctrl && !shift && !alt && key == 0x44 {
                    let id = GetDlgCtrlID(message.hwnd) as usize;
                    let text_field = matches!(id, ids::SCENE_FILTER | ids::SEARCH | ids::FIND_INPUT | ids::REPLACE_INPUT |
                        ids::TERMINAL_IN | crate::scene_inspector::FILTER)
                        || (crate::scene_inspector::FIELD_START..crate::scene_inspector::FIELD_END).contains(&id);
                    let scene = APP.with(|slot| slot.borrow().as_ref().is_some_and(|app| app.layout == Layout::Scene));
                    if scene && !text_field {
                        SendMessageW(window, WM_COMMAND, ids::SCENE_DUPLICATE_ENTITY, 0);
                        continue;
                    }
                }
                if !ctrl && !shift && !alt && key == 0x71 {
                    let id = GetDlgCtrlID(message.hwnd) as usize;
                    let scene = APP.with(|slot| slot.borrow().as_ref().is_some_and(|app| app.layout == Layout::Scene));
                    if scene && id == ids::SCENE_LIST {
                        SendMessageW(window, WM_COMMAND, ids::SCENE_RENAME_ENTITY, 0);
                        continue;
                    }
                }
                if ctrl && !alt && (key == 0x5a || (!shift && key == 0x59)) {
                    let id = GetDlgCtrlID(message.hwnd) as usize;
                    let text_field = matches!(id, ids::SCENE_FILTER | ids::SEARCH | ids::FIND_INPUT | ids::REPLACE_INPUT |
                        ids::TERMINAL_IN | crate::scene_inspector::FILTER)
                        || (crate::scene_inspector::FIELD_START..crate::scene_inspector::FIELD_END).contains(&id);
                    let scene = APP.with(|slot| slot.borrow().as_ref().is_some_and(|app| app.layout == Layout::Scene));
                    if scene && !text_field {
                        let cmd = if key == 0x59 || shift { ids::SCENE_REDO } else { ids::SCENE_UNDO };
                        SendMessageW(window, WM_COMMAND, cmd, 0);
                        continue;
                    }
                }

                if message.hwnd == editor && ((!ctrl && matches!(key, 0x08 | 0x2e | VK_TAB | 0x0d))
                    || (alt && matches!(key, 0x26 | 0x28))
                    || (ctrl && matches!(key, 0x4b | 0x56 | 0x58 | 0x59 | 0x5a | 0xbf | 0x0d))) {
                    APP.with(|slot| {
                        if let Some(app) = slot.borrow().as_ref() { app.editor.unfold_all(); }
                    });
                }

                if ctrl && key == VK_TAB {
                    APP.with(|slot| {
                        if let Some(app) = slot.borrow_mut().as_mut() {
                            app.cycle_tab(shift);
                        }
                    });
                    continue;
                }
                if ctrl && key == VK_SPACE {
                    SendMessageW(window, WM_COMMAND, ids::COMPLETE, 0);
                    continue;
                }
                if ctrl && shift && key == 0x50 {
                    // Ctrl+Shift+P: Command Palette
                    SendMessageW(window, WM_COMMAND, ids::CMD_PALETTE, 0);
                    continue;
                }
                if ctrl && shift && key == 0x4F {
                    // Ctrl+Shift+O: Go to Symbol in File
                    SendMessageW(window, WM_COMMAND, ids::GOTO_SYMBOL, 0);
                    continue;
                }
                if ctrl && shift && key == 0x46 {
                    // Ctrl+Shift+F: Find in Files
                    SendMessageW(window, WM_COMMAND, ids::SEARCH_FILES, 0);
                    continue;
                }
                if ctrl && shift && key == 0x4D {
                    // Ctrl+Shift+M: Focus Problems Panel
                    SendMessageW(window, WM_COMMAND, ids::BOTTOM_PROBLEMS, 0);
                    continue;
                }
                if ctrl && shift && key == 0x45 {
                    APP.with(|slot| {
                        if let Some(app) = slot.borrow_mut().as_mut() {
                            app.explorer_visible = true;
                            app.place();
                        }
                    });
                    SetFocus(GetDlgItem(window, ids::SEARCH as i32));
                    continue;
                }
                if !ctrl && alt && !shift && key == 0x5A {
                    // Alt+Z: Toggle Word Wrap
                    SendMessageW(window, WM_COMMAND, ids::WORD_WRAP, 0);
                    continue;
                }
                if (shift && alt && key == 0x46) || (ctrl && shift && key == 0x49) {
                    // Shift+Alt+F / Ctrl+Shift+I: Format Document
                    SendMessageW(window, WM_COMMAND, ids::FORMAT_CODE, 0);
                    continue;
                }
                if ctrl && shift && key == 0x53 {
                    // Ctrl+Shift+S: Save All
                    SendMessageW(window, WM_COMMAND, ids::SAVE_ALL, 0);
                    continue;
                }
                if ctrl && !shift && key == 0x4F {
                    SendMessageW(window, WM_COMMAND, if alt { ids::OPEN_PROJECT } else { ids::OPEN_FILE }, 0);
                    continue;
                }
                if ctrl && !shift && key == 0x50 {
                    // Ctrl+P: Quick Open File
                    SendMessageW(window, WM_COMMAND, ids::QUICK_OPEN, 0);
                    continue;
                }
                if ctrl && key == 0x48 {
                    // Ctrl+H: Find and Replace
                    APP.with(|slot| {
                        if let Some(app) = slot.borrow_mut().as_mut() {
                            app.toggle_find_bar(true, true);
                        }
                    });
                    continue;
                }
                if ctrl && key == 0x46 {
                    // Ctrl+F: Find in file
                    APP.with(|slot| {
                        if let Some(app) = slot.borrow_mut().as_mut() {
                            app.toggle_find_bar(true, false);
                        }
                    });
                    continue;
                }
                if ctrl && key == 0x47 {
                    // Ctrl+G: Go to line
                    APP.with(|slot| {
                        if let Some(app) = slot.borrow_mut().as_ref() {
                            app.action_goto_line();
                        }
                    });
                    continue;
                }
                if ctrl && key == 0x4E {
                    // Ctrl+N: New file
                    SendMessageW(window, WM_COMMAND, ids::NEW_FILE, 0);
                    continue;
                }
                if ctrl && (key == 0xBB || key == 0x6B) {
                    SendMessageW(window, WM_COMMAND, ids::ZOOM_IN, 0);
                    continue;
                }
                if ctrl && (key == 0xBD || key == 0x6D) {
                    SendMessageW(window, WM_COMMAND, ids::ZOOM_OUT, 0);
                    continue;
                }
                if ctrl && key == 0x30 {
                    SendMessageW(window, WM_COMMAND, ids::ZOOM_RESET, 0);
                    continue;
                }
                // Enter in Search opens first visible file
                if key == 0x0d && message.hwnd == GetDlgItem(window, ids::SEARCH as i32) {
                    APP.with(|slot| {
                        if let Some(app) = slot.borrow_mut().as_mut() {
                            if let Some(row) = app.rows.iter().find(|r| !r.folder) {
                                let path = row.path.clone();
                                if app.open(path).is_ok() {
                                    SetFocus(app.editor.hwnd);
                                }
                            }
                        }
                    });
                    continue;
                }
                if ctrl && key == 0xC0 /* VK_OEM_3 (`) */ {
                    // Ctrl+`: Toggle Terminal
                    APP.with(|slot| {
                        if let Some(app) = slot.borrow_mut().as_mut() {
                            if app.output_visible && app.bottom_tab == BottomTab::Terminal {
                                app.output_visible = false;
                                app.place();
                                SetFocus(app.editor.hwnd);
                            } else {
                                app.bottom_tab = BottomTab::Terminal;
                                app.output_visible = true;
                                app.place();
                                SetFocus(app.terminal_in);
                            }
                        }
                    });
                    continue;
                }
                if message.hwnd == GetDlgItem(window, ids::TERMINAL_IN as i32) {
                    if key == 0x0d {
                        APP.with(|slot| {
                            if let Some(app) = slot.borrow_mut().as_mut() {
                                let cmd = read_text(app.terminal_in);
                                let trimmed = cmd.trim();
                                if !trimmed.is_empty() {
                                    app.term_history.push(trimmed.to_string());
                                    app.term_hist_idx = app.term_history.len();
                                    if trimmed.eq_ignore_ascii_case("cls")
                                        || trimmed.eq_ignore_ascii_case("clear")
                                    {
                                        set_text(app.terminal_out, "");
                                    } else {
                                        app.terminal.send_command(&cmd);
                                    }
                                    set_text(app.terminal_in, "");
                                    app.git_poller.refresh(&app.options.root);
                                }
                            }
                        });
                        continue;
                    }
                    if key == 0x26 || key == 0x28 {
                        // Terminal command history Up/Down
                        APP.with(|slot| {
                            if let Some(app) = slot.borrow_mut().as_mut() {
                                if !app.term_history.is_empty() {
                                    if key == 0x26 {
                                        app.term_hist_idx = app.term_hist_idx.saturating_sub(1);
                                        let entry = &app.term_history[app.term_hist_idx];
                                        set_text(app.terminal_in, entry);
                                        SendMessageW(app.terminal_in, EM_SETSEL, entry.len(), entry.len() as isize);
                                    } else if app.term_hist_idx + 1 < app.term_history.len() {
                                        app.term_hist_idx += 1;
                                        let entry = &app.term_history[app.term_hist_idx];
                                        set_text(app.terminal_in, entry);
                                        SendMessageW(app.terminal_in, EM_SETSEL, entry.len(), entry.len() as isize);
                                    } else {
                                        app.term_hist_idx = app.term_history.len();
                                        set_text(app.terminal_in, "");
                                    }
                                }
                            }
                        });
                        continue;
                    }
                }
                // Enter / Esc inside Find or Replace bar
                if message.hwnd == GetDlgItem(window, ids::FIND_INPUT as i32)
                    || message.hwnd == GetDlgItem(window, ids::REPLACE_INPUT as i32)
                {
                    if key == 0x0d {
                        let cmd = if message.hwnd == GetDlgItem(window, ids::REPLACE_INPUT as i32) {
                            ids::REPLACE_ONE
                        } else if shift {
                            ids::FIND_PREV
                        } else {
                            ids::FIND_NEXT
                        };
                        SendMessageW(window, WM_COMMAND, cmd, 0);
                        continue;
                    }
                    if key == 0x1b {
                        SendMessageW(window, WM_COMMAND, ids::FIND_CLOSE, 0);
                        continue;
                    }
                }

                let shortcut = match key {
                    VK_F1 => Some(ids::HOVER_INFO),
                    VK_F12 => Some(ids::GOTO_DEF),
                    VK_F5 if shift && ctrl => Some(ids::RESTART),
                    VK_F5 if shift => Some(ids::STOP),
                    VK_F5 => Some(ids::RUN),
                    VK_F6 => Some(ids::TEST),
                    VK_F8 | VK_F4 => Some(ids::NEXT_ERROR),
                    VK_F3 if shift => Some(ids::FIND_PREV),
                    VK_F3 => Some(ids::FIND_NEXT),
                    0xdb if ctrl && shift && !alt => Some(ids::FOLD_BLOCK),
                    0xdd if ctrl && shift && !alt => Some(ids::UNFOLD_BLOCK),
                    0x42 if ctrl && shift => Some(ids::BUILD_PROJECT),
                    0x45 if ctrl && shift => Some(ids::EXPORT_PRESET),
                    0x42 if ctrl => Some(ids::EXPLORER_VIEW),
                    0x49 if ctrl && !shift && !alt => Some(ids::SCENE_VIEW),
                    0x53 if ctrl => Some(ids::SAVE),
                    0x4a if ctrl => Some(ids::TOGGLE_OUTPUT),
                    0x57 if ctrl => Some(ids::CLOSE_TAB),
                    0x31 if ctrl => Some(ids::CODE_VIEW),
                    0x32 if ctrl => Some(ids::SCENE_VIEW),
                    0x33 if ctrl => Some(ids::RIG_VIEW),
                    0x34 if ctrl => Some(ids::SPLIT_VIEW),
                    0x35 if ctrl => Some(ids::UI_VIEW),
                    _ => None,
                };
                if let Some(id) = shortcut {
                    SendMessageW(window, WM_COMMAND, id, 0);
                    continue;
                }
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        APP.with(|slot| slot.replace(None));
        UnregisterClassW(name.as_ptr(), instance);
        UnregisterClassW(gutter_name.as_ptr(), instance);
        UnregisterClassW(hover_name.as_ptr(), instance);
        DeleteObject(brush);
    }
    Ok(())
}

const ASSET_DROP_MESSAGE: u32 = WM_APP + 17;

thread_local! {
    static ASSET_DRAG: std::cell::Cell<(bool, bool, i32, i32, usize)> = const { std::cell::Cell::new((false, false, 0, 0, usize::MAX)) };
}

unsafe extern "system" fn assets_list_proc(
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
            let hit = SendMessageW(hwnd, LB_ITEMFROMPOINT, 0, (((y as u16 as u32) << 16) | (x as u16 as u32)) as isize);
            let row = if (hit >> 16) == 0 { (hit & 0xffff) as usize } else { usize::MAX };
            ASSET_DRAG.with(|s| s.set((true, false, x, y, row)));
        }
        WM_MOUSEMOVE => {
            let x = (l & 0xffff) as i16 as i32;
            let y = ((l >> 16) & 0xffff) as i16 as i32;
            let dragging = ASSET_DRAG.with(|state| {
                let (pressed, mut dragging, sx, sy, row) = state.get();
                if !pressed || (w & 1) == 0 || row == usize::MAX {
                    return false;
                }
                if !dragging && ((x - sx).abs() > 6 || (y - sy).abs() > 6) {
                    let in_scene = APP.with(|slot| slot.borrow().as_ref().is_some_and(|app| app.layout == Layout::Scene));
                    if in_scene {
                        dragging = true;
                        SetCapture(hwnd);
                    }
                }
                state.set((pressed, dragging, sx, sy, row));
                dragging
            });
            if dragging { return 0; }
        }
        WM_LBUTTONUP => {
            let dropped = ASSET_DRAG.with(|state| {
                let (_, dragging, _, _, row) = state.get();
                state.set((false, false, 0, 0, usize::MAX));
                dragging.then_some(row)
            });
            if let Some(row) = dropped {
                if GetCapture() == hwnd { ReleaseCapture(); }
                let x = (l & 0xffff) as i16 as i32;
                let y = ((l >> 16) & 0xffff) as i16 as i32;
                let mut pt = windows_sys::Win32::Foundation::POINT { x, y };
                ClientToScreen(hwnd, &mut pt);
                let over_viewport = APP.with(|slot| {
                    slot.borrow().as_ref().is_some_and(|app| {
                        app.scene.viewport_at_screen_point(pt.x, pt.y).is_some()
                    })
                });
                if over_viewport && row != usize::MAX {
                    PostMessageW(GetParent(hwnd), ASSET_DROP_MESSAGE, row, 0);
                }
                return 0;
            }
        }
        WM_CAPTURECHANGED => {
            ASSET_DRAG.with(|s| s.set((false, false, 0, 0, usize::MAX)));
        }
        _ => {}
    }
    windows_sys::Win32::UI::Shell::DefSubclassProc(hwnd, message, w, l)
}
