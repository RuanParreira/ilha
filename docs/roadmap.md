# Roadmap

Lista viva das próximas features da ilha, na ordem em que vamos
fazer. Marque `[x]` ao concluir e anote a versão em que saiu. Ideias novas
entram em "Depois"; o detalhe técnico de cada etapa fica em
[plano-windows.md](plano-windows.md).

## 1. Agents (Claude Code e Codex)

Os agents são lidos dos logs locais (`%USERPROFILE%\.claude\projects` e
`%USERPROFILE%\.codex\sessions`), então valem o CLI, a aba Code do Claude
Desktop e o Codex (CLI, app e extensão). Conversas comuns do Claude Desktop e
sessões na nuvem não deixam log local e ficam de fora. Sem logs, a aba não
aparece e nada roda.

- [x] **Fase 1: aba Agents.** Mascote ao vivo, um pet por sessão, limites do
      plano (`claude -p /usage`), tokens de hoje e barras de 7 dias, seletor
      Claude/Codex.
- [x] **Fase 2: ilha fechada.** Slime trabalhando na ilha recolhida (um por
      sessão, até 3) e aviso de "pronto!" quando o turno termina com você fora
      do terminal/app. Fecha a 0.2.0.
- [ ] **Fase 3: hooks no Windows.** `ilha-windows.exe --hook <tipo>` grava as
      marcas de "esperando aprovação", "compactando" e "sessão encerrada" em
      `%LOCALAPPDATA%\Ilha\claude` (a ilha já observa essa pasta), sem
      `jq`. Instalar e remover pela janela de configurações. Os hooks são
      opcionais: sem eles, só esses três estados não aparecem.
- [ ] **Fase 4: focar a sessão.** Clicar no aviso ou num slime traz o terminal
      ou o app da sessão para a frente (`SetForegroundWindow` tem restrições).
- [x] Aba Agents aparecer sem reiniciar a ilha quando o Claude Code/Codex for
      instalado depois.

## 2. Janela de configurações

Janela separada, normal (com borda e na barra de tarefas), aberta pela
botão no canto da ilha aberta e pelo item "Configurações" no menu do ícone da
bandeja (clique direito, ao lado de "Encerrar a ilha"). Preferências em
`%LOCALAPPDATA%\Ilha\config.json`, aplicadas ao vivo (`src/settings.rs`).

- [x] Botão na ilha e item "Configurações" no menu da bandeja.
- [ ] Atalho "Configurações da Ilha" no menu Iniciar. Como só roda uma ilha por
      vez, ele avisa a ilha aberta para mostrar a janela.
- [x] **Ocultação:** "nunca", "inteligente" (padrão) e "sempre". Inteligente = janela com o topo sob a ilha no
      monitor da ilha (com a barra de tarefas embaixo, ela cobre as abas do
      Chrome). Oculta, vira só a ponta da ilha no topo (140×8, sem orelhas),
      que não cobre as abas; o mouse nela traz a pílula de volta, e avisos
      (agent pronto, timer, agenda) a mostram. Não usar appbar
      (`SHAppBarMessage`): reservaria a largura inteira da tela. Em tela
      cheia ela some em qualquer das três.
- [ ] **Posição da ilha** no topo: esquerda, centro ou direita. Nas laterais
      (vertical) seria redesenhar pílula, bolinha e páginas; fica para depois.
- [x] **Monitor** da ilha com dois ou mais monitores; desconectado o
      escolhido, ela fica no principal até ele voltar.
- [x] **Borda** da ilha (desligada por padrão).
- [x] **Estilo da ilha:** presa ao topo (padrão) ou **flutuante**, solta da
      borda, como nos Macs novos.
- [x] **Vidro** na flutuante (desligado por padrão): mostra o que está atrás da
      ilha. Sem placa de vídeo, ou com os efeitos de transparência do Windows
      desligados, ela volta ao preto.
- [x] **Cor de destaque:** seis tons prontos, azul por padrão.
- [x] **Iniciar com o Windows:** o mesmo atalho que o instalador cria.
- [x] **Desativar os agents** (esconde a aba e para de ler os logs).
- [ ] **Hooks do Claude:** instalar/remover com um clique (fase 3 dos agents).
- [ ] **Personalizar o Início:** escolher o que aparece na tela inicial, como
      o despertador/timer ou os agents.

## 3. Notificações do sistema

- [ ] Mostrar na ilha as notificações dos outros apps do Windows. Exige
      investigar a API (`UserNotificationListener`), a permissão do usuário e
      se funciona sem empacotamento (MSIX). Não mostrar nada sem uma fonte
      confiável.

## Depois

- Analisar com o uso. Pendências antigas que continuam valendo: trocar a
  saída de áudio pelo Mixer, leitor de tela (`a11y`), avisos de bateria e
  volume na ilha fechada, compromissos que repetem e edição de compromissos.
