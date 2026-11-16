# Arquitetura

## Visão geral

Um processo libcosmic **sem janela principal** (`no_main_window(true)`) que cria uma única layer surface no `init`:

- camada `Overlay` (acima do painel do COSMIC, que usa `Top`; também fica sobre tela cheia);
- ancorada em `TOP`, margem 0, `exclusive_zone: -1` (ignora a zona do painel para ficar por cima dele);
- tamanho fixo `SURFACE_W`×`SURFACE_H`, fundo transparente;
- `KeyboardInteractivity::None`;
- região de input = retângulo da ilha (o resto da superfície deixa o clique passar).

Toda a UI é renderizada em `view_window(surface_id)`. `view()` existe só para satisfazer o trait.

## Módulos

| Arquivo | Papel |
|---|---|
| `src/app.rs` | `Application` (estado, `update`, `view_window`, subscriptions), modos, avisos |
| `src/anim.rs` | `Spring` (mola semi-implícita, subpassos de 1/240 s) e `IslandAnim` (largura, altura, fade) |
| `src/shape.rs` | `canvas::Program` que desenha a silhueta: topo reto, "orelhas" côncavas, cantos de baixo arredondados |
| `src/media.rs` | MPRIS no D-Bus de sessão: lista os players, escolhe qual mostrar (`pick`), envia comandos |
| `src/battery.rs` | UPower `DisplayDevice` no D-Bus de sistema |
| `src/camera.rs` | Câmera em uso: inotify em `/dev/video*` (abrir/fechar) + `/proc/*/fd` para saber quem |
| `src/fullscreen.rs` | Thread com conexão Wayland própria: `zcosmic_toplevel_info` + `ext_workspace` → há janela em tela cheia na área de trabalho ativa? Qual `app_id` está focado (avisos do Claude só fora do terminal)? Também foca o terminal de uma sessão (`focus`: canal calloop + `zcosmic_toplevel_manager.activate`, casando o título da janela com o `aiTitle` da sessão). |
| `src/calendar.rs` | Grade do mês (6 semanas, domingo primeiro) e nomes em pt-BR; tem testes |
| `src/agenda.rs` | Compromissos locais (`~/.local/share/ilha/agenda.json`, gravado via temporário + rename): parse da hora digitada ("15h", "9:30", "0930"), próximo compromisso e lembretes que caíram num intervalo (10 min antes e na hora); tem testes |
| `src/agents.rs` | Tipos normalizados de agente, consumo e sessão; combina atividade para a ilha fechada sem misturar os detalhes da aba Agents |
| `src/codex.rs` | Rollouts locais do Codex, leitura incremental e deduplicação por thread/resposta; eventos de hooks, limites e sessões; sem chamadas ao modelo |
| `src/claude.rs` | Consumo do Claude Code: lê `~/.claude/projects/**/*.jsonl` (inotify via `notify`, só o que foi acrescentado), deduplica por `message.id`+`requestId`, totais por dia, sessão atual e se está ativo; limites do plano via `claude -p --no-session-persistence /usage`; tem testes |
| `src/notifications.rs` | Conexão D-Bus de sessão em modo monitor (`BecomeMonitor`) copiando chamadas `Notify`; extrai título, texto (sem HTML) e ícone |
| `src/alsa.rs` | Controles de hardware da placa (o mesmo do `alsamixer`) via `amixer -c N scontents`/`sset`; tem testes |
| `src/mascot.rs` | Pets em pixel art: Claude laranja com broto e Codex azul com visor; grade 20×13, canvas por quadros de 150 ms e 18 ações; touca e máscara no modo noturno; testes comparam os pixels com a prévia aprovada |
| `src/pets.rs` | Lógica dos pets por sessão: prioridade das poses (uma só para o pet único e os vários), cor fixa por sessão (paleta por agente; sozinha no agente usa a cor principal; lembrada 10 min), ordem de chegada estável e quem espera aprovação nunca fica de fora |
| `src/meter.rs` | Barra de uso em canvas (trilho, até dois segmentos, tracinho de ritmo); usada na página do Claude |
| `src/wave.rs` | Ondinhas do modo mídia (canvas, 6 barras finas de 2 px animadas por senoides; não seguem o som) |
| `src/timer.rs` | Timer/pomodoro: fim como hora de parede (`SystemTime`, não para na suspensão), pausar/retomar, foco → pausa; aro de progresso (canvas) |
| `src/tray.rs` | Bandeja de arquivos: lista persistida em `~/.cache/ilha/bandeja`, `text/uri-list` (ler/escrever, percent-encoding), ícone por extensão, contorno tracejado da área de soltar |
| `src/volume.rs` | Volume/mute/saída padrão via `pactl subscribe` + `pactl list sinks`; apps gravando (`source-outputs`) |
| `data/ilha.service` | Serviço systemd de usuário (`WantedBy=cosmic-session.target`, `Restart=on-failure`) |

