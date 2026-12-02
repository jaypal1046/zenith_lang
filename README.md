# Zenith

Code-first game SDK and language.

Zenith is being shaped around one main goal: build games through stable, explicit code instead of editor-heavy UI workflows. The center of the repo is the language, the game runtime, typed resources, fast iteration loops, and shared 2D/3D engine concepts.

App, web, and UI-first work still exists in the repository, but it is no longer the main product story. Those surfaces are secondary targets and compatibility layers, not the identity of the project.

## Direction

Zenith is aiming to compete on:

- code-first scene and gameplay authoring
- direct property access from language code
- typed runtime/resource handles instead of fragile string-heavy hot paths
- fast compile, watch, and hot-reload loops
- shared 2D and 3D mental models
- predictable performance through data-oriented runtime cleanup

Zenith is not aiming to become another editor-centric Unity clone or another app framework that also happens to do games.

## Current Focus

The repo is currently centered on:

- language frontend and static analysis
- native code generation
- game runtime in `engine/include/zenith/game/`
- material/resource property modeling in code
- gameplay productivity tools such as watch/dev loops, test harnesses, and asset commands
- **Code-First Game SDK**:
  - Native GPU double-buffered windowing & 2D immediate renderer ([zenith_window.h](file:///c:/Jay/_Plugin/zenith_lang/include/zenith/game/zenith_window.h))
  - Cache-friendly Entity Component System (ECS) ([zenith_ecs.h](file:///c:/Jay/_Plugin/zenith_lang/include/zenith/game/zenith_ecs.h))
  - $O(N \log N)$ Spatial Hash Grid & Physics Raycasting ([zenith_spatial.h](file:///c:/Jay/_Plugin/zenith_lang/include/zenith/game/zenith_spatial.h))
  - Flutter-style composable UI tree (`Container`, `Stack`, `Row`, `Column`, `Image`, `Button` with actions) ([zenith_gui.h](file:///c:/Jay/_Plugin/zenith_lang/include/zenith/game/zenith_gui.h))
  - Cutscene & video stream playback ([zenith_video.h](file:///c:/Jay/_Plugin/zenith_lang/include/zenith/game/zenith_video.h))
  - Particle emitter engine ([zenith_particles.h](file:///c:/Jay/_Plugin/zenith_lang/include/zenith/game/zenith_particles.h))
  - Audio manager ([zenith_audio.h](file:///c:/Jay/_Plugin/zenith_lang/include/zenith/game/zenith_audio.h))
  - Stack-based game state machine ([zenith_state.h](file:///c:/Jay/_Plugin/zenith_lang/include/zenith/game/zenith_state.h))

Secondary or maintenance-only areas:

- app-shell positioning
- web-first marketing
- widget-library-first messaging
- SSR/site-oriented storytelling

## Quick Start

On Windows, run `.\zenith.exe studio` to open a workspace with a source editor, character preview, scene inspector, and build output. Run desktop games in their own window and web games in Chrome. See the [Zenith Studio guide](docs/ZENITH_STUDIO.md) for controls and the development plan.

After building the compiler, run `npm run docs` from the repository root and open [http://127.0.0.1:8000/](http://127.0.0.1:8000/). This builds and serves the documentation using Python and Node.js. Use `npm run docs:serve` to serve an existing build. The [engine guide](docs/ENGINE_GUIDE.md) covers the native scene workflow in Markdown.

To test the engine's Zenith-authored 3D path, build the compiler and run `examples\game_sdk\run_textured_scene_3d.bat`. The [textured scene example](examples/game_sdk/textured_scene_3d.zen) creates and animates a textured mesh through scene APIs; the runtime draws it automatically. Add `--check` to the launcher for GPU integration checks.

## SDK verification

Run `python scripts/verify_sdk.py` on Windows with Python and GCC installed. This rebuilds the compiler, compiles SDK regression tests, runs Zenith async examples, and verifies invalid `await` is rejected. It leaves individual logs and `report.json` in `build/sdk_checks/`, returning a nonzero exit code on failure. It does not run game demos. Runtime tests use copied fixtures under `build/sdk_checks/fixtures/`, keeping generated imports out of project assets.

Run `python scripts/package_sdk.py` to create a content-identified Windows source SDK ZIP under `build/sdk_package/`. It includes compiler sources, headers, asset-free samples, build instructions, the project license and a file-hash manifest. The command verifies extracted hashes, rebuilds the packaged compiler, and builds/runs the samples from an unrelated temporary directory with a restricted environment. Reports and per-step logs stay in `build/sdk_package/`. GCC and Windows libraries are external prerequisites; no toolchain binaries or game assets are bundled. This checks local isolation, not installation on a fresh machine.

The report fingerprints source, headers, package files, SDK examples/assets, and test sources. Changes during verification fail the overall run. Compare the recorded fingerprint with current inputs before relying on an older report.

Add `--native` for window lifecycle, raw mouse capture, and GPU scene checks. Focus each input-check window when it appears. These checks fail rather than silently pass if focus is unavailable. The default report lists those checks as skipped. Passing the suite verifies its covered behavior, not commercial readiness.

Closing/destroying an SDK window closes that window's loop without posting a thread-wide quit message. Genuine `WM_QUIT` requests are preserved through window initialization and handled by the event pump. This allows windows to reopen without inheriting a quit request from their predecessors.

| SDK area | Available baseline | Work still required |
| --- | --- | --- |
| Runtime | Fixed updates, focus handling, shutdown/error cleanup, owned C++ tasks and Zenith string-task callbacks with cancellation/deadlines | General language-level async lifetimes, nonblocking `await`, worker-side cancellation in Zenith |
| Input | Shared keyboard/mouse state, capture, frame edges | Action bindings, controller support and device testing |
| Scenes | Entity hierarchy, prefabs, streamed entity groups, state stack | Complete scene transition lifecycle and failure recovery |
| Assets | Metadata, bundles, bounded async file/OBJ loading, async BMP decoding, mesh and 3D texture-cache admission budgets | Unified texture handles, in-flight/driver memory accounting, upload scheduling |
| Rendering | Windows OpenGL scene path, OBJ/BMP textures, cameras | Integrated 3D lighting, shadows, material pipeline, skeletal animation |
| Physics | Fixed simulation, collision layers/queries, controller checks | Broader shape coverage, performance and stability testing |
| Audio | Basic Windows WAV playback; separate bus/spatial calculations | Integrated multi-voice playback, mixing, streaming, backend validation |
| APIs | Zenith scene bindings, typed views, compiler diagnostics | API coverage/compatibility checks, full compile-time null safety, async streams |
| Tools | Inspector/debug views, profiler | Integrated profiling, asset inspection, thread/performance diagnostics |
| Distribution | Repeatable verification with logs and report | Versioned SDK packages, dependency/license manifest, clean-machine installation checks |

The profiler supports nested sections and concurrent callers. Reset clears aggregate metrics and the calling thread's active sections; synchronize workers before resetting if a clean capture boundary is required. State-stack rendering uses a snapshot, so transitions during rendering affect the next render pass.

Event dispatch also snapshots listeners: subscribing or clearing during a callback affects subsequent publications. The event bus remains synchronous and requires caller-side synchronization when accessed from multiple threads.

Destroying the last copy of an unfinished `stdlib::Promise` wakes its futures; `get()` reports `std::future_errc::broken_promise`. Destroying one copy leaves other producers usable. Generated Zenith `await` still blocks while work is pending.

`runGameLoop` rejects pending `Future.wait()`, `get()`, and generated `await` on its thread with a `std::logic_error`, rather than freezing input/rendering. Ready results remain usable. Use scene task completion callbacks or poll `is_ready()` between frames; main outside the game loop and worker threads may still wait. This guard does not implement suspend-and-resume language `await`.

Scenes can call `awaitFuture(future, successName, failureName, timeoutMs)` to consume a `Future<String>` without blocking or starting a waiting worker. Completion callbacks run during host polling on the engine thread. It returns a task ID usable with `cancelAsyncTask`; cancellation, deadline expiry and host shutdown detach observation without stopping or consuming the external producer. Successful delivery consumes the future once. Both callback names must identify synchronous `Void(String)` methods. See `examples/game_sdk/async_future_completion.zen`. C++ callers can use `tasks.observe(future, onSuccess, onFailure, deadline)` for value and void futures. This callback API does not change the language `await` operator.

`SceneGame` destruction runs the same shutdown path as explicit shutdown: workers stop, callbacks detach, the scene cleanup hook runs once, and renderer caches clear. A scene must outlive its host; keep the graphics context alive until host cleanup finishes. Cleanup exceptions during destruction are reported to stderr without replacing an exception already unwinding.

Resource cache clearing does not recycle asset handle IDs. A retained handle can reload its original path without aliasing a different asset loaded after the clear. External shared asset references remain alive; clearing the cache is not a request to invalidate objects held by another scene.

After building native SDK checks, run `build\sdk_checks\test_relative_mouse.exe --soak` for a 60-second continuous capture/input check. Keep its window focused; focus loss interrupts the timed portion rather than counting as a pass. Add `--dpi-aware` to test an aware host. The test also checks physical cursor boundaries, repeated recovery and minimize/restore. It is an automated input check, not a gameplay playthrough.

Use `build\sdk_checks\test_relative_mouse.exe --physical` for three manual Alt-Tab cycles with real mouse movement. Hover in the game window and press **P** to capture. Windows focus loss and an interactive window resize release capture and clear held input. Studio Pause also clears input and suppresses gameplay input until Resume.

Async instance methods are rejected until generated workers can retain their owning objects safely. Use standalone async functions with copied inputs, or scene-owned `startAsyncTask` workers with synchronous completion callbacks. Generated standalone async workers are owned by the runtime and drained when `main` returns, including nested launches and exception unwinding. Normal cleanup drains workers before finalizing Python or collecting garbage. Workers that never finish can still delay shutdown; generated `await` remains blocking, and per-call concurrency is not yet bounded.

Windows native `Game` instances own `tasks`. Use `tasks.submit(work, onSuccess, onFailure)` from `init`, `update`, or completion callbacks for background C++ work; the loop polls completions on the engine thread without waiting for unfinished jobs. Success receives the result (no argument for `void`); failure receives `std::exception_ptr`. Callback exceptions propagate through normal loop cleanup. Submissions from callbacks are processed on a later poll. The loop discards pending callbacks, requests cancellation, and joins accepted work before calling `shutdown()`. Do not access scene or GPU state from worker functions. Standalone `AsyncTasks` users must poll and shut down on the thread that created it, before destroying objects used by workers. This API does not change generated Zenith `await`, and is not integrated with the terminal fallback loop.

`submit` returns a copyable `TaskControl` handle whose `cancel()` is thread-safe. A worker may accept `TaskControl` to check `stopRequested()` or call `throwIfStopped()`. Cancelled work that has not started is skipped. Scope destruction and shutdown request cancellation; workers must cooperate to stop promptly. Work that ignores cancellation can still delay shutdown. Pass an optional fourth argument of type `std::chrono::steady_clock::time_point` to set a deadline; its default is no deadline. Cancellation reports `TaskCancelled`, and expiry reports `TaskTimedOut`, through the failure callback at the next poll. Deadline/cancellation checks happen before dispatch, so a result waiting for delivery can expire; a callback already executing is not withdrawn. Deadlines do not kill worker threads. Polling and restarting from inside a completion callback are rejected; submitting or shutting down there is supported.

```cpp
auto control = tasks.submit(
    [](zenith::TaskControl token) {
        token.throwIfStopped();
        return 42; // Check the token between bounded units of longer work.
    },
    [](int value) { /* Use the result on the engine thread. */ },
    [](std::exception_ptr error) { /* Handle failure, cancellation, or timeout. */ },
    std::chrono::steady_clock::now() + std::chrono::seconds(5));
// control.cancel(); // Request cancellation when the result is no longer needed.
```

Native future results are single-consumer: retrieving a result twice (including through copied futures) throws. Optional future storage supports values without default constructors and move-only results.

Try the native Windows City Sandbox with `examples\game_sdk\run_city_demo.bat` (GCC required). Walk, shoot, drive, and complete a courier mission in one scene. Press P to start. See the [game SDK examples](examples/game_sdk/README.md) for controls and checks.

Build the compiler:

```bash
git clone https://github.com/jaypal1046/zenith_lang.git
cd zenith_lang
build.bat
```

Create a game-oriented project:

```bash
zenith create my_game
cd my_game
zenith run
```

Watch for edits, build, and run the gameplay harness from the project root:

```bash
zenith dev
zenith build
zenith test
```

Compile a Zenith source file directly:

```bash
zenith tests/language_tests/test_math_assets.zen -target cpp
```

Use the fast iteration loop:

```bash
zenith dev tests/language_tests/test_math_assets.zen --profile debug --flow transpile
```

## Language and Runtime Shape

Zenith is moving toward a compact systems-oriented gameplay language with:

- first-class math/value types such as `Vec2`, `Vec3`, `Vec4`, and `Mat4`
- typed asset references such as `texture(...)`, `audio(...)`, `mesh(...)`, `shader(...)`, and `material(...)`
- explicit scene/runtime APIs
- code-visible materials and resource properties
- code-first camera, transform, collider, and character behavior

Example:

```zenith
import std.io;

Void main() {
    let move2 = Vec2(3, 4);
    let offset = move2 + Vec2(1, 2);
    let tex = texture("asset://textures/player.png");

    println("offset.x = " + offset.x);
    println("offset.y = " + offset.y);
    println("length = " + move2.length());
    println("texture = " + tex.path);
}
```

## Core Commands

Primary workflow:

```bash
zenith <file.zen> [-target cpp|web|wasm] [--profile debug|dev|release] [-o <output>]
zenith watch <file.zen> [-target cpp|web|wasm] [--profile debug|dev|release] [--flow native|transpile]
zenith dev <file.zen> [-target cpp|web|wasm] [--profile debug|dev|release] [--flow native|transpile]
```

Game/project workflow:

```bash
zenith create <name|.> [--template game|app|package]
zenith run [file.zen] [-d <device>]
zenith dev [file.zen]
zenith build [file.zen] [-d <device>]
zenith test [file.zen|--sdk]
zenith devtools
zenith doctor
```

Run `zenith run` from the project directory to build and launch on the current desktop. Use `-d web` to select the browser. Use `zenith dev` to rebuild on save and restart the native app. `zenith build` writes artifacts under `build/`, and `zenith test` runs the game's headless harness. From the SDK checkout on Windows, `zenith test --sdk --native` includes window, input, and GPU checks.

Project creation defaults to the game template. Use `--template=app` for the application scaffold.

The game template puts startup in `lib/main.zen`, scenes in `lib/scenes/`, and reusable rules in `lib/game/`. The same 2D starter can open on Windows and Web. [Game project standard and current platform support](docs/PROJECT_STANDARD.md)

Asset workflow:

```bash
zenith assets import <source> [--out path] [--group name] [--bundle name] [--db path]
zenith assets bake [--out path] [--db path]
zenith assets list [--db path]
zenith assets bundle create <name> [--db path]
zenith assets bundle add <bundle> <asset> [--db path]
zenith assets budget status [--db path]
zenith assets reload --dirty [--db path]
zenith assets poll [--db path]
```

Tooling:

```bash
zenith lsp
zenith daemon start [-d <dir>]
zenith daemon stop
zenith daemon status
```

## Repository Map

Important directories:

- `src/compiler/frontend/` - lexer, parser, semantic analysis, formatter
- `src/compiler/backend/` - C++, JS, and WASM code generators
- `src/cli/main.cpp` - CLI entry point
- `engine/include/zenith/game/` - game runtime, physics, world, scene, resources
- `include/zenith/common/` - shared runtime support
- `tests/language_tests/` - language-level Zenith samples and regressions
- `tests/runtime/` - C++ runtime validation
- `plan/game_sdk_pivot.md` - product-direction document for the game-first pivot
- `plan/action_plan.md` - execution roadmap aligned to the pivot

## Roadmap

As of July 23, 2026, the active direction is:

1. strengthen typed language/runtime primitives
2. keep the entity/scene/resource model code-first
3. improve ECS/data-oriented runtime paths
4. expand streaming, characters, rendering, and asset workflow lanes
5. keep productivity tooling optional and lightweight

The main roadmap documents are:

- [plan/game_sdk_pivot.md](plan/game_sdk_pivot.md)
- [plan/action_plan.md](plan/action_plan.md)

## Optional Targets

Web, WASM, app-shell, and UI-oriented features are still present for experimentation, tooling, or compatibility work. They should be treated as optional targets, not the top-level identity of Zenith.

That means:

- game/runtime work should lead the roadmap
- README examples should stay gameplay-oriented first
- language evolution should prefer explicit engine/runtime concepts over widget-first syntax

## Contributing

When making roadmap or documentation changes, prefer language that reinforces:

- game SDK first
- code as the source of truth
- explicit runtime concepts
- optional tooling instead of tooling-owned workflows

If a change makes Zenith read like an app framework first, it is probably moving in the wrong direction.

## License

MIT. See [LICENSE](LICENSE).
