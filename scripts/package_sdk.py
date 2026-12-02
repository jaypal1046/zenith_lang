"""Package a Windows source SDK and smoke-test it outside the checkout."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

from verify_sdk import ROOT, SOURCES

BUILD = ROOT / "build/sdk_package"
LIBS = ["-lws2_32", "-lwinhttp", "-lopengl32", "-lgdi32", "-luser32", "-lwinmm", "-lcomctl32", "-lpthread"]


def payload():
    files = {name: (ROOT / name).read_bytes() for name in [*SOURCES, "src/compiler/backend/cpp_identifier.h", "src/ui/win32_window.cpp", "tools/rig_inspector.cpp",
                                                        "tools/blender/export_character.py",
                                                        "tools/studio/Cargo.toml", "tools/studio/Cargo.lock",
                                                        "tools/studio/src/main.rs", "LICENSE"]}
    files.update({path.relative_to(ROOT).as_posix(): path.read_bytes()
                  for folder in ("include", "engine/include", "templates")
                  for path in (ROOT / folder).rglob("*") if path.is_file()})
    for name, source in {
        "async_scene_tasks": "examples/game_sdk/async_scene_tasks.zen",
        "async_shutdown": "tests/language_tests/test_async_shutdown.zen",
        "async_future_completion": "examples/game_sdk/async_future_completion.zen",
    }.items():
        files[f"examples/{name}.zen"] = (ROOT / source).read_bytes()
    command = " ".join(["-std=c++17", "-O0", *SOURCES, "-Iinclude", "-o", "zenith.exe", *LIBS])
    files["BUILD_SDK.bat"] = (
        '@echo off\r\nsetlocal\r\ncd /d "%~dp0"\r\n'
        'if not defined CXX set "CXX=g++"\r\n'
        f'"%CXX%" {command}\r\nexit /b %errorlevel%\r\n'
    ).encode()
    files["README.txt"] = (
        "Zenith Windows source SDK snapshot\n\n"
        "Prerequisites: Windows, MinGW GCC 10+ with C++17 support. Add its bin folder to PATH.\n"
        "Run BUILD_SDK.bat to build zenith.exe. Set CXX to a compiler executable path if needed.\n"
        "Generate a sample:\n"
        "  zenith.exe examples/async_scene_tasks.zen -target cpp -o example.cpp\n"
        "Build it:\n"
        "  g++ -std=c++17 -Iinclude example.cpp -o example.exe " + " ".join(LIBS) + "\n"
        "Run example.exe; it opens a native scene and exits after an async callback.\n\n"
        "SDK_MANIFEST.json records every source file hash and the snapshot identity.\n"
        "The platform project templates are included. The Android template includes the Gradle Wrapper.\n"
        "Compiler binaries, toolchain libraries and game assets are external to this source snapshot.\n"
        "The toolchain and Windows system libraries are external prerequisites.\n"
        "This source snapshot does not certify commercial readiness or fresh-machine compatibility.\n"
    ).encode()
    return files


def snapshot(files):
    hashes = {name: hashlib.sha256(data).hexdigest() for name, data in sorted(files.items())}
    identity = hashlib.sha256(json.dumps(hashes, sort_keys=True).encode()).hexdigest()
    return identity, hashes


def main():
    if os.name != "nt":
        raise SystemExit("This package check currently supports Windows only")
    compiler = shutil.which(os.environ.get("CXX") or "g++")
    if not compiler:
        raise SystemExit("Install GCC or set CXX to its executable path")
    files = payload()
    identity, hashes = snapshot(files)
    manifest = {"format_version": 1, "snapshot_sha256": identity, "platform": "windows",
                "package_kind": "source", "license": "MIT; see LICENSE",
                "external_dependencies": ["MinGW GCC 10+ / C++17", "Windows system libraries"], "files": hashes}
    files["SDK_MANIFEST.json"] = json.dumps(manifest, indent=2).encode()
    BUILD.mkdir(parents=True, exist_ok=True)
    archive = BUILD / f"zenith-sdk-windows-source-{identity[:12]}.zip"
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as package:
        for name, data in sorted(files.items()):
            info = zipfile.ZipInfo(name, date_time=(2000, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o100644 << 16
            package.writestr(info, data)

    windows = Path(os.environ["SystemRoot"])
    env = {key: os.environ[key] for key in ["SystemRoot", "SystemDrive", "ComSpec", "TEMP", "TMP"] if key in os.environ}
    env.update(CXX=compiler, PATH=os.pathsep.join([str(Path(compiler).parent), str(windows / "System32"), str(windows)]))
    checks = []

    def run(name, command, cwd, marker=None):
        print(f"CHECK {name}", flush=True)
        result = subprocess.run([str(part) for part in command], cwd=cwd, env=env,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace", timeout=300)
        log = BUILD / f"{name}.log"
        log.write_text(result.stdout, encoding="utf-8")
        passed = result.returncode == 0 and (marker is None or marker in result.stdout)
        checks.append({"name": name, "passed": passed, "returncode": result.returncode, "log": str(log)})
        if not passed:
            raise RuntimeError(f"{name} failed; see {log}")
        print(f"PASS {name}", flush=True)

    error = None
    try:
        with tempfile.TemporaryDirectory(prefix="zenith sdk check ") as temporary:
            sdk = Path(temporary) / "SDK Source"
            client = Path(temporary) / "External Client"
            client.mkdir()
            with zipfile.ZipFile(archive) as package:
                package.extractall(sdk)
            actual = {path.relative_to(sdk).as_posix(): hashlib.sha256(path.read_bytes()).hexdigest()
                      for path in sdk.rglob("*") if path.is_file() and path.name != "SDK_MANIFEST.json"}
            if actual != hashes:
                raise RuntimeError("Extracted SDK file hashes differ from the manifest")
            checks.append({"name": "archive_integrity", "passed": True})
            run("build_packaged_compiler", [env.get("ComSpec", str(windows / "System32/cmd.exe")), "/d", "/c", "BUILD_SDK.bat"], sdk)
            for name, marker in [("async_shutdown", "ASYNC_CHILD_DRAINED"), ("async_scene_tasks", "SDK task complete"),
                                 ("async_future_completion", "SDK future complete")]:
                generated = client / f"{name}.cpp"
                executable = client / f"{name}.exe"
                run(f"generate_{name}", [sdk / "zenith.exe", sdk / f"examples/{name}.zen", "-target", "cpp", "-o", generated], client)
                run(f"build_{name}", [compiler, "-std=c++17", "-O0", "-I", sdk / "include", generated, "-o", executable, *LIBS], client)
                run(f"run_{name}", [executable], client, marker)
    except (OSError, subprocess.SubprocessError, RuntimeError) as failure:
        error = str(failure)
    source_changed = snapshot(payload())[0] != identity
    report = {"archive": str(archive), "snapshot_sha256": identity, "compiler": compiler,
              "validation": "isolated temporary-folder build with restricted environment; not a fresh machine",
              "source_changed_during_run": source_changed, "checks": checks, "error": error,
              "passed": error is None and not source_changed and all(check["passed"] for check in checks)}
    (BUILD / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(f"{'PASS' if report['passed'] else 'FAIL'}: {archive}")
    if error:
        print(error)
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