## Modos

`Mode` define o que é mostrado e o tamanho-alvo (`Mode::size`):

| Modo | Quando | Tamanho |
|---|---|---|
| `Idle` | padrão: pílula vazia, sem relógio (a ilha não mostra hora: o relógio do painel fica na direita) | 160×32 (altura do painel) |
| `Compact` | atividade ao vivo: mascote do Claude ou arquivos na bandeja | 320×32 (mesma largura do modo mídia) |
| `Media` | (capa à esquerda, ondinhas na cor da capa à direita, nada no meio; o título fica para a ilha aberta) algum player com status `Playing`, ou até `MEDIA_LINGER` (4 s) depois de parar — evita piscar em seek/troca de faixa | 320×32 |
| `Event` | aviso transitório no padrão da ilha fechada (ícone à esquerda, indicador à direita): bateria, saída de áudio e fim do timer (`EVENT_DURATION`, 3 s). Volume não: o OSD do COSMIC já mostra e não dá para desligar | 320×32 |
| `Expanded` | ilha aberta (clique): tela inicial com player (ou "Nada tocando"), faixa do calendário e círculo no canto (timer, Claude ou atalho do timer) | 672×176 |
| `Calendar` | mês inteiro (clique na faixa do calendário): grade à esquerda (clicar escolhe o dia; pontinho = tem compromisso), à direita o dia escolhido, os compromissos dele (até 3, "x" apaga) e o campo para marcar (título + hora opcional; Enter ou "+"). Lembretes checados no `MinuteTick`; voltando de suspensão, só os dos últimos 5 min | 672×296 |
| `Claude` | aba Agents, em 3 colunas sem cards: mascote e status; limites de sessão e semana; tokens de hoje e 7 dias | 672×176 |
| `Mixer` | volume geral e saída à esquerda; uma linha por app tocando som à direita (rola com mais de 4), com mudo | 672×176 |
| `Hardware` | ajustes da placa da saída atual (botão ⚙ no mixer): sliders de cada controle, "Manter PCM e PCM 1 iguais" e "Igualar agora" | 672×176 |
| `AudioSettings` | configurações de áudio (botão ⚙ no mixer): saída e microfone em menus suspensos, volume/mudo do microfone, atalho para `Hardware` | 672×176 |
| `Notification` | há notificação na fila (a da frente; 4 s, pausa com o mouse em cima, até 5 na fila) | 380×56 |
| `Countdown` | timer correndo ou pausado (passa na frente da mídia): aro à esquerda, tempo à direita; tique de 1 s só enquanto corre; no fim, `pw-play` do `alarm-clock-elapsed.oga` e aviso (só o som com a ilha aberta) | 320×32 |
| `Timer` | página do timer: aro com o tempo, pausar/cancelar; à direita 1/5/15/25 min e pomodoro (25 + 5), com o que está correndo aceso | 672×176 |
| `Hidden` | janela em tela cheia na área ativa (sem região de input) | 190×0 |

