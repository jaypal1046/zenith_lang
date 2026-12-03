# Zenith Studio

Zenith Studio puts the source editor, Character Preview, and Scene Inspector in one Windows workspace. Play the game in its own desktop window or in Google Chrome. It uses the same compiler and native renderer as the CLI.

## Open and run a project

From the Zenith checkout, build the compiler with `build.bat`. Put Rust with Cargo and a C++17 GCC toolchain on `PATH`. The Studio launcher builds the Rust desktop application on first use.

```powershell
.\zenith.exe studio
```

Use **File → New Project** to create a Game or Package project with `zenith create`, or **File → Open Folder** to open an existing workspace. **Ctrl+O** opens a file and **Ctrl+Alt+O** opens a folder. Create or open a `.zen` file, choose **Run → Set Active File as Entry** if the project has multiple runnable files, then press **F5**.

**Run → Run Configuration** shows the SDK compiler and saves the entry file, target, desktop working directory, and desktop program arguments for this project on this computer. Enter paths relative to the project or use absolute paths. Use quotes around arguments that contain spaces. Desktop games open in their own native window. The Web target opens `build/dev/index.html` in Google Chrome, which must be installed. Studio rebuilds the page on saved source changes. Refresh the Chrome tab to load the latest build.

Choose **Desktop** or **Web (Google Chrome)** from the target dropdown beside **Run**. **Run** saves the project, builds the selected target, and launches the game. Studio keeps the selected editing layout. The button becomes **Stop** until you end the session, even if a console program has already exited. Changing targets ends the current run session and saves the selected target. The target dropdown and the **Run** menu also provide **Restart**, **Build Release**, **Run Tests**, and **Run Configuration**.

| Action | Shortcut | Behavior |
| --- | --- | --- |
| Run | **F5** | Build and launch the selected entry, then watch `.zen` files saved in Studio or another editor. On Desktop, a successful rebuild starts a fresh process. |
| Restart | **Ctrl+Shift+F5** | Save open files, rebuild immediately, and relaunch on success. Desktop runtime state starts fresh. |
| Stop | **Shift+F5** | End the watch session and stop active compiler, desktop game, or test processes. Chrome tabs stay open. |
| Build Release | **Ctrl+Shift+B** | Write production output to `build/release/` without launching it. |
| Export Windows Preset | **Ctrl+Shift+E** | Save/load `zenith.export.zen`, build release, and package executable, assets, and scene/UI/animation/input data to `exports/windows/`. |

Studio keeps the latest successful development output in `build/dev/`. Desktop **Run** uses the same development build profile as `zenith run`. Desktop output includes the generated C++ and executable. The Web target writes HTML. Both development and release output stay on disk after Studio closes. If a rebuild fails, Studio shows the error above the bottom panel and records it in **Output**. Syntax errors in the entry file and its imports show the file, line, and column. Use **F8** to jump to the location in **Problems**. The previous desktop game keeps running. Saving a fix retries the build.

Use `import std.io;` for `print("text")`, `println("text")`, and `log("text")`. Desktop runtime output appears in Studio's **Output** as the program writes it. `print` stays on the same line. `println` and `log` end the line. Web runtime messages appear in the browser console.

The **Terminal** menu opens a Windows command shell in the project folder. Studio adds the SDK compiler to that shell's PATH, so `zenith run`, `zenith build`, and `zenith test` work there. Use `zenith run path\to\file.zen` to run a particular file from the shell. In PowerShell from the SDK checkout, run a file with `.\zenith.exe run path\to\file.zen`.

```powershell
.\zenith.exe studio C:\games\my_game
.\zenith.exe studio path/to/main.zen --mesh path/to/character.obj --rig path/to/character.zanim
```

## Editor basics

