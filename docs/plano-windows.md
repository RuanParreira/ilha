# Portabilidade da Ilha para Windows

## Andamento

Primeiro incremento: workspace com pacote Windows separado, mesma revisão de
libcosmic, silhueta e animações reutilizadas, região nativa de janela baseada
no contorno e controles para abrir, recolher e sair. O pacote Linux continua
na raiz, com suas dependências e comandos de instalação preservados.

Este incremento ainda não conclui a etapa 1: validação física de múltiplos
monitores, mudanças de escala, suspensão e regressão numa sessão COSMIC
continua necessária antes de declarar suporte estável.

Bloqueio de acessibilidade encontrado: o recurso `a11y` da revisão fixada
falha em `accesskit_winit/platform_impl/windows.rs` com `E0782`, por usar
`&Window` onde o Winit atual fornece um trait. O protótipo mantém navegação
por teclado, mas o suporte aos controles em leitores de tela está pendente;
resolver antes de uma versão estável, sem atualizar dependências Linux
incidentalmente.

Validação do primeiro incremento em 15/11/2026:

- Build Windows com `--locked`, dois testes e Clippy sem avisos aprovados.
- Formatação e revisão de whitespace aprovadas.
- Janela real verificada: abertura por clique, fechamento por Esc e pelo
  botão Fechar, navegação por Tab com foco visível, ativação por Enter,
  recolhimento ao trocar de aplicativo e encerramento por Alt+F4.
- Região nativa testada em fatores 1, 1,25, 1,5 e 2, incluindo cantos e área
  externa. Isso não substitui testes físicos de mudança de DPI/monitor.
- Mesma revisão de libcosmic e mesmas versões das dependências anteriores;
  o lockfile recebeu somente o pacote Windows.
- Linux/COSMIC, suspensão e mudanças físicas de monitor/DPI não executados.

Segundo incremento: substituição da tela provisória pela composição da tela
inicial COSMIC, faixa de dias atual e timer/pomodoro com a lógica e os testes
originais. A mídia aparece como indisponível até a integração Windows.
O timer mantém a contagem na ilha recolhida; alerta sonoro ainda pendente.

Correção da renderização Windows: `ShowWindow` somente na inicialização,
reutilização da região enquanto geometria e DPI permanecem iguais, posição
reavaliada apenas nos eventos de janela e remoção do repaint nativo forçado
durante animações. Fundo nativo preto evita exposição de cor clara; conteúdo
recebe fade e só aparece quando o fundo está próximo do tamanho final,
seguindo a regra de cobertura da versão Linux.

Dez testes, Clippy e formatação aprovados. O teste nativo adicional garante que
atualizar a região não torna visível uma janela escondida. Fluidez e flashes
exigem validação visual; testes unitários não medem a percepção da animação.
Build `release` gerado e aberto no Windows. Nas aberturas observadas, o fundo
permaneceu preto durante a transição e a interface final manteve a composição
esperada. O ícone do timer é embarcado para não depender do tema de ícones do
sistema. Comparações de fluidez devem usar `--release`; não foi medido tempo
de quadro nem garantida equivalência de desempenho com COSMIC.

## Objetivo

Instalação local Windows disponível em `scripts/windows.ps1`: recompila,
atualiza o binário por usuário e cria o atalho no menu Iniciar. Início no
login é opcional por `-StartOnLogin`. Não é ainda o instalador público `.exe`
da etapa 5. O executável release usa o subsistema gráfico Windows, sem
console, e um lock no perfil impede duas instâncias sobrepostas. O arquivo
do lock pode permanecer após sair: o lock real é liberado pelo sistema.
Verificação local: havia duas versões do executável release sobrepostas;
após substituí-las, dois novos acionamentos mantiveram somente um processo
instalado. A janela instalada abriu, recolheu com Esc e abriu novamente.
Onze testes Rust, teste PowerShell e Clippy aprovados. Cabeçalho PE verificado
como subsistema gráfico Windows. Início no login depende da opção do usuário.