Prioridade: evento > notificação > tela cheia (`Hidden`) > aberta (`open`) > mídia tocando > compacto. Avisos e notificações aparecem também sobre tela cheia. Abre com clique; fecha ao perder o foco (clique em outra janela) ou Esc; mouse em cima de notificação a segura (`mode()` / `resting_mode()`).

## Fluxo de uma mudança

1. Subscription emite mensagem (`MediaChanged`, `BatteryChanged`, `MinuteTick`, `Hover`, `Frame`).
2. `update` altera o estado e sempre chama `retarget()`.
3. `retarget()`: se o modo mudou, atualiza `shown`, define o alvo das molas, reinicia o fade e envia `set_input_zone` com o novo retângulo.
4. Enquanto `anim.running()`, a subscription `window::frames()` fica ativa e cada `Frame` avança a animação. Parada, não há redraw.

## Navegação

Com a ilha aberta (`Mode::is_panel`), as abas ficam no topo dela (`tab_layer`, altura `TAB_BAR`): Início, Agents (Claude Code e Codex), Timer, Mixer e Bandeja. Ficam à esquerda; todas as páginas têm a mesma largura (`PANEL_W`), então só a altura anima e as abas não saem do lugar. Estão numa camada própria, que não faz fade na troca de página. Na tela inicial, com mais de um player, o botão de troca fica no canto da barra. A região de input aberta é a própria ilha; trocando de página, cobre a antiga e a nova até o próximo retarget.

O botão do dispositivo (player e mixer) abre um menu suspenso (`menu_layer`), uma camada própria no fim do `Stack` em coordenadas da superfície (`menu_origin`): mudar a estrutura da página para encaixar o menu fazia o iced recriar o estado dela e a ilha engasgava. No player o menu abre para baixo, saindo da ilha (a região de mouse inclui o menu, `update_menu_zone`), e tem um atalho "Mixer de volume"; no mixer abre abaixo do botão no topo. Uma camada transparente por baixo fecha ao clicar fora. Escolher uma saída faz `pactl set-default-sink`.

## Renderização (`view_window`)

`Stack` com até três camadas, todas `Fill`:

1. `canvas(IslandShape { w, h })` com o tamanho animado (largura arredondada para par).
2. Conteúdo do modo anterior (`leaving`), saindo em fade (`fade_out`, 0,18 s).
3. Conteúdo do modo atual (`shown`), entrando em fade (`fade_in`, 0,32 s).

Cada conteúdo é montado no tamanho **final** do seu modo (`content_layer`), centralizado no topo. Opacidade = fade × `coverage(modo)`, onde `coverage` = quanto o fundo atual cobre o tamanho daquele modo (smoothstep 0,85→1). Assim o novo só aparece quando o fundo chega e o antigo some antes de o fundo encolher por baixo dele. A opacidade vai na cor do container (texto/ícones) e é passada explicitamente para imagens, botões e barras.

## Animação

Duas molas (`Motion` em `anim.rs`):

- `SNAPPY` (rigidez 190, amortecimento 22, razão ≈ 0,8, leve overshoot): abrir/fechar com o mouse (`Expanded`) e notificações.
- `SOFT` (75 / 17, ≈ criticamente amortecida, sem overshoot): trocas sozinhas (vazia ↔ mídia ↔ aviso ↔ escondida).
- `HOVER` (160 / 21,5, razão ≈ 0,85): crescer/encolher com o mouse sobre a ilha fechada.

Fades: entra em 0,42 s, sai em 0,22 s, com smootherstep. Cantos de baixo e orelhas são curvas contínuas (Bézier, estilo squircle), não arcos.

`SURFACE_W/H` têm folga para o overshoot e para as orelhas (`EAR` = 10 px de cada lado). Ajustes finos: `Motion::*`, `FADE_IN_SECS`, `FADE_OUT_SECS` em `anim.rs`; `EAR`, `CORNER` em `shape.rs`.

## Integração com o sistema