| Menu | Controls |
| --- | --- |
| File | New Project, New File, New Folder, Open File, Open Folder, Open Recent, Save, Save As, Save All, Compare with Disk, Reload from Disk, and Close Tab. |
| Edit | Per-tab Undo and Redo, clipboard actions, Select All, Find, Replace, Go to Line, Format Document, and Toggle Line Comment. |
| View | Click an arrow in the editor gutter to fold or unfold a brace block. Use **Ctrl+Shift+[** and **Ctrl+Shift+]** for the block at the cursor, or use **Fold All Blocks** and **Unfold All Blocks**. Studio keeps the complete source when saving a folded file. Editing or navigating into hidden text expands the folded view. |
| Run | Run Project, Restart, Stop, Build Release, Run Tests, and Set Active File as Entry. |
| Settings | Dark or Light theme, Word Wrap, Line Numbers, and Editor Text Size. Studio remembers these choices when it restarts. |

Studio keeps each open tab's undo history while you switch files. About every 750 ms it checkpoints unsaved text for crash recovery. Reopening the same project restores recovered drafts as unsaved tabs. If the disk file changed, **File → Compare with Disk** shows the disk version and your buffer side by side and identifies the first differing line. Use **Save As** to keep both versions, or **Reload from Disk** to discard your draft.

## Scene Inspector and Character Preview

Choose **Scene** for the 3D scene-building workspace, or **UI** (**Ctrl+5**) for the 2D & UI canvas workspace (create and position panels, labels, buttons, and images with responsive **Anchor**, **Layout** containers (`Free`, `Column`, `Row`, `Stack`), **Parent** nesting, multi-resolution screen size previews, and **Connect Click** signal-to-Zenith callback generation saved to `zenith.ui.zen`). The Hierarchy is on the left, the live viewport is in the center, and the Inspector stays on the right. The lower dock holds **Assets**, **Output**, **Terminal**, **Problems**, **Animation** (keyframe timeline for scene entities and `idle` / `walk` / `run` state-machine transitions saved to `zenith.animations.zen`), **Input** (keyboard, mouse, and controller bindings for named actions such as `Jump` and `Interact`, saved to `zenith.input.zen`), and **Profiler** (live entity/collider counts, collision-shape overlay toggle, and per-phase frame-time breakdown). **Assets** uses the project browser. Double-click a file to open it in **Code**. Choose **Code**, **Rig**, or **Split** from the rail to switch workspaces.

From the SDK checkout, `zenith studio` opens Character Control Lab. The left rail gives you **Code**, **Scene**, **Rig**, and **Split**. **Split** shows the Scene Inspector and Character Preview alongside the code editor. In the lab's desktop game window, use **WASD** to move, **Shift** to run, and **Space** to jump. The Scene Inspector shows movement details on **Controller** and animation details on the nested **Player model**.

| Panel | Workflow |
| --- | --- |
| Explorer | Click **Files** or press **Ctrl+B** to toggle the project tree. Use **Ctrl+P** for Quick Open, **Ctrl+Shift+F** to search saved text across the project, and **Ctrl+Shift+P** for commands. Open UTF-8 text up to 1 MiB. Binary and larger files show path and size. **Show generated** includes build and cache directories. |
| Source | Use **Ctrl+Tab** to switch tabs and **Ctrl+W** to close a tab. Tabs keep edits, undo history, and cursor position while you switch files. Clean tabs refresh after disk edits. If a file changes while you have unsaved edits, Studio keeps both versions and marks the tab's breadcrumb. Use **Compare with Disk** to review them. |
| Desktop game controls | Use **Pause** or **Step** in the Studio toolbar to control the game window. |
| Scene Hierarchy and Inspector | Click **Scene** or press **Ctrl+2** to load the project's scene while the game is stopped. Filter by entity name or type and double-click a parent to collapse or expand it. Select a row to see its local transform, available 3D physics properties, and animation state. |
| Character Preview | Open a `.zmodel` or an OBJ and `.zanim` pair in **Rig**. Pick joints, view skin weights, and scrub clips. Select **Movement** to test the character controller and configure its animation clips. |
| Build and Run | Run launches the selected project entry and watches saved source. Restart relaunches the game after a successful rebuild. Build Release is available separately. |
| Output, Problems, and Terminal | **Ctrl+J** toggles the bottom panel. A failed build opens Problems for source diagnostics or Output for other failures. **F8** jumps through diagnostics. **Test** runs the project gameplay harness or asks for a standalone `.zen` test file. |

