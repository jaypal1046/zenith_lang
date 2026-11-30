# Windows

Run `windows\build.bat` to build into `build\windows`, or use `zenith run -d windows` from the project root. The build uses MinGW `g++` and `windres`.

| File | Customize |
| --- | --- |
| `assets/app.ico` | Explorer and window icon. Keep resource ID `1` when editing `resources.rc`. |
| `resources.rc` | Product name, company, version, and additional Windows resources. |
| `app.manifest` | Windows application settings such as execution level. |
| `src/integrations.cpp` | SDK initialization, game event handlers, and shutdown. |
| `compiler.rsp` | MinGW compiler and linker arguments. Paths are relative to the project root. |

Add headers under `windows/include/`. Add a compatible library or extra C++ source to
`compiler.rsp`, for example `"windows/lib/vendor.a"` or `"windows/src/vendor_adapter.cpp"`.
Put runtime DLLs in `windows/dlls/` so the build copies them beside the executable.

In Zenith, use `import std.platform;` and call `emitPlatformEvent("level_completed", "1");`.
The `onEvent` function receives that event and payload. It also receives `app:startup` before
the entry point runs and `app:shutdown` on normal exit. Handle any vendor exceptions inside
the callback. The starter handler has no external dependencies.