- **MPRIS**: match rule em `PropertiesChanged` no path `/org/mpris/MediaPlayer2` + `NameOwnerChanged` filtrado por `org.mpris.MediaPlayer2.*`, debounce de 60 ms, fallback a cada 10 s. Mostra o player escolhido na página (botão com o nome do próximo, só com mais de um); senão, o primeiro `Playing`; senão, o primeiro `Paused`. A escolha cai quando outro player começa a tocar ou, se o escolhido está pausado, quando a ilha fecha. Proxies com `CacheProperties::No`.
- **Tolerância da mídia**: com a ilha recolhida, `media::during_linger` mantém a última faixa que tocava durante os 4 s. Um vídeo antigo pausado, de outro player ou de outra faixa no mesmo navegador, não substitui essa mídia. Ao expirar o prazo, a ilha recolhe normalmente. Com a ilha aberta, escolher manualmente um player pausado continua permitido.
- **Capa**: `mpris:artUrl` só se for `file://` e o arquivo existir. Ao mudar o caminho, `load_art` decodifica em `spawn_blocking`, recorta o centro em quadrado e reduz para 112 px (`ART_PIXELS`); resultado chega em `ArtLoaded` e é descartado se a faixa já mudou. `org.mpris.MediaPlayer2.playerctld` é ignorado (só espelha outro player).
- **Progresso**: `mpris:length` vem no metadata; `Position` é consultada a cada 1 s apenas com a ilha expandida e mídia com duração. Se o player tem `CanSeek` e `mpris:trackid`, a barra é um slider: arrastar só atualiza a tela (`seek_drag`); soltar chama `SetPosition(trackid, µs)`.
- **UPower**: `PropertiesChanged` no `DisplayDevice`, fallback 60 s. Se `IsPresent` for falso (desktop), a stream termina sem emitir nada.
- **Volume**: processo filho `pactl subscribe` (reiniciado se morrer); em eventos `on sink #`/`on server`, debounce de 30 ms e leitura de `pactl get-default-sink` + `pactl list sinks` em texto com `LC_ALL=C.UTF-8` (o modo `-f json` do pactl falha com acentos). Primeiro valor é só o estado inicial; depois, mudança de sink = aviso de saída, mudança de % ou mute = aviso de volume. Sem bibliotecas nativas (evita `libpulse-dev`/`libpipewire-dev`) e sem depender de crates GPL do cosmic-settings.
- **Notificações**: só observa; o servidor continua sendo o `cosmic-notifications`, com os balões desligados pelo override `~/.config/cosmic/com.system76.CosmicNotifications/v1/max_notifications` = `0` (o histórico do applet continua; apagar o arquivo traz os balões de volta) (a ilha não pode invocar ações nem fechar notificações). Clique: dispensa e abre o app com `gtk-launch <desktop-entry>` (id validado: só `[A-Za-z0-9._-]`). Ícone: `image-data` (reduzido a 96 px) > `image-path` > `app_icon` como caminho > `app_icon`/`desktop-entry` como nome de ícone. Decodificação em `spawn_blocking`. Respeita o "Não perturbe" do COSMIC lendo `~/.config/cosmic/com.system76.CosmicNotifications/v1/do_not_disturb`.
- **Claude Code**: leitura inicial (em `spawn_blocking`) só de arquivos modificados nos últimos 8 dias; depois inotify recursivo em `~/.claude/projects`, debounce de 300 ms, lê do último offset (guarda linha incompleta; arquivo menor que o offset = recomeça). Filtro barato por substring (`"usage"`/`"cwd"`) antes do JSON. Ativo = turno aberto (prompt/resposta vistos sem o `system/turn_duration` que fecha o turno, nem `"text":"[Request interrupted by user`), com teto de 10 min sem escrita: comando longo não grava nada até terminar. Linhas de comandos locais (`"content":"<command-name>`, `<local-command-…`, ex.: `/compact`) não abrem turno: nenhum `turn_duration` viria fechá-lo. O mesmo vale para o resumo da compactação (`isCompactSummary`) e linhas `isMeta`; a linha `compact_boundary` fecha o turno que o `/compact` digitado abriu, sem comemorar. A stream acorda no prazo mais próximo (fim de comemoração, susto, teto de turno), não no mais distante. Na partida, a leitura inicial não dispara eventos, mas turno aberto continua ativo, contando da data do arquivo (a ilha pode reiniciar no meio de um turno). Subagentes (`subagents/`) não fecham turno, então neles vale só a escrita dos últimos 20 s. O fim do turno ao vivo dispara 4 s de comemoração. A ferramenta vem do `"name"` do `tool_use` (Bash → notebook, Edit/Write → lápis, Read/Grep/Glob → lupa, Web/MCP → globo, Agent → ajudantes). "Esperando aprovação" vem de hooks do Claude Code no `~/.claude/settings.json`, instalados por `scripts/claude-hooks.py` (idempotente: troca os hooks da ilha, reconhecidos pelo caminho das marcas, sem mexer nos outros; `--remove` tira): `PermissionRequest` cria `~/.cache/ilha/claude/<session_id>.waiting`; `PostToolUse`, `PostToolUseFailure`, `PermissionDenied`, `Stop`, `UserPromptSubmit` e `SessionEnd` apagam. A ilha observa a pasta (inotify) e ignora marcas com mais de 30 min. "Compactando" segue o mesmo esquema: `PreCompact` cria `<session_id>.compacting`; `PostCompact`, `Stop`, `SessionEnd` e `UserPromptSubmit` (compactação cancelada não roda o `PostCompact`) apagam; marcas com mais de 10 min são ignoradas (durante a compactação nada é escrito no log; a linha `compact_boundary` só aparece no fim). Sessão encerrada (`/exit`, `/clear`, terminal fechado: o Claude Code roda o hook também nesse caso): `SessionEnd` (síncrono) cria `<session_id>.ended` com o motivo dentro (`clear`, `prompt_input_exit`...); a sessão deixa de contar como ativa (sair no meio do turno não grava o fim dele) e o pet se despede por 2,1 s (acena e desaparece; no `/clear`, que não fecha o terminal, uma vassoura passa por cima e surge um brilho de limpeza, em 2,7 s). Escrita da sessão mais de 5 s depois da marca a anula (sessão retomada; o Claude Code ainda grava umas linhas logo depois do hook); marcas com mais de 1 dia são apagadas na partida. Marca de sessão sem log é ignorada (sessões em segundo plano, como `claude -p` sem persistência, também rodam o hook). Não há evento de "aprovado": aprovado um comando longo, a marca só sai quando ele termina. A stream acorda sozinha para virar "parado". Os logs não têm a % do limite do plano: ela vem de `claude -p --no-session-persistence --settings '{"disableAllHooks":true}' /usage` (sem hooks: senão o `SessionEnd` marcaria a consulta como sessão encerrada) (o Claude Code consulta a conta com o login dele; `/usage` não manda mensagem ao modelo; sem persistência, não cria log que pareceria atividade). Consulta a cada 3 min enquanto ativo ou até 15 min depois de parar, a cada 10 min com o limite esgotado, ao abrir a página (se a última tiver mais de 1 min) e nunca parado com limite sobrando. Pensando × trabalhando vem da última linha escrita: `"type":"tool_use"` = usando ferramenta (trabalhando); resposta sem ferramenta ou linha `"type":"user"` (prompt, resultado de ferramenta) = vez do modelo (pensando); só substring, sem JSON. Página do Claude (aba Agents, 3 colunas): mascote e status; sessão e semana com %, tempo até zerar e tracinho de ritmo; tokens de hoje e barras de 7 dias. Mascote: na ilha fechada aparece pensando, trabalhando ou dormindo (limite em 100%, "z" subindo), como atividade ao vivo: ele à esquerda e, à direita, há quanto tempo o turno está aberto e os tokens de saída dele (`1m 9s · ↓ 3.1k`; do horário do prompt no log; com várias sessões, o mais antigo e a soma; âmbar esperando); na página, também parado (pisca). Com duas ou mais sessões em andamento (turno aberto, marca dos hooks ou evento recente), um slime por sessão (até 3): o tracker guarda por sessão (`Pulse`: ferramenta, fim de turno, erro, interrupção; subagentes contam para a sessão que os chamou) e o `ClaudeStats` traz `sessions`. Só anima enquanto está na tela.
- **Mixer**: o mesmo `pactl subscribe` também reage a `on sink-input #`; `pactl list sink-inputs` é agrupado por `application.name` (ícone de `application.icon_name`). Rajadas de eventos são descartadas após o debounce. Mudo via `set-sink-mute`/`set-sink-input-mute toggle`.
- **Desbalanço do fone (Fuxi-H3)**: o PipeWire, ao mudar o volume do sistema, mexe só no controle `PCM` (índice 0) da placa; o `PCM 1` fica para trás e o fone desbalanceia. Com "Manter PCM e PCM 1 iguais" (ligado por padrão; preferência em `~/.config/ilha/sync-hardware`, `0` = desligado), a cada mudança da saída padrão a ilha roda `alsa::equalize`: todos os canais dos controles com o mesmo nome recebem o valor do primeiro canal do índice 0.
- **Microfone**: o mesmo `pactl subscribe` reage a `on source #`; `pactl list sources` (sem `.monitor`) + `get-default-source`. `set-default-source`, `set-source-volume`, `set-source-mute @DEFAULT_SOURCE@ toggle`. O menu suspenso é o mesmo das saídas (`MenuKind::Input`).
- **Hardware (ALSA)**: a placa vem de `alsa.card` da saída padrão (`pactl list sinks`). A página relê `amixer -c N scontents` a cada 1 s enquanto aberta (reflete mudanças feitas no `alsamixer`); mudar um slider faz `amixer -c N -q sset 'NOME',IDX E%,D%`.
- **Ondinhas**: tick de 50 ms (~20 fps) só com o modo mídia mostrando algo tocando; ~2% de um núcleo (o tiny-skia redesenha a superfície inteira). Cor = média da capa ponderada pela saturação (`accent_color`), azul se a capa for cinza.
- **Relógio**: stream que dorme até a virada do minuto.
- **Painel do COSMIC**: o relógio do painel é removido pelo override `~/.config/cosmic/com.system76.CosmicPanel.Panel/v1/plugins_center` = `Some([])`. Apagar o arquivo restaura o padrão (`/usr/share/cosmic/...`).

