# Zenith Game SDK Examples

These examples exercise the current code-first game runtime.

## Owned asynchronous scene tasks (Windows native)

[async_scene_tasks.zen](async_scene_tasks.zen) starts background work from `onLoad` and receives its result on the engine thread. `startAsyncTask(worker, input, successMethod, failureMethod, timeoutMs)` requires `Function<String, String>` and returns an integer task ID. The named callbacks must be synchronous `Void` methods with one `String` argument. Unknown names and invalid signatures fail before scheduling. Use `cancelAsyncTask(id)` to request cancellation; completed/unknown IDs return false. A timeout of `-1` disables the deadline; `0` expires immediately; values below `-1` are rejected.

Worker input is copied. Keep workers independent of scene, GPU, and shared mutable state. Callbacks may update the scene. Cancellation/deadline errors are delivered as strings through the failure callback. Running workers cannot be interrupted through this string-task API, so long-running work may delay shutdown. The host drains work and discards pending callbacks before scene shutdown. This API requires `scene.run()` or an initialized C++ `SceneGame` host; it does not change the blocking behavior of `await` or provide an asynchronous stream API.

The SDK verifier compiles and checks this example, including callback thread ownership, cancellation, deadlines, invalid callbacks, worker failures, and shutdown.

## Asynchronous file loading (Windows native)

[async_file_loading.zen](async_file_loading.zen) uses `readFileAsync(path, successMethod, failureMethod, maxBytes, timeoutMs)`. It returns a task ID and uses the same scene host, `Void(String)` callbacks, cancellation, deadlines, and shutdown behavior as `startAsyncTask`. File errors and invalid file/size arguments reach the failure callback. Callback/timeout validation happens before scheduling.

Paths are UTF-8. Only regular files are accepted. Each read requires an explicit limit from 1 byte to 32 MiB; the limit is checked before and during reading. Reads preserve bytes, including NUL and original line endings, in a `String` without decoding. Cancellation is checked between 64 KiB chunks. A deadline cannot interrupt an OS read already in progress. This returns bytes only; use `loadMeshAsync` below for OBJ decoding/cache publication. GPU upload scheduling and asynchronous streams remain unfinished.

## Asynchronous OBJ decoding (Windows native)

[async_mesh_loading.zen](async_mesh_loading.zen) uses `loadMeshAsync(path, successMethod, failureMethod, maxBytes, timeoutMs)`. It reads and validates OBJ data on a worker, then admits the mesh to the resource cache on the engine thread. The success callback receives the normalized path; `loadMesh(path)` then returns the cached handle. The same task IDs, cancellation, deadline, and `Void(String)` callback rules apply.

Reads use the bounded file loader and parsing checks cancellation between records. Parse errors, unsupported formats, cache-budget rejection, and stale metadata reach the failure callback. Existing cached meshes are reused, including when their source file is unavailable; an existing cache entry is never replaced by a late load. Cached hits do not reread the file, so `maxBytes` limits disk reads, not cached geometry. Use explicit reload APIs to replace cached data. Metadata changes during a new load require retrying it.

This path prepares CPU mesh data without GPU uploads. Cache budgets apply at publication; temporary input, parser buffers, and in-flight results are not covered by that budget. See the BMP texture path below; broader image formats, per-frame GPU upload scheduling, and async streams remain unfinished.

## Asynchronous 3D textures (Windows OpenGL)

[async_texture_loading.zen](async_texture_loading.zen) chains an async mesh load with `preloadTexture3DAsync(path, successMethod, failureMethod, maxBytes, timeoutMs)`. BMP bytes are read and decoded on a worker; GPU upload and completion callbacks run on the engine thread. The success callback receives the normalized path, ready to assign to `mesh3D(entity).texturePath`.

