"""Valida instalação reversível, privacidade e escrita concorrente dos hooks."""
import concurrent.futures
import copy
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("codex_hooks", Path(__file__).with_name("codex-hooks.py"))
hooks = importlib.util.module_from_spec(spec)
spec.loader.exec_module(hooks)


class HooksTest(unittest.TestCase):
    def test_idempotent_preserves_other_handlers(self):
        original = {"description": "personal", "hooks": {"Stop": [{"matcher": "x", "hooks": [
            {"type": "command", "command": "echo other"}]}]}}
        settings = copy.deepcopy(original)
        hooks.install(settings)
        once = copy.deepcopy(settings)
        hooks.strip(settings)
        hooks.install(settings)
        self.assertEqual(settings, once)
        hooks.strip(settings)
        self.assertEqual(settings, original)

    def test_installer_writes_backup_and_removes_only_its_hooks(self):
        with tempfile.TemporaryDirectory() as directory:
            settings = Path(directory) / "hooks.json"
            original = {"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "echo keep"}]}]}}
            settings.write_text(json.dumps(original))
            command = [sys.executable, str(Path(__file__).with_name("codex-hooks.py")), "--settings", str(settings)]
            subprocess.run(command, check=True, capture_output=True)
            self.assertEqual(json.loads(settings.with_name("hooks.json.bak-ilha").read_text()), original)
            once = settings.read_text()
            subprocess.run(command, check=True, capture_output=True)
            self.assertEqual(settings.read_text(), once)
            subprocess.run(command + ["--remove"], check=True, capture_output=True)
            self.assertEqual(json.loads(settings.read_text()), original)

    def test_concurrent_events_do_not_store_conversation(self):
        with tempfile.TemporaryDirectory() as directory:
            cache = Path(directory)
            raw = {"session_id": "safe-id", "hook_event_name": "PreToolUse", "tool_name": "Bash",
                   "prompt": "secret", "tool_input": {"command": "secret"}, "tool_response": "secret"}
            with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
                list(pool.map(lambda _: hooks.emit(raw, cache), range(40)))
            lines = (cache / "safe-id.jsonl").read_text().splitlines()
            self.assertEqual(len(lines), 40)
            for line in lines:
                self.assertNotIn("secret", line)
                self.assertEqual(json.loads(line)["payload"]["tool_name"], "Bash")
            self.assertEqual((cache / "safe-id.jsonl").stat().st_mode & 0o777, 0o600)
            with self.assertRaises(ValueError):
                hooks.emit({**raw, "session_id": "../../escape"}, cache)


if __name__ == "__main__":
    unittest.main()