## Segurança / privacidade

Sem rede, sem root. Única escrita em disco: `~/.config/ilha/sync-hardware` (preferência). Executa `pactl`, `amixer` e `gtk-launch`. Lê metadados de mídia e bateria, os contadores de tokens dos logs do Claude Code (não o texto das conversas, que é pulado pelo filtro) e **o conteúdo das notificações** (só para exibir; nada é guardado além da fila em memória). Único comando enviado: play/pause/próxima/anterior ao clicar.

## Bandeja de arquivos

Arrastar arquivos (`text/uri-list`) para a ilha: a superfície inteira é um `dnd_destination` (libcosmic) e a região de input dela é a ilha, então até fechada ela recebe o arrasto. Ao entrar, abre na página Bandeja (`drag_opened`); se o arrasto sai sem soltar, fecha depois de 350 ms (abrir muda a região e pode gerar um sai/entra em seguida). Ao soltar, guarda só os caminhos (pede `Copy`: "mover" deixaria a origem apagar o arquivo) e a ilha fecha quando o mouse sai (aberta sem clique, não tem o foco que a fecharia). Cada item é um `dnd_source` com `text/uri-list`: quem copia ou move é o destino. Solto num destino, o item sai da bandeja (arrasto cancelado não conta); itens cujo arquivo sumiu saem ao carregar a lista.