This uses the 3D renderer's context-owned cache, which is also used by drawing. Existing cached textures are reused without rereading their files, and host shutdown deletes the cached GPU textures before destroying the context. It does not populate the separate legacy `ResourceManager` texture handles. The same task IDs, callback validation, cancellation, and deadlines apply. BMP support remains uncompressed 24-bit RGB, at most 4096x4096; async input is additionally limited to the caller's byte cap (1 byte to 32 MiB). Cached hits ignore the file-size cap because no file is read.

Use `setTexture3DMemoryBudget(bytes)` to limit accounted RGB pixel bytes in this renderer cache. Zero (the default) disables the limit; negative values, an unattached scene, or lowering the limit below current usage return false and preserve the previous limit. `texture3DMemoryUsage()` and `texture3DMemoryBudget()` expose counters (saturating at the Zenith `Int` maximum). Both async preloads and synchronous draw-time loads check the limit before GPU allocation. Rejected uploads preserve existing textures. Clearing/shutdown releases accounted usage; the configured renderer limit persists across clears. This budget excludes driver overhead, decoding buffers, textures owned elsewhere, and legacy resource handles.

GPU upload itself is synchronous on the context thread and can exceed a frame budget. Cancellation cannot interrupt an upload already started. PNG/JPEG decoding, in-flight memory budgets, per-frame upload scheduling, and async streams remain unfinished. Run the verifier with `--native` for GPU pixels/state/cleanup, budget admission, and shared-cache checks; CPU decoding is checked by default.

## Engine-managed textured 3D scene (Windows)

Build the current compiler with `quick_build.bat`, then run `examples\game_sdk\run_textured_scene_3d.bat` from the repository root. The complete example is [textured_scene_3d.zen](textured_scene_3d.zen). It contains no C++ or OpenGL calls.

The scene enables `autoRenderWorld3D`, creates a mesh entity, assigns `mesh3D(entity).texturePath`, creates a primary camera, and updates `transform3D(entity).rotationY`. The engine handles mesh drawing, texture upload/cache/cleanup, camera transforms, near/far clipping, normalized viewports, visibility, parent transforms, and the 2D overlay state. Transform rotations are in radians. One BMP texture is bound per OBJ mesh.

Run `examples\game_sdk\run_textured_scene_3d.bat --check` to compile the same Zenith scene and verify its GPU output, transforms, camera, overlays, errors, and cleanup.

Run `examples\game_sdk\run_textured_scene_3d.bat --interactive` from the repository root to explore the Motor Hall. WASD walks, the arrow keys look, Space jumps, and Shift sprints. P captures or releases the mouse. Esc pauses and releases the mouse. From the pause menu, use Esc or Enter to resume or Q to quit. Switching away after gameplay starts also pauses the scene. Keyboard movement and look work without mouse capture. The room uses the SDK character controller for gravity and collision. `setCharacterMoveRelative3D(player, right, forward, yaw)` maps movement onto the horizontal plane. `lookCamera3D(camera, deltaX, deltaY, sensitivity, invertY)` applies raw mouse counts with sensitivity in radians per count. Mesh colors are authored with `mesh3D(entity).tint`, using a color name or `#RRGGBB`. Use `--check-input` with `run_textured_scene_3d.bat` to verify movement and lifecycle callbacks.

Look at the teal lighting panel to the right of the entrance and press E when the prompt appears. `raycastCamera3D(camera, maxDistance, layerMask)` returns the nearest collider visible along the camera's center ray. Its origin and direction follow the camera's parent hierarchy. Include solid blockers in the mask and exclude the player collider by assigning it a separate layer.

Use the number-row keys to tune mouse aim. Press 1 or 2 to adjust sensitivity from 25% to 250%, 3 to invert vertical mouse aim, and 0 to restore the defaults. The HUD shows the current settings, and arrow-key aim stays consistent. Motor Hall saves changed settings to the local `motor_hall_aim.cfg` file when it closes normally and loads them next time. A missing or invalid file loads the defaults. Other Zenith scenes can use `loadAimSettings3D(path)` and `saveAimSettings3D(path, sensitivityPercent, invertY)` with their own files.