Abertura por clique: a janela não usa mais `WS_EX_NOACTIVATE` quando recolhida.
O Windows pode ativá-la no primeiro clique; a exibição inicial continua com
`SW_SHOWNOACTIVATE`, sem tomar foco no login. O foco anterior é lembrado na
entrada do ponteiro para devolver ao recolher por Esc. Teste nativo verifica
que ciclos de abertura/fechamento não restauram o bloqueio de ativação.
O teste de interface automatizado ativa o alvo antes de clicar; por isso não
substitui a validação manual de um clique com outro aplicativo em foco.
Após instalar essa correção, o usuário confirmou abertura no primeiro clique
com outro aplicativo em foco.

Refinamento das animações: o runtime gerava ~1250 quadros/s sem vsync
(intervalos de ~1,4 ms), trocando a região da janela várias vezes entre duas
composições do DWM. Cada quadro agora espera `DwmFlush`; medido em monitor de
180 Hz, os quadros ficaram em ~5,5 ms. O conteúdo aberto usa um progresso
próprio que inverte a partir do valor atual, em vez de reiniciar o crossfade a
cada abertura/fechamento, o que fazia o conteúdo piscar em cliques rápidos.
Teste cobre a continuidade da opacidade em alternâncias rápidas. A percepção
visual do piscar ainda depende de confirmação manual.

Moldura azul-clara: ao minimizar o app em primeiro plano, o Windows ativa a
ilha (topmost, primeira na ordem Z) e pinta a moldura nativa sobre a área
sem decoração; o renderer só redesenha o que mudou e a cor ficava até o
próximo clique. Um subclass da janela responde `WM_NCACTIVATE` sem repintar
e ignora `WM_NCPAINT`. Reproduzido e verificado com o Bloco de notas
maximizado e minimizado; o clique continuou abrindo a ilha depois disso.

`DwmFlush` foi trocado por uma espera até o próximo vblank calculada com
`DwmGetCompositionTimingInfo`, limitada a um período: sem outra mudança na
tela o `DwmFlush` pode bloquear o loop de eventos sem prazo.

Clique que não abria com outro app em foco: com a barra de tarefas no topo
da tela (e transparente pelo TranslucentTB), a `Shell_TrayWnd`, também
topmost, sobe acima da ilha quando usada. A ilha continua visível, mas
`WindowFromPoint` no centro dela devolvia a barra. Um `SetWinEventHook` em
`EVENT_SYSTEM_FOREGROUND` volta a ilha ao topo da faixa topmost a cada troca
de primeiro plano. Verificado após clicar na barra, maximizar, minimizar e
restaurar pela barra. Uma subida da barra sem troca de primeiro plano não
é coberta.

Contorno serrilhado: a silhueta vinha só do `SetWindowRgn`, binário. O
fundo do runtime passou a ser transparente (o winit já liga
`DwmEnableBlurBehindWindow` em janelas transparentes e o tiny-skia preserva
o alpha no BitBlt do softbuffer), então a borda com antialias do canvas
aparece. A região ficou 2 px maior que o contorno, só para não cortar essa
borda; ela continua definindo onde o clique chega. Conferido ampliando a
captura da ilha fechada e aberta.

Hover igual ao COSMIC: a ilha fechada cresce (40, 6) px pelas molas de
tamanho com `Motion::HOVER` (antes só +12 px de largura) e o cursor vira
mão. Medido na tela: 200×38 com o mouse em cima, 160×32 depois de sair.

