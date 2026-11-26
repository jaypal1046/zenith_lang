# SDK input verification — 24 November 2026

## Update from 25 November 2026

The most recent full Windows run of `python scripts/verify_sdk.py --native` produced **76 passes, 2 blocked checks, and 0 failures** before the manual test was separated from the automated cursor checks. The engine event loop, held-input reset, minimize/restore, close/reopen, textured lighting, and skeletal animation checks passed. Both `relative_mouse` and `relative_mouse_dpi_aware` timed out waiting for foreground focus. The separate zombie input probe passed ten scripted recovery cycles. Physical mouse and Alt-Tab playtesting and a full gameplay playthrough remain open.

Current report: `build/sdk_checks/report.json`. SDK source SHA-256: `7066d3614e216b4d13a5441ecb5c39a0ca7df86eba4a4b08cca5e887de8fc61e`.

The later capture change requires the pointer to be inside the game before confinement and releases capture if a window move or resize leaves it outside. The rebuilt window lifecycle and Motor Hall input tests passed. Startup and shutdown smoke checks confirmed that the demo and manual probe leave cursor confinement unchanged before P. A direct foreground check of the outside-pointer case was blocked by window focus. The full report predates this targeted follow-up.

## Previous run

The fresh Windows SDK run completed with **64 of 66 checks passed, two blocked, and zero assertion/build failures**. The overall result remains unsuccessful until the foreground input checks pass. Check counts include compilation, code generation, and execution.

Command: `python scripts/verify_sdk.py --native`

Machine-readable evidence: `build/sdk_checks/report.json`, with individual logs beside it.

SDK source SHA-256: `e11b97b59414831dc16280fd12e403ce338eb77c3ca422a6201546d09091918c`. No SDK inputs changed during verification; the fingerprint was checked against current source after the run. This fingerprint covers the SDK suite inputs, not the optional zombie demo probe below.

## Confirmed fixes

- Windows key auto-repeat could reactivate a held key after focus loss cleared it. The new regression failed against the old code. Repeat messages now leave the reset key inactive until it is released and pressed again.
- Minimize and native move/resize interruptions now independently clear keys, mouse buttons, wheel, and accumulated mouse motion, release capture, and notify the host of the interruption. The engine host therefore resumes with zero elapsed time; the zombie demo's existing loop pauses when it consumes that notification.
- Mouse capture validates native coordinate queries and preserves the native error through rollback. Windows callers can inspect `GetLastError()` immediately after capture fails; missing focus reports `ERROR_NOT_READY`, and an uninitialized window reports `ERROR_INVALID_WINDOW_HANDLE`.
- The verifier records focus-blocked checks separately and still returns failure for them. Close/reopen and shutdown tests run independently of the foreground input probe.

## Results

| Check | Result | Evidence and limit |
| --- | --- | --- |
| SDK input lifecycle regression | Pass | Ten synthetic focus/minimize/resize reset cycles; held-key repeat suppression; fresh key presses. |
| Native SDK window minimize/restore | Pass | Three real `ShowWindow` minimize/restore cycles, with input reset and valid restored dimensions. This is not a zombie-demo playthrough. |
| Runtime lifecycle | Pass | Close/reopen, worker shutdown, engine-thread async delivery, genuine thread quit, and exception cleanup. |
| Remaining SDK checks | Pass | Headless runtime, assets/streaming, movement/camera, generated Zenith examples, native rendering/textures, async/concurrency, and compile-error validation. |
| Foreground event-loop input | Blocked | `stage=0, gained=0, lost=1`; no foreground focus gain before the 45-second deadline. |
| Raw mouse capture | Blocked | Window could not obtain foreground focus before the 45-second deadline. The original capture assertion has not been established as an SDK defect. |
| Optional zombie input consumer probe | Pass | Ten cycles of fresh movement/look, focus-loss reset, no stale movement/fire/camera delta, and successful fresh input. Uses scripted messages, not physical mouse motion or Alt-Tab. |

## Zombie consumer probe

The optional probe is `tests/demo_probes/zombie_input_reliability.cpp`. It includes the existing local zombie demo without changing its gameplay code. It is separate from the SDK suite and requires that demo source to be available.

Run from the repository root after creating `build/sdk_checks`:

```powershell
g++ -std=c++17 -O0 -Iinclude tests/demo_probes/zombie_input_reliability.cpp -o build/sdk_checks/zombie_input_reliability.exe -lopengl32 -lgdi32 -luser32 -lwinmm -lws2_32 -lwinhttp
./build/sdk_checks/zombie_input_reliability.exe
```

Probe log: `build/sdk_checks/zombie_input_reliability.log`. Demo source SHA-256 when tested: `fd2417795ce916ff49f3cb7caa457e9a62834b0b27c12151e959e6755d357da7`.

## Remaining control checks

On an interactive Windows desktop, rerun `test_engine_event_loop.exe` and `test_relative_mouse.exe` from `build/sdk_checks`, keeping their windows focused. Then run the zombie demo through repeated Alt-Tab, minimize/restore, P/click/Escape pause/resume, held movement/fire/aim keys, physical mouse motion, and window resizing. Confirm no stuck movement, lost capture, resume-click firing, or camera jumps. Rerun the full verifier after any further SDK fix.

To record physical input separately, build `tests/runtime/test_relative_mouse.cpp` and run it with `--physical` from a Windows console. Move the pointer well inside the window and press P when ready to capture. Follow the prompts for three cycles of physical mouse movement, holding W, switching away, and returning to recapture. Press Esc to cancel and release the cursor. This mode skips the automated checks that reposition the pointer or move the window. It requires native relative deltas and verifies that focus loss clears the held key, deltas, and capture. If Windows denies both SDK capture and a direct `ClipCursor` call with unchanged bounds, the test reports a desktop blocker.

Physical controls, the demo's complete pause/resume loop, and full gameplay remain unverified. Passing the automated checks does not establish commercial readiness. No gameplay or visual features were added.
