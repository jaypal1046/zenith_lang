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
use windows_sys::Win32::Foundation::HWND;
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

fn game_view(pane: HWND) -> HWND {
    unsafe {
        FindWindowExW(
            pane,
            null_mut(),
            wide("ZenithWindowClass").as_ptr(),
            std::ptr::null(),
        )
    }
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

impl Drop for Workspace {
    fn drop(&mut self) {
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
        (!window.is_null() && !item(window, 113).is_null()).then_some(window)
    });
    post_action(workspace.window, 101);
    wait("starter opens Game viewport", 180, || {
        let child = game_view(item(workspace.window, 113));
        let status = text(item(workspace.window, 115));
        assert!(!status.contains("Build failed"), "{}", text(item(workspace.window, 112)));
        (!child.is_null()).then_some(())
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
    post_action(workspace.window, 212);
    let dialog = find_dialog("Run Configuration", 103);
    set_text(item(dialog, 102), "");
    unsafe { SendMessageW(item(dialog, 103), CB_SETCURSEL, 1, 0); }
    post_action(dialog, 1);
    wait("toolbar displays the Web target", 10, || (text(item(workspace.window, 215)) == "Web").then_some(()));
    post_action(workspace.window, 173);
    wait("the Web target builds HTML", 60, || {
        (project.join("build/release/index.html").is_file() && text(item(workspace.window, 115)).contains("Build succeeded")).then_some(())
    });
    assert!(dev.join("chosen.exe").is_file());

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
fn code_game_and_character_share_one_workspace() {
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
    Void onFrame(dt: Float) {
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
        .arg(compiler)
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
    let game = item(113);
    let preview = item(114);
    let editor = item(111);
    let output = item(112);
    let status = item(115);
    println!("Opened Rust Studio and located the source and viewport controls");
    let click = |id| unsafe { PostMessageW(workspace.window, WM_COMMAND, id, 0) };
    let edit =
        |source| unsafe { SendMessageW(editor, WM_SETTEXT, 0, wide(source).as_ptr() as isize) };

    click(173);
    wait("standalone build succeeds", 180, || {
        let state = text(status);
        assert!(!state.contains("failed") && !state.contains("See Output"), "{state}\n{}", text(output));
        (state.contains("Build succeeded") && text(output).contains("Built ")).then_some(())
    });
    assert!(game_view(game).is_null(), "Build should leave Game idle");
    assert!(workspace.directory.join("build/release/main.exe").is_file());

    click(214);
    wait("run build starts", 10, || text(status).contains("Building").then_some(()));
    wait("toolbar replaces Run with Stop", 10, || (text(item(214)) == "Stop").then_some(()));
    click(214);
    wait("stop cancels the build", 10, || (text(status) == "Stopped").then_some(()));
    wait("toolbar returns to Run", 10, || text(item(214)).contains("Run").then_some(()));
    assert!(game_view(game).is_null());

    click(101);
    let first = wait("first game view and startup log", 180, || {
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
        let child = game_view(game);
        (!child.is_null() && text(output).contains("STUDIO_FIRST")).then_some(child)
    });
    println!("Game built and displayed inside Studio");
    wait("print reaches Output while the runtime is still running", 5, || {
        text(output).contains("[Game] STUDIO_UNTERMINATED").then_some(())
    });
    unsafe {
        PostMessageW(first, WM_LBUTTONDOWN, 1, 24 | (24 << 16));
        PostMessageW(first, WM_LBUTTONUP, 0, 24 | (24 << 16));
        PostMessageW(first, WM_KEYDOWN, b'W' as usize, 1);
    }
    wait("keyboard input reaches the embedded game", 10, || {
        text(output).contains("STUDIO_VIEWPORT_INPUT").then_some(())
    });
    unsafe {
        PostMessageW(first, WM_KEYUP, b'W' as usize, 1);
    }
    let rig = wait("character preview in the adjacent pane", 120, || {
        let child = game_view(preview);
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
    click(175);
    wait("wide layout keeps the game and Scene panel visible together", 15, || {
        (unsafe { IsWindowVisible(game) != 0 && IsWindowVisible(scene_list) != 0 }
            && scene_index("Animated child") >= 0).then_some(())
    });
    unsafe {
        SetWindowPos(workspace.window, null_mut(), 0, 0, 960, 650,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER);
    }
    wait("compact Scene panel receives live entities", 15, || {
        (unsafe { IsWindowVisible(scene_list) != 0 && IsWindowVisible(game) == 0 }
            && scene_index("Animated child") >= 0)
            .then_some(())
    });
    assert_eq!(unsafe { IsWindowVisible(game) }, 0);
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
    wait("game advances", 6, || (ticks() >= 2).then_some(()));
    click(104);
    sleep(Duration::from_millis(350));
    let frozen = ticks();
    let frozen_inspector = text(scene_details);
    sleep(Duration::from_millis(350));
    assert_eq!(ticks(), frozen, "pause should stop game updates");
    for _ in 0..12 {
        click(105);
        sleep(Duration::from_millis(75));
    }
    wait("step advances paused game", 5, || {
        (ticks() > frozen).then_some(())
    });
    wait("a frame step refreshes the selected entity", 5, || {
        let details = text(scene_details);
        (details.contains("Animated child") && details != frozen_inspector).then_some(())
    });
    click(175);
    wait("compact layout returns to the same game viewport", 5, || {
        (unsafe { IsWindowVisible(game) } != 0 && game_view(game) == first).then_some(())
    });
    println!("Pause and frame step control the embedded runtime");

    edit("Void main( {");
    click(102);
    wait("parser error visible in Studio", 25, || {
        text(output).contains("Parser Error:").then_some(())
    });
    wait("failed build opens Problems", 10, || {
        (unsafe { IsWindowVisible(item(167)) } != 0).then_some(())
    });
    let banner = item(217);
    assert_ne!(unsafe { IsWindowVisible(banner) }, 0);
    assert!(text(banner).contains("Parser Error:"));
    let dev = workspace.directory.join("build/dev");
    let generated = fs::read_to_string(dev.join("main.cpp")).unwrap();
    assert!(generated.contains("STUDIO_FIRST"));
    assert_eq!(
        game_view(game),
        first,
        "failed rebuild should preserve the game"
    );
    let failures = text(output).matches("[Studio] Build failed.").count();
    click(216);
    wait("Restart on broken source reports the error and keeps the previous preview", 25, || {
        (text(output).matches("[Studio] Build failed.").count() > failures
            && unsafe { IsWindowVisible(banner) } != 0).then_some(())
    });
    assert_eq!(game_view(game), first);
    let repaired = source.replace("STUDIO_FIRST", "STUDIO_SECOND");
    edit(&repaired);
    click(102);
    wait("corrected build replaces game viewport", 180, || {
        let child = game_view(game);
        (!child.is_null() && child != first && text(output).contains("STUDIO_SECOND")).then_some(())
    });
    assert_eq!(
        game_view(preview),
        rig,
        "code rebuild should preserve the character preview"
    );
    assert_eq!(fs::read_to_string(&entry).unwrap(), repaired);
    assert_eq!(unsafe { IsWindowVisible(banner) }, 0);
    assert_eq!(fs::read_dir(&dev).unwrap().count(), 3);
    assert!(fs::read_to_string(dev.join("main.cpp")).unwrap().contains("STUDIO_SECOND"));
    let second = game_view(game);
    let launches = text(output).matches("[Game] STUDIO_SECOND").count();
    click(216);
    wait("Restart relaunches the saved source from the same output folder", 180, || {
        let child = game_view(game);
        (!child.is_null() && child != second && text(output).matches("[Game] STUDIO_SECOND").count() > launches)
            .then_some(())
    });
    click(103);
    wait("stop ends the watch session", 10, || text(item(214)).contains("Run").then_some(()));
    assert!(dev.join("main.exe").is_file());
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

    let game = unsafe { GetDlgItem(workspace.window, 113) };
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
        assert_eq!(IsWindowVisible(game), 0);
        assert_eq!(IsWindowVisible(rig), 0);
        SendMessageW(workspace.window, WM_COMMAND, 121, 0);
        assert_ne!(IsWindowVisible(rig), 0);
        SendMessageW(workspace.window, WM_COMMAND, 122, 0);
        assert_ne!(IsWindowVisible(game), 0);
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
        assert!(game_view(game).is_null());
        assert!(!text(output).contains("changed on disk"));
    }
}