Tela cheia: como no COSMIC, a ilha recolhe e anima para (120, 0) com a
mola suave; com altura zero a janela é escondida (`SW_HIDE`), sem ficar uma
topmost vazia sobre o app, e reexibida ao sair. Detecção: janela em primeiro
plano cobrindo o monitor da ilha (fora área de trabalho e barra), conferida
a cada troca de primeiro plano e a cada mudança de posição dela
(`EVENT_OBJECT_LOCATIONCHANGE`, para F11). O aviso de appbar do shell
(`ABN_FULLSCREENAPP`) foi testado e descartado: disparava pela sobreposição
transparente de tela inteira de outro app e chegava antes da troca de
primeiro plano. Verificado com janela sem borda do tamanho da tela e com
redimensionamento estilo F11; a ilha voltou a 160×32 e a abrir no clique.

Ao sair da tela cheia o Explorer reordena a barra de tarefas para o topo
depois da troca de primeiro plano, e ela voltava a cobrir a ilha (só a
folga de 2 px abaixo dos 32 px da barra recebia clique). Um hook em
`EVENT_OBJECT_SHOW`..`EVENT_OBJECT_REORDER` sobe a ilha quando a
`Shell_TrayWnd` muda; a barra emite o reorder como `OBJID_CLIENT`, então
não se filtra por objeto. `unhide` também sobe a ilha. Verificado com
`WindowFromPoint` no centro da ilha em 6 ciclos seguidos; CPU em repouso 0.

Acabamento da saída/entrada de tela cheia: indo para (190, 0) com a mola
suave, a ilha passava os últimos quadros como uma faixa larga de 1 a 4 px.
Agora o alvo é (120, 0), encolhendo para o centro do topo, e abaixo de
24 px de altura a silhueta esmaece junto com a altura (canvas próprio do
Windows; `shape.rs` não mudou). O fechamento normal não é afetado: o
balanço da mola fica perto de 30 px. Conferido em quadros capturados a cada
~45 ms durante a saída e a entrada.

Contorno claro ao sair da tela cheia do YouTube: o app ainda cobre o topo
por alguns quadros depois do aviso, antes de a barra voltar, e a ilha
começava a reaparecer meio transparente sobre a página branca. A volta agora
espera 250 ms (`RESTORE_DELAY`); voltar à tela cheia nesse intervalo cancela.
Também: transições do DWM desligadas e borda do Windows 11 sem cor
(`DWMWA_TRANSITIONS_FORCEDISABLED`, `DWMWA_BORDER_COLOR`), porque a janela
do winit tem `WS_CAPTION` e o `SW_SHOW` da volta podia ser animado com
moldura. Conferido com uma janela branca saindo de tela cheia para
maximizada: a ilha só aparece depois da barra.

Ferramenta de Captura: a camada dela é topmost, cobre o monitor e fica em
primeiro plano, então contava como tela cheia (a ilha esmaecia por cima da
camada) e o hook de primeiro plano subia a ilha acima dela. Agora uma
janela topmost em primeiro plano (exceto a barra de tarefas) não conta como
tela cheia e a ilha não sobe acima dela; fica visível, embaixo da camada.
Conferido com `ms-screenclip:`: ilha visível abaixo das duas janelas da
captura; ao fechar, volta ao topo sobre a barra. Tela cheia comum segue
escondendo.

Revisão do app Windows (duas camadas), correções:

- Gancho de posição (F11) só para o processo da janela da frente, refeito a
  cada troca de primeiro plano. Global, recebia cada movimento do cursor:
  78 ms de CPU em ~8 s de mouse andando; agora 0 com app nativo à frente e
  ~31 ms em 23 s no pior caso medido (app Electron à frente). O aviso
  `ABN_FULLSCREENAPP` foi retestado como gatilho e não chegou, nem com
  `MarkFullscreenWindow`.
- Bug achado no teste de partida: ao sair da tela cheia, o primeiro quadro
  da mola tem altura < 1 e o `layout` escondia a janela de novo; escondida,
  não recebia quadros e ficava invisível até a próxima tela cheia. Esconder
  agora é decisão do app (`fullscreen` e altura < 1), não só da altura.
- Partida com app já em tela cheia: a janela nasce escondida, sem piscar.
- Contador do timer centrado na altura atual (hover de 38 px).
- `show()`/`unhide()` removidos: a janela começa marcada como invisível e o
  `layout` mostra.

