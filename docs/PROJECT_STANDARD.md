# Zenith game project standard

A Zenith game starts in `Void main()`. The entry point creates the first `Scene` and calls `scene.run()`. The SDK host opens a window or browser canvas, owns the game loop, and calls the scene hooks.

## Responsibilities

| Part | Owns |
| --- | --- |
| `main()` | Startup and selection of the first scene. |
| `Scene` | Gameplay lifecycle, world, entities, cameras, and coordination of input, simulation, and rendering. A game can use the same Scene lifecycle for 2D or 3D. |
| `Canvas` | Drawing commands inside `onDraw(Canvas canvas, Float alpha)` for HUD text, menus, overlays, and custom 2D drawing. |
| Gameplay helpers | Reusable rules such as movement, scoring, or race timing. Give helpers typed inputs and results so the logic can run headless. |
| Platform adapters | Host-specific input, windows, rendering, audio, storage, permissions, and packaging. Keep them behind the SDK or a small project-owned interface. |

```zenith
import "scenes/starter_scene.zen";

Void main() {
    StarterScene scene = StarterScene();
    scene.run();
}
```

Use `onLoad()` to initialize entities, cameras, and assets. Read input in `onFrame(Float dt)`. Use the fixed-step hooks for rules tied to simulation time, such as physics and collision-driven gameplay. Draw the HUD in `onDraw(Canvas canvas, Float alpha)`. See the [scene lifecycle and timing details](ENGINE_GUIDE.md#read-a-scene-from-top-to-bottom).

## Source and supporting files

| Path | Purpose |
| --- | --- |
| `zenith.yaml` | Project name, version, description, scaffolded platforms, and dependencies. |
| `lib/main.zen` | Shared entry for CLI and Studio. |
| `lib/scenes/` | Scene files, starting with `starter_scene.zen`. |
| `lib/game/` | Shared game rules, starting with `movement.zen`. Add a file when the rule has a clear responsibility or needs independent tests. |
| `assets/` | Runtime resources. Use project-relative asset paths and portable file names with matching case. |
| `windows/` | Executable icon and metadata, application manifest, native integration code, and MinGW dependency arguments. |
| `web/` | Browser head markup, web app manifest, icons, and JavaScript integration code. |
| `tests/` | Test fixtures and the sample native gameplay harness. Add tests for the project's shared rules and for target-specific behavior as needed. |
| `README.md` | Setup, controls, and commands for a developer opening the project. |
| `build/` | Generated output from CLI and Studio. Studio replaces its development output in `build/dev/` and writes release output to `build/release/`. |

`zenith create my_game` adds build files for Windows, Linux, macOS, Android, iOS, and Web. In Studio, clear any platforms you want to omit in **New Zenith Project**. In the CLI, use `zenith create my_game --platforms windows,web`. Zenith records the selection in `zenith.yaml`. The build or run command selects the current build target independently.

## Windows and Web integrations

To publish an event from the shared game code, import `std.platform` and call
`emitPlatformEvent("level_completed", "1")`. The second argument is a string payload.

On Windows, handle events in `windows/src/integrations.cpp`. Add compatible libraries to
`windows/compiler.rsp` and put runtime DLLs under `windows/dlls/`. Edit `windows/resources.rc`
and `windows/assets/app.ico` to brand the executable.

On Web, add SDK script tags to `web/head.html` and listen for `zenith:platform` in
`web/public/integrations.js`. The build publishes `web/public/` under `platform/`, including
the web app manifest and favicon. Both adapters receive `app:startup`.

## Platform contract

Keep gameplay and the entry point shared. Expose gameplay actions such as Move, Jump, or Pause through a common interface, then map them to a keyboard, gamepad, or touch controls on each target. Keep native services such as file access and permissions behind a narrow interface. Each target should document which APIs it provides and compile with a clear diagnostic for required APIs it cannot provide. A feature with an optional capability should define and test its fallback.

Flutter's documentation makes two boundaries explicit. Browser code has different filesystem and network access, and native plugins can have separate platform implementations. Zenith should make those differences visible at the SDK boundary early, so adding a device rarely requires changes throughout gameplay. Flutter also distinguishes embedded interactive experiences from document-centric websites. Zenith's Web game target is for interactive games. [Flutter Web FAQ](https://docs.flutter.dev/platform-integration/web/faq) · [Flutter federated plugins](https://docs.flutter.dev/packages-and-plugins/developing-packages#federated-plugins)

| Target | Current path | Evidence needed for release |
| --- | --- | --- |
| Windows | Native desktop CLI and Studio preview. | Build and launch from a clean checkout. Verify the required 2D or 3D renderer, input, audio, and release assets on Windows. |
| Web | HTML and JavaScript with the 2D browser runtime. | Load through a local HTTP server and test supported browsers, keyboard or touch, resizing, and required assets. |
| macOS | The CMake scaffold builds an app bundle. The current game loop uses terminal output. | Verify the bundle and its assets on a Mac. |
| Linux | The build script stages a host executable and assets. The current game loop uses terminal output. | Build and run on the Linux distributions you intend to support. |
| Android | The generated Gradle project translates Zenith, builds a native shared library, and packages an APK. The current Android game loop is headless. | Verify launch and Logcat on a device. On-screen rendering, touch input, and runtime access to APK assets need platform support. |
| iOS | The CMake scaffold builds an Xcode simulator bundle. The UIKit launcher runs the current headless game loop. | Verify the simulator build and device signing on macOS. On-screen game rendering and touch input need platform support. |
| WebAssembly | Generates WAT and a loader. | Verify compilation to a browser-loadable binary and runtime capability coverage before treating it as a game deployment target. |

Use the same target checks for the starter and for any first-party SDK feature advertised across platforms. A build check establishes that code compiles. A runtime check establishes that the program opens, renders, responds to input, and shuts down on the target. A release check establishes that deployed output includes the assets and configuration it needs.
