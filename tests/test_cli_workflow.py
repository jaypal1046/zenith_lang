"""Exercise the project CLI against a freshly built Zenith executable."""

from contextlib import contextmanager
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

    def test_create_build_run_and_gameplay_harness(self):
        project = self.workspace / "sample project"
        self.run_cli("create", project.name, expected="zenith test")
        entry = project / "lib/main.zen"
        self.assertTrue(entry.is_file())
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

    def test_standalone_and_package(self):
        source = self.workspace / "stand alone & sample.zen"
        source.write_text(HELLO, encoding="utf-8")
        self.run_cli("run", source.name, "--device", "desktop", expected="PROJECT_EXECUTED")
        source.write_text("Int main() { return 7; }\n", encoding="utf-8")
        self.run_cli("test", source.name, status=7, expected="Program exited with code 7")

        package = self.workspace / "package"
        self.run_cli("create", package.name, "--template", "package", expected="zenith test lib/main.zen")
        self.assertTrue((package / "lib/main.zen").is_file())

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
        self.run_cli("create", "sample_app", "--template=app", expected="App source entrypoint")
        app = self.workspace / "sample_app"
        self.assertTrue((app / "lib/main.zen").is_file())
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
