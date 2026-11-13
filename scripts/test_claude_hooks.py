"""Valida identificação do Desktop sem alterar configurações pessoais."""
import copy
import json
import os
from pathlib import Path
import runpy
import shlex
import subprocess
import tempfile
import unittest

hooks = runpy.run_path(str(Path(__file__).with_name("claude-hooks.py")))


class ClaudeHooksTest(unittest.TestCase):
    def test_installer_preserves_other_hooks_and_is_idempotent(self):
        original = {"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "echo other"}]}]}}
        settings = copy.deepcopy(original)
        hooks["install"](settings)
        once = copy.deepcopy(settings)
        hooks["strip"](settings)
        hooks["install"](settings)
        self.assertEqual(settings, once)
        hooks["strip"](settings)
        self.assertEqual(settings, original)

    def test_desktop_marker_is_removed_when_same_session_resumes_in_cli(self):
        with tempfile.TemporaryDirectory() as directory:
            cache = Path(directory)
            command = hooks["SOURCE"].replace(hooks["MARKS"], shlex.quote(directory))
            for entrypoint, desktop in [("claude-desktop", True), ("cli", False), ("local-agent", True), ("sdk-cli", False)]:
                result = subprocess.run(command, shell=True, input=json.dumps({"session_id": "same-session"}),
                    text=True, capture_output=True, env={**os.environ, "CLAUDE_CODE_ENTRYPOINT": entrypoint})
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual((cache / "same-session.desktop").exists(), desktop)

    def test_markers_are_synchronous_and_lifecycle_clears_them(self):
        settings = {}
        hooks["install"](settings)
        self.assertTrue(all(not h.get("async", False)
            for entries in settings["hooks"].values()
            for entry in entries for h in entry["hooks"]))
        with tempfile.TemporaryDirectory() as directory:
            payload = json.dumps({"session_id": "ordered-session"})
            for event in ["PermissionRequest", "Stop", "PreCompact", "UserPromptSubmit"]:
                for name, command, _ in hooks["HOOKS"]:
                    if name == event:
                        result = subprocess.run(command.replace(hooks["MARKS"], shlex.quote(directory)),
                            shell=True, input=payload, text=True, capture_output=True)
                        self.assertEqual(result.returncode, 0, result.stderr)
                if event == "PermissionRequest":
                    self.assertTrue((Path(directory) / "ordered-session.waiting").exists())
                elif event == "Stop":
                    self.assertFalse((Path(directory) / "ordered-session.waiting").exists())
                elif event == "PreCompact":
                    self.assertTrue((Path(directory) / "ordered-session.compacting").exists())
                else:
                    self.assertFalse((Path(directory) / "ordered-session.compacting").exists())

    def test_installer_preserves_configuration_and_backup(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = Path(directory) / "settings.json"
            original = {"model": "personal", "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "echo keep"}]}]}}
            settings.write_text(json.dumps(original))
            command = [os.sys.executable, str(Path(__file__).with_name("claude-hooks.py")), "--settings", str(settings)]
            subprocess.run(command, check=True, capture_output=True)
            self.assertEqual(json.loads(settings.with_name("settings.json.bak-ilha").read_text()), original)
            installed = settings.read_text()
            subprocess.run(command, check=True, capture_output=True)
            self.assertEqual(settings.read_text(), installed)
            subprocess.run(command + ["--remove"], check=True, capture_output=True)
            self.assertEqual(json.loads(settings.read_text()), original)
            self.assertEqual(list(Path(directory).glob(".ilha-hooks-*")), [])


if __name__ == "__main__":
    unittest.main()
