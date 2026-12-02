"""Exercise the project CLI against a freshly built Zenith executable."""

from contextlib import contextmanager
import io
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import time
import unittest


ROOT = Path(__file__).resolve().parents[1]
ZENITH = ROOT / ("zenith.exe" if os.name == "nt" else "zenith")
HELLO = 'import std.io;\nVoid main() { println("PROJECT_EXECUTED"); }\n'
PLATFORMS = {"windows", "linux", "mac", "android", "ios", "web"}
EVENT_GAME = 'import std.platform;\nVoid main() { emitPlatformEvent("level_completed", "1"); }\n'


class CliWorkflowTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="zenith CLI & ")
        self.addCleanup(directory.cleanup)
        self.workspace = Path(directory.name)

    def run_cli(self, *arguments, cwd=None, status=0, expected=""):
        result = subprocess.run(
            [str(ZENITH), *arguments], cwd=cwd or self.workspace,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
            errors="replace", timeout=180,
        )
        self.assertEqual(result.returncode, status, result.stdout)
        self.assertIn(expected, result.stdout)
        return result.stdout

    def test_help_and_diagnostics(self):
        self.run_cli("--help", expected="zenith devtools")
        for command in ("create", "run", "build", "dev", "watch", "test"):
            with self.subTest(command=command):
                self.run_cli(command, "--help", expected=command)
        self.run_cli("devtools", "--help", expected="Zenith developer tools")
        self.run_cli("devtools", "rig", "--help", expected="Inspect the hierarchy")
        self.run_cli("devtools", "doctor", expected="[found] Zenith SDK headers")
        self.run_cli("create", "typo", "--template=wrong", status=1, expected="Choose the game")
        self.run_cli("build", "-d", status=1, expected="requires a device")
        self.run_cli("run", "--device-type=wrong", status=1, expected="Unknown platform")
        self.run_cli("dev", "--target", "web", status=1, expected="No Zenith project entry point")
        self.run_cli("test", status=1, expected="No tests/gameplay_harness.cpp")
        self.run_cli("test", "--sdk", status=1, expected="from the SDK checkout")
        self.assertEqual(list(self.workspace.iterdir()), [])

    def test_create_platform_selection(self):
        self.run_cli("create", "selected", "--platforms=windows, web")
        project = self.workspace / "selected"
        self.assertEqual({name for name in PLATFORMS if (project / name).is_dir()},
                         {"windows", "web"})
        manifest = (project / "zenith.yaml").read_text(encoding="utf-8")
        self.assertIn("platforms: [windows, web]", manifest)
        self.assertFalse((project / "zenith.project").exists())
        self.assertFalse((project / "zenith.json").exists())
        for file in ("windows/build.bat", "windows/app.manifest", "windows/resources.rc",
                     "windows/assets/app.ico", "windows/compiler.rsp", "windows/src/integrations.cpp",
                     "web/build.bat", "web/build.sh", "web/head.html",
                     "web/public/manifest.webmanifest", "web/public/integrations.js",
                     "web/public/assets/icon.svg"):
            self.assertTrue((project / file).is_file(), file)

        self.run_cli("create", "portable", "--platforms", "all", "--template", "package")
        portable = self.workspace / "portable"
        self.assertTrue(all((portable / name / "README.md").is_file() for name in PLATFORMS))
        for file in ("linux/build.sh", "mac/CMakeLists.txt", "mac/Info.plist", "mac/Launch.cpp",
                     "mac/ZenithSources.cmake", "mac/build-bundle.sh", "ios/CMakeLists.txt",
                     "ios/AppInfo.plist", "ios/Launch.mm", "ios/ZenithSources.cmake",
                     "ios/build-simulator.sh"):
            self.assertTrue((portable / file).is_file(), file)
        self.run_cli("create", "invalid", "--platforms", "windows,wrong", status=1,
                     expected="Unknown project platform")
        self.run_cli("create", "invalid", "--platforms=web,", status=1,
                     expected="comma-separated list")
        self.run_cli("create", "invalid", "--platforms", status=1,
                     expected="requires a value")
        self.assertFalse((self.workspace / "invalid").exists())

    def test_yaml_dependency_updates_preserve_platforms(self):
        self.run_cli("create", "yaml-game", "--platforms", "web")
        project = self.workspace / "yaml-game"
        manifest = project / "zenith.yaml"
        original = manifest.read_text(encoding="utf-8")
        self.run_cli("add", "sample-package", cwd=project, expected="Updated the project manifest")
        self.assertIn("  sample-package:", manifest.read_text(encoding="utf-8"))
        self.run_cli("remove", "sample-package", cwd=project)
        self.assertEqual(manifest.read_text(encoding="utf-8"), original)

    @unittest.skipUnless(os.name == "nt", "Windows native toolchain required")
    def test_windows_project_resources_and_sdk_events(self):
        project = self.workspace / "native branding"
        self.run_cli("create", project.name, "--platforms", "windows")
        (project / "lib/main.zen").write_text(EVENT_GAME, encoding="utf-8")
        rc = project / "windows/resources.rc"
        rc.write_text(rc.read_text(encoding="utf-8").replace("Zenith Application", "Test Game"),
                      encoding="utf-8")
        (project / "windows/dlls").mkdir()
        (project / "windows/src/sdk.cpp").write_text(
            '#include <cstdio>\nextern "C" __declspec(dllexport) void record(const char* name, const char* payload) {\n'
            '    std::printf("%s:%s\\n", name, payload);\n}\n', encoding="utf-8")
        subprocess.run(["g++", "-shared", "windows/src/sdk.cpp", "-o", "windows/dlls/sdk.dll",
                        "-Wl,--out-implib,windows/sdk.a"], cwd=project, check=True, timeout=30)
        (project / "windows/compiler.rsp").write_text("windows/sdk.a\n", encoding="utf-8")
        (project / "windows/src/integrations.cpp").write_text(
            '#include "zenith/std/platform.hpp"\n'
            'extern "C" __declspec(dllimport) void record(const char*, const char*);\n'
            'void zenith::platform::onEvent(const char* name, const char* payload) noexcept {\n'
            '    record(name, payload);\n}\n', encoding="utf-8")
        self.run_cli("build", "lib/main.zen", "-d", "windows", "--output-dir", "build/custom output",
                     "--profile", "debug", cwd=project, expected="Built")
        output = project / "build/custom output"
        executable = output / "main.exe"
        self.assertTrue((output / "sdk.dll").is_file())
        pe = executable.read_bytes()
        self.assertIn(b".rsrc\0", pe)
        self.assertIn(b"requestedExecutionLevel", pe)
        self.assertIn("Test Game".encode("utf-16le"), pe)
        result = subprocess.run([str(executable)], cwd=project, capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(result.stdout.splitlines(), ["app:startup:", "level_completed:1", "app:shutdown:"])

    @unittest.skipUnless(shutil.which("node"), "Node.js is needed to run generated JavaScript")
    def test_web_project_head_assets_and_sdk_events(self):
        project = self.workspace / "web branding"
        self.run_cli("create", project.name, "--platforms", "web")
        (project / "lib/main.zen").write_text(EVENT_GAME, encoding="utf-8")
        with (project / "web/head.html").open("a", encoding="utf-8") as head:
            head.write('\n<meta name="theme-color" content="#123456">\n')
        with (project / "web/public/integrations.js").open("a", encoding="utf-8") as script:
            script.write("\nwindow.addEventListener('zenith:platform', event => events.push(event.detail));\n")
        (project / "assets/test.txt").write_text("shared asset", encoding="utf-8")
        self.run_cli("build", "lib/main.zen", "-d", "web", "--output-dir", "build/custom output",
                     cwd=project, expected="HTML output")
        output = project / "build/custom output"
        (project / "assets/test.txt").write_text("updated shared asset", encoding="utf-8")
        self.run_cli("build", "-d", "web", "--output-dir", "build/custom output", cwd=project)
        self.assertEqual((output / "assets/test.txt").read_text(encoding="utf-8"), "updated shared asset")
        manifest = json.loads((output / "platform/manifest.webmanifest").read_text(encoding="utf-8"))
        self.assertTrue((output / "platform" / manifest["icons"][0]["src"]).is_file())
        script = output / "check.mjs"
        script.write_text(r"""import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInThisContext } from 'node:vm';
const listeners = new Map();
globalThis.events = [];
globalThis.window = {
    addEventListener(name, callback) {
        const callbacks = listeners.get(name) ?? [];
        callbacks.push(callback);
        listeners.set(name, callbacks);
    },
    dispatchEvent(event) { for (const callback of listeners.get(event.type) ?? []) callback(event); },
};
globalThis.document = { addEventListener() {} };
globalThis.CustomEvent = class { constructor(type, {detail}) { this.type = type; this.detail = detail; } };
const html = readFileSync('index.html', 'utf8');
assert.match(html.split('</head>')[0], /name="theme-color"/);
for (const [, src, body] of html.matchAll(/<script(?: src="([^"]+)")?>([\s\S]*?)<\/script>/g)) {
    runInThisContext(src ? readFileSync(src, 'utf8') : body);
}
for (const callback of listeners.get('load')) await callback();
assert.deepEqual(events, [{name: 'app:startup', payload: ''}, {name: 'level_completed', payload: '1'}]);
""", encoding="utf-8")
        result = subprocess.run(["node", str(script)], cwd=output, capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_create_android_scaffold(self):
        self.run_cli("create", "9 Birds & Bees", "--platforms", "android",
                     expected="Added Android Gradle project")
        project = self.workspace / "9 Birds & Bees"
        android = project / "android"
        for path in ("settings.gradle", "build.gradle", "gradle.properties", "gradlew", "gradlew.bat",
                     "gradle/wrapper/gradle-wrapper.jar", "gradle/wrapper/gradle-wrapper.properties",
                     "app/build.gradle", "app/src/main/AndroidManifest.xml",
                     "app/src/main/cpp/CMakeLists.txt", "app/src/main/cpp/NativeActivity.cpp",
                     "app/src/main/res/values/strings.xml", "app/src/main/res/values/styles.xml",
                     "app/src/main/res/drawable/ic_launcher.xml"):
            self.assertTrue((android / path).is_file(), path)
        self.assertIn('applicationId "com.zenith.app.p_9_birds___bees"',
                      (android / "app/build.gradle").read_text(encoding="utf-8"))
        self.assertIn('"9 Birds &amp; Bees"',
                      (android / "app/src/main/res/values/strings.xml").read_text(encoding="utf-8"))
        self.assertFalse((project / "windows").exists())
        self.assertFalse((project / "include").exists())
        self.assertFalse((android / "local.properties").exists())

    def test_create_build_run_and_gameplay_harness(self):
        project = self.workspace / "sample project"
        self.run_cli("create", project.name, expected="zenith test")
        entry = project / "lib/main.zen"
        self.assertTrue(entry.is_file())
        self.assertFalse((project / "include").exists())
        self.assertTrue(all((project / name / "README.md").is_file() for name in PLATFORMS))
        entry.write_text(HELLO, encoding="utf-8")
        self.run_cli("create", ".", cwd=project, status=1, expected="already exists")
        self.assertEqual(entry.read_text(encoding="utf-8"), HELLO)

        build = self.run_cli("build", cwd=project, expected="Built")
        self.assertNotIn("PROJECT_EXECUTED", build)
        self.run_cli("run", cwd=project, expected="PROJECT_EXECUTED")
        self.run_cli("build", "--device-type=web", cwd=project, expected="HTML output")
        self.assertIn("PROJECT_EXECUTED", (project / "build/index.html").read_text(encoding="utf-8"))
        self.run_cli("build", "-d", "wasm", cwd=project, expected="WASM output ready")
        self.assertTrue((project / "build/main.wat").is_file())
        self.assertTrue((project / "build/main_wasm.html").is_file())
        self.run_cli("test", cwd=project, expected="snapshot_ok=1")

    def test_run_reports_source_locations_and_recovers(self):
        project = self.workspace / "run project"
        lib = project / "lib"
        lib.mkdir(parents=True)
        entry = lib / "main.zen"
        imported = lib / "game rules.zen"
        source = 'import "game rules.zen";\n' + HELLO
        valid_import = "Int score() { return 1; }\n"
        entry.write_text(source, encoding="utf-8")
        imported.write_text(valid_import, encoding="utf-8")
        self.run_cli("run", cwd=project, expected="PROJECT_EXECUTED")

        entry.write_text("\nVoid main( {\n", encoding="utf-8")
        failure = self.run_cli("run", cwd=project, status=1, expected="main.zen:2:12: Parser Error:")
        self.assertNotIn("PROJECT_EXECUTED", failure)
        entry.write_text(source, encoding="utf-8")
        imported.write_text("\n\nVoid broken( {\n", encoding="utf-8")
        failure = self.run_cli(
            "run", cwd=project, status=1, expected=f"{imported}:3:14: Parser Error:",
        )
        self.assertNotIn("PROJECT_EXECUTED", failure)

        imported.write_text(valid_import, encoding="utf-8")
        entry.write_text(source.replace("PROJECT_EXECUTED", "PROJECT_REPAIRED"), encoding="utf-8")
        self.run_cli("run", cwd=project, expected="PROJECT_REPAIRED")

    def test_lsp_resolves_starter_imports_and_recovers_from_errors(self):
        self.run_cli("create", "starter scene")
        project = self.workspace / "starter scene"
        entry = project / "lib/main.zen"
        source = entry.read_text(encoding="utf-8")
        uri = entry.as_uri()
        requests = []
        for version, text in enumerate((source, source.replace("scene.run()", "scene.missing()"),
                                        'import "scenes/missing.zen";', "Void main( {", source), 1):
            document = {"uri": uri, "version": version}
            if version == 1:
                method = "didOpen"
                params = {"textDocument": {**document, "languageId": "zenith", "text": text}}
            else:
                method = "didChange"
                params = {"textDocument": document, "contentChanges": [{"text": text}]}
            body = json.dumps({"jsonrpc": "2.0", "method": "textDocument/" + method, "params": params}).encode()
            requests.append(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)

        result = subprocess.run([str(ZENITH), "lsp"], cwd=project, input=b"".join(requests),
                                capture_output=True, timeout=30, check=True)
        output = io.BytesIO(result.stdout)
        diagnostics = []
        for _ in requests:
            length = output.readline().decode().removeprefix("Content-Length: ").strip()
            self.assertTrue(length.isdigit(), result.stdout)
            self.assertEqual(output.readline(), b"\r\n")
            params = json.loads(output.read(int(length)))["params"]
            self.assertEqual(params["uri"], uri)
            diagnostics.append(params["diagnostics"])
        self.assertEqual(output.read(), b"")
        first, bad_method, missing_import, bad_syntax, last = diagnostics
        self.assertEqual(first, [])
        self.assertIn("has no method named 'missing'", bad_method[0]["message"])
        self.assertEqual(bad_method[0]["range"]["start"]["line"], 4)
        self.assertIn("Could not open imported file", missing_import[0]["message"])
        self.assertEqual(len(bad_syntax), 1)
        self.assertEqual(last, [])

    def test_lsp_nullable_signature_and_diagnostics(self):
        uri = (self.workspace / "main.zen").as_uri()
        valid = "Int read(Int? value = null) { return value!!; }"
        invalid = "Int read(Int value) { return value!!; }"
        document = {"uri": uri, "languageId": "zenith", "version": 1, "text": valid}
        messages = [
            {"method": "textDocument/didOpen", "params": {"textDocument": document}},
            {"id": 1, "method": "textDocument/hover",
             "params": {"textDocument": {"uri": uri}, "position": {"line": 0, "character": 6}}},
            {"method": "textDocument/didChange",
             "params": {"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": invalid}]}},
        ]
        requests = []
        for message in messages:
            body = json.dumps({"jsonrpc": "2.0", **message}).encode()
            requests.append(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
        result = subprocess.run([str(ZENITH), "lsp"], cwd=self.workspace, input=b"".join(requests),
                                capture_output=True, timeout=30, check=True)
        stream = io.BytesIO(result.stdout)
        responses = []
        for _ in messages:
            length = int(stream.readline().decode().removeprefix("Content-Length: ").strip())
            self.assertEqual(stream.readline(), b"\r\n")
            responses.append(json.loads(stream.read(length)))
        valid_report, hover, invalid_report = responses
        self.assertEqual(valid_report["params"]["diagnostics"], [])
        self.assertIn("read(Int? value = ...)", hover["result"]["contents"]["value"])
        diagnostic = invalid_report["params"]["diagnostics"][0]
        self.assertIn("requires a nullable value", diagnostic["message"])
        self.assertEqual(diagnostic["range"]["start"]["character"], invalid.index("!!"))

    def test_standalone_and_package(self):
        source = self.workspace / "stand alone & sample.zen"
        source.write_text(HELLO, encoding="utf-8")
        self.run_cli("run", source.name, "--device", "desktop", expected="PROJECT_EXECUTED")
        source.write_text("Int main() { return 7; }\n", encoding="utf-8")
        self.run_cli("test", source.name, status=7, expected="Program exited with code 7")

        package = self.workspace / "package"
        self.run_cli("create", package.name, "--template", "package", expected="zenith test lib/main.zen")
        self.assertTrue((package / "lib/main.zen").is_file())

    def test_desktop_nullable_values_and_argument_rules(self):
        source = self.workspace / "nullable.zen"
        shutil.copyfile(ROOT / "tests/language_tests/nullable_values.zen", source)
        output = self.run_cli("run", source.name, expected="nullable results: 0,7,7")
        self.assertEqual(output.count("fallback called"), 3, output)
        for expected in ("asserted score: 0", "nullable list absent", "explicit null: 7"):
            self.assertIn(expected, output)

        formatted = self.run_cli("format", source.name, expected="Int requireValue(Int? value)")
        self.assertIn("return value!!;", formatted)
        self.assertIn("List<Int>? items = null;", formatted)
        source.write_text(formatted, encoding="utf-8")
        self.run_cli(str(source), "-o", "formatted.cpp")
        self.run_cli(str(source), "-target", "wasm", status=1, expected="requires the Desktop or Web target")

        for invalid, error in (
            ("Void f(Int? value) {} Void main() { f(); }", "expects 1 arguments, got 0"),
            ("Void f(Int value = null) {}", "Cannot assign type 'Null'"),
            ("Int f(Int value) { return value!!; }", "requires a nullable value"),
            ("Void main() { let value = null; }", "Cannot infer the type of null"),
        ):
            with self.subTest(invalid=invalid):
                source.write_text(invalid, encoding="utf-8")
                self.run_cli(str(source), status=1, expected=error)

        source.write_text("Int main() { Int? value = null; return value!!; }", encoding="utf-8")
        result = subprocess.run([str(ZENITH), "run", source.name], cwd=self.workspace,
                                capture_output=True, text=True, timeout=90)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("Null assertion failed: value is null", result.stderr)

    @unittest.skipUnless(shutil.which("node"), "Node.js is needed to run generated JavaScript")
    def test_web_nullable_assertions_and_fallbacks(self):
        source = self.workspace / "nullable.zen"
        source.write_text("""
Int requireValue(Int? value) { return value!!; }
Int read(Int? value = null) { return value ?? 7; }
Bool isAbsent(Int? value) { return value == null; }
Bool requireFlag(Bool? flag) { return flag!!; }
""", encoding="utf-8")
        self.run_cli(str(source), "-target", "web", "-o", "nullable.mjs")
        script = self.workspace / "check.mjs"
        script.write_text("""import assert from 'node:assert/strict';
import { requireValue, read, isAbsent, requireFlag } from './nullable.mjs';
assert.equal(read(), 7);
assert.equal(read(0), 0);
assert.equal(isAbsent(null), true);
assert.equal(isAbsent(0), false);
assert.equal(requireValue(0), 0);
assert.equal(requireFlag(false), false);
assert.throws(() => requireValue(null), /Null assertion failed/);
""", encoding="utf-8")
        result = subprocess.run(["node", str(script)], cwd=self.workspace,
                                capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_standard_input_import_is_typed(self):
        source = self.workspace / "axis.zen"
        target = source.with_suffix(".cpp")
        binding = 'Float readAxis() { return getAxis("a", "d"); }\n'
        source.write_text("import std.input;\nimport std.input;\n" + binding, encoding="utf-8")
        self.run_cli(str(source), "-o", str(target))
        self.assertEqual(target.read_text(encoding="utf-8").count("float getAxis("), 1)
        source.write_text(binding, encoding="utf-8")
        self.run_cli(str(source), "-o", str(target), status=1, expected="Type Mismatch")
        source.write_text("import std.input;\n" + binding.replace('"a"', "1"), encoding="utf-8")
        self.run_cli(str(source), "-o", str(target), status=1, expected="Call Argument Mismatch")

    @unittest.skipUnless(shutil.which("node"), "Node.js is needed to run generated JavaScript")
    def test_standard_input_web_exports(self):
        source = self.workspace / "axis.zen"
        source.write_text('import std.input;\nFloat readAxis() { return getAxis("a", "d"); }\n',
                          encoding="utf-8")
        self.run_cli(str(source), "-target", "web", "-o", "axis.mjs")
        script = self.workspace / "check.mjs"
        script.write_text("""import assert from 'node:assert/strict';
import { readAxis, isKeyPressed, wasKeyPressed, wasKeyReleased, getMouseX } from './axis.mjs';
assert.equal(readAxis(), 0);
globalThis.window = { _zenith_keys: {a: true}, _zenith_justPressed: {a: true} };
assert.equal(readAxis(), -1);
assert.equal(isKeyPressed('a'), true);
assert.equal(wasKeyPressed('a'), true);
window._zenith_keys.d = true;
assert.equal(readAxis(), 0);
window._zenith_keys.a = false;
window._zenith_justReleased = {a: true};
assert.equal(readAxis(), 1);
assert.equal(wasKeyReleased('a'), true);
window._zenith_mouseX = 12;
assert.equal(getMouseX(), 12);
""", encoding="utf-8")
        result = subprocess.run(["node", str(script)], cwd=self.workspace,
                                capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    @unittest.skipUnless(shutil.which("cargo") and shutil.which("dart"), "app template tools are unavailable")
    def test_app_template(self):
        self.run_cli("create", "sample_app", "--template=app", "--platforms", "windows,web",
                     expected="App source entrypoint")
        app = self.workspace / "sample_app"
        self.assertTrue((app / "lib/main.zen").is_file())
        self.assertTrue((app / "windows/build.bat").is_file())
        self.assertTrue((app / "web/build_wasm.sh").is_file())
        self.assertEqual({name for name in PLATFORMS if (app / name).is_dir()}, {"windows", "web"})
        self.assertFalse((app / "desktop").exists())
        self.run_cli("build", "-d", "web", cwd=app, expected="HTML output")
        if os.name == "nt":
            self.run_cli("build", cwd=app, expected="Built")
            executable = app / "build/sample_app.exe"
            result = subprocess.run([str(executable)], cwd=app, input="", text=True,
                                    capture_output=True, errors="replace", timeout=30)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("Rendered UI Layout Tree", result.stdout)

    @contextmanager
    def watching(self, *arguments):
        log = self.workspace / "watcher.log"
        options = {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP} if os.name == "nt" else {"start_new_session": True}
        interrupt = signal.CTRL_BREAK_EVENT if os.name == "nt" else signal.SIGINT
        with log.open("w", encoding="utf-8") as output:
            process = subprocess.Popen([str(ZENITH), *arguments], cwd=self.workspace,
                                       stdout=output, stderr=subprocess.STDOUT, **options)
            try:
                yield process, log
            finally:
                if process.poll() is None:
                    process.send_signal(interrupt)
                    try:
                        process.wait(timeout=20)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait(timeout=10)
        self.assertEqual(process.returncode, 0, log.read_text(encoding="utf-8", errors="replace"))
        self.assertIn("[Dev] Stopped.", log.read_text(encoding="utf-8", errors="replace"))

    def wait_for_text(self, path, expected, process):
        deadline = time.monotonic() + 120
        while process.poll() is None and time.monotonic() < deadline:
            if path.exists() and expected in path.read_text(encoding="utf-8", errors="replace"):
                return
            time.sleep(0.1)
        self.fail((self.workspace / "watcher.log").read_text(encoding="utf-8", errors="replace"))

    def test_dev_recovers_from_a_parse_error(self):
        entry = self.workspace / "main.zen"
        entry.write_text(HELLO, encoding="utf-8")
        with self.watching("dev") as (process, log):
            self.wait_for_text(log, "PROJECT_EXECUTED", process)
            entry.write_text("Void main( {\n", encoding="utf-8")
            self.wait_for_text(log, "Parser Error:", process)
            entry.write_text(HELLO.replace("PROJECT_EXECUTED", "REBUILT_EXECUTED"), encoding="utf-8")
            self.wait_for_text(log, "REBUILT_EXECUTED", process)
        self.assertFalse((self.workspace / "build/zenith-dev" / str(process.pid)).exists())

    def test_watch_notices_edits_within_one_second(self):
        entry = self.workspace / "standalone.zen"
        target = entry.with_suffix(".html")
        first_time = int(time.time()) * 1_000_000_000 + 100_000_000
        second_time = first_time + 1_000_000
        entry.write_text(HELLO.replace("PROJECT_EXECUTED", "FIRST"), encoding="utf-8")
        os.utime(entry, ns=(first_time, first_time))

        with self.watching("watch", entry.name, "-target", "web") as (process, _):
            self.wait_for_text(target, "FIRST", process)
            entry.write_text(HELLO.replace("PROJECT_EXECUTED", "AFTER"), encoding="utf-8")
            os.utime(entry, ns=(second_time, second_time))
            self.wait_for_text(target, "AFTER", process)


if __name__ == "__main__":
    unittest.main(verbosity=2)
