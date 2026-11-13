#!/usr/bin/env python3
"""Instala (ou atualiza) no ~/.claude/settings.json os hooks do Claude Code
que avisam a ilha do que os logs não mostram. Cada hook só cria ou apaga uma
marca vazia em ~/.cache/ilha/claude/<session_id>.<tipo>:

- `.waiting`: pedido de aprovação aberto (o mascote acena);
- `.compacting`: compactando o contexto (varre com a vassourinha);
- `.ended`: sessão encerrada, com o motivo dentro (`clear`, ...): o slime se
  despede, ou é limpo no `/clear`.

Os hooks da ilha são reconhecidos pelo caminho das marcas: rodar de novo
troca os antigos pelos atuais, sem duplicar e sem mexer nos outros hooks.
Faz backup em settings.json.bak-ilha antes de gravar. Depois, abra /hooks no
Claude Code (ou reinicie) para valerem. Os hooks usam o `jq` (sem ele, falham
em silêncio).

    scripts/claude-hooks.py            # instala/atualiza
    scripts/claude-hooks.py --remove   # tira os hooks da ilha
"""

import argparse
import json
import os
import shutil
import tempfile

MARKS = "~/.cache/ilha/claude"


def touch(ext):
    return (
        f'jq -r .session_id | {{ read -r s; mkdir -p {MARKS} && touch {MARKS}/"$s".{ext}; }}'
    )


def remove(ext):
    return f'jq -r .session_id | {{ read -r s; rm -f {MARKS}/"$s".{ext}; }}'


# Encerrar grava o motivo na marca. Síncrono: assíncrono pode morrer junto
# com o Claude Code no /exit.
ENDED = (
    "jq -r '.session_id + \" \" + (.reason // \"\")' | "
    f'{{ read -r s r; mkdir -p {MARKS} && printf %s "$r" > {MARKS}/"$s".ended; }}'
)

# A origem também identifica sessões retomadas pela interface desktop. O CLI
# remove a marca ao retomar a mesma sessão, sem depender do texto do log.
SOURCE = (
    "jq -r .session_id | "
    f'{{ read -r s; mkdir -p {MARKS} && '
    'case "${CLAUDE_CODE_ENTRYPOINT:-}" in '
    f'claude-desktop|claude-desktop-3p|local-agent|local_agent) touch {MARKS}/"$s".desktop ;; '
    f'*) rm -f {MARKS}/"$s".desktop ;; esac; }}'
)

# Marcas síncronas: um pedido atrasado não pode recriar a espera após Stop.
# (evento, comando, assíncrono)
HOOKS = [
    ("SessionStart", SOURCE, False),
    ("PermissionRequest", touch("waiting"), False),
    *[
        (event, remove("waiting"), False)
        for event in [
            "PostToolUse",
            "PostToolUseFailure",
            "PermissionDenied",
            "Stop",
            "UserPromptSubmit",
            "SessionEnd",
        ]
    ],
    ("PreCompact", touch("compacting"), False),
    # O próximo prompt também apaga: compactação cancelada (Esc) não roda
    # o PostCompact.
    *[
        (event, remove("compacting"), False)
        for event in ["PostCompact", "Stop", "SessionEnd", "UserPromptSubmit"]
    ],
    ("SessionEnd", ENDED, False),
]


def is_ours(hook):
    return MARKS in hook.get("command", "")


def strip(settings):
    """Tira os hooks da ilha; entradas e eventos que ficarem vazios somem."""
    hooks = settings.get("hooks", {})
    for event in list(hooks):
        entries = []
        for entry in hooks[event]:
            kept = [h for h in entry.get("hooks", []) if not is_ours(h)]
            if kept:
                entries.append({**entry, "hooks": kept})
            elif not entry.get("hooks"):
                entries.append(entry)
        if entries:
            hooks[event] = entries
        else:
            del hooks[event]


def install(settings):
    hooks = settings.setdefault("hooks", {})
    for event, command, run_async in HOOKS:
        hook = {"type": "command", "command": command, "timeout": 5}
        if run_async:
            hook["async"] = True
        hooks.setdefault(event, []).append({"hooks": [hook]})


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--remove", action="store_true", help="só tira os hooks da ilha")
    parser.add_argument(
        "--settings",
        default=os.path.expanduser("~/.claude/settings.json"),
        help="arquivo de configuração (padrão: ~/.claude/settings.json)",
    )
    args = parser.parse_args()
    if not args.remove and shutil.which("jq") is None:
        print("aviso: jq não encontrado; os hooks dependem dele (sudo apt install jq)")

    settings = {}
    if os.path.exists(args.settings):
        with open(args.settings) as f:
            settings = json.load(f)
        shutil.copy(args.settings, args.settings + ".bak-ilha")

    if not isinstance(settings, dict) or not isinstance(settings.get("hooks", {}), dict):
        raise ValueError("configuração de hooks inválida; arquivo preservado")
    strip(settings)
    if not args.remove:
        install(settings)

    directory = os.path.dirname(os.path.abspath(args.settings))
    os.makedirs(directory, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=".ilha-hooks-", dir=directory)
    try:
        with os.fdopen(fd, "w") as f:
            json.dump(settings, f, indent=2, ensure_ascii=False)
            f.write("\n")
            f.flush()
            os.fsync(f.fileno())
        os.replace(temporary, args.settings)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)
    action = "removidos" if args.remove else "instalados"
    print(f"hooks da ilha {action} em {args.settings}")


if __name__ == "__main__":
    main()