Verificado: F11, 12 ciclos de tela cheia com tempos aleatórios, partida em
tela cheia (nenhum quadro visível, volta ao sair), Ferramenta de Captura,
clique para abrir; 13 testes, Clippy e fmt.

Entregar uma versão Windows preservando o aplicativo COSMIC, sua identidade
visual e sua instalação. Manter um repositório, compartilhar lógica quando
houver uso real nas duas versões e distribuir instaladores separados.

Alvo inicial: Windows 11 x64. Compatibilidade com outras versões e arquiteturas
dependerá de validação específica.

## Organização incremental

```text
ilha/
├── Cargo.toml                 # pacote Linux atual + workspace
├── Cargo.lock
├── src/                       # aplicativo COSMIC preservado inicialmente
├── data/ilha.service
├── crates/
│   └── ilha-core/             # lógica efetivamente usada pelos dois aplicativos
├── apps/
│   └── ilha-windows/          # aplicativo e integrações Windows
├── packaging/
│   ├── linux/
│   └── windows/
└── .github/workflows/
```

Não mover todo o aplicativo Linux durante a criação do workspace. Preservar
`cargo install --path . --locked`, o binário `ilha` e o serviço existente.
O executável Windows terá o nome `ilha-windows.exe`.

Usar seleção explícita de pacote nos builds e testes de cada sistema.
Não exigir que os dois aplicativos compilem no mesmo sistema com
`cargo build --workspace`. Manter toolchain e dependências fixadas; não
atualizar libcosmic como parte incidental da portabilidade.

## Etapa 1 — Janela Windows e viabilidade gráfica

1. Verificar Rust, linker MSVC e Windows SDK disponíveis.
2. Criar o workspace e o pacote Windows sem extrair lógica ainda.
3. Testar primeiro a revisão atual de libcosmic com janela convencional,
   recursos adequados ao Windows e sem layer-shell. Se houver bloqueio,
   registrar a causa antes de escolher Iced diretamente ou outra solução.
4. Implementar a ilha vazia, transparente, sem bordas e centralizada no topo.
5. Preservar o desenho e as animações existentes conforme a compatibilidade
   permitir. Integrar APIs Win32 apenas onde necessário.
6. Resolver foco, região clicável, escala por monitor, fechamento e saída
   explícita do aplicativo.

Critério de conclusão: ilha abre e fecha por clique/Esc, não bloqueia cliques
fora da forma, não rouba foco quando está fechada e continua posicionada após
mudança de escala ou monitor. Validar escalas 100%, 125%, 150% e 200% quando
disponíveis, além de mudança de resolução e conexão/desconexão de monitor.
Definir e testar o comportamento sobre aplicativos em tela cheia; não prometer
equivalência com a camada Overlay do Wayland.

Não portar todas as telas antes dessa validação. Comparar consumo parado e
durante animações; evitar redesenho contínuo em repouso.

## Etapa 2 — Primeira versão útil: Agents e pets

1. Extrair para `ilha-core` os tipos normalizados dos agentes e a lógica
   necessária de consumo, sessões e atividade, preservando testes.
2. Remover da lógica compartilhada dependências de cores, widgets e desenho
   COSMIC somente quando necessário; renderização permanece nas interfaces.
3. Adaptar descoberta de diretórios Windows, mantendo `CODEX_HOME` e outras
   configurações existentes quando aplicáveis. Não depender de `HOME`/XDG.
4. Portar leitura incremental dos históricos locais de Codex e Claude,
   validando os formatos e caminhos efetivamente disponíveis no Windows.
5. Renderizar pets, poses e página Agents com os mesmos comportamentos.
6. Adaptar hooks separadamente: shell Unix, `shlex.quote`, `O_NOFOLLOW` e
   permissões POSIX não podem ser presumidos no Windows. Garantir que o
   gravador e o leitor usem o mesmo diretório de eventos.