## Integração Codex

`codex::watch` observa sessões e eventos via inotify, com debounce de 300 ms.
A leitura inicial considera arquivos modificados nos últimos oito dias.
Cada arquivo mantém offset e cauda incompleta em bytes, inclusive se uma
escrita dividir um caractere UTF-8. Reiniciar a ilha não comemora eventos
antigos; truncamento reinicia a leitura e IDs de resposta evitam duplicação.

`token_usage_record` fornece uso por resposta; o campo `thread_id` identifica
o proprietário original mesmo em cópias de histórico. Logs antigos usam
incrementos de `total_token_usage`, ignorando repetições. Cache é parte da
entrada e raciocínio é parte da saída. `rate_limits` fornece percentuais,
duração e reset das janelas; uma janela vencida fica indisponível até nova
atualização, sem inventar consumo zero nem continuar mostrando esgotamento.

`task_started`, `task_complete` e `turn_aborted` controlam turnos. Há um teto
de segurança de 30 min sem atividade. Subagentes identificados por
`source.subagent.thread_spawn.parent_thread_id` não criam mascotes extras;
seus tokens continuam no histórico. O vínculo inclui sua saída no turno do
pai. Logs sem esse metadado não permitem inferir o vínculo com segurança.

`scripts/codex-hooks.py` instala handlers em `$CODEX_HOME/hooks.json`, com
backup e escrita atômica, sem modificar hooks de outros aplicativos. Cada
handler registra uma linha JSONL em `$XDG_CACHE_HOME/ilha/codex/<sessão>.jsonl`,
com sessão, evento, instante, pasta e nome da ferramenta. O arquivo usa
permissão 0600. Hooks síncronos mantêm ordem entre eventos do agente; não
produzem contexto, decisões de aprovação nem bloqueios. Eventos mais antigos
não substituem estados novos vindos de outro arquivo. Aprovação é limpa no
resultado da ferramenta, próximo prompt, interrupção, fim de turno ou sessão;
sem evento de resolução, um comando longo pode manter o aviso até terminar.

