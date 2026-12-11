# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Ilha: dynamic island para Windows 10/11 (64 bits). Rust + libcosmic (renderer tiny-skia); um crate só, na raiz (`src`, `assets`). Código, comentários e textos da UI em português.

Nasceu como ilha para o COSMIC (Pop!_OS). Essa versão foi descontinuada e removida; está guardada na tag `cosmic-final`. Os módulos que eram compartilhados (`claude.rs`, `codex.rs`, `mascot.rs`, `pets.rs`, `agenda.rs`, `timer.rs`, `anim.rs`...) agora moram em `src`.

## Comandos

```powershell
.\scripts\windows.ps1 install      # compila e instala em %LOCALAPPDATA%\Programs\Ilha, reinicia a ilha
.\scripts\windows.ps1 stop         # encerra a ilha
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings   # manter sem warnings
cargo fmt --all
```

Depois de mudar a ilha, instalar com `install` e conferir na tela. Para validar visual: screenshot recortado no topo central (a tela do usuário pode ter conversas privadas). Antes de instalar, ver se não há um timer correndo (o install reinicia a ilha e zera o timer).

`cargo test` roda os testes da lógica pura (agenda, calendário, claude, codex, mascote, pets, timer, mídia, bandeja...).

## Armadilhas (não reintroduzir)

- **Design system** (`ds.rs`, `docs/design-system.md`): cartões, blocos, atalhos, cores e medidas saem dele, não de números soltos.
- **Fade do conteúdo vem da cor do container** (`text_color` com alpha). Nada além de texto herda isso: imagens usam `Image::opacity`; **ícones simbólicos usam `tinted_icon(svg, tamanho, cor, alpha)`** (o tiny-skia pinta SVG com a cor do tema mas descarta o alpha dela); barras, sliders e fundos recebem o alpha no estilo. Senão os elementos surgem antes da ilha abrir.
- **Poppins**: a altura de linha padrão deixa vão entre título e detalhe (usar `line_height(1.2)`), e o texto sobe ~1 px dentro de botões de altura fixa (`container(..).center_y(Fill)` com `padding::top(2)`). Medir em pixels no screenshot, não no olho.
- **Conteúdo é montado no tamanho final da página** numa camada separada do fundo animado. Não colocar conteúdo dentro de container com o tamanho animado (re-layout/ellipsis por quadro = tremor).
- **Renderer é o tiny-skia (CPU), de propósito**: o `wgpu` sobe muito a RAM. Sem sombra com desfoque.
- **Tempo das animações dá a volta a cada hora** (`anim_clock`): em `f32`, segundos desde a partida perdem precisão com a ilha semanas no ar.
- **A ilha não acessa a rede.** Capas vêm do Windows; limites do Claude vêm de `claude -p /usage`.
- libcosmic está fixado num `rev` no `Cargo.toml`.

## Versões e releases

- SemVer `MAIOR.MENOR.CORREÇÃO`, em `0.x.y` enquanto a ilha está em teste com amigos.
  - **CORREÇÃO** (0.1.0 → 0.1.1): só correções de bug e ajustes visuais, sem função nova.
  - **MENOR** (0.1.3 → 0.2.0): função nova ou mudança de comportamento visível. A correção volta a 0.
  - **MAIOR**: 1.0.0 quando estiver estável para qualquer pessoa. Depois disso, sobe só em mudanças que quebram dados ou hábitos.
- A versão fica num lugar só: `version` em `Cargo.toml`. O `build.rs` embute no `.exe`, e o `installer.iss` lê do `.exe`. Não repetir a versão em outro arquivo.
- Nunca reaproveitar um número já distribuído. O `AppId` do `installer.iss` nunca muda: é ele que faz o instalador atualizar em vez de duplicar.
- Para lançar uma versão:
  1. Ter o trabalho da versão já commitado, com a árvore limpa.
  2. Rodar `.\scripts\windows.ps1 release -Version X.Y.Z`. Ele muda o `Cargo.toml` e o `Cargo.lock`, compila e gera `target\installer\IlhaSetup-X.Y.Z.exe`.
  3. O usuário testa o instalador. Os comandos do Claude rodam numa sandbox: o registro que eles gravam (Aplicativos instalados, aviso de "já instalada") não vale no Windows real.
  4. Commit `chore(windows): versão X.Y.Z` e tag anotada `windows-vX.Y.Z`.
  5. Push só com autorização: `git push origin master windows windows-vX.Y.Z`.
  6. Com autorização, publicar o GitHub Release: `gh release create windows-vX.Y.Z target\installer\IlhaSetup-X.Y.Z.exe --title "Ilha para Windows X.Y.Z"`, com notas curtas sobre o que mudou. O link de Download do README (`releases/latest`) passa a apontar para ele. Não há atualização automática, porque a ilha não acessa a rede. Quem já tem a ilha roda o instalador novo.

## Commits

Conventional Commits em pt-BR, assunto curto, corpo curto (uma ou duas linhas) só quando ajuda. Escopo `windows` para o app; `agents`/`pets` para o mascote e as sessões; sem escopo para docs gerais.

## Docs

- `docs/design-system.md`: cores, medidas e peças da interface.
- `docs/roadmap.md`: próximas features, em ordem. Marcar `[x]` ao concluir.
- `docs/plano-windows.md`: registro histórico do port para Windows.
- `docs/referencias.md`: projetos estudados e por que não foram usados como base.
