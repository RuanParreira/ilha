# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Ilha: dynamic island para o COSMIC desktop (Pop!_OS 24.04, Wayland). Rust + libcosmic, desenhada como layer-shell surface. Projeto pessoal, local. Código, comentários e textos da UI em português.

**Foco atual: a versão Windows (`apps/ilha-windows`).** A versão COSMIC está pausada (não descontinuada): não testar no Pop!_OS a cada mudança, mas ao mexer em código compartilhado (`src/anim.rs`, `Cargo.lock` da raiz) evitar quebrar o build COSMIC e avisar quando puder afetá-lo.

## Comandos

```sh
cargo build --release                       # build
cargo clippy && cargo fmt                   # lint/format (manter clippy sem warnings)
./target/release/ilha                       # rodar à mão (pare o serviço antes: systemctl --user stop ilha)
RUST_LOG=warn,ilha=debug ./target/release/ilha   # com logs de debug

# Instalar a versão que sobe no login (serviço systemd de usuário)
cargo install --path . --locked && systemctl --user restart ilha
journalctl --user -u ilha -f                # logs do serviço

# Hooks do Claude Code que a ilha usa (esperando aprovação, compactando,
# sessão encerrada); idempotente, faz backup, precisa do jq. Depois: /hooks
# no Claude Code.
scripts/claude-hooks.py                     # --remove tira
```

Não há testes automatizados. Para validar visual: `cosmic-screenshot --interactive=false --notify=false -s <dir>` e ler a imagem (a ilha fica no topo central). Hover não dá para simular: rode com `ILHA_DEBUG_EXPANDED=1` para a ilha abrir já aberta, ou `ILHA_DEBUG_EXPANDED=calendar|claude|mixer|hardware|settings|tray|timer` para abrir nessa página (`ILHA_DEBUG_MENU=1` abre junto o menu de saídas; `ILHA_DEBUG_MASCOT=thinking|working|writing|searching|web|team|waiting|compacting|celebrating|oops|startled|petted|leaving|cleared|idle|bored|napping|sleeping` fixa a pose do mascote, `=tour` passa por todas, começando e terminando pensando; `ILHA_DEBUG_TIRED=1` deixa ele cansado; `ILHA_DEBUG_NIGHT=1` põe a touquinha; `ILHA_DEBUG_SESSIONS=thinking,waiting,working` finge uma sessão por pose; `ILHA_DEBUG_EVENT=output|charging|unplugged|full|low|agenda|claude|codex` fixa um aviso na ilha fechada (`claude`/`codex`: o "terminou" com o pet); `ILHA_DEBUG_PRIVACY=mic|camera|both` acende os pontinhos de microfone/câmera; `ILHA_DEBUG_PLAYER=<nome no barramento>` escolhe o player; `ILHA_DEBUG_TIMER=<segundos>` começa o foco de um pomodoro com essa duração) (um clique fora ou Esc fecha). Recorte só o topo do screenshot antes de olhar (a tela do usuário pode ter conversas privadas): ver o snippet com GdkPixbuf no histórico ou usar `new_subpixbuf`.

`cargo test` roda os testes da lógica pura (`agenda.rs`, `calendar.rs`, `claude.rs`, `volume.rs`, `alsa.rs`, `wave.rs`, `mascot.rs`, `pets.rs`, `timer.rs`, `media.rs`).

Dependências de sistema para compilar: `libxkbcommon-dev libexpat1-dev libfontconfig-dev libfreetype-dev cmake`.

## Armadilhas (não reintroduzir)