Use **Set as Run Entry** from the Explorer context menu to target a different `.zen` file. Studio restores tabs, layout, and Explorer and Scene panel visibility when you return to a project. Switching projects stops the previous project's task processes and starts a terminal in the new project folder.

The Inspector refreshes the running scene roughly six times per second and shows up to 1,024 entities. Use **Split** to keep it visible with the Character Preview and source editor. Console programs report their output in **Output**.

### Edit a desktop scene

1. Open **Scene**. Use the Scene tab bar (**+ Level**) to open and switch between `.zen` levels and `.zscene.zen` reusable scenes. Reusable `.zscene.zen` scenes load directly without compiling, and `.zen` levels show their cached scene data immediately and reuse cached builds when unchanged. Right-drag to orbit, middle-drag to pan, and scroll to zoom. **Frame** (**F**) centers the selected object. **Fit All** (**Home**) frames the visible scene. Use **Hide** and **Show All** to look inside buildings in the editor.
2. Select an object and choose **Move** (**W**), **Rotate** (**E**), or **Scale** (**R**). Drag the X, Y, or Z handle. For rotation, drag across the axis handle. For scale, drag along it. The Inspector groups properties into **Transform**, **Lighting**, **Mesh renderer**, **Collider**, **Camera**, and **Script** (typed `@inspect` / `@export` variables such as `Float moveSpeed = 5.0;` from project `.zen` scripts). Search by property or group name. Press **Enter** or **Set** to apply a row, or **Esc** to restore the current value. Rotation uses degrees and requires a compatible collider. Scaling an eligible box also updates its collider dimensions.
3. Select a **Directional Light** and drag its **Aim** handle or enter its world-space direction in the Inspector. Select a **Point Light** to see its range guide. In **Lighting**, edit intensity, color, enabled state, or point-light range. In **Mesh renderer**, edit tint, toggle mesh visibility, or click **Pick** on **Mesh asset**, **Texture**, or **Material** to replace them. Drag a `.obj` or `.zmodel` mesh from **Assets** into the viewport to spawn it into the scene. Click **+ Collider** to attach a Box, Sphere, or Capsule collider and drag its green handles in the viewport to resize it, or edit **Collider** and **Camera** properties (including **Main camera**) in the Inspector. Click **Player Cam** to preview what the main camera sees. The viewport's **Lighting** button switches between scene and neutral preview lighting. The runtime applies edits before the next update or draw, including while paused.
4. Use **Ctrl+Z** to undo and **Ctrl+Shift+Z** to redo in Scene. Each viewport drag is one history entry. **Revert Edits** discards the pending session. **Apply to Scene** saves it and starts a new history.

Choose **Navigate** (**Q**) to inspect the scene without editing object transforms. Click **Fit All** (**Home**) to frame the entire visible scene, then drag with the left or right mouse button to orbit it. On a touchpad, swipe with two fingers over the viewport to orbit vertically or horizontally. Hold **Shift** while swiping vertically if your touchpad only sends vertical scroll. Use **Ctrl** with scrolling to zoom, and middle-drag or **Shift**-drag to pan. Press **W**, **E**, or **R** to return to Move, Rotate, or Scale.

**View** offers **Perspective**, **Orthographic**, **Top**, **Bottom**, **Front**, **Back**, **Left**, and **Right**. While editing, switching views keeps the on-screen selection in place, right-drag orbits it, and **F** centers it. In Navigate mode, orbit and view changes use the current framing. Right-drag from **Player Cam** to return to the editor view.

### Author entities in the Hierarchy