The attendant beside the entrance idles and waves when you use the lighting panel. `bindAnimation3D(entity, path)` attaches a Zenith `.zanim` rig to an imported OBJ. `playAnimation3D(entity, clip, loop, blendSeconds)` plays a named clip, optionally fading from the current pose. `animationPlaying3D(entity)` lets a scene detect when a one-shot clip finishes. Animators advance with the scene frame clock, stop advancing while the scene is paused, and keep their playback state per entity.

The text rig format uses `bone parent x y z` for a hierarchy of local bind translations. Use `-1` for the root and define each parent before its children. A `weight count influences bone weight ...` record assigns up to four influences to the next `count` expanded OBJ vertices. Cover every vertex in face order and make each influence set sum to one. A clip starts with `clip name durationSeconds` and ends with `end`. Each `key bone timeSeconds dx dy dz rx ry rz` sets a local offset from the bind pose and Euler rotation in degrees. Keys for the same bone must increase in time. Match the start and end poses of a loop. See `examples/assets/sdk/attendant.zanim` for a working rig. The renderer applies skinning on the CPU. glTF animation import and GPU skinning are outside this path.

The native scene loop shares one input store with C++ and Zenith scripts. Quick taps preserve both press/release edges; key repeat creates no extra press edges. Focus loss, minimizing, and entering/leaving native window resizing clear input and release the cursor. A key held across an input reset must be released and pressed again; auto-repeat cannot reactivate it. Background updates pause, minimized windows skip drawing, and the first update after focus returns or a resize interruption uses zero elapsed time. Frame time is capped at 0.1 seconds. Shutdown runs on normal exit and exceptions, with graphics resources released before window destruction.

`NativeWindow::captureMouse(true)` returns false when capture is unavailable. On Windows, `GetLastError()` immediately after failure reports `ERROR_INVALID_WINDOW_HANDLE` before initialization, `ERROR_NOT_READY` if the window lacks focus or the pointer is outside its capture area, or the failed native API's error. If a moved or resized window no longer contains the pointer, the SDK releases capture and resets input. Hover inside the Motor Hall window and press P to recapture. The arrow keys remain available for aiming.

Run `python scripts/verify_sdk.py --native` for the complete SDK checks. The report is `build/sdk_checks/report.json`. Input tests that cannot obtain focus report `blocked`; blocked checks keep the overall result unsuccessful. Native minimize/restore and input-reset tests, plus separate close/reopen, worker-shutdown and exception-cleanup tests, run without requiring foreground focus. Repeated real Alt-Tab, raw mouse motion, and the zombie demo's pause/resume still require interactive control checks.

Scene timing bounds catch-up work with `maxFixedStepsPerFrame` and drops excess whole steps. Invalid elapsed times become zero; invalid fixed-step settings disable automatic stepping. Pausing in a fixed callback stops remaining steps after the current step completes. `onFrame` still runs while paused. Changes to `fixedDeltaTime` inside a fixed callback take effect on the next frame.

The Windows OpenGL renderer uses OBJ normals for ambient and diffuse shading when a scene has enabled lights. Use `spawnDirectionalLight3D` for a world-space direction and `spawnPointLight3D` for a light at an entity's world position. Point light strength falls to 10% at its `range`. The renderer uses the available OpenGL light slots, with directional lights assigned first. Scenes without active lights keep their original unlit appearance. Shadows, custom shaders/materials, animation playback, and other native backends are outside the current rendering path. Headless gameplay harnesses exercise scene logic without rasterizing 3D.

## Play City Sandbox (Windows)

Run `examples\game_sdk\run_city_demo.bat` from the repository root; press P to start. Requires GCC with C++17 support (on PATH or installed through Scoop).

