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


if __name__ == "__main__":
    unittest.main()