1. Click **Add Entity** to create an empty 3D entity, a mesh from a project `.obj` or `.zmodel`, a point light, or a directional light. Give the new entity a name. Studio creates it at the scene root and selects it for editing.
2. Click **Rename** (or press **F2** in the Hierarchy) to rename the selected entity without changing its stable ID. Child parent references and saved edits stay intact.
3. Use **Ctrl+Click** or **Shift+Click** in the Hierarchy to multi-select entities. Click **Duplicate** (**Ctrl+D**) to clone the selected entities and their child branches, or **Delete** (**Del**) to remove them. **Undo** restores an entire deleted or moved branch.
4. Drag entities onto another entity (or below the list for Scene root) in the Hierarchy, or use **Change Parent**, to reparent single or multi-selected branches. Reparenting keeps local transform values and supports branches without physics bodies or colliders.
5. Click **Save Branch** to save the selected entity and its children as a reusable `.zscene.zen` file (for example `scenes/lamp_post.zscene.zen`). Click **Place Scene** in any level to instantiate it. Instances inherit updates to the original `.zscene.zen` file and can override their own properties in `zenith.scene-edits.zen`.
6. Use **Apply to Scene** to save created entities, renames, duplicates, deletions, reusable scene instances, parent links, and property edits together. **Revert Edits** removes newly created drafts and restores deleted entities, previous names, and parents. Studio restores saved edits into the named Zenith scene on the next desktop start.

### Edit saved scene changes in code

**Apply to Scene** writes `zenith.scene-edits.zen`. Use **Source** in Scene to open it in the code editor. Each `Void editN() { ... }` block uses readable named Zenith fields (`scene`, `id`, `name`, `parentId`, `position`, `rotation`, `scale`, `direction`, `lightIntensity`, `lightColor`, `lightEnabled`, `lightRange`, `meshTint`, `meshVisible`, `createType`, `createAsset`) keyed by the entity's stable `id`. Save manual changes and use **Restart** to load them. Legacy V1/V2 `.zen` and `.tsv` files remain readable.

```zenith
// ZENITH_SCENE_EDITS_V3
Void edit1() {
    String scene = "Courtyard";
    String id = "pillar";
    String name = "Pillar";
    Vec3 position = Vec3(3, 0, 0);
}
```

For handwritten scene logic, use the `std.game` APIs in `onLoad()`, including `spawnMesh`, `spawnPointLight3D`, `setParent`, and `transform3D`. The generated file contains the saved Studio overrides for those scene entities.

The viewport uses a simplified shaded preview with mesh tint and flat material colors. Dense meshes are sampled and skinned meshes show their rest geometry. Use the game window to check textures and animated poses.

**Run** opens the game in its own window and connects Studio to the running scene. **Stop** returns to the editing preview. Save changes with **Apply to Scene** before switching between editing and playing. Saved edits are applied after scene startup on the next Windows desktop run, including `zenith run` from the project root. Keep scene and entity names stable. For repeated names, Studio uses their startup order.

In **Rig → Open Character**, choose an OBJ mesh and its matching `.zanim` file.
The rig tools have their own camera, playback clock, and selected joint. Save edits to the
open `.zanim` file to reload it.

Choose **Movement** and click inside the viewport to focus it. Use **WASD** to move,
**Shift** to run, and **Space** to jump. Right-drag to orbit and scroll to zoom. The preview
uses a capsule on a practice floor. Click the **Idle**, **Walk**, **Run**, or **Airborne**
row to cycle through the imported clips. The preview matches those four clip names
automatically when they are present.

Adjust walk speed, run speed, jump speed, and turn response in the side panel. **Reset**
returns the character to the center with the same settings. **Copy setup** copies the
values and clip names as Zenith declarations for use in your scene.

The lab uses a capsule for movement and a child entity for the skinned model. After each physics step, the actual horizontal velocity and grounded state choose the next clip. `faceDirection3D(model, vx, vz, response, dt)` turns the model's local +Z axis toward its movement using a frame-rate-independent response. The chase camera follows the physics position. These settings are separate from the authored walk, run, and airborne clips.

