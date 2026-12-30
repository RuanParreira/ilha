# Ilha

[![CI](https://github.com/RuanParreira/ilha/actions/workflows/ci.yml/badge.svg)](https://github.com/RuanParreira/ilha/actions/workflows/ci.yml)
[![Versão](https://img.shields.io/github/v/release/RuanParreira/ilha?label=vers%C3%A3o)](https://github.com/RuanParreira/ilha/releases/latest)
[![Licença](https://img.shields.io/github/license/RuanParreira/ilha?label=licen%C3%A7a)](LICENSE)

Uma ilha dinâmica no topo da tela do Windows: música, agenda, timer, tarefas,
volume, arquivos e seus agentes de código (Claude Code e Codex) num só lugar,
sempre à mão e fora do caminho.

![A ilha aberta na aba Início, com o player, a semana e os atalhos de timer e tarefas](docs/img/ilha.png)

Feita em Rust com [libcosmic](https://github.com/pop-os/libcosmic). Roda
inteira no seu computador: **não acessa a internet** e não coleta nada
(detalhes em [Privacidade](#privacidade)).

## Download

Windows 10 ou 11, 64 bits.

1. Baixe o `IlhaSetup-<versão>.exe` mais recente em
   [Releases](https://github.com/RuanParreira/ilha/releases/latest).
2. Abra o instalador. Ele não é assinado, então o Windows pode mostrar
   "O Windows protegeu o computador": clique em **Mais informações** e depois
   em **Executar assim mesmo**.
3. Escolha se a ilha inicia junto com o Windows e conclua.

A ilha aparece no topo da tela; clique nela para abrir. Esc ou um clique
fora a recolhem. Ela também tem um ícone na bandeja do sistema (ao lado do
relógio, talvez dentro da seta ^): o clique abre a ilha, e o botão direito
mostra "Configurações" e "Encerrar a ilha".

Para atualizar, rode o instalador da versão nova: agenda, tarefas e bandeja
são mantidas. Para remover, use **Configurações > Aplicativos > Aplicativos
instalados > Ilha**.

## O que ela faz

**Fechada**, a ilha é uma pílula discreta que mostra o que está acontecendo:
a capa e as ondas da música tocando, o timer correndo, o pet do agente
trabalhando, um lembrete da agenda. Com um app ocupando o topo (maximizado ou
encaixado), ela se recolhe a um traço para não cobrir as abas; em tela cheia,
some.

**Aberta**, tem uma aba para cada coisa:

- **Início:** a semana com os dias marcados, o player e atalhos para o timer
  e as tarefas. Clicar na semana abre a agenda: calendário do mês e
  compromissos do dia. Os com horário avisam 5, 10, 15 ou 30 minutos antes
  (ou só na hora); os de dia todo avisam às 9:00.
- **Timer:** contagem simples ou pomodoro, com som do Windows no fim. A
  contagem segue visível com a ilha fechada.
- **Mixer:** volume geral, troca da saída de som e volume de cada app que
  está tocando.
- **Tarefas:** uma lista rápida de afazeres, com progresso.
- **Bandeja:** arraste arquivos do Explorador para a ilha e depois arraste-os
  para onde quiser. Ela guarda só o caminho; os arquivos não saem do lugar.
- **Agents:** aparece se você usa o Claude Code ou o Codex. Mostra um pet que
  acompanha o que o agente está fazendo (um por sessão), os tokens de hoje e
  dos últimos 7 dias e os limites do plano. Quando um turno termina, a ilha
  avisa.

Nas **configurações** (menu do ícone da bandeja ou o botão no canto da ilha
aberta) você escolhe quando a ilha se oculta, em qual monitor ela fica, a cor
de destaque, a borda, se ela fica presa ao topo ou flutuante, se a flutuante é de
vidro, se inicia com o Windows e se mostra os agents.

O player funciona com qualquer app que publique controles de mídia no Windows
(Spotify, navegadores, etc.).

## Privacidade

A ilha não faz nenhuma conexão de rede. Tudo o que ela mostra vem do próprio
Windows ou de arquivos locais:

- agenda, tarefas, bandeja e preferências ficam em `%LOCALAPPDATA%\Ilha`;
- com o vidro ligado, a ilha lê a imagem da tela atrás dela só para desenhá-lo;
  nada disso é gravado;
- capas e controles de mídia vêm das sessões de mídia do Windows;
- os dados dos agentes vêm dos logs locais em `%USERPROFILE%\.claude` e
  `%USERPROFILE%\.codex`, lidos só para contar tokens e saber o estado da
  sessão. Os limites do Codex também vêm desses logs; os do Claude, do
  próprio Claude Code (`claude -p /usage`), que consulta a sua conta. A ilha
  em si não abre nenhuma conexão.

## Compilar

Precisa do [Rust](https://rustup.rs) e das ferramentas C++ do Visual Studio
Build Tools.

```powershell
git clone https://github.com/RuanParreira/ilha
cd ilha
.\scripts\windows.ps1 install
```

O `install` compila, instala em `%LOCALAPPDATA%\Programs\Ilha`, cria o atalho
no menu Iniciar e abre a ilha. Depois de mudar o código, rode de novo. Com
`-StartOnLogin`, ela também inicia junto com o Windows.

```powershell
.\scripts\windows.ps1 start       # abre a instalação existente
.\scripts\windows.ps1 stop        # encerra a ilha
.\scripts\windows.ps1 uninstall   # remove app e atalhos, mantém os dados
.\scripts\windows.ps1 release     # gera o instalador (precisa do Inno Setup 6)
```

Testes e lint:

```powershell
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo fmt --all --check
```

O código está em `src` e os recursos (ícones e fonte) em `assets`. As cores,
medidas e peças da interface estão em
[docs/design-system.md](docs/design-system.md), e as próximas funções, em
[docs/roadmap.md](docs/roadmap.md).

## Limitações conhecidas

- Leitores de tela ainda não leem os controles da ilha (a navegação por Tab
  funciona).
- Pedidos de aprovação do Claude Code ainda não aparecem na ilha: dependem
  dos hooks do Claude no Windows, que estão no [roadmap](docs/roadmap.md).
- Os limites do plano do Claude precisam do
  [Claude Code CLI](https://code.claude.com/docs/en/setup)
  instalado. Só com o Claude Desktop, a aba Agents mostra o pet, as sessões e
  os tokens, mas não os limites.
- O instalador não é assinado, por isso o aviso do Windows ao abrir.

## Contribuir

Issues e pull requests são bem-vindos. O CI confere formatação, clippy e
testes em cada PR; rode os mesmos comandos de [Compilar](#compilar) antes
de enviar.

## História

A Ilha nasceu no Pop!_OS, como uma ilha para o desktop COSMIC, e depois foi
portada para o Windows, que hoje é o foco do projeto. A versão COSMIC foi
descontinuada; o código dela está guardado na tag
[`cosmic-final`](https://github.com/RuanParreira/ilha/tree/cosmic-final).

## Licença

Copyright (C) 2026 Ruan Parreira.

Código sob a [GPL-3.0](LICENSE): você pode usar, estudar, modificar e
redistribuir, inclusive versões alteradas, desde que elas sigam sob a GPL-3.0
com o código-fonte disponível. A fonte Poppins segue a própria licença, a
[OFL](assets/fonts/poppins/OFL.txt).

O nome **Ilha** e o ícone do projeto não fazem parte da licença: versões
modificadas distribuídas por terceiros devem usar outro nome e outro ícone.