- **Superfície tem tamanho fixo** (`SURFACE_W`×`SURFACE_H`); a ilha é desenhada dentro. Redimensionar a layer surface por quadro fazia o texto tremer.
- **Conteúdo é montado no tamanho final do modo** (`Mode::size`) numa camada do `Stack` separada do fundo animado. Não colocar conteúdo dentro de container com o tamanho animado (re-layout/ellipsis por quadro = tremor).
- **Largura animada arredondada para par** (`IslandAnim::size`), para o centro não cair em meio pixel.
- **Abrir/fechar**: abre com clique (`mouse_area` só com a ilha fechada). Fecha quando a superfície perde o foco do teclado (`event::wayland::LayerEvent::Unfocused` — layer surfaces não emitem `window::Event::Unfocused`; a superfície é `KeyboardInteractivity::OnDemand`, então clicar nela dá o foco e clicar em outra janela tira; cliques fora da superfície não chegam até ela) ou com Esc. `close()` desliga e religa a interatividade para devolver o foco. O hover (`CursorEntered`/`CursorLeft` da superfície, não `mouse_area`, que ignora a saída do cursor) só pausa notificações. A região de input (`set_input_zone`) é a ilha; muda em `retarget()`.
- **Fade do conteúdo vem da cor do container** (`text_color` com alpha). Nada além de texto herda isso: imagens usam `Image::opacity`; **ícones usam `faded_icon(nome, tamanho, alpha)`** (o tiny-skia pinta SVG com a cor do tema mas descarta o alpha dela; só `Icon::opacity` funciona); botões de ícone usam `button::custom(faded_icon(..))`, nunca `button::icon`; barras/sliders/fundos recebem o alpha no estilo. Senão os elementos surgem antes da ilha abrir.
- **Renderer é o tiny-skia (CPU), de propósito**: o feature `wgpu` do libcosmic sobe a RAM de ~29 MB para ~105 MB. No tiny-skia, sombras com desfoque estão desligadas no iced (um halo em camadas foi tentado e ficou feio; a capa usa só um contorno sutil, `framed_art`).
- **Blur automático desligado** (`set_auto_blur` no `init`): com o vidro fosco do tema, o libcosmic borra a superfície inteira (`SURFACE_W`×`SURFACE_H`), não só a ilha.
- **Tempo das animações dá a volta a cada hora** (`anim_clock`): em `f32`, segundos desde a partida perdem precisão com o serviço semanas no ar e a animação passa a pular quadros.
- **Processos disparados do `update`** (pactl, gtk-launch) usam `crate::spawn_detached` (std + thread que faz `wait`), não `tokio::process`.
- D-Bus é orientado a sinais (PropertiesChanged/NameOwnerChanged) com poll lento de fallback. Não voltar a polling rápido; em repouso o processo deve ficar em ~0% CPU.
- **Capa do álbum é recortada em quadrado no código** (`load_art`, `spawn_blocking`): o widget de imagem não recorta com `ContentFit::Cover` e miniaturas 16:9 vazavam da ilha. Só `file://`; URLs `http(s)` são ignoradas de propósito (a ilha não acessa a rede).
- `Position` do MPRIS não emite sinal: é consultada a cada 1 s **só enquanto expandida** com mídia.
- libcosmic está fixado num `rev` no `Cargo.toml`; APIs de layer-shell vêm de `cosmic::iced::platform_specific`. Ao atualizar o rev, conferir `get_layer_surface`, `set_input_zone`, `SctkLayerSurfaceSettings`.

## Versões e releases (Windows)

- SemVer `MAIOR.MENOR.CORREÇÃO`, em `0.x.y` enquanto a ilha está em teste com amigos.
  - **CORREÇÃO** (0.1.0 → 0.1.1): só correções de bug e ajustes visuais, sem função nova.
  - **MENOR** (0.1.3 → 0.2.0): função nova ou mudança de comportamento visível. A correção volta a 0.
  - **MAIOR**: 1.0.0 quando estiver estável para qualquer pessoa. Depois disso, sobe só em mudanças que quebram dados ou hábitos.
- A versão fica num lugar só: `version` em `apps/ilha-windows/Cargo.toml`. O `build.rs` embute no `.exe`, e o `installer.iss` lê do `.exe`. Não repetir a versão em outro arquivo.
- O pacote COSMIC (`Cargo.toml` da raiz) tem versão própria e não sobe junto.
- Nunca reaproveitar um número já distribuído. O `AppId` do `installer.iss` nunca muda: é ele que faz o instalador atualizar em vez de duplicar.
- Para lançar uma versão:
  1. Ter o trabalho da versão já commitado, com a árvore limpa.
  2. Rodar `.\scripts\windows.ps1 release -Version X.Y.Z`. Ele muda o `Cargo.toml` e o `Cargo.lock`, compila e gera `target\installer\IlhaSetup-X.Y.Z.exe`.
  3. O usuário testa o instalador. Os comandos do Claude rodam numa sandbox: o registro que eles gravam (Aplicativos instalados, aviso de "já instalada") não vale no Windows real.
  4. Commit `chore(windows): versão X.Y.Z` e tag anotada `windows-vX.Y.Z`.
  5. Push só com autorização: `git push origin master windows windows-vX.Y.Z`.
  6. Com autorização, publicar o GitHub Release: `gh release create windows-vX.Y.Z target\installer\IlhaSetup-X.Y.Z.exe --title "Ilha para Windows X.Y.Z"`, com notas curtas sobre o que mudou. O link de Download do README (`releases/latest`) passa a apontar para ele. Não há atualização automática, porque a ilha não acessa a rede. Quem já tem a ilha roda o instalador novo.

## Docs

- `docs/arquitetura.md`: módulos, fluxo de mensagens, modos, animação, integração com o sistema.
- `docs/roadmap.md`: features futuras e ideias.
- `docs/roadmap-windows.md`: próximas features da ilha Windows, em ordem (agents, janela de configurações, notificações). Marcar `[x]` ao concluir.
- `docs/referencias.md`: projetos estudados e por que não foram usados como base.
