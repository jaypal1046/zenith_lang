#![cfg(windows)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn unique_tag() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let seq = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{}-{nanos}-{seq}", std::process::id())
}
use std::os::windows::ffi::OsStringExt;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn wait<T>(label: &str, seconds: u64, mut check: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < end, "Timed out: {label}");
        sleep(Duration::from_millis(60));
    }
}

fn text(hwnd: HWND) -> String {
    let length = unsafe { SendMessageW(hwnd, WM_GETTEXTLENGTH, 0, 0) } as usize;
    let mut buffer = vec![0u16; length + 1];
    let copied =
        unsafe { SendMessageW(hwnd, WM_GETTEXT, buffer.len(), buffer.as_mut_ptr() as isize) };
    String::from_utf16_lossy(&buffer[..copied.max(0) as usize])
}

fn rig_window(pane: HWND) -> HWND {
    unsafe {
        FindWindowExW(
            pane,
            null_mut(),
            wide("ZenithWindowClass").as_ptr(),
            std::ptr::null(),
        )
    }
}

fn desktop_game(project: &Path) -> HWND {
    game_window_in(&project.join("build/zenith-studio"))
}

fn game_window_in(build: &Path) -> HWND {
    struct Search<'a> {
        build: &'a Path,
        window: HWND,
    }
    unsafe extern "system" fn find_game(hwnd: HWND, context: LPARAM) -> i32 {
        let mut class = [0u16; 32];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) as usize;
        if !class[..len].iter().copied().eq("ZenithWindowClass".encode_utf16()) {
            return 1;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return 1;
        }
        let mut image = [0u16; 1024];
        let mut len = image.len() as u32;
        let result = QueryFullProcessImageNameW(process, 0, image.as_mut_ptr(), &mut len);
        CloseHandle(process);
        let search = &mut *(context as *mut Search<'_>);
        if result != 0 && PathBuf::from(std::ffi::OsString::from_wide(&image[..len as usize]))
            .starts_with(search.build)
        {
            search.window = hwnd;
            return 0;
        }
        1
    }
    let mut search = Search { build, window: null_mut() };
    unsafe { EnumWindows(Some(find_game), (&mut search as *mut Search<'_>) as LPARAM); }
    search.window
}

fn find_window(class: &str, title: &str) -> HWND {
    unsafe { FindWindowW(wide(class).as_ptr(), wide(title).as_ptr()) }
}

fn item(window: HWND, id: i32) -> HWND {
    unsafe { GetDlgItem(window, id) }
}

fn set_text(window: HWND, value: &str) {
    unsafe { SendMessageW(window, WM_SETTEXT, 0, wide(value).as_ptr() as isize); }
}

fn post_action(window: HWND, action: usize) {
    unsafe { PostMessageW(window, WM_COMMAND, action, 0); }
}

struct Workspace {
    directory: PathBuf,
    studio: Child,
    window: HWND,
}

impl Workspace {
    fn close(&mut self) {
        unsafe {
            PostMessageW(self.window, WM_CLOSE, 0, 0);
        }
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end && matches!(self.studio.try_wait(), Ok(None)) {
            sleep(Duration::from_millis(50));
        }
        if matches!(self.studio.try_wait(), Ok(None)) {
            let _ = self.studio.kill();
        }
        let _ = self.studio.wait();
        self.window = null_mut();
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.close();
        let _ = fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn game_template_builds_same_scene_for_desktop_and_web() {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    let root = sdk.join("build/studio-checks").join(format!("standard {}", unique_tag()));
    let project = root.join("starter");
    fs::create_dir_all(&project).unwrap();
    let compiler = sdk.join("zenith.exe");
    let cli = |folder: &Path, args: &[&str]| {
        Command::new(&compiler).current_dir(folder).args(args).output().unwrap()
    };

    let created = cli(&root, &["create", "starter"]);
    assert!(created.status.success(), "{}", String::from_utf8_lossy(&created.stderr));
    let entry = fs::read_to_string(project.join("lib/main.zen")).unwrap();
    assert!(entry.contains("scenes/starter_scene.zen") && entry.contains("scene.run()"));
    assert!(project.join("lib/game/movement.zen").is_file());
    assert!(project.join("README.md").is_file());
    assert!(project.join("tests/gameplay_harness.cpp").is_file());
    assert!(!project.join("include").exists());
    assert!(!project.join("desktop").exists());
    for platform in ["windows", "linux", "mac", "android", "ios", "web"] {
        assert!(project.join(platform).join("README.md").is_file(), "{platform}");
    }

    for (target, output) in [("desktop", "build/starter.exe"), ("web", "build/index.html")] {
        let build = cli(&project, &["build", "--device", target, "--profile", "debug"]);
        assert!(build.status.success(), "{target}\n{}\n{}",
            String::from_utf8_lossy(&build.stdout), String::from_utf8_lossy(&build.stderr));
        assert!(project.join(output).is_file(), "missing {output}");
    }
    let native = fs::read_to_string(project.join("build/main.cpp")).unwrap();
    let web = fs::read_to_string(project.join("build/index.html")).unwrap();
    for output in [native, web] {
        assert!(output.contains("class StarterScene"));
        assert!(output.contains("moveWithin"));
        assert!(output.contains("WASD to move"));
    }

    let studio = Command::new(env!("CARGO_BIN_EXE_zenith-studio"))
        .arg(&project).arg("--compiler").arg(&compiler)
        .env("LOCALAPPDATA", root.join("profile"))
        .spawn().unwrap();
    let mut workspace = Workspace { directory: root, studio, window: null_mut() };
    workspace.window = wait("starter opens in Studio", 20, || {
        let window = find_window("ZenithStudioWorkspace", "Zenith Studio | starter");
        (!window.is_null() && !item(window, 114).is_null()).then_some(window)
    });
    post_action(workspace.window, 101);
    wait("starter opens its own desktop window", 180, || {
        let game = desktop_game(&project);
        let status = text(item(workspace.window, 115));
        assert!(!status.contains("Build failed"), "{}", text(item(workspace.window, 112)));
        (!game.is_null()).then_some(())
    });
}

#[test]
fn studio_live_edits_keep_the_game_running_and_survive_restart() {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    let root = sdk.join("build/studio-checks").join(format!("live edits {}", unique_tag()));
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("tree.obj"), "v 0 0 0\nv 1 0 0\nv 0 2 0\nf 1 2 3\n").unwrap();
    fs::write(root.join("main.zen"), r##"import std.game;
class LiveEditCheck() implements Scene {
    Void onLoad() {
        name = "Live edit check";
        autoRenderWorld3D = true;
        spawnCamera3D("Camera", 0.0, 1.0, 10.0, 60.0, true);
        EntityId tree = spawnMesh("Tree", "tree.obj", "", 1.0, 0.0, 0.0);
        attachBoxCollider3D(tree, 1.0, 2.0, 1.0, false);
        Mesh3DView treeSurface = mesh3D(tree);
        treeSurface.tint = "#4cbd65";
        EntityId branch = spawnMesh("Branch", "tree.obj", "", 8.0, 0.0, 0.0);
        Mesh3DView branchSurface = mesh3D(branch);
        branchSurface.visible = false;
        EntityId other = spawnMesh("Branch", "tree.obj", "", 9.0, 0.0, 0.0);
        Mesh3DView otherSurface = mesh3D(other);
        otherSurface.visible = false;
        spawnPointLight3D("Trail light", 0.0, 3.0, 3.0, "#ffffff", 0.5, 18.0);
        spawnDirectionalLight3D("Daylight", 4.0, 4.0, 2.0, 0.0, -1.0, 0.0, "#ffe0bd", 0.75, false);
    }
}
Void main() { LiveEditCheck scene = LiveEditCheck(); scene.run(); }
"##).unwrap();
    let studio = Command::new(env!("CARGO_BIN_EXE_zenith-studio"))
        .arg(&root).arg("--compiler").arg(sdk.join("zenith.exe"))
        .env("LOCALAPPDATA", root.join("profile")).spawn().unwrap();
    let mut workspace = Workspace { directory: root, studio, window: null_mut() };
    let title = format!("Zenith Studio | {}", workspace.directory.file_name().unwrap().to_string_lossy());
    workspace.window = wait("Studio window", 20, || {
        let window = find_window("ZenithStudioWorkspace", &title);
        (!window.is_null() && !item(window, 179).is_null()).then_some(window)
    });
    let window = workspace.window;
    let list = item(window, 179);
    let details = item(window, 181);
    let output = item(window, 112);
    let saved = workspace.directory.join("zenith.scene-edits.zen");
    let game = || desktop_game(&workspace.directory);
    let select = |label: &str| {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let row = unsafe { SendMessageW(list, LB_FINDSTRINGEXACT, usize::MAX, wide(label).as_ptr() as isize) };
            if row >= 0 { break; }
            assert!(Instant::now() < deadline,
                "Missing {label}. Hierarchy visible: {}. Scene: {}. Status: {}. Output:\n{}",
                unsafe { IsWindowVisible(list) }, text(item(window, 177)), text(item(window, 115)), text(output));
            sleep(Duration::from_millis(60));
        }
        wait("entity selected in the current scene", 15, || {
            let current = text(details);
            if current.starts_with(&format!("{label}\r\n")) && !current.contains("Waiting for the running game") { return Some(()); }
            unsafe {
                let row = SendMessageW(list, LB_FINDSTRINGEXACT, usize::MAX, wide(label).as_ptr() as isize);
                if row >= 0 {
                    SendMessageW(list, LB_SETSEL, 0, -1);
                    SendMessageW(list, LB_SETSEL, 1, row);
                    SendMessageW(list, LB_SETCARETINDEX, row as usize, 0);
                    SendMessageW(window, WM_COMMAND, 179 | ((LBN_SELCHANGE as usize) << 16), list as isize);
                }
            }
            None
        });
    };
    let inspect = |expected: &str| {
        let deadline = Instant::now() + Duration::from_secs(12);
        wait(expected, 13, || {
            let current = text(details);
            assert!(current.contains(expected) || Instant::now() < deadline, "Expected {expected:?}, inspector has {current:?}. Status: {}", text(item(window, 115)));
            current.contains(expected).then_some(())
        });
    };
    let edit = |id, title, value| {
        wait("live edit button enabled", 12, || (unsafe { IsWindowEnabled(item(window, id as i32)) } != 0).then_some(()));
        post_action(window, id);
        let dialog = wait(title, 12, || {
            let dialog = find_window("ZenithStudioPrompt", title);
            (!dialog.is_null() && !item(dialog, 11).is_null()).then_some(dialog)
        });
        set_text(item(dialog, 11), value);
        post_action(dialog, 1);
    };
    let inline = |row: i32, axis, value| {
        let apply = 520 + row;
        let field = item(window, 540 + row * 3 + axis);
        wait("Inspector field ready", 12, || {
            (unsafe { IsWindowVisible(field) } != 0 && unsafe { IsWindowEnabled(item(window, apply)) } != 0).then_some(())
        });
        set_text(field, value);
        unsafe { SendMessageW(field, WM_KEYDOWN, 0x0d, 0); }
    };
    let pick = |title, label| {
        let (dialog, list, row) = wait(title, 15, || {
            let dialog = find_window("ZenithStudioPicker", title);
            let list = item(dialog, 12);
            if dialog.is_null() || list.is_null() { return None; }
            let row = unsafe { SendMessageW(list, LB_FINDSTRINGEXACT, usize::MAX, wide(label).as_ptr() as isize) };
            (row >= 0).then_some((dialog, list, row))
        });
        unsafe { SendMessageW(list, LB_SETCURSEL, row as usize, 0); }
        post_action(dialog, 1);
    };
    let add_entity = |kind, name, asset| {
        wait("Add Entity enabled", 12, || (unsafe { IsWindowEnabled(item(window, 239)) } != 0).then_some(()));
        post_action(window, 239);
        pick("Add Entity", kind);
        if let Some(asset) = asset { pick("Choose Project Mesh", asset); }
        let dialog = wait("Name Entity", 12, || {
            let dialog = find_window("ZenithStudioPrompt", "Name Entity");
            (!dialog.is_null() && !item(dialog, 11).is_null()).then_some(dialog)
        });
        set_text(item(dialog, 11), name);
        post_action(dialog, 1);
        select(name);
        inspect("Entity created.");
    };
    let rename_entity = |new_name| {
        wait("Rename enabled", 12, || (unsafe { IsWindowEnabled(item(window, 245)) } != 0).then_some(()));
        post_action(window, 245);
        let dialog = wait("Rename Entity", 12, || {
            let dialog = find_window("ZenithStudioPrompt", "Rename Entity");
            (!dialog.is_null() && !item(dialog, 11).is_null()).then_some(dialog)
        });
        set_text(item(dialog, 11), new_name);
        post_action(dialog, 1);
        select(new_name);
        inspect("Entity renamed.");
    };
    let change_parent = |target| {
        wait("Change Parent enabled", 12, || (unsafe { IsWindowEnabled(item(window, 240)) } != 0).then_some(()));
        post_action(window, 240);
        pick("Change Parent", target);
        inspect("Parent changed.");
    };

    post_action(window, 175);
    wait("scene workspace shows the Assets tray and hides the editor", 12, || {
        unsafe {
            (IsWindowVisible(item(window, 225)) != 0 && IsWindowVisible(item(window, 110)) != 0
                && IsWindowVisible(item(window, 111)) == 0 && IsWindowVisible(item(window, 224)) != 0)
                .then_some(())
        }
    });
    let bounds = |id| {
        let mut rect = windows_sys::Win32::Foundation::RECT::default();
        assert_ne!(unsafe { GetWindowRect(item(window, id), &mut rect) }, 0);
        rect
    };
    wait("Scene panes are docked", 10, || {
        let [hierarchy, scene, inspector, assets] = [179, 224, 181, 110].map(bounds);
        (hierarchy.right < scene.left && scene.right < inspector.left
            && scene.bottom < assets.top && assets.right < inspector.left
            && bounds(223).bottom > assets.top).then_some(())
    });
    wait("the scene opens while the game is stopped", 120, || {
        let log = text(output);
        assert!(!log.contains("Build failed") && !log.contains("runtime_error"), "{log}");
        (text(item(window, 115)).contains("Scene preview ready") && game().is_null()).then_some(())
    });
    add_entity("Empty 3D Entity", "Draft group", None);
    add_entity("Point Light", "Draft lamp", None);
    change_parent("Draft group");
    inspect("Parent   Draft group");
    select("Draft group");
    post_action(window, 246);
    inspect("Duplicated branch.");
    select("Draft group Copy");
    post_action(window, 247);
    inspect("Deleted branch.");
    wait("Delete removes the duplicated branch", 10, || {
        (unsafe { SendMessageW(list, LB_FINDSTRINGEXACT, usize::MAX, wide("Draft group Copy").as_ptr() as isize) } == -1).then_some(())
    });
    post_action(window, 241);
    inspect("Undid scene edit.");
    select("Draft group Copy");
    post_action(window, 241);
    wait("Undo removes duplicate", 10, || {
        (unsafe { SendMessageW(list, LB_FINDSTRINGEXACT, usize::MAX, wide("Draft group Copy").as_ptr() as isize) } == -1).then_some(())
    });
    select("Draft lamp");
    post_action(window, 241);
    wait("Undo clears parent", 10, || (!text(details).contains("Parent   Draft group")).then_some(()));
    post_action(window, 241);
    inspect("Undid scene edit.");
    wait("Undo removes a created node", 10, || {
        (unsafe { SendMessageW(list, LB_FINDSTRINGEXACT, usize::MAX, wide("Draft lamp").as_ptr() as isize) } == -1).then_some(())
    });
    post_action(window, 242);
    select("Draft lamp");
    inspect("Redid scene edit.");
    post_action(window, 242);
    inspect("Parent   Draft group");
    post_action(window, 223);
    inspect("Reverted live edits.");
    assert_eq!(unsafe { SendMessageW(list, LB_FINDSTRINGEXACT, usize::MAX, wide("Draft lamp").as_ptr() as isize) }, -1);
    select("Tree");
    inspect("Position\r\nX 1.00");
    let field_is_visible = |id| unsafe { IsWindowVisible(item(window, id)) != 0 };
    wait("mesh-specific Inspector properties", 10, || {
        (field_is_visible(540) && field_is_visible(564) && !field_is_visible(549)).then_some(())
    });
    post_action(window, 571);
    wait("Transform collapses", 10, || (!field_is_visible(540)).then_some(()));
    let properties_filter = item(window, 570);
    set_text(properties_filter, "Position");
    wait("the property filter exposes the matching field", 10, || {
        (field_is_visible(540) && !field_is_visible(564)).then_some(())
    });
    set_text(properties_filter, "");
    wait("clearing the filter restores group state", 10, || {
        (!field_is_visible(540) && field_is_visible(564)).then_some(())
    });
    post_action(window, 571);
    inline(0, 0, "2");
    inspect("Position\r\nX 2.00");
    post_action(window, 241);
    inspect("Position\r\nX 1.00");
    post_action(window, 242);
    inspect("Position\r\nX 2.00");
    post_action(window, 223);
    inspect("Reverted live edits.");
    inspect("Position\r\nX 1.00");
    inline(8, 0, "#229966");
    inspect("Mesh tint   #229966");
    post_action(window, 529);
    inspect("Mesh   Hidden");
    post_action(window, 223);
    inspect("Mesh tint   #4CBD65");
    inspect("Mesh   Visible");
    post_action(window, 119);
    wait("Code restores the editor", 12, || {
        unsafe { (IsWindowVisible(item(window, 111)) != 0 && IsWindowVisible(item(window, 224)) == 0).then_some(()) }
    });
    post_action(window, 175);
    post_action(window, 101);
    let first = wait("game launch", 120, || {
        let log = text(output);
        assert!(!log.contains("Build failed") && !log.contains("runtime_error"), "{log}");
        let game = game();
        (!game.is_null()).then_some(game)
    });
    select("Tree");
    inspect("Position\r\nX 1.00");
    let viewport = item(window, 224);
    let mut area = windows_sys::Win32::Foundation::RECT::default();
    unsafe {
        assert_ne!(IsWindowVisible(viewport), 0);
        GetClientRect(viewport, &mut area);
        SetForegroundWindow(window);
    }
    let x = area.right / 2;
    let y = area.bottom / 2 + 5;
    let cursor = |x: i32, y: i32| ((x as u16 as u32) | ((y as u16 as u32) << 16)) as isize;
    // The first fit centers on the scene's only mesh. Click it to select it,
    // then drag over the ground plane through the real viewport control.
    select("Trail light");
    edit(235, "Light Settings", "#88AAFF 1 20");
    inspect("Light color   #88AAFF");
    inspect("Range   20.00");
    post_action(window, 223);
    inspect("Light color   #FFFFFF");
    unsafe {
        SendMessageW(viewport, WM_LBUTTONDOWN, 1, cursor(x, y));
        SendMessageW(viewport, WM_MOUSEMOVE, 1, cursor(x + 30, y));
        SendMessageW(viewport, WM_LBUTTONUP, 0, cursor(x + 30, y));
    }
    inspect("Live edit applied.");
    assert!(text(details).starts_with("Tree"));
    let moved = text(details);
    assert!(!moved.contains("Position\r\nX 1.00"), "{moved}");
    assert_eq!(game(), first);
    assert!(!saved.exists(), "Live editing should leave the project file untouched");
    post_action(window, 223);
    inspect("Reverted live edits.");
    inspect("Position\r\nX 1.00");
    inline(0, 0, "3");
    inspect("Position\r\nX 3.00");
    inline(2, 0, "2");
    inspect("Scale\r\nX 2.00");
    select("Branch");
    inspect("Position\r\nX 8.00");
    inline(1, 1, "45");
    inspect("Rotation (degrees)\r\nX 0.00   Y 45.00");
    select("Trail light");
    inspect("Light intensity   0.50");
    inline(3, 0, "2");
    inspect("Light intensity   2.00");
    inline(5, 0, "#88AAFF");
    inspect("Light color   #88AAFF");
    inline(7, 0, "20");
    inspect("Range   20.00");
    select("Daylight");
    inspect("Directional Light");
    inspect("Light color   #FFE0BD");
    inline(4, 0, "1");
    inspect("Direction\r\nX 1.00   Y -1.00");
    select("Tree");
    inline(8, 0, "#229966");
    inspect("Mesh tint   #229966");
    add_entity("Empty 3D Entity", "Prop group", None);
    add_entity("Mesh", "Lantern mesh", Some("tree.obj"));
    change_parent("Prop group");
    inspect("Parent   Prop group");
    inline(0, 0, "12");
    inspect("Position\r\nX 12.00");
    select("Prop group");
    rename_entity("Props");
    select("Lantern mesh");
    inspect("Parent   Props");
    post_action(window, 222);
    inspect("Saved scene edits.");
    let source = fs::read_to_string(&saved).unwrap();
    assert!(source.lines().next() == Some("// ZENITH_SCENE_EDITS_V3")
        && source.contains("String scene = \"Live edit check\";")
        && source.contains("String id = \"tree\";")
        && source.contains("Vec3 position = Vec3(3, 0, 0);")
        && source.contains("Vec3 scale = Vec3(2, 1, 1);")
        && source.contains("String meshTint = \"#229966\";")
        && source.contains("Bool meshVisible = true;")
        && source.contains("String id = \"trail_light\";")
        && source.contains("Float lightIntensity = 2;")
        && source.contains("String lightColor = \"#88AAFF\";")
        && source.contains("Bool lightEnabled = true;")
        && source.contains("Float lightRange = 20;")
        && source.contains("String id = \"branch_1\";")
        && source.contains("Vec3 rotation = Vec3(0, ")
        && source.contains("String id = \"daylight\";")
        && source.contains("Vec3 direction = Vec3(1, -1, 0);")
        && source.contains("String id = \"lantern_mesh\";")
        && source.contains("String parentId = \"prop_group\";")
        && source.contains("Vec3 position = Vec3(12, 0, 0);")
        && source.contains("String createType = \"mesh\";")
        && source.contains("String createAsset = \"tree.obj\";")
        && source.contains("String id = \"prop_group\";")
        && source.contains("String name = \"Props\";")
        && source.contains("String createType = \"empty\";"), "{source}");
    fs::write(&saved, source.replace("Vec3(12, 0, 0)", "Vec3(13, 0, 0)")).unwrap();
    assert_eq!(game(), first);

    post_action(window, 216);
    wait("a fresh runtime", 120, || {
        let game = game();
        (!game.is_null() && game != first && unsafe { IsWindow(first) } == 0).then_some(())
    });
    select("Lantern mesh");
    inspect("Parent   Props");
    inspect("Position\r\nX 13.00");
    change_parent("Scene root");
    assert!(!text(details).contains("Parent   Props"));
    post_action(window, 223);
    inspect("Parent   Props");
    select("Tree");
    inspect("Position\r\nX 3.00");
    inspect("Scale\r\nX 2.00");
    inspect("Mesh tint   #229966");
    select("Branch");
    inspect("Rotation (degrees)\r\nX 0.00   Y 45.00");
    select("Trail light");
    inspect("Light intensity   2.00");
    inspect("Range   20.00");
    select("Daylight");
    inspect("Direction\r\nX 1.00   Y -1.00");
    post_action(window, 103);
    wait("Stop reconnects to preview without recompiling", 12, || {
        let log = text(output);
        assert!(!log.contains("Build failed") && !log.contains("runtime_error"), "{log}");
        (text(item(window, 115)).contains("Scene preview ready") && game().is_null()).then_some(())
    });
    inspect("Direction\r\nX 1.00   Y -1.00");
}

#[test]
fn scene_workspace_keeps_source_editor_out_of_the_viewport() {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    let directory = sdk.join("build/studio-checks").join(format!("scene layout {}", unique_tag()));
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("main.zen"), "Int main() { return 0; }\n").unwrap();
    fs::write(directory.join("notes.txt"), "Scene layout test").unwrap();
    let studio = Command::new(env!("CARGO_BIN_EXE_zenith-studio"))
        .arg(&directory).arg("--compiler").arg(sdk.join("zenith.exe"))
        .env("LOCALAPPDATA", directory.join("profile")).spawn().unwrap();
    let mut workspace = Workspace { directory, studio, window: null_mut() };
    let title = format!("Zenith Studio | {}", workspace.directory.file_name().unwrap().to_string_lossy());
    workspace.window = wait("Studio editor opens", 15, || {
        let window = find_window("ZenithStudioWorkspace", &title);
        (!window.is_null() && text(item(window, 111)).contains("Int main()")).then_some(window)
    });
    let window = workspace.window;
    let explorer = item(window, 110);
    unsafe {
        let row = SendMessageW(explorer, LB_FINDSTRINGEXACT, usize::MAX, wide("notes.txt").as_ptr() as isize);
        assert!(row >= 0, "notes.txt should appear in the explorer");
        SendMessageW(explorer, LB_SETCURSEL, row as usize, 0);
        SendMessageW(window, WM_COMMAND, 110 | ((LBN_SELCHANGE as usize) << 16), explorer as isize);
        assert_eq!(text(item(window, 111)), "Scene layout test");

        SendMessageW(window, WM_COMMAND, 175, 0);
        assert_ne!(IsWindowVisible(item(window, 224)), 0);
        assert_ne!(IsWindowVisible(item(window, 284)), 0);
        assert_eq!(IsWindowVisible(item(window, 264)), 0);

        SendMessageW(window, WM_COMMAND, 200, 0);
        assert!(text(item(window, 111)).contains("Int main()"));
        assert_eq!(IsWindowVisible(item(window, 111)), 0);
        assert_ne!(IsWindowVisible(item(window, 224)), 0);

        SendMessageW(window, WM_COMMAND, 268, 0);
        assert_ne!(IsWindowVisible(item(window, 265)), 0);
        assert_eq!(IsWindowVisible(item(window, 266)), 0);
        SendMessageW(window, WM_COMMAND, 268, 0);
        for view in [224, 265, 266, 267] {
            assert_ne!(IsWindowVisible(item(window, view)), 0);
        }

        SendMessageW(window, WM_COMMAND, 790, 0);
        let colliders = item(window, 791);
        assert_ne!(IsWindowVisible(colliders), 0);
        assert_eq!(text(colliders), "Colliders: Off");
        SendMessageW(window, WM_COMMAND, 791, 0);
        assert_eq!(text(colliders), "Colliders: On");
        SendMessageW(window, WM_COMMAND, 791, 0);
        assert_eq!(text(colliders), "Colliders: Off");

        SendMessageW(window, WM_COMMAND, 119, 0);
        assert_ne!(IsWindowVisible(item(window, 111)), 0);
        assert_eq!(IsWindowVisible(item(window, 224)), 0);
        assert_eq!(IsWindowVisible(item(window, 267)), 0);
    }
}

#[test]
fn studio_reopens_scene_from_cache_before_build_finishes() {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    let directory = sdk.join("build/studio-checks").join(format!("scene-cache {}", unique_tag()));
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("main.zen"), r#"import std.game;
class CachedScene() implements Scene {
    Void onLoad() {
        name = "Cached level";
        spawnCamera3D("Camera", 0.0, 1.0, 10.0, 60.0, true);
    }
}
Void main() { CachedScene scene = CachedScene(); scene.run(); }
"#).unwrap();
    let start = || Command::new(env!("CARGO_BIN_EXE_zenith-studio"))
        .arg(&directory).arg("--compiler").arg(sdk.join("zenith.exe"))
        .env("LOCALAPPDATA", directory.join("profile")).spawn().unwrap();
    let title = format!("Zenith Studio | {}", directory.file_name().unwrap().to_string_lossy());
    let find = || wait("Studio workspace", 20, || {
        let window = find_window("ZenithStudioWorkspace", &title);
        (!window.is_null() && !item(window, 179).is_null()).then_some(window)
    });
    let mut workspace = Workspace { directory: directory.clone(), studio: start(), window: null_mut() };
    workspace.window = find();
    post_action(workspace.window, 175);
    wait("the scene creates a cache", 120, || {
        let output = text(item(workspace.window, 112));
        assert!(!output.contains("Build failed"), "{output}");
        text(item(workspace.window, 115)).contains("Scene preview ready").then_some(())
    });
    workspace.close();
    workspace.studio = start();
    workspace.window = find();
    post_action(workspace.window, 175);
    wait("the previous scene appears before the compiler finishes", 10, || {
        (text(item(workspace.window, 226)) == "Cached Scene Preview"
            && text(item(workspace.window, 177)).contains("Cached level")
            && unsafe { IsWindowEnabled(item(workspace.window, 220)) } == 0).then_some(())
    });
}

#[test]
fn character_package_renders_in_game_and_studio() {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    let root = sdk.join("build/studio-checks").join(format!("character {}", unique_tag()));
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("hero.zmodel"), r#"zenith-model 1
mesh "body.obj"
rig "motion.zanim"
material front "Front fabric" 1 1 1 "fabric.bmp"
material back "Back trim" 0 0.5 1 ""
"#).unwrap();
    fs::write(root.join("body.obj"), "v -1 0 0\nv 0 0 0\nv 0 1 0\nv 1 0 0\nv 1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\ng front\nf 1/1 2/2 3/3\ng back\nf 2/1 4/2 5/3\n").unwrap();
    fs::write(root.join("motion.zanim"), "bone -1 0 0 0 root\nbone 0 0 1 0 head\nweight 3 1 0 1\nweight 3 1 1 1\nclip idle 1\nkey 0 0 0 0 0 0 0 0\nend\nclip walk 1\nkey 1 0 0 0 0 0 0 0\nkey 1 1 0 0.5 0 0 0 45\nend\n").unwrap();
    let mut bmp = [0u8; 58];
    bmp[..2].copy_from_slice(b"BM");
    for (offset, value) in [(2, 58u32), (10, 54), (14, 40), (18, 1), (22, 1), (34, 4)] {
        bmp[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    bmp[26] = 1;
    bmp[28] = 24;
    bmp[56] = 255;
    let texture = root.join("fabric.bmp");
    fs::write(&texture, bmp).unwrap();
    let compiler = sdk.join("zenith.exe");
    let check = || Command::new(&compiler).current_dir(&root)
        .args(["devtools", "rig", "hero.zmodel", "--check"]).output().unwrap();
    let result = check();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let report = String::from_utf8_lossy(&result.stdout);
    for expected in ["2 triangles, 2 bones, 2 clips", "Front fabric", "Back trim", "fabric.bmp", "Clip: walk"] {
        assert!(report.contains(expected), "{report}");
    }
    fs::rename(&texture, root.join("hidden.bmp")).unwrap();
    let result = check();
    assert!(!result.status.success());
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(error.contains("hero.zmodel:4") && error.contains("fabric.bmp"), "{error}");
    fs::rename(root.join("hidden.bmp"), &texture).unwrap();

    fs::write(root.join("main.zen"), r#"import std.io;
import std.game;
class ModelCheck() implements Scene {
    Int frames = 0;
    Void onLoad() {
        autoRenderWorld3D = true;
        spawnCamera3D("Camera", 0.0, 0.5, 3.0, 60.0, true);
        EntityId model = spawnMesh("Imported", "hero.zmodel", "", 0.0, 0.0, 0.0);
        if (playAnimation3D(model, "walk", true, 0.0)) {
            println("PACKAGED_MODEL_PLAYING");
        }
    }
    Void onFrame(Float dt) {
        frames = frames + 1;
        if (frames == 3) { println("PACKAGED_MODEL_RENDERED"); }
    }
}
Void main() { ModelCheck scene = ModelCheck(); scene.run(); }
"#).unwrap();
    let studio = Command::new(env!("CARGO_BIN_EXE_zenith-studio"))
        .arg(&root).arg("--compiler").arg(&compiler).arg("--mesh").arg(root.join("hero.zmodel"))
        .env("LOCALAPPDATA", root.join("profile")).spawn().unwrap();
    let mut workspace = Workspace { directory: root, studio, window: null_mut() };
    let title = format!("Zenith Studio | {}", workspace.directory.file_name().unwrap().to_string_lossy());
    workspace.window = wait("character package Studio window", 20, || {
        let window = find_window("ZenithStudioWorkspace", &title);
        (!window.is_null() && !item(window, 114).is_null()).then_some(window)
    });
    let output = item(workspace.window, 112);
    wait("package metadata and textured rig preview", 140, || {
        (!rig_window(item(workspace.window, 114)).is_null()
            && text(output).contains("Material: Front fabric")
            && text(output).contains("Clip: walk")).then_some(())
    });
    post_action(workspace.window, 101);
    wait("packaged model animation and game renderer", 180, || {
        let log = text(output);
        assert!(!log.contains("Build failed") && !log.contains("runtime_error"), "{log}");
        (!desktop_game(&workspace.directory).is_null()
            && log.contains("PACKAGED_MODEL_PLAYING") && log.contains("PACKAGED_MODEL_RENDERED")).then_some(())
    });
}

#[test]
fn type_first_parameters_run_with_required_and_optional_arguments() {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    let directory = sdk.join("build/studio-checks").join(format!("parameters {}", unique_tag()));
    fs::create_dir_all(&directory).unwrap();
    let entry = directory.join("main.zen");
    fs::write(&entry, r#"import std.io;
class Meter(Float limit = 3.0) {
    Float read(Float scale = 2.0) { return limit * scale; }
    Float sample() { return read(); }
}
String report(Meter meter, String label, Bool boosted = false) {
    if (boosted) { return label + String(meter.sample()); }
    return label + String(meter.read(1.0));
}
Int legacy(value: Int = 4) { return value; }
Int inferred(value = 7) { return value; }
Void main() {
    Meter meter = Meter();
    println(report(meter, "normal="));
    println(report(meter, "boosted=", true));
    println("legacy=" + String(legacy()));
    println("inferred=" + String(inferred()));
}
"#).unwrap();

    let cli = |args: &[&str], success| {
        let result = Command::new(sdk.join("zenith.exe"))
            .current_dir(&directory).args(args).output().unwrap();
        let stdout = String::from_utf8_lossy(&result.stdout);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert_eq!(result.status.success(), success, "{stdout}\n{stderr}");
        format!("{stdout}\n{stderr}")
    };
    let output = cli(&["run"], true);
    for expected in ["normal=3", "boosted=6", "legacy=4", "inferred=7"] {
        assert!(output.contains(expected), "{output}");
    }
    let formatted = cli(&["format", "main.zen"], true);
    assert!(formatted.contains("report(Meter meter, String label, Bool boosted = false)"));
    assert!(formatted.contains("legacy(Int value = 4)"));

    cli(&["build", "--device", "web"], true);
    let html = fs::read_to_string(directory.join("build/index.html")).unwrap();
    assert!(html.contains("constructor(limit = 3.0)"));
    assert!(html.contains("read(scale = 2.0)"));
    assert!(html.contains("report(meter, label, boosted = false)"));

    for (source, expected) in [
        ("Void f(Float dt = 0.0, String label) {}", "Required parameter 'label' must come before"),
        (r#"Void f(Float dt = "bad") {}"#, "Cannot assign type 'String'"),
        ("Void f(float dt) {}", "Float dt"),
        ("Void f(Float dt, Bool boost = false) {} Void main() { f(); }", "expects 1 to 2 arguments, got 0"),
    ] {
        fs::write(&entry, source).unwrap();
        let error = cli(&["build"], false);
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn project_creation_run_configuration_and_crash_recovery() {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    let directory = sdk.join("build/studio-checks").join(format!("recovery {}", unique_tag()));
    let profile = directory.join("profile");
    fs::create_dir_all(&directory).unwrap();
    let launch = |root: &Path| {
        Command::new(env!("CARGO_BIN_EXE_zenith-studio"))
            .arg("--compiler").arg(sdk.join("zenith.exe"))
            .env("LOCALAPPDATA", &profile).arg(root).spawn().unwrap()
    };
    let studio_title = |root: &Path| format!("Zenith Studio | {}", root.file_name().unwrap().to_string_lossy());
    let find_studio = |root: &Path| {
        wait("workspace opens", 15, || {
            let window = find_window("ZenithStudioWorkspace", &studio_title(root));
            (!window.is_null() && !item(window, 111).is_null() && unsafe { IsWindowVisible(window) != 0 }).then_some(window)
        })
    };
    let find_dialog = |title: &str, control| {
        wait(title, 10, || {
            let dialog = find_window("ZenithStudioWorkspaceDialog", title);
            (!dialog.is_null() && !item(dialog, control).is_null() && unsafe { IsWindowVisible(dialog) != 0 }).then_some(dialog)
        })
    };
    let mut workspace = Workspace {
        directory: directory.clone(), studio: launch(&directory), window: find_studio(&directory),
    };
    let project = directory.join("Game with spaces");
    post_action(workspace.window, 211);
    let dialog = find_dialog("New Zenith Project", 205);
    set_text(item(dialog, 100), "Game with spaces");
    set_text(item(dialog, 101), &directory.display().to_string());
    for id in 200..206 {
        let checkbox = item(dialog, id);
        assert_eq!(unsafe { SendMessageW(checkbox, BM_GETCHECK, 0, 0) }, 1);
        unsafe { SendMessageW(checkbox, BM_CLICK, 0, 0); }
    }
    assert_eq!(unsafe { IsWindowEnabled(item(dialog, 1)) }, 0);
    for id in [200, 205] {
        unsafe { SendMessageW(item(dialog, id), BM_CLICK, 0, 0); }
    }
    assert_ne!(unsafe { IsWindowEnabled(item(dialog, 1)) }, 0);
    post_action(dialog, 1);
    wait("Zenith CLI creates and opens a game project", 45, || {
        (text(workspace.window) == studio_title(&project) && text(item(workspace.window, 115)) == "Project opened").then_some(())
    });
    let manifest = fs::read_to_string(project.join("zenith.yaml")).unwrap();
    assert!(manifest.contains("platforms: [windows, web]"));
    assert!(project.join("windows/README.md").is_file());
    assert!(project.join("web/README.md").is_file());
    assert!(project.join("windows/build.bat").is_file());
    assert!(project.join("web/build.bat").is_file());
    for platform in ["linux", "mac", "android", "ios"] {
        assert!(!project.join(platform).exists(), "{platform}");
    }
    assert!(project.join("lib/main.zen").is_file());

    fs::create_dir(project.join("runtime data")).unwrap();
    fs::write(project.join("chosen.zen"), "import std.io;\nVoid main() { println(\"STUDIO_PROFILE_ENTRY\"); }\n").unwrap();
    fs::write(project.join("note.txt"), "saved version").unwrap();
    post_action(workspace.window, 212);
    let dialog = find_dialog("Run Configuration", 103);
    set_text(item(dialog, 100), "chosen.zen");
    set_text(item(dialog, 101), "runtime data");
    set_text(item(dialog, 102), r#"--demo "two words""#);
    post_action(dialog, 1);
    wait("run settings save", 10, || (text(item(workspace.window, 115)) == "Run configuration saved").then_some(()));
    unsafe { PostMessageW(workspace.window, WM_CLOSE, 0, 0); }
    wait("normal close", 10, || workspace.studio.try_wait().unwrap());

    workspace.studio = launch(&project);
    workspace.window = find_studio(&project);
    post_action(workspace.window, 212);
    let dialog = find_dialog("Run Configuration", 103);
    assert_eq!(text(item(dialog, 100)), "chosen.zen");
    assert_eq!(text(item(dialog, 101)), "runtime data");
    assert_eq!(text(item(dialog, 102)), r#"--demo "two words""#);
    assert_eq!(unsafe { SendMessageW(item(dialog, 103), CB_GETCURSEL, 0, 0) }, 0);
    post_action(dialog, 2);
    wait("configuration closes", 8, || (unsafe { IsWindow(dialog) == 0 }).then_some(()));
    post_action(workspace.window, 101);
    wait("F5 runs the saved entry", 180, || {
        let output = text(item(workspace.window, 112));
        let status = text(item(workspace.window, 115));
        assert!(!status.contains("failed") && status != "See Output", "{status}\n{output}");
        output.contains("STUDIO_PROFILE_ENTRY").then_some(())
    });
    let dev = project.join("build/dev");
    assert!(dev.join("chosen.exe").is_file());
    assert!(dev.join("main.cpp").is_file());
    wait("console exit preserves the watch session", 15, || {
        let state = text(item(workspace.window, 115));
        (state.contains("exit code: 0") && state.contains("Watching")).then_some(())
    });
    fs::write(project.join("chosen.zen"), "import std.io;\nVoid main() { log(\"STUDIO_EXTERNAL_SAVE\"); }\n").unwrap();
    wait("external save reruns the completed program", 90, || {
        text(item(workspace.window, 112)).contains("[Game] STUDIO_EXTERNAL_SAVE").then_some(())
    });
    post_action(workspace.window, 219); // Web in the target dropdown
    wait("toolbar displays the Web target", 10, || (text(item(workspace.window, 215)) == "Web").then_some(()));
    assert!(text(item(workspace.window, 214)).contains("Run"));
    post_action(workspace.window, 173);
    wait("the Web target builds HTML", 60, || {
        (project.join("build/release/index.html").is_file() && text(item(workspace.window, 115)).contains("Build succeeded")).then_some(())
    });
    assert!(dev.join("chosen.exe").is_file());
    post_action(workspace.window, 218); // Desktop in the target dropdown
    wait("toolbar displays the Desktop target", 10, || (text(item(workspace.window, 215)) == "Desktop").then_some(()));
    post_action(workspace.window, 212);
    let dialog = find_dialog("Run Configuration", 103);
    assert_eq!(text(item(dialog, 101)), "runtime data");
    assert_eq!(text(item(dialog, 102)), r#"--demo "two words""#);
    post_action(dialog, 2);
    wait("configuration closes", 8, || (unsafe { IsWindow(dialog) == 0 }).then_some(()));

    let open = |window, name: &str| unsafe {
        let list = item(window, 110);
        let index = SendMessageW(list, LB_FINDSTRINGEXACT, usize::MAX, wide(name).as_ptr() as isize);
        assert_ne!(index, -1, "Explorer row {name}");
        SendMessageW(list, LB_SETCURSEL, index as usize, 0);
        SendMessageW(window, WM_COMMAND, 110 | ((LBN_SELCHANGE as usize) << 16), list as isize);
    };
    open(workspace.window, "note.txt");
    let note = item(workspace.window, 111);
    unsafe {
        SendMessageW(note, 0x00b1, 0, -1);
        SendMessageW(note, 0x00c2, 1, wide("unsaved local draft").as_ptr() as isize);
    }
    assert_eq!(text(note), "unsaved local draft");
    assert_ne!(unsafe { SendMessageW(note, 0x00c6, 0, 0) }, 0, "native editor recorded the edit");
    open(workspace.window, "chosen.zen");
    assert_ne!(item(workspace.window, 111), note);
    open(workspace.window, "note.txt");
    assert_eq!(item(workspace.window, 111), note);
    assert_ne!(unsafe { SendMessageW(note, 0x00c6, 0, 0) }, 0, "tab switch kept its native undo stack");
    unsafe { SendMessageW(workspace.window, WM_COMMAND, 185, 0); }
    assert_eq!(text(note), "saved version");
    unsafe { SendMessageW(workspace.window, WM_COMMAND, 186, 0); }
    assert_eq!(text(note), "unsaved local draft");

    let recovery_dir = profile.join("ZenithStudio/recovery");
    wait("unsaved draft is committed to recovery storage", 10, || {
        recovery_dir.read_dir().ok()?.flatten().any(|root| {
            root.path().read_dir().into_iter().flatten().flatten().any(|file| {
                file.path().extension().is_some_and(|ext| ext == "draft")
                    && fs::read(file.path()).ok().is_some_and(|bytes| bytes.windows(b"unsaved local draft".len())
                        .any(|section| section == b"unsaved local draft"))
            })
        }).then_some(())
    });
    workspace.studio.kill().unwrap();
    workspace.studio.wait().unwrap();
    fs::write(project.join("note.txt"), "edited outside Studio").unwrap();

    workspace.studio = launch(&project);
    workspace.window = find_studio(&project);
    wait("crash draft is restored", 10, || (text(item(workspace.window, 111)) == "unsaved local draft").then_some(()));
    unsafe { SendMessageW(workspace.window, WM_COMMAND, 102, 0); }
    assert_eq!(fs::read_to_string(project.join("note.txt")).unwrap(), "edited outside Studio");
    assert!(text(item(workspace.window, 112)).contains("Compare with Disk"));
    post_action(workspace.window, 213);
    let compare = find_dialog("Compare with Disk", 101);
    assert_eq!(text(item(compare, 100)), "edited outside Studio");
    assert_eq!(text(item(compare, 101)), "unsaved local draft");
    post_action(compare, 2);
    wait("comparison closes", 8, || (unsafe { IsWindow(compare) == 0 }).then_some(()));
    fs::write(project.join("note.txt"), "saved version").unwrap();
    unsafe { SendMessageW(workspace.window, WM_COMMAND, 102, 0); }
    assert_eq!(fs::read_to_string(project.join("note.txt")).unwrap(), "unsaved local draft");
}

#[test]
fn desktop_run_keeps_the_character_preview_and_inspector_in_studio() {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let compiler = sdk.join("zenith.exe");
    assert!(
        compiler.is_file(),
        "Build the Zenith compiler before running the integration test"
    );
    let directory = sdk
        .join("build/studio-checks")
        .join(format!("workspace {}", unique_tag()));
    fs::create_dir_all(&directory).unwrap();
    fs::copy(sdk.join("examples/assets/sdk/attendant.obj"), directory.join("hero.obj")).unwrap();
    fs::copy(sdk.join("examples/assets/sdk/attendant.zanim"), directory.join("hero.zanim")).unwrap();
    let source = r##"import std.io;
import std.input;
import std.game;
class StudioCheck() implements Scene {
    Int frames = 0;
    Float distance = 0.0;
    EntityId model;
    Void onLoad() {
        name = "Studio Scene";
        clearColor = "#275747";
        EntityId controller = spawnCharacter3D("Controller", "", "", "", 0.0, 0.0, 0.0);
        model = spawnMesh("Animated child", "hero.obj", "", 0.0, 0.0, 0.0);
        setParent(model, controller);
        if (bindAnimation3D(model, "hero.zanim")) { playAnimation3D(model, "idle", true, 0.0); }
        println("STUDIO_FIRST");
        print("STUDIO_UNTERMINATED");
    }
    Void onFrame(Float dt) {
        distance = distance + 0.1;
        Transform3DView pose = transform3D(model);
        pose.x = distance;
        frames = frames + 1;
        if (frames == 10) { frames = 0; println(""); log("STUDIO_TICK"); }
        if (wasKeyPressed("w")) { println("STUDIO_VIEWPORT_INPUT"); }
    }
}
Void main() { StudioCheck scene = StudioCheck(); scene.run(); }
"##;
    let entry = directory.join("main.zen");
    fs::write(&entry, source).unwrap();
    let studio = Command::new(env!("CARGO_BIN_EXE_zenith-studio"))
        .arg(&directory)
        .arg("--compiler")
        .arg(&compiler)
        .env("LOCALAPPDATA", directory.join("profile"))
        .arg("--mesh")
        .arg(sdk.join("examples/assets/sdk/attendant.obj"))
        .arg("--rig")
        .arg(sdk.join("examples/assets/sdk/attendant.zanim"))
        .spawn()
        .unwrap();
    let mut workspace = Workspace {
        directory,
        studio,
        window: null_mut(),
    };
    let title = format!(
        "Zenith Studio | {}",
        workspace.directory.file_name().unwrap().to_string_lossy()
    );
    workspace.window = wait("studio window", 15, || {
        let hwnd = unsafe {
            FindWindowW(
                wide("ZenithStudioWorkspace").as_ptr(),
                wide(&title).as_ptr(),
            )
        };
        (!hwnd.is_null()
            && unsafe { IsWindowVisible(hwnd) != 0 && !GetDlgItem(hwnd, 112).is_null() })
        .then_some(hwnd)
    });
    let item = |id| unsafe { GetDlgItem(workspace.window, id) };
    let game = || desktop_game(&workspace.directory);
    let preview = item(114);
    let editor = item(111);
    let output = item(112);
    let status = item(115);
    println!("Opened Rust Studio and located the source and viewport controls");
    let click = |id| unsafe { PostMessageW(workspace.window, WM_COMMAND, id, 0) };
    let edit =
        |source| unsafe { SendMessageW(editor, WM_SETTEXT, 0, wide(source).as_ptr() as isize) };

    let cli_build = workspace.directory.join("build/zenith-run/main");
    let cli_run = || {
        let mut command = Command::new(&compiler);
        command.current_dir(&workspace.directory).args(["run", "main.zen"]);
        command
    };
    let check_cli_game = |startup: &str| {
        let mut child = cli_run()
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(180);
        let window = loop {
            let window = game_window_in(&cli_build);
            if !window.is_null() || child.try_wait().unwrap().is_some() {
                break window;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                break window;
            }
            sleep(Duration::from_millis(60));
        };
        if !window.is_null() {
            assert!(unsafe { GetParent(window) }.is_null());
            unsafe { PostMessageW(window, WM_CLOSE, 0, 0); }
        }
        let output = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success() && !window.is_null() && stdout.contains(startup),
            "CLI game did not launch and exit successfully.\n{stdout}\n{stderr}");
    };
    check_cli_game("STUDIO_FIRST");

    click(173);
    wait("standalone build succeeds", 180, || {
        let state = text(status);
        assert!(!state.contains("failed") && !state.contains("See Output"), "{state}\n{}", text(output));
        (state.contains("Build succeeded") && text(output).contains("Built ")).then_some(())
    });
    assert!(game().is_null(), "Build should leave Game idle");
    assert!(workspace.directory.join("build/release/main.exe").is_file());

    click(214);
    wait("run build starts", 10, || text(status).contains("Building").then_some(()));
    wait("toolbar replaces Run with Stop", 10, || (text(item(214)) == "Stop").then_some(()));
    click(214);
    wait("stop cancels the build", 10, || (text(status) == "Stopped").then_some(()));
    wait("toolbar returns to Run", 10, || text(item(214)).contains("Run").then_some(()));
    assert!(game().is_null());

    click(101);
    let first = wait("desktop window and startup log", 180, || {
        assert_ne!(
            unsafe { IsWindow(workspace.window) },
            0,
            "Studio closed during the build"
        );
        let state = text(status);
        assert!(
            !state.contains("failed") && !state.contains("See Output"),
            "{state}\n{}",
            text(output)
        );
        let window = game();
        (!window.is_null() && text(output).contains("STUDIO_FIRST")).then_some(window)
    });
    assert!(unsafe { GetParent(first) }.is_null());
    assert_ne!(unsafe { IsWindowVisible(editor) }, 0);
    assert_ne!(unsafe { IsWindowVisible(preview) }, 0);
    wait("print reaches Output while the runtime is still running", 5, || {
        text(output).contains("[Game] STUDIO_UNTERMINATED").then_some(())
    });
    // Windows may reserve foreground focus for another app during an automated run.
    if unsafe { GetForegroundWindow() == first } {
        unsafe { PostMessageW(first, WM_KEYDOWN, b'W' as usize, 1); }
        wait("keyboard input reaches the focused desktop game", 10, || {
            (text(output).contains("STUDIO_VIEWPORT_INPUT") || unsafe { GetForegroundWindow() != first })
                .then_some(())
        });
        unsafe { PostMessageW(first, WM_KEYUP, b'W' as usize, 1); }
    }
    let rig = wait("character preview in the adjacent pane", 120, || {
        let child = rig_window(preview);
        (!child.is_null()).then_some(child)
    });
    let scene_list = item(179);
    let scene_details = item(181);
    let scene_index = |name: &str| unsafe {
        SendMessageW(scene_list, LB_FINDSTRINGEXACT, usize::MAX, wide(name).as_ptr() as isize)
    };
    let select_scene_row = |name: &str, notification: u32| unsafe {
        let index = scene_index(name);
        assert!(index >= 0, "Missing scene row {name}");
        SendMessageW(scene_list, LB_SETCURSEL, index as usize, 0);
        SendMessageW(workspace.window, WM_COMMAND, 179 | ((notification as usize) << 16), scene_list as isize);
    };
    unsafe {
        ShowWindow(workspace.window, SW_RESTORE);
        SetWindowPos(workspace.window, null_mut(), 0, 0, 1400, 770,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER);
    }
    click(122);
    wait("wide layout shows the preview and Scene panel together", 15, || {
        (unsafe { IsWindowVisible(preview) != 0 && IsWindowVisible(scene_list) != 0 }
            && scene_index("Animated child") >= 0).then_some(())
    });
    unsafe {
        SetWindowPos(workspace.window, null_mut(), 0, 0, 960, 650,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER);
    }
    wait("compact Scene panel receives live entities", 15, || {
        (unsafe { IsWindowVisible(scene_list) != 0 && IsWindowVisible(preview) != 0 }
            && scene_index("Animated child") >= 0)
            .then_some(())
    });
    assert_ne!(unsafe { IsWindowVisible(item(104)) }, 0);
    assert!(scene_index("Controller") < scene_index("Animated child"));
    select_scene_row("Controller", LBN_DBLCLK);
    assert!(scene_index("Animated child") < 0);
    let scene_filter = item(178);
    unsafe { SendMessageW(scene_filter, WM_SETTEXT, 0, wide("Animated").as_ptr() as isize) };
    assert!(scene_index("Controller") >= 0, "Filter should retain ancestors");
    select_scene_row("Animated child", LBN_SELCHANGE);
    assert!(text(scene_details).contains("Clip   idle"));
    assert!(text(scene_details).contains("Blend   100%"));
    let ticks = || text(output).matches("STUDIO_TICK").count();
    click(104);
    wait("Studio pauses the desktop game", 5, || (text(item(104)) == "Resume").then_some(()));
    sleep(Duration::from_millis(350));
    let frozen = ticks();
    let frozen_inspector = text(scene_details);
    sleep(Duration::from_millis(350));
    assert_eq!(ticks(), frozen, "pause should stop game updates");
    for _ in 0..12 {
        click(105);
        sleep(Duration::from_millis(125));
    }
    wait("step advances paused game", 5, || {
        (ticks() > frozen).then_some(())
    });
    wait("a frame step refreshes the selected entity", 5, || {
        let details = text(scene_details);
        (details.contains("Animated child") && details != frozen_inspector).then_some(())
    });
    click(121);
    wait("preview layout keeps the same desktop game running", 5, || {
        (unsafe { IsWindowVisible(preview) } != 0 && game() == first).then_some(())
    });

    edit("\nVoid main( {\n");
    click(102);
    wait("parser error visible in Studio", 25, || {
        text(output).contains("main.zen:2:12: Parser Error:").then_some(())
    });
    wait("failed build opens Problems", 10, || {
        (unsafe { IsWindowVisible(item(167)) } != 0).then_some(())
    });
    let banner = item(217);
    assert_ne!(unsafe { IsWindowVisible(banner) }, 0);
    assert!(text(banner).contains("main.zen:2:12: Parser Error:"));
    let failure = cli_run().output().unwrap();
    assert_eq!(failure.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&failure.stderr).contains("main.zen:2:12: Parser Error:"));
    assert!(game_window_in(&cli_build).is_null());
    let dev = workspace.directory.join("build/dev");
    let generated = fs::read_to_string(dev.join("main.cpp")).unwrap();
    assert!(generated.contains("STUDIO_FIRST"));
    assert_eq!(
        game(),
        first,
        "failed rebuild should preserve the game"
    );
    let failures = text(output).matches("[Studio] Build failed.").count();
    click(216);
    wait("Restart on broken source reports the error and keeps the previous preview", 25, || {
        (text(output).matches("[Studio] Build failed.").count() > failures
            && unsafe { IsWindowVisible(banner) } != 0).then_some(())
    });
    assert_eq!(game(), first);
    let repaired = source.replace("STUDIO_FIRST", "STUDIO_SECOND");
    edit(&repaired);
    click(102);
    let second = wait("corrected build replaces the desktop game window", 180, || {
        let window = game();
        (!window.is_null() && window != first && text(output).contains("STUDIO_SECOND")).then_some(window)
    });
    assert_eq!(
        rig_window(preview),
        rig,
        "code rebuild should preserve the character preview"
    );
    assert_eq!(fs::read_to_string(&entry).unwrap(), repaired);
    assert_eq!(unsafe { IsWindowVisible(banner) }, 0);
    assert_eq!(fs::read_dir(&dev).unwrap().count(), 3);
    assert!(fs::read_to_string(dev.join("main.cpp")).unwrap().contains("STUDIO_SECOND"));
    let launches = text(output).matches("[Game] STUDIO_SECOND").count();
    click(216);
    wait("Restart relaunches the saved source from the same output folder", 180, || {
        let window = game();
        (!window.is_null() && window != second && text(output).matches("[Game] STUDIO_SECOND").count() > launches)
            .then_some(())
    });
    click(103);
    wait("stop closes the desktop game and ends the watch session", 10, || {
        (game().is_null() && text(item(214)).contains("Run")).then_some(())
    });
    assert_eq!(rig_window(preview), rig, "Stop should leave the rig preview open");
    assert!(dev.join("main.exe").is_file());
    check_cli_game("STUDIO_SECOND");
    assert_eq!(
        fs::read_to_string(cli_build.join("main.cpp")).unwrap(),
        fs::read_to_string(dev.join("main.cpp")).unwrap(),
        "CLI and Studio should generate the same code for the same source and profile"
    );
    println!("A failed save preserved the game, and fixing the code replaced it without closing the rig preview");
}

#[test]
fn opens_from_zenith_cli() {
    check_project_panel(true);
}

#[test]
fn project_panel_shows_source_and_assets() {
    check_project_panel(false);
}

fn check_project_panel(launch_from_cli: bool) {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    let directory = sdk
        .join("build/studio-checks")
        .join(format!("launcher {}", unique_tag()));
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("main.zen"), "import std.io;\nInt main() { println(\"STUDIO_TERMINAL_RUN\"); return 0; }\n").unwrap();
    fs::create_dir(directory.join("model")).unwrap();
    fs::create_dir_all(directory.join("model/scenes/empty")).unwrap();
    fs::create_dir(directory.join("build")).unwrap();
    fs::create_dir(directory.join("build/cache")).unwrap();
    for (file, bytes) in [
        ("README.md", b"# Sample project" as &[u8]),
        ("convert_models.py", b"# Conversion script"),
        ("run_example.bat", b"@echo off"),
        ("game.cpp", b"// Native code"),
        ("model/character.obj", b"# Wavefront mesh"),
        ("model/character.glb", b"glTF\x02\0\0\0"),
        ("model/character.bmp", b"BM\0\0"),
        ("build/generated.cpp", b"// Build output"),
    ] {
        fs::write(directory.join(file), bytes).unwrap();
    }
    let compiler = sdk.join("zenith.exe");
    let mut command = if launch_from_cli {
        let mut command = Command::new(&compiler);
        command.current_dir(&directory).arg("studio");
        command
    } else {
        let mut command = Command::new(env!("CARGO_BIN_EXE_zenith-studio"));
        command.arg("--compiler").arg(compiler);
        command
    };
    let next_project = directory.join(format!("next project {}", unique_tag()));
    if !launch_from_cli {
        fs::create_dir(&next_project).unwrap();
        fs::write(next_project.join("notes.txt"), "A workspace can start with just a text file.").unwrap();
        let profile = directory.join("profile");
        fs::create_dir_all(profile.join("ZenithStudio")).unwrap();
        fs::write(
            profile.join("ZenithStudio/recent_projects.txt"),
            next_project.display().to_string(),
        ).unwrap();
        command.env("LOCALAPPDATA", profile);
    }
    let studio = command.arg(&directory).spawn().unwrap();
    let mut workspace = Workspace {
        directory,
        studio,
        window: null_mut(),
    };
    let title = format!(
        "Zenith Studio | {}",
        workspace.directory.file_name().unwrap().to_string_lossy()
    );
    workspace.window = wait(
        "studio window",
        if launch_from_cli { 120 } else { 15 },
        || {
            assert!(
                workspace.studio.try_wait().unwrap().is_none(),
                "Zenith CLI exited during launch"
            );
            let window = unsafe {
                FindWindowW(
                    wide("ZenithStudioWorkspace").as_ptr(),
                    wide(&title).as_ptr(),
                )
            };
            (!window.is_null()
                && unsafe { IsWindowVisible(window) != 0 && !GetDlgItem(window, 111).is_null() })
            .then_some(window)
        },
    );
    let editor = || unsafe { GetDlgItem(workspace.window, 111) };
    assert!(text(editor()).contains("Int main()"));
    let menu = unsafe { GetMenu(workspace.window) };
    assert_eq!(unsafe { GetMenuItemCount(menu) }, 6);
    for id in [102, 103, 106, 131, 142, 173] {
        assert!(item(workspace.window, id).is_null(), "Toolbar still duplicates menu action {id}");
    }
    assert!(!item(workspace.window, 214).is_null() && !item(workspace.window, 215).is_null());
    let run_menu = unsafe { GetSubMenu(menu, 3) };
    assert_eq!(unsafe { GetMenuItemID(run_menu, 0) }, 101);
    if !launch_from_cli {
        let settings_menu = unsafe { GetSubMenu(menu, 5) };
        assert_ne!(unsafe { GetMenuState(settings_menu, 194, MF_BYCOMMAND) } & MF_CHECKED, 0);
        unsafe {
            SendMessageW(workspace.window, WM_COMMAND, 195, 0);
            SendMessageW(workspace.window, WM_COMMAND, 196, 0);
            SendMessageW(workspace.window, WM_COMMAND, 197, 0);
        }
        let preferences = fs::read_to_string(workspace.directory.join("profile/ZenithStudio/settings.txt")).unwrap();
        assert!(preferences.contains("theme=light"));
        assert!(preferences.contains("line_numbers=false"));
        assert!(preferences.contains("zoom=110"));
        assert_ne!(unsafe { GetMenuState(settings_menu, 195, MF_BYCOMMAND) } & MF_CHECKED, 0);
        unsafe {
            SendMessageW(workspace.window, WM_COMMAND, 194, 0);
            SendMessageW(workspace.window, WM_COMMAND, 196, 0);
            SendMessageW(workspace.window, WM_COMMAND, 199, 0);
            SendMessageW(workspace.window, WM_COMMAND, 161, 0);
        }
        let terminal_input = unsafe { GetDlgItem(workspace.window, 163) };
        let terminal_output = unsafe { GetDlgItem(workspace.window, 162) };
        unsafe {
            SendMessageW(terminal_input, WM_SETTEXT, 0, wide("zenith run").as_ptr() as isize);
            PostMessageW(terminal_input, WM_KEYDOWN, 0x0d, 0);
        }
        wait("zenith run works in Studio's project terminal", 90, || {
            let log = text(terminal_output);
            assert!(!log.contains("is not recognized"), "{log}");
            log.contains("STUDIO_TERMINAL_RUN").then_some(())
        });
        unsafe { SendMessageW(workspace.window, WM_COMMAND, 160, 0); }
    }
    let list = unsafe { GetDlgItem(workspace.window, 110) };
    let select_folder_or_file = |path: &str| unsafe {
        let index = SendMessageW(
            list,
            LB_FINDSTRINGEXACT,
            usize::MAX,
            wide(path).as_ptr() as isize,
        );
        assert!(index >= 0, "{path} should appear in the Project panel");
        SendMessageW(list, LB_SETCURSEL, index as usize, 0);
        SendMessageW(
            workspace.window,
            WM_COMMAND,
            110 | ((LBN_SELCHANGE as usize) << 16),
            list as isize,
        );
    };
    let index = |path: &str| unsafe {
        SendMessageW(
            list,
            LB_FINDSTRINGEXACT,
            usize::MAX,
            wide(path).as_ptr() as isize,
        )
    };
    for path in [
        "README.md",
        "convert_models.py",
        "run_example.bat",
        "game.cpp",
        "model",
    ] {
        assert!(
            index(path) >= 0,
            "{path} should appear in the Project panel"
        );
    }
    assert!(index("model\\character.glb") < 0);
    select_folder_or_file("model");
    assert!(index("model\\character.obj") >= 0);
    assert!(index("model\\character.bmp") >= 0);
    select_folder_or_file("model\\scenes");
    assert!(index("model\\scenes\\empty") >= 0);
    fs::create_dir(workspace.directory.join("model/scenes/new-folder")).unwrap();
    wait("Explorer notices a folder created externally", 8, || {
        (index("model\\scenes\\new-folder") >= 0).then_some(())
    });
    select_folder_or_file("model\\character.glb");
    assert!(text(editor()).contains("8 bytes"));
    assert_ne!(
        unsafe { GetWindowLongW(editor(), GWL_STYLE) } & ES_READONLY,
        0
    );
    select_folder_or_file("README.md");
    assert_eq!(text(editor()), "# Sample project");
    assert_eq!(
        unsafe { GetWindowLongW(editor(), GWL_STYLE) } & ES_READONLY,
        0
    );
    assert!(index("build\\generated.cpp") < 0);
    unsafe {
        SendMessageW(workspace.window, WM_COMMAND, 117, 0);
    }
    select_folder_or_file("build");
    assert!(index("build\\generated.cpp") >= 0);
    assert!(index("build\\cache") >= 0);
    let search = unsafe { GetDlgItem(workspace.window, 118) };
    unsafe {
        SendMessageW(search, WM_SETTEXT, 0, wide("convert").as_ptr() as isize);
    }
    assert!(index("convert_models.py") >= 0 && index("README.md") < 0);
    unsafe {
        SendMessageW(search, WM_SETTEXT, 0, wide("").as_ptr() as isize);
    }

    unsafe {
        SendMessageW(editor(), WM_SETTEXT, 0, wide("# Draft").as_ptr() as isize);
    }
    select_folder_or_file("game.cpp");
    assert_eq!(text(editor()), "// Native code");
    unsafe {
        SendMessageW(workspace.window, WM_COMMAND, 119, 0);
    }
    let tab = |name| {
        (200..207).find(|id| {
            let button = unsafe { GetDlgItem(workspace.window, *id) };
            (unsafe { IsWindowVisible(button) != 0 }) && text(button).ends_with(name)
        })
    };
    let readme = tab("README.md").expect("both adjacent open tabs should be visible");
    unsafe {
        SendMessageW(workspace.window, WM_COMMAND, readme as usize, 0);
    }
    assert_eq!(text(editor()), "# Draft");
    assert_eq!(
        fs::read_to_string(workspace.directory.join("README.md")).unwrap(),
        "# Sample project"
    );
    unsafe {
        SendMessageW(workspace.window, WM_COMMAND, 102, 0);
    }
    assert_eq!(
        fs::read_to_string(workspace.directory.join("README.md")).unwrap(),
        "# Draft"
    );
    let readme_path = workspace.directory.join("README.md");
    fs::write(&readme_path, "# External version").unwrap();
    wait("clean tab reloads after external edit", 8, || {
        (text(editor()) == "# External version").then_some(())
    });
    unsafe { SendMessageW(editor(), WM_SETTEXT, 0, wide("# Local edits").as_ptr() as isize) };
    fs::write(&readme_path, "# Conflicting version on disk").unwrap();
    unsafe { SendMessageW(workspace.window, WM_COMMAND, 102, 0) };
    assert_eq!(text(editor()), "# Local edits");
    assert_eq!(fs::read_to_string(&readme_path).unwrap(), "# Conflicting version on disk");
    let output = unsafe { GetDlgItem(workspace.window, 112) };
    assert!(text(output).contains("changed on disk"));
    fs::write(&readme_path, "# External version").unwrap();
    unsafe { SendMessageW(workspace.window, WM_COMMAND, 102, 0) };
    assert_eq!(fs::read_to_string(&readme_path).unwrap(), "# Local edits");

    if !launch_from_cli {
        unsafe { PostMessageW(workspace.window, WM_COMMAND, 148, 0) };
        let picker = wait("Find in Files opens", 8, || {
            let window = unsafe {
                FindWindowW(wide("ZenithStudioPicker").as_ptr(), wide("Find in Files").as_ptr())
            };
            (!window.is_null() && unsafe { !GetDlgItem(window, 12).is_null() }).then_some(window)
        });
        let query = unsafe { GetDlgItem(picker, 11) };
        let results = unsafe { GetDlgItem(picker, 12) };
        for value in ["Native code", "Local edits"] {
            unsafe { SendMessageW(query, WM_SETTEXT, 0, wide(value).as_ptr() as isize) };
        }
        wait("search shows results for the latest query", 8, || {
            let matches = unsafe {
                SendMessageW(results, LB_FINDSTRINGEXACT, usize::MAX, wide("README.md:1").as_ptr() as isize)
            };
            (matches >= 0).then_some(())
        });
        assert_eq!(unsafe { SendMessageW(results, LB_GETCOUNT, 0, 0) }, 1);
        unsafe { PostMessageW(picker, WM_CLOSE, 0, 0) };
        wait("search returns control to Studio", 8, || {
            (unsafe { IsWindow(picker) == 0 && IsWindowEnabled(workspace.window) != 0 })
                .then_some(())
        });
    }
    unsafe { PostMessageW(workspace.window, WM_COMMAND, 124, 0) };
    wait("the README tab closes", 8, || tab("README.md").is_none().then_some(()));
    assert_eq!(text(editor()), "// Native code");

    let scene = unsafe { GetDlgItem(workspace.window, 179) };
    let rig = unsafe { GetDlgItem(workspace.window, 114) };
    let output = unsafe { GetDlgItem(workspace.window, 112) };
    unsafe {
        SendMessageW(workspace.window, WM_COMMAND, 174, 0);
        assert_eq!(IsWindowVisible(list), 0);
        SendMessageW(workspace.window, WM_COMMAND, 174, 0);
        assert_ne!(IsWindowVisible(list), 0);
    }
    unsafe {
        SendMessageW(workspace.window, WM_COMMAND, 119, 0);
        assert_eq!(IsWindowVisible(scene), 0);
        assert_eq!(IsWindowVisible(rig), 0);
        SendMessageW(workspace.window, WM_COMMAND, 121, 0);
        assert_ne!(IsWindowVisible(rig), 0);
        SendMessageW(workspace.window, WM_COMMAND, 122, 0);
        assert_ne!(IsWindowVisible(scene), 0);
        assert_ne!(IsWindowVisible(rig), 0);
        SendMessageW(workspace.window, WM_COMMAND, 123, 0);
        assert_eq!(IsWindowVisible(output), 0);
    }

    if !launch_from_cli {
        let status = unsafe { GetDlgItem(workspace.window, 115) };
        unsafe { SendMessageW(workspace.window, WM_COMMAND, 101, 0) };
        assert!(text(status).contains("Building"));
        unsafe { PostMessageW(workspace.window, WM_COMMAND, 156, 0) };
        let picker = wait("Open Recent Project has a selection", 8, || {
            let dialog = unsafe {
                FindWindowW(wide("ZenithStudioPicker").as_ptr(), wide("Open Recent Project").as_ptr())
            };
            let results = unsafe { GetDlgItem(dialog, 12) };
            (!results.is_null() && unsafe { SendMessageW(results, LB_GETCURSEL, 0, 0) } == 0)
                .then_some(dialog)
        });
        unsafe { PostMessageW(picker, WM_COMMAND, 1, 0) };
        let new_title = format!("Zenith Studio | {}", next_project.file_name().unwrap().to_string_lossy());
        let terminal = unsafe { GetDlgItem(workspace.window, 162) };
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let title = text(workspace.window);
            let state = text(status);
            let shell = text(terminal);
            if title == new_title
                && state == "Project opened"
                && shell.contains(&next_project.display().to_string())
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Project switch did not finish. Title: {title:?}. Status: {state:?}. Terminal: {shell:?}. Output: {:?}",
                text(output)
            );
            sleep(Duration::from_millis(60));
        }
        assert!(text(editor()).contains("Open a file"));
        select_folder_or_file("notes.txt");
        assert_eq!(text(editor()), "A workspace can start with just a text file.");
        assert!(desktop_game(&next_project).is_null());
        assert!(!text(output).contains("changed on disk"));
    }
}
