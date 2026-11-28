"""Verify the Windows SDK without running game demos. Use --native for window/GPU checks."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / "build" / "sdk_checks"
WORK = BUILD / "fixtures"
SOURCES = ["src/cli/main.cpp", "src/compiler/frontend/lexer.cpp", "src/compiler/frontend/parser.cpp",
           "src/compiler/frontend/semantic.cpp", "src/compiler/frontend/formatter.cpp", "src/tooling/lsp/lsp.cpp",
           "src/compiler/backend/codegen.cpp", "src/compiler/backend/cpp_expressions.cpp", "src/compiler/backend/cpp_classes.cpp", "src/compiler/backend/js_codegen.cpp", "src/compiler/backend/wasm_codegen.cpp"]
HEADLESS = ["async_safety", "async_tasks", "texture_decode", "scene_timing", "engine_input", "profiler", "state_lifecycle", "world_dense_storage",
            "asset_pipeline", "scene_streaming_layers", "mesh_import", "character_controller_3d",
            "locomotion_3d", "animation_3d", "character_controller_lab", "follow_camera_3d", "tilemap_debug_tools", "gameplay_harness",
            "zen_scene_input", "zen_async_tasks", "zen_async_file", "zen_async_mesh", "zen_async_future"]
NATIVE = ["window_input_lifecycle", "engine_event_loop", "relative_mouse", "rig_inspector", "zen_scene_render_3d", "zen_async_texture"]


def source_fingerprint():
    files = {ROOT / "scripts/verify_sdk.py", ROOT / "tools/rig_inspector.cpp"}
    for directory in ["src", "include", "package", "examples/assets"]:
        files.update(path for path in (ROOT / directory).rglob("*") if path.is_file())
    files.update((ROOT / "examples/game_sdk").glob("*.zen"))
    files.update((ROOT / "tests/runtime").glob("*.cpp"))
    files.update((ROOT / "tests/language_tests").glob("*.zen"))
    digest = hashlib.sha256()
    for path in sorted(files):
        digest.update(path.relative_to(ROOT).as_posix().encode("utf-8") + b"\0")
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    return digest.hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native", action="store_true", help="also open native windows; focus each input-check window")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("This verification target currently supports Windows only")
    compiler = os.environ.get("CXX") or shutil.which("g++")
    if not compiler:
        candidate = Path.home() / "scoop/apps/gcc/current/bin/g++.exe"
        if candidate.is_file():
            compiler = str(candidate)
    if not compiler:
        parser.error("Install GCC with C++17 support or set CXX to g++.exe")
    resolved_compiler = shutil.which(compiler)
    if not resolved_compiler:
        parser.error("CXX must name an available compiler executable")
    env = os.environ.copy()
    env["PATH"] = str(Path(resolved_compiler).parent) + os.pathsep + env.get("PATH", "")
    BUILD.mkdir(parents=True, exist_ok=True)
    WORK.mkdir(parents=True, exist_ok=True)
    shutil.copytree(ROOT / "examples/assets", WORK / "examples/assets", dirs_exist_ok=True)
    results = []
    initial_source = source_fingerprint()
    flags = ["-std=c++17", "-O0", "-fmax-errors=5", "-Iinclude"]
    libs = ["-lws2_32", "-lwinhttp", "-lopengl32", "-lgdi32", "-luser32", "-lwinmm", "-lcomctl32"]

    def run(name, command, expected_error=None, expected_text=None, timeout=180, cwd=ROOT, focus_required=False):
        print(f"CHECK {name}", flush=True)
        start = time.monotonic()
        returncode = None
        blocked = False
        try:
            process = subprocess.run([str(part) for part in command], cwd=cwd, env=env,
                                     stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                     text=True, errors="replace", timeout=timeout)
            output = process.stdout
            returncode = process.returncode
            blocked = focus_required and returncode == 2
            passed = (process.returncode != 0 and expected_error in output) if expected_error else process.returncode == 0
            if expected_text:
                passed = passed and expected_text in output
        except (subprocess.TimeoutExpired, OSError) as error:
            output = str(error)
            passed = False
        log = BUILD / f"{name}.log"
        log.write_text(output, encoding="utf-8")
        status = "passed" if passed else "blocked" if blocked else "failed"
        results.append({"name": name, "passed": passed, "status": status, "returncode": returncode,
                        "seconds": round(time.monotonic()-start, 2), "log": str(log)})
        print(f"{status.upper()} {name}" + ("" if passed else f" - {log}"), flush=True)
        return passed

    def verify():
        zenith = BUILD / "zenith.exe"
        if not run("compiler", [resolved_compiler, *flags, *SOURCES, "-o", zenith, *libs, "-lpthread"], timeout=300):
            return
        for entry in ["interactive_scene_3d", "character_controller_lab", "textured_scene_3d", "async_scene_tasks", "async_file_loading", "async_mesh_loading", "async_texture_loading", "async_future_completion"]:
            if not run(f"generate_{entry}", [zenith, f"examples/game_sdk/{entry}.zen", "-target", "cpp", "-o", f"build/{entry}.cpp"]):
                return
        for name in HEADLESS + (NATIVE if args.native else []):
            target = BUILD / f"test_{name}.exe"
            if run(f"build_{name}", [resolved_compiler, *flags, f"tests/runtime/test_{name}.cpp", "-o", target, *libs]):
                run(name, [target], timeout=60, cwd=WORK, focus_required=name in {"engine_event_loop", "relative_mouse"})
                if name == "engine_event_loop":
                    run("engine_lifecycle", [target, "--reopen"], timeout=60, cwd=WORK)
                if name == "relative_mouse":
                    run("relative_mouse_dpi_aware", [target, "--dpi-aware"], timeout=60, cwd=WORK, focus_required=True)
        for name, marker in [("async", "SUCCESS"), ("concurrency", "Concurrency check passed!"),
                             ("async_shutdown", "ASYNC_CHILD_DRAINED")]:
            source = BUILD / f"test_{name}.cpp"
            target = BUILD / f"test_{name}.exe"
            if run(f"generate_{name}", [zenith, f"tests/language_tests/test_{name}.zen", "-target", "cpp", "-o", source]):
                if run(f"build_{name}", [resolved_compiler, *flags, source, "-o", target, *libs]):
                    run(name, [target], expected_text=marker, timeout=30, cwd=WORK)
        run("reject_non_future_await", [zenith, "tests/language_tests/test_await_non_future_compile_error.zen",
                                      "-target", "cpp", "-o", BUILD / "invalid_await.cpp"],
            expected_error="await requires a Future")
        run("reject_invalid_task_worker", [zenith, "tests/language_tests/test_scene_task_worker_compile_error.zen",
                                         "-target", "cpp", "-o", BUILD / "invalid_task_worker.cpp"],
            expected_error="Call Argument Mismatch")
        for name in ["async_method", "async_scene_method"]:
            run(f"reject_{name}", [zenith, f"tests/language_tests/test_{name}_compile_error.zen",
                                  "-target", "cpp", "-o", BUILD / f"invalid_{name}.cpp"],
                expected_error="Async instance methods are not supported")
        run("reject_invalid_scene_future", [zenith, "tests/language_tests/test_scene_future_compile_error.zen",
                                           "-target", "cpp", "-o", BUILD / "invalid_scene_future.cpp"],
            expected_error="Call Argument Mismatch")

    try:
        verify()
    except KeyboardInterrupt:
        results.append({"name": "interrupted", "passed": False})
    source_changed = initial_source != source_fingerprint()
    report = {"platform": sys.platform, "native_requested": args.native,
              "source_sha256": initial_source, "source_changed_during_run": source_changed,
              "skipped": [] if args.native else NATIVE,
              "checks": results, "passed": bool(results) and not source_changed and all(item["passed"] for item in results)}
    (BUILD / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(f"{sum(item['passed'] for item in results)}/{len(results)} checks passed; report: {BUILD / 'report.json'}")
    if source_changed:
        print("SDK inputs changed during verification; run verification again.")
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