One connected scene tests walking, sprinting, jumping, shooting, entering/exiting a car, driving, building collisions, and a two-stage courier mission. Clear the three guards and collect the gold case on foot, then drive to the delivery marker and stop. Free roaming remains available after delivery.

- On foot: WASD or arrow keys move, Shift sprint, Space jump, F or left click shoot.
- In car: W/S or Up/Down accelerate or reverse, A/D or Left/Right steer, Space brake. Stop before exiting.
- Mouse looks freely without holding a button. Third person is the default: the character is visible on foot and the complete car is visible while driving. V switches to/from first person.
- E enter/exit car; mouse wheel zooms, C recenters the view.
- [ / ] decreases/increases mouse sensitivity; the current percentage is shown at the top right. Restarting the mission preserves it for the current session.
- P pauses/resumes; Escape pauses and releases the mouse (Escape again while paused exits). R restarts. Losing window focus pauses and releases mouse capture.
- Minimap: white player, cyan car, red guards, gold objective.

First person places the camera at the character's eye position, so buildings cannot come between the camera and player. Looking up/down also changes the shooting direction. On foot, movement is relative to the view: left/right strafe without turning the camera. Driving never automatically turns the camera away from where you are looking. Relative mouse input continues rotating even at the window edges.

Third person uses an offset shoulder view so the character does not cover the crosshair, with smooth walking/driving distance changes and building/boundary obstruction handling. Switching views preserves the look angle within the mode's limits. The wheel changes field of view in first person and follow distance in third person.

Shooting traces through the camera crosshair, then from the character toward that point. This keeps third-person shots aligned with the view while preventing shooting through cover beside the character. Guards use capsule hit volumes; hits no longer use a broad aiming cone.

In very tight spaces the character/car is temporarily hidden to keep the view clear. Camera obstruction tests currently cover buildings and map boundaries, not small decorative props.

Checks: `run_city_demo.bat --self-test` and `run_city_demo.bat --render-test`.

The car is loaded from an [OBJ model and BMP texture](../assets/city_car/README.md). Player and guards use an [imported segmented character](../assets/city_character/README.md) with idle, walk, run, jump, and aiming poses. Movement blends into idle when stopped or blocked; running uses a stronger stride. These are rigid-joint procedural poses, not imported skinned animation clips.

The environment uses procedural geometry, simple lighting, fog, and bitmap text. Driving is an arcade controller, not wheel/suspension simulation. This is native C++ gameplay on Zenith's runtime; skinned animation, audio, pedestrians/traffic, saving, and Zenith-language authoring are not implemented in this demo.

## Play Sentinel Arena (Windows)

Run `examples\game_sdk\run_arena_3d.bat` from the repository root. Requires GCC with C++17 support (on PATH or installed through Scoop). Press P to start.

This native C++ prototype uses Zenith's scene, character physics, window, input, and 3D primitive renderer. Defeat three sentinels, then enter the gate at the far end. Geometry is procedural; no external assets are required.

- WASD: camera-relative movement; Q/E: orbit camera; Space: jump.
- Hold F or left mouse button: radial melee attack.
- P: pause; R: restart; Escape: exit.

Sentinels turn orange before attacking. Leave the ring before it fills, then counterattack during their recovery. Hits flash white. Switching to another window pauses the game and clears held inputs; press P to resume. Restart also resets the camera.

Run `examples\game_sdk\run_arena_3d.bat --self-test` for gameplay checks, or `--render-test` for OpenGL camera and cube rendering checks. The render check opens a window briefly.

This is a prototype, with no imported models, skeletal animation, audio, save system, or Zenith-language gameplay yet.

## Files

- `code_first_scene.zen`
  A pure Zenith `Scene` sample that uses builtin `Scene` and `Canvas` runtime types plus direct entity, camera, hierarchy, texture/resource, first-class `Character2D` scene properties, explicit 2D capsule/circle collider properties, overlap and `raycast2D` queries, and code-controlled 2D audio sources/listeners from code.