A aba Agents seleciona provedor para mascotes, totais e limites. Fora dela,
`agents::combine` prioriza pedidos de aprovação e reúne sessões dos dois
provedores, até o limite visual existente de três mascotes. Os avisos mantêm
provedor e destino: terminal para CLI; janela Codex/ChatGPT para Desktop.
Logs e hooks são interfaces distintas: o formato dos rollouts é interno;
hooks seguem a documentação oficial em https://learn.chatgpt.com/docs/hooks.


## Claude Desktop local

O adaptador Claude continua lendo apenas os JSONL de `~/.claude/projects`.
`entrypoint` classifica origens `claude-desktop`, `claude-desktop-3p`,
`local-agent` e `local_agent` como Desktop. O `SessionStart` dos hooks também
mantém `<session_id>.desktop` em `~/.cache/ilha/claude`, observada por inotify.
A marca é removida ao retomar a sessão com um entrypoint de CLI. Não lê
bancos do navegador, cookies nem texto do chat comum.

O destino de foco usa `Option<Provider>`: `None` indica terminal; `Some`
identifica qual aplicativo Desktop ativar. Isso também controla supressão de
avisos quando a janela correspondente já está focada. `com.anthropic.Claude`
é o app_id registrado pelo launcher instalado. Codex/ChatGPT mantêm a
classificação anterior e são excluídos da lista de terminais.

O chat comum do Claude.ai e sessões cloud não disponibilizam, nesta
integração local, o mesmo fluxo de eventos e contadores. Sua atividade não
é estimada a partir do foco da janela. O suporte local da aba Code segue a
documentação https://code.claude.com/docs/en/desktop; origem de log e app_id
foram conferidos também no runtime/launcher instalado.


### Revisão automática e avisos de aprovação no Codex

`PermissionRequest` também ocorre para revisão automática. O adaptador lê
`turn_context.approvals_reviewer` e não sinaliza espera pelo usuário quando
seu valor é `auto_review`. Com revisão manual (ou modo desconhecido), mantém
o aviso. A ordem dos eventos de aprovação usa um relógio separado da
atividade: um `PostToolUse` atrasado limpa o pedido correspondente mesmo se
um evento mais novo do rollout já tiver sido lido. Eventos anteriores a um
pedido novo ou pertencentes a outro turno não limpam esse pedido.
