# Zenith Engine Guide

Zenith is a code-first game SDK and language. A game defines scenes and gameplay in `.zen` files. The compiler checks those files and generates C++ or browser-ready HTML and JavaScript. The platform runtime supplies the window, input, timing, scene and rendering services available for the chosen target.

## Build your first game

From the repository root on Windows, make sure GCC is available on PATH. Then run the following commands in PowerShell.

```powershell
.\build.bat
.\zenith.exe create my_game
Set-Location my_game
..\zenith.exe run
```

The game template is the default. `lib/main.zen` launches the scene, `lib/scenes/starter_scene.zen` owns the playable scene, and `lib/game/movement.zen` contains the shared movement rules. Edit the scene and rerun from the project folder. Put runtime assets under `assets/` and resolve their paths relative to the project root. [Game project standard](PROJECT_STANDARD.md)

Run `.\tests\run_gameplay_harness.bat` from the game project to exercise fixed updates, debug output, and inspector behavior without opening a game window.

## Compile a Zenith source file

From the repository root, run the included textured scene launcher for a complete native build and run. It invokes the Zenith compiler, passes the generated C++ through GCC, and launches the result.

```powershell
.\examples\game_sdk\run_textured_scene_3d.bat
```

To see the transpilation step in isolation, run the following command after creating the `build/` directory.

```powershell
.\zenith.exe examples/game_sdk/textured_scene_3d.zen -target cpp -o build/textured_scene_3d.cpp
```

The generated C++ includes `zenith_runtime.h`. This header dispatches to a platform runtime and includes the game SDK. For web, use `-target web` with the 2D `examples/game_sdk/gameplay_input.zen` example. The resulting HTML contains the generated JavaScript and browser runtime.

## Read a scene from top to bottom

Open `examples/game_sdk/textured_scene_3d.zen`. Its `main()` creates a `TexturedScene3D` and calls `scene.run()`. In `onLoad()`, the scene enables automatic 3D rendering, spawns an OBJ mesh, assigns its BMP texture through `mesh3D(car)`, and spawns a primary camera.

```zenith
Void onFrame(Float dt) {
    Transform3DView carTransform = transform3D(car);
    carTransform.rotationY = carTransform.rotationY + dt * 0.5;
}
```

`car` is the entity ID returned by `spawnMesh`. `transform3D(car)` returns a typed view into that entity's transform. The rotation is in radians and `dt` is elapsed time in seconds, so the mesh rotates at about half a radian per second as the runtime renders it.

| Native scene hook | Use it for |
| --- | --- |
| `onLoad()` | Spawn entities, configure the scene, and initiate asset loads. |
| `onFrame(dt)` | Poll input and update frame-dependent state. It runs before that frame's fixed steps. |
| `onFixedUpdate(dt)` | Apply simulation logic at `fixedDeltaTime`. The host can run zero or multiple steps per frame, capped by `maxFixedStepsPerFrame`. |
| `onPostPhysics(dt)` | Read the results after automatic physics and transform synchronization. |
| `onDraw(canvas, alpha)` | Draw a custom canvas overlay. `alpha` is the interpolation fraction. |
| `onShutdown()` | Clean up scene-owned state as the native host exits. |

## Input, assets, and background work

- **Input**. Add `import std.input;` at the top of the source file. Use `getAxis("a", "d")` for movement and `wasKeyPressed("r")` to trigger a restart once per press. The complete Move a Square scene is in `examples/04-games/move-square.zen`. The Motor Hall example shows mouse capture and camera-relative movement.
- **3D assets**. The textured sample uses an OBJ mesh and an uncompressed 24-bit BMP texture. The renderer owns its GPU texture cache. Scene code can request a preload before assigning the texture path.
- **Async tasks**. Scene-owned work delivers completion callbacks on the engine thread. Use `readFileAsync`, `loadMeshAsync`, and `preloadTexture3DAsync` in the Windows native path when appropriate. Use `awaitFuture` to observe a `Future<String>` from a scene. A pending language `await` on the game-loop thread is rejected because waiting there would stall frames.

See `examples/game_sdk/README.md` in the checkout for callback signatures, asset limits, and detailed controls.

## Run the showcases

| Example | How to try it |
| --- | --- |
| Textured 3D scene | Run `examples/game_sdk/run_textured_scene_3d.bat` on Windows. |
| Motor Hall | Add `--interactive` to the same command. Use WASD to move, arrow keys to look, P to toggle mouse capture, and Esc to pause. |
| Gameplay input | Launch the playable demo on the documentation site. It is compiled from `examples/game_sdk/gameplay_input.zen`. |
| The Last Lantern | Read `examples/game_sdk/lantern/render.cpp` for a Windows capture experiment that drives a scene on a fixed timeline and reads back rendered frames. |

## Platform support and verification

The Windows path has the native OpenGL renderer and the SDK regression suite. The web backend generates HTML and JavaScript, including a 2D canvas runtime. Linux and macOS have game-template build scripts. Android and iOS have runtime headers and build tooling. Each target needs its own rendering, input, and packaging checks.

```powershell
python scripts/verify_sdk.py
python scripts/verify_sdk.py --native
```

The first command runs the headless Windows suite. The second adds native window, mouse, and GPU checks. Keep input-check windows focused when requested. Use `build/sdk_checks/report.json` to see which checks passed, failed, or were skipped and which source fingerprint the results cover.

## Source map

| Location | Responsibility |
| --- | --- |
| `src/compiler/frontend/` and `include/frontend/` | Lexing, parsing, semantics, and formatting. |
| `src/compiler/backend/` and `include/backend/` | C++, web, and WebAssembly generation. |
| `engine/include/zenith/game/` | Implementation of scenes, entities, input, rendering, physics, assets, and tasks. SDK code includes these headers as `zenith/game/…`. |
| `include/zenith_runtime.h` | Platform runtime selection and SDK entry point. |
| `examples/game_sdk/` | Game and API examples. |
| `tests/runtime/` | Runtime regressions and integration checks. |

## Build the documentation website

Build the Zenith compiler, then run `npm run docs` from the checkout with Python 3 and Node.js 20 or newer on PATH. Open [http://127.0.0.1:8000/](http://127.0.0.1:8000/) and press Ctrl+C to stop the server. The server uses Node.js built-ins, so you can run it immediately.

Use `npm run docs:serve` or `node scripts/serve_docs.mjs` to serve an existing build. Choose another port with `npm run docs:serve -- --port 8080`. To generate the files without serving them, run `python scripts/build_docs.py` and open `build/docs-site/index.html` directly.

Edit articles under `docs/site/articles/` and runnable tutorial snippets under `examples/01-basics/ through examples/04-games/`. Rebuild to update the tutorials, reference pages, search, and compiled browser demo.
