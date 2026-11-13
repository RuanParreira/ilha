# Ilha

Uma ilha dinâmica para o COSMIC desktop (Rust + libcosmic, layer-shell).

## Instalar / atualizar

```sh
cargo install --path . --locked
cp data/ilha.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now ilha.service
```

Depois de mudar o código: `cargo install --path . --locked && systemctl --user restart ilha`.

## Comandos úteis

```sh
systemctl --user status ilha     # está rodando?
journalctl --user -u ilha -f     # logs
systemctl --user stop ilha       # parar agora
systemctl --user disable ilha    # não iniciar mais no login
```

## Relógio do painel

A ilha fica no lugar do relógio do painel. Para tirar o relógio:

```sh
echo 'Some([])' > ~/.config/cosmic/com.system76.CosmicPanel.Panel/v1/plugins_center
```

Para trazer de volta: apague esse arquivo.


## Agents: Claude Code e Codex

A aba Agents separa consumo e limites de Claude e Codex. Na ilha fechada,
até três mascotes acompanham sessões simultâneas: Claude em laranja, Codex
em azul. O seletor desabilita agentes sem histórico local.

O histórico do Codex vem de `$CODEX_HOME/sessions` (padrão:
`~/.codex/sessions`). A leitura é local e incremental; não chama o modelo,
não lê credenciais e não envia conversas. Tokens em cache e raciocínio não
são somados duas vezes. Limites refletem a última atualização dos logs;
quando a janela expira, o valor antigo deixa de ser mostrado.

Para estados detalhados, como aprovação e compactação:

```sh
python3 scripts/codex-hooks.py
```

No Codex CLI, abra `/hooks`, revise e confie nos hooks da ilha. Novas
conversas carregam a configuração; no aplicativo desktop, reabra o app se
os hooks ainda não aparecerem. Os hooks dependem do suporte da versão
instalada e gravam apenas metadados em `$XDG_CACHE_HOME/ilha/codex` (padrão:
`~/.cache/ilha/codex`), com arquivos privados. Não armazenam prompts,
comandos ou resultados. Nenhum hook aprova nem bloqueia ações do agente.

O instalador preserva hooks existentes, faz backup em `hooks.json.bak-ilha`
e aceita `--settings ARQUIVO`. Para remover somente a integração:

```sh
python3 scripts/codex-hooks.py --remove
```

A ilha funciona sem os hooks, com menor precisão nas poses das ferramentas
e sem detectar pedidos de aprovação. O formato dos logs do Codex é interno;
atualizações podem exigir ajustes no adaptador. Clicar em uma notificação
ou mascote de múltiplas sessões foca a janela do Codex Desktop ou o terminal.
No Desktop, isso não seleciona automaticamente a conversa.

Validação:

```sh
cargo test --locked
cargo clippy --all-targets -- -D warnings
cargo fmt --check
python3 -B scripts/test_codex_hooks.py
```


### Claude Desktop

Sessões **locais da aba Code** usam o mesmo histórico e os mesmos hooks do
Claude Code CLI. A ilha identifica `entrypoint` do runtime incorporado e o
hook `SessionStart` mantém uma marca de origem por sessão. Ao retomar a mesma
sessão no CLI, a marca é removida. Foco e avisos distinguem Claude Desktop,
Codex Desktop e terminais, sem misturar janelas dos provedores.

Depois de atualizar a ilha, atualize também os hooks do Claude:

```sh
python3 scripts/claude-hooks.py
```

Revise as alterações em `/hooks` no Claude Code CLI e abra uma nova sessão
local na aba Code do Desktop. As marcas de aprovação e compactação são
atualizadas por hooks síncronos curtos, evitando que uma marca atrasada
reapareça depois de encerrar o turno. O instalador preserva hooks alheios e cria
`~/.claude/settings.json.bak-ilha`. A detecção de origem também funciona pelo
log quando os hooks não estão ativos; aprovação e compactação continuam
precisando dos hooks. O clique foca o aplicativo, sem selecionar a conversa.

**Chat comum do Claude.ai não é monitorado.** Nesta integração, ele não
fornece histórico local de tokens nem eventos de hooks equivalentes aos do
Claude Code. Manter o aplicativo aberto não conta como atividade. Sessões
Code remotas/cloud também não são cobertas por esses arquivos locais.
