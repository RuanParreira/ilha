#!/usr/bin/env python3
"""Instala hooks do Codex para a ilha, preservando os hooks existentes.

    scripts/codex-hooks.py                 # instala/atualiza; depois /hooks
    scripts/codex-hooks.py --remove        # remove somente os hooks da ilha
    scripts/codex-hooks.py --settings FILE # configuração alternativa

Os hooks gravam só evento, sessão, pasta e família da ferramenta. Nunca
persistem prompts, comandos, resultados, credenciais ou texto das conversas.
"""

import argparse
import datetime
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import sys
import tempfile

MARKER = "ilha-codex-events-v1"
EVENTS = (
    "SessionStart", "SessionEnd", "UserPromptSubmit", "PreToolUse",
    "PermissionRequest", "PostToolUse", "PreCompact", "PostCompact",
    "Interrupt", "Stop",
)


def strip(settings):
    hooks = settings.get("hooks", {})
    for event in list(hooks):
        kept = []
        for entry in hooks[event]:
            handlers = entry.get("hooks", [])
            remaining = [h for h in handlers if MARKER not in h.get("command", "")]
            if remaining:
                kept.append({**entry, "hooks": remaining})
            elif not handlers:
                kept.append(entry)
        if kept:
            hooks[event] = kept
        else:
            del hooks[event]


def install(settings):
    hooks = settings.setdefault("hooks", {})
    command = f"{shlex.quote(sys.executable)} {shlex.quote(str(Path(__file__).resolve()))} --event {MARKER}"
    for event in EVENTS:
        hooks.setdefault(event, []).append({"hooks": [{
            "type": "command", "command": command, "timeout": 3,
        }]})


def emit(raw, cache=None):
    session = raw.get("session_id", "")
    event = raw.get("hook_event_name")
    if not isinstance(session, str) or not re.fullmatch(r"[A-Za-z0-9_-]{1,160}", session):
        raise ValueError("session_id inválido")
    if event not in EVENTS:
        raise ValueError("evento inválido")
    payload = {"session_id": session, "event": event}
    for name in ("cwd", "turn_id", "tool_name"):
        value = raw.get(name)
        if isinstance(value, str):
            payload[name] = value[:1024]
    response = raw.get("tool_response")
    if event == "PostToolUse" and isinstance(response, dict):
        payload["failed"] = response.get("is_error") is True or (
            isinstance(response.get("exit_code"), int) and response["exit_code"] != 0
        )
    at = datetime.datetime.now(datetime.timezone.utc)
    record = {"timestamp": at.isoformat(), "type": "ilha_hook", "payload": payload}
    cache = cache or Path(os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache"))) / "ilha/codex"
    cache.mkdir(parents=True, exist_ok=True, mode=0o700)
    # Uma escrita com O_APPEND mantém eventos concorrentes em linhas separadas.
    data = (json.dumps(record, ensure_ascii=False) + "\n").encode()
    fd = os.open(cache / f"{session}.jsonl", os.O_WRONLY | os.O_CREAT | os.O_APPEND | os.O_NOFOLLOW, 0o600)
    try:
        if os.write(fd, data) != len(data):
            raise OSError("escrita incompleta do evento")
    finally:
        os.close(fd)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--remove", action="store_true")
    codex_home = Path(os.environ.get("CODEX_HOME", str(Path.home() / ".codex")))
    parser.add_argument("--settings", type=Path, default=codex_home / "hooks.json")
    parser.add_argument("--event", choices=[MARKER], help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.event:
        try:
            emit(json.load(sys.stdin))
        except (OSError, ValueError, TypeError) as error:
            print(f"ilha: não consegui registrar evento do Codex: {error}", file=sys.stderr)
        # Stop espera JSON; nenhuma saída adiciona contexto ou decide permissões.
        print("{}")
        return
    path = args.settings.expanduser()
    settings = json.loads(path.read_text()) if path.exists() else {}
    if not isinstance(settings, dict) or not isinstance(settings.get("hooks", {}), dict):
        raise ValueError("configuração de hooks inválida; arquivo preservado")
    strip(settings)
    if not args.remove:
        install(settings)
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.exists():
        shutil.copy2(path, path.with_name(path.name + ".bak-ilha"))
    fd, temporary = tempfile.mkstemp(prefix=".ilha-hooks-", dir=path.parent)
    try:
        with os.fdopen(fd, "w") as output:
            json.dump(settings, output, indent=2, ensure_ascii=False)
            output.write("\n")
            output.flush()
            os.fsync(output.fileno())
        os.replace(temporary, path)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)
    print(f"hooks da ilha {'removidos' if args.remove else 'instalados'} em {path}")
    if not args.remove:
        print("No Codex CLI, abra /hooks e revise/confie nos hooks da ilha para ativá-los.")


if __name__ == "__main__":
    main()