- `code_first_scene_3d.zen`  
  A pure Zenith `Scene` sample that uses the same code-first scene model for 3D character state, typed mesh/shader/material/audio handles for hot-path resource binding, camera state, rigid-body properties, explicit 3D sphere/box collider properties, overlap and `raycast3D` queries, 3D audio sources/listeners, point/directional lights, and code-defined material properties like text/radio/image/button/color plus typed `MaterialPropertyView` and `MaterialPropertyOptionView` access (`kind`, `label`, `options`, indexed names, direct property mutation, per-option labels/values, callback names, trigger counts), executable button callbacks through `triggerMaterialButton`, generic typed property dispatch through `notifyMaterialProperty`, and code-driven material cloning for fast variant authoring without relying on editor-side setup.
- `gameplay_input.zen`
  A Zenith game-loop sample that uses builtin input helpers like `isKeyPressed`, `wasKeyPressed`, `wasKeyReleased`, and `getAxis`.
- `playable_slice.zen`
  A small code-first playable slice that combines typed texture/audio handles, tilemap-backed scene setup, explicit top-down movement, code-side collision resolution against solid colliders, primary-camera follow, asset bundle and memory-budget wiring, optional inspector cycling, and always-available debug overlay rendering in one sample game loop.
- `follow_camera_scene.cpp`
  A C++ scene sample built on `zenith::game::Scene`, `World`, fixed-step simulation, prefab spawning, and primary-camera follow.

## Build The Scene Sample In Zenith

```bash
zenith examples/game_sdk/code_first_scene.zen -target cpp -o examples/game_sdk/code_first_scene.cpp
```

Optional native build on Windows:

```bash
g++ -std=c++17 -Iinclude examples/game_sdk/code_first_scene.cpp -o examples/game_sdk/code_first_scene.exe -lws2_32 -lwinhttp -lopengl32 -lgdi32 -luser32
```

## Build The 3D Scene Sample In Zenith

```bash
zenith examples/game_sdk/code_first_scene_3d.zen -target cpp -o examples/game_sdk/code_first_scene_3d.cpp
```

Optional native build on Windows:

```bash
g++ -std=c++17 -Iinclude examples/game_sdk/code_first_scene_3d.cpp -o examples/game_sdk/code_first_scene_3d.exe -lws2_32 -lwinhttp -lopengl32 -lgdi32 -luser32
```

## Build The Gameplay Input Sample

```bash
zenith examples/game_sdk/gameplay_input.zen -target cpp -o examples/game_sdk/gameplay_input.cpp
```

Optional native build on Windows:

```bash
g++ -std=c++17 -Iinclude examples/game_sdk/gameplay_input.cpp -o examples/game_sdk/gameplay_input.exe -lws2_32 -lwinhttp -lopengl32 -lgdi32 -luser32
```

## Build The Playable Slice Sample

```bash
zenith examples/game_sdk/playable_slice.zen -target cpp -o examples/game_sdk/playable_slice.cpp
```

Optional native build on Windows:

```bash
g++ -std=c++17 -Iinclude examples/game_sdk/playable_slice.cpp -o examples/game_sdk/playable_slice.exe -lws2_32 -lwinhttp -lopengl32 -lgdi32 -luser32
```

## Build The Scene Sample

```bash
g++ -std=c++17 -Iinclude examples/game_sdk/follow_camera_scene.cpp -o examples/game_sdk/follow_camera_scene.exe -lopengl32 -lgdi32 -luser32
```

## Controls

- `W`, `A`, `S`, `D` or arrow keys: move
- `Space`: flash the player yellow
- `Escape`: pause/resume in the C++ scene sample
- `Space` in `playable_slice.zen`: toggle debug overlay
- `Tab` in `playable_slice.zen`: cycle the minimal inspector target
- `R` in `playable_slice.zen`: restart the slice
