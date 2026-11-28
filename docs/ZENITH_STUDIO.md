# Zenith Studio

Zenith Studio puts source, the running game, and an independent character preview in one Windows workspace. It uses the same compiler and native renderer as the CLI.

## Open and run a project

From the Zenith checkout, build the compiler with `build.bat`. Put Rust with Cargo and a C++17 GCC toolchain on `PATH`. The Studio launcher builds the Rust desktop application on first use.

```powershell
.\zenith.exe studio
```

Use **File → New Project** to create a Game or Package project with `zenith create`, or **File → Open Folder** to open an existing workspace. **Ctrl+O** opens a file and **Ctrl+Alt+O** opens a folder. Create or open a `.zen` file, choose **Run → Set Active File as Entry** if the project has multiple runnable files, then press **F5**.

**Run → Run Configuration** shows the SDK compiler and saves the entry file, target, desktop working directory, and desktop program arguments for this project on this computer. Enter paths relative to the project or use absolute paths. Use quotes around arguments that contain spaces. Desktop programs start in Studio's Game view when they create a window. The Web target opens `build/dev/index.html` in the default browser. Studio rebuilds this page on saved source changes. Refresh the browser to see the latest page.

The toolbar shows the current target beside a single **Run** button. **Run** saves the project and starts a development preview. The button becomes **Stop** until you end the session, even if a console program has already exited. The target dropdown and the **Run** menu provide **Restart**, **Build Release**, **Run Tests**, and **Run Configuration**.

| Action | Shortcut | Behavior |
| --- | --- | --- |
| Run | **F5** | Build and launch the selected entry, then watch `.zen` files saved in Studio or another editor. On Desktop, a successful rebuild starts a fresh process. |
| Restart | **Ctrl+Shift+F5** | Save open files, rebuild immediately, and relaunch on success. Desktop runtime state starts fresh. |
| Stop | **Shift+F5** | End the watch session and stop active compiler, game, or test processes. |
| Build Release | **Ctrl+Shift+B** | Write production output to `build/release/` without launching it. |

Studio keeps the latest successful development output in `build/dev/`. Desktop output includes the generated C++ and executable. The Web target writes HTML. Both development and release output stay on disk after Studio closes. If a rebuild fails, Studio shows the error above the bottom panel and records it in **Output** with source locations in **Problems** when available. A previous desktop preview keeps running. Saving a fix retries the build.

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

## Game and rig views

From the SDK checkout, `zenith studio` opens Character Control Lab. The left rail gives you **Code**, **Game**, **Rig**, and **Split**. With Game running, use **WASD** to move, **Shift** to run, and **Space** to jump. The Scene Inspector shows movement details on **Controller** and animation details on the nested **Player model**.

| Panel | Workflow |
| --- | --- |
| Explorer | Click **Files** or press **Ctrl+B** to toggle the project tree. Use **Ctrl+P** for Quick Open, **Ctrl+Shift+F** to search saved text across the project, and **Ctrl+Shift+P** for commands. Open UTF-8 text up to 1 MiB. Binary and larger files show path and size. **Show generated** includes build and cache directories. |
| Source | Use **Ctrl+Tab** to switch tabs and **Ctrl+W** to close a tab. Tabs keep edits, undo history, and cursor position while you switch files. Clean tabs refresh after disk edits. If a file changes while you have unsaved edits, Studio keeps both versions and marks the tab's breadcrumb. Use **Compare with Disk** to review them. |
| Game | Play the native scene. Pause or step a frame from the toolbar. A game can also manage its own pause state. |
| Scene Hierarchy and Inspector | Click **Scene** or press **Ctrl+I** while running a `Scene`. Filter by entity name or type and double-click a parent to collapse or expand it. Select a row to see its local transform, available 3D physics properties, and animation state. On smaller windows, use the same button to return to Game. Pause and Step remain available. |
| Rig Preview | Open an OBJ and `.zanim` pair. Pick joints, view weights, play or scrub clips, and preview joint rotations. Save edits to the open `.zanim` file to reload the preview. |
| Build and Run | Run launches the selected project entry and watches saved source. Restart starts the preview with fresh runtime state after a successful rebuild. Build Release is available separately. |
| Output, Problems, and Terminal | **Ctrl+J** toggles the bottom panel. A failed build opens Problems for source diagnostics or Output for other failures. **F8** jumps through diagnostics. **Test** runs the project gameplay harness or asks for a standalone `.zen` test file. |

Use **Set as Run Entry** from the Explorer context menu to target a different `.zen` file. Studio restores tabs, layout, and Explorer and Scene panel visibility when you return to a project. Switching projects stops the previous project's task processes and starts a terminal in the new project folder.

The live Inspector is read-only. It refreshes the running scene roughly six times per second and shows up to 1,024 entities. On wider windows it docks beside Game while code stays visible. Console programs report their output in **Output**.

Rig Preview has its own camera, playback clock, and selected joint. Preview sliders apply temporary offsets. Persistent rig changes go through the source file.

The lab uses a capsule for movement and a child entity for the skinned model. After each physics step, the actual horizontal velocity and grounded state choose the next clip. `faceDirection3D(model, vx, vz, response, dt)` turns the model's local +Z axis toward its movement using a frame-rate-independent response. The chase camera follows the physics position. These settings are separate from the authored walk, run, and airborne clips.

## Editor comparison and priorities

| Workflow | Studio today | Priority still open |
| --- | --- | --- |
| Code workspace | Explorer, Quick Open, project search, per-tab undo, draft recovery, disk comparison, and Zenith language-server completion, hover, and definitions. | Add project-wide rename and references. |
| Build, run, and test | CLI-backed project creation, saved run configurations, Build, Run, Stop, Test, source diagnostics, output, and a project shell. | Add saved test configurations, test discovery, an interactive terminal, and source debugging with breakpoints and variable inspection. |
| Scene and game | Embedded Game, pause and single-frame step, live read-only hierarchy and inspector, independent character preview. | Add a scene authoring viewport, transform gizmos, and undoable changes. |
| Animation and assets | Explorer displays project assets. Rig Preview opens an OBJ and `.zanim`, scrubs clips, and previews joint offsets. | Import skinned glTF, persist animation assignments and transitions, and expose clip and asset validation. |

VS Code provides the reference workflows for editor navigation, workspace restoration, Problems, and build and debug tasks. Unity distinguishes the Scene, Game, Hierarchy, Inspector, Project, and Console windows. Godot’s remote scene tree provides a model for inspecting a running game while source stays open. [VS Code workbench](https://code.visualstudio.com/docs/editing/getting-started/userinterface) · [Unity editor windows](https://docs.unity.com/en-us/engine/6000.6/manual/unity-editor/editor-windows-views-reference) · [Godot remote scene tree](https://docs.godotengine.org/en/4.4/classes/class_editorsettings.html#class-editorsettings-property-debugger-auto-switch-to-remote-scene-tree)