## Godot workflow comparison

| Godot workflow | Zenith Studio | Next implementation step |
| --- | --- | --- |
| A scene is a tree of nodes that can be saved and instanced. | The Hierarchy creates and reparents 3D entities and saves them with their scene. | Save and instance reusable scene branches. |
| The Inspector displays, groups, and filters the selected node's properties. | The Scene Inspector edits transforms, lights, and mesh properties directly. | Extend it to cameras, physics, and user-defined properties. |
| Resources hold reusable data such as meshes, textures, and materials. | The Hierarchy can place project meshes. Assets remain browsable in Studio. | Assign and replace mesh, texture, and material references in the Inspector. |
| The 2D workspace lays out UI, and signals connect events to callbacks. | Studio provides a 3D workspace and the Zenith code editor. | Build a 2D UI workspace with layout editing and an event picker. |

[Nodes and scenes](https://docs.godotengine.org/en/stable/getting_started/step_by_step/nodes_and_scenes.html) · [Inspector](https://docs.godotengine.org/en/stable/tutorials/editor/inspector_dock.html) · [Resources](https://docs.godotengine.org/en/stable/tutorials/scripting/resources.html) · [Signals](https://docs.godotengine.org/en/stable/getting_started/step_by_step/signals.html)

## Other editor priorities

| Workflow | Studio today | Priority still open |
| --- | --- | --- |
| Code workspace | Explorer, Quick Open, project search, per-tab undo, draft recovery, disk comparison, and Zenith language-server completion, hover, and definitions. | Add project-wide rename and references. |
| Build, run, and test | CLI-backed project creation, saved run configurations, Build, Run, Stop, Test, source diagnostics, output, and a project shell. | Add saved test configurations, test discovery, an interactive terminal, and source debugging with breakpoints and variable inspection. |
| Scene and game | Separate desktop game window or Chrome, desktop pause and frame step, transform and light-aim handles, and independent character preview. | Add per-action undo for scene editing. |
| Animation and assets | Explorer displays project assets. Rig Preview opens an OBJ and `.zanim`, scrubs clips, and previews joint offsets. | Import skinned glTF, persist animation assignments and transitions, and expose clip and asset validation. |

## Import a rigged Blender character

Use Blender 4.2 or later. Save the scene with the armature selected, or pass its
object name with `--armature`. The exporter uses that armature's active action
and NLA actions. To pick individual clips, repeat `--action NAME`. Run the
command from the SDK checkout and choose a new output folder in the game project.

```powershell
blender --background "C:\Game\hero.blend" --python-exit-code 1 --python tools/blender/export_character.py -- --out "C:\Game\assets\hero" --action Idle --action Walk
.\zenith.exe devtools rig "C:\Game\assets\hero\hero.zmodel" --check
```

Keep the exported folder together. The `.zmodel` references sibling mesh,
animation, and texture files. Choose **Open Character** in Studio and open the
`.zmodel`. The Character Preview shows the rig and its surfaces. **Output**
lists the imported materials, textures, bone count, and clip names, or shows the
file that could not be read.

Use the same package in a Windows desktop scene. Loading it binds the skeleton
automatically. Pass the exact clip name printed by the checker.

```zenith
EntityId hero = spawnMesh("Hero", "assets/hero/hero.zmodel", "", 0.0, 0.0, 0.0);
Bool playing = playAnimation3D(hero, "Walk", true, 0.2);
```

The format supports one armature with up to 256 bones, four normalized weights
per vertex, and up to 64 animation clips. Materials carry opaque base colors
and direct base-color image textures. Apply other mesh modifiers and bake the
material's base color to an image if it uses procedural nodes. Export supports
bone translation and rotation. Animated bone scale, shape keys, and Blender
shader effects require a different pipeline.
