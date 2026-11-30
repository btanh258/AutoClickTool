import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import threading
import unittest
import zipfile
from types import SimpleNamespace
from unittest.mock import Mock, patch

APP = runpy.run_path(str(Path(__file__).with_name("AutoClickTool.pyw")))
MacroTool = APP["MacroTool"]
KEYBOARD = APP["keyboard"]
MOUSE = APP["mouse"]


class PlaybackTests(unittest.TestCase):
    def test_plus_and_legacy_combo(self):
        for saved, expected in [("+", "+"), ("ctrl+c", "c"), ("Key.enter", KEYBOARD.Key.enter)]:
            self.assertEqual(MacroTool._parse_key(None, saved), expected)

    def test_record_and_play_are_exclusive(self):
        app = SimpleNamespace(is_recording=True, is_playing=False, _quitting=False)
        MacroTool.start_playing(app)
        app.is_playing, app.is_recording = True, False
        MacroTool.start_recording(app)
        MacroTool.load_quick(app, None)

    def test_f11_releases_only_held_inputs_before_returning_to_idle(self):
        app = SimpleNamespace(events=[
            ("key_press", "a", 0), ("key_release", "a", 0),
            ("key_press", "Key.ctrl_l", 0), ("mouse_down", (1, 2, "Button.left"), 0),
            ("mouse_up", (1, 2, "Button.left"), 5), ("key_release", "Key.ctrl_l", 5),
        ], _stop_event=threading.Event(), update_status=Mock(), after=Mock(),
            is_playing=True, _finish_playing=Mock(), _move_mouse_to=Mock())
        app._parse_key = MacroTool._parse_key.__get__(app)
        app._play_one = MacroTool._play_one.__get__(app)
        with patch.object(KEYBOARD, "Listener") as listener, patch.object(
                KEYBOARD, "Controller") as keys, patch.object(MOUSE, "Controller") as mouse:
            def interrupt(_):
                listener.call_args.kwargs["on_press"](KEYBOARD.Key.f11)
                return False
            app._sleep_interruptible = interrupt
            MacroTool.play_macro(app, 1, 0, 1, 0)
            self.assertEqual([c.args[0] for c in keys.return_value.release.call_args_list],
                             ["a", KEYBOARD.Key.ctrl_l])
            mouse.return_value.release.assert_called_once_with(MOUSE.Button.left)
            self.assertTrue(app.is_playing)
            app.after.assert_called_once_with(0, app._finish_playing)

    def test_negative_monitor_coordinates(self):
        move = APP["_send_input_move_to"]
        send = Mock(return_value=True)
        with patch.dict(move.__globals__, _VIRTUAL_SCREEN=(-1920, 0, 3840, 1080), _send_input=send):
            self.assertTrue(move(-960, 540))
        send.assert_called_once_with(16388, 32798, 0xC001)


class UpdateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # Exercise the real Windows helper with a tiny GUI executable that can
        # acknowledge startup or exit early. It never sends desktop input.
        cls.build = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.build.cleanup)
        root = Path(cls.build.name)
        source = root / "Startup.cs"
        source.write_text('''
using System;
using System.IO;
class Startup {
    static void Main() {
        string work = Environment.GetEnvironmentVariable("AUTOCLICKTOOL_UPDATE_WORK");
        if (work != null && !File.Exists(Path.Combine(Environment.CurrentDirectory, "fail-start")))
            File.WriteAllText(Path.Combine(work, "ready"), "");
    }
}
''')
        cls.fixture = root / "Startup.exe"
        compiler = Path(os.environ["SystemRoot"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
        subprocess.run([compiler, "/nologo", "/target:winexe", "/out:" + str(cls.fixture), source],
                       check=True)

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.target = self.root / "Ứng dụng có khoảng trắng"
        self.target.mkdir()
        self.runtime = self.target / "_internal"
        self.runtime.mkdir()
        self.exe = self.target / "AutoClickTool.exe"
        self.exe.write_bytes(self.fixture.read_bytes())
        self.config = self.target / "AutoClickTool_config.json"
        self.macro = self.runtime / "macro.json"
        self.macro.write_text("[]")
        self.config.write_text(str(self.macro), encoding="utf-8")
        self.library = self.runtime / "lib.txt"
        self.library.write_text("old")
        self.unrelated = self.target.with_suffix(".old") / "personal.txt"
        self.unrelated.parent.mkdir()
        self.unrelated.write_text("keep")
        self.archive = self.root / "release.zip"
        with zipfile.ZipFile(self.archive, "w") as z:
            z.write(self.fixture, "AutoClickTool/AutoClickTool.exe")
            z.writestr("AutoClickTool/_internal/lib.txt", "new")
            z.writestr("AutoClickTool/_internal/new.txt", "added")

    def update(self, install=None, package=None, kind="zip"):
        prepare = APP["prepare_update"]
        with patch.dict(prepare.__globals__, CONFIG_FILE=str(self.config),
                        _get_install_dir=lambda: install), patch.object(subprocess, "Popen") as launch:
            self.assertTrue(prepare(package or self.archive, kind, self.exe))
        cmd = list(launch.call_args.args[0])
        cmd[-1] = "2147483647"  # An absent PID simulates the old app having exited.
        return subprocess.run(cmd, cwd=self.root, timeout=90, capture_output=True)

    def assert_user_files(self):
        self.assertEqual(Path(self.config.read_text(encoding="utf-8")).read_text(), "[]")
        self.assertEqual(self.unrelated.read_text(), "keep")

    def test_upgrade_keeps_user_files_and_confirms_startup(self):
        result = self.update()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.library.read_text(), "new")
        self.assertFalse(list(self.target.glob(".autoclick-update-*")))
        self.assert_user_files()

    def test_startup_failure_rolls_back_replaced_and_added_files(self):
        (self.target / "fail-start").touch()
        result = self.update()
        self.assertEqual(result.returncode, 1)
        self.assertEqual(self.library.read_text(), "old")
        self.assertFalse((self.runtime / "new.txt").exists())
        log, = self.target.glob(".autoclick-update-*/update-error.txt")
        self.assertIn("startup", log.read_text())
        self.assert_user_files()

    def test_copy_failure_restores_previous_files(self):
        (self.runtime / "new.txt").mkdir()
        self.assertEqual(self.update().returncode, 1)
        self.assertEqual(self.library.read_text(), "old")
        self.assertTrue((self.runtime / "new.txt").is_dir())
        self.assert_user_files()

    def test_onefile_migration_preserves_slot_paths(self):
        portable = self.root / "Downloads"
        portable.mkdir()
        self.exe = self.exe.rename(portable / self.exe.name)
        self.config = self.config.rename(portable / self.config.name)
        # LOCALAPPDATA may use a DOS short name or another noncanonical path.
        # Exercise equivalent spellings even on volumes without short names.
        install = self.root / "Downloads" / ".." / "LocalAppData" / "AutoClickTool"
        self.assertEqual(self.update(install=install).returncode, 0)
        self.assertTrue(self.exe.exists())
        self.assertTrue((install / self.exe.name).exists())
        self.assertEqual(Path((install / self.config.name).read_text(encoding="utf-8")), self.macro)
        self.assert_user_files()

    def test_exe_only_release_replaces_just_executable(self):
        with self.exe.open("ab") as stream:
            stream.write(b"old version")
        self.assertEqual(self.update(package=self.fixture, kind="exe").returncode, 0)
        self.assertEqual(self.exe.read_bytes(), self.fixture.read_bytes())
        self.assertEqual(self.library.read_text(), "old")
        self.assert_user_files()

    def test_bad_archive_leaves_installation_alone(self):
        self.archive.write_bytes(b"incomplete")
        with patch.object(subprocess, "Popen") as launch:
            self.assertFalse(APP["prepare_update"](self.archive, "zip", self.exe))
        launch.assert_not_called()
        self.assertFalse(list(self.target.glob(".autoclick-update-*")))
        self.assert_user_files()