Critério de conclusão: sessão real atualiza consumo e pose, múltiplas sessões
permanecem separadas e arquivos ausentes ou incompletos não derrubam a ilha.
O aplicativo funciona sem hooks; estados que dependem deles só entram após
validação. Preservar hooks alheios, backups e privacidade dos eventos.

## Etapa 3 — Recursos locais

Portar calendário, agenda e timer/pomodoro. Separar regras de desenho apenas
nos módulos que precisarem disso. Usar diretórios Windows apropriados para
dados e cache, sem migrar nem sobrescrever dados Linux.

Critério de conclusão: agenda persiste após reiniciar, falha de gravação não
perde dados existentes e timer mantém comportamento correto após suspensão.
Adaptar som do timer, sem depender de `pw-play`.

## Etapa 4 — Integrações Windows

Implementar em incrementos independentes:

1. Mídia e controles por APIs de sessões de mídia do Windows.
2. Volume, mudo, dispositivos e mixer por APIs de áudio do Windows.
3. Bateria e alimentação por APIs de energia.
4. Detecção de tela cheia e foco de aplicativos, respeitando restrições do
   Windows para ativação de janelas.
5. Bandeja de arquivos, incluindo caminhos com espaços, Unicode e unidades.

Notificações de outros aplicativos e indicadores de câmera/microfone exigem
investigação própria de APIs, permissões e empacotamento. Não fazem parte da
primeira versão. Não apresentar indicadores sem uma fonte confiável.
Controles ALSA não têm correspondência genérica garantida no Windows;
disponibilizar somente controles realmente suportados.

## Etapa 5 — Instaladores e GitHub Releases

Durante desenvolvimento, usar executável Windows portátil. Após estabilizar:

- Windows: instalador `.exe`, preferencialmente por usuário, com remoção e
  opção de iniciar no login; preservar dados em atualizações.
- Pop!_OS/COSMIC: pacote `.deb` com dependências e serviço de usuário; a
  instalação do pacote não deve executar configuração COSMIC na conta root
  nem modificar automaticamente o relógio do painel.
- Revisar licença do projeto e das dependências antes de distribuir binários.

Criar CI para testar o núcleo compartilhado nos dois sistemas e compilar cada
aplicativo no seu sistema. Fixar versões das imagens de build e do Rust,
compilando com `--locked`. Linux exige bibliotecas de desenvolvimento próprias;
compilação em runner Linux não valida a interface COSMIC.

Uma tag de versão dispara builds e empacotamento. Publicar os arquivos e seus
hashes SHA-256 em uma release em rascunho. A publicação final exige autorização
e teste dos pacotes em instalações limpas. Assinatura Windows será avaliada
antes da distribuição pública; arquivos sem assinatura podem gerar avisos.

Exemplo de arquivos de uma release:

```text
ilha-0.2.0-windows-x64-setup.exe
ilha-0.2.0-popos-cosmic-amd64.deb
SHA256SUMS
```

Enquanto houver diferença de recursos, informar explicitamente o que cada
versão suporta e identificar Windows como experimental.

## Validação e preservação do Linux

- Manter os testes existentes e adicionar testes pequenos para lógica nova,
  caminhos, leitura de logs e persistência, conforme cada módulo for portado.
- Rodar formatação, testes e Clippy nos pacotes compatíveis de cada sistema.
- Validar visualmente no Windows e numa sessão COSMIC real, incluindo
  abertura, fechamento, agentes, suspensão e inicialização no login.
- Não prometer regressão zero sem executar a versão Linux. Registrar quando
  essa validação estiver pendente.
- Não fazer commit, push, tag ou publicação sem autorização correspondente.

## Primeira entrega de implementação

Workspace mínimo, aplicativo Linux preservado e protótipo Windows da ilha
vazia com foco, transparência, região clicável e animação validados. A escolha
final da stack gráfica depende dessa prova. Agents e pets entram em seguida.
