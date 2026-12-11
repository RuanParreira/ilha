# Ilha

Uma ilha dinâmica no topo da tela, para Windows 10/11 (64 bits) e para o
COSMIC desktop (Pop!_OS). Feita em Rust com libcosmic.

## Download (Windows)

1. Baixe o `IlhaSetup-<versão>.exe` da versão mais recente em
   [Releases](https://github.com/RuanParreira/ilha/releases/latest).
2. Abra o instalador. O instalador não é assinado; se o Windows mostrar
   "O Windows protegeu o computador", clique em **Mais informações** e depois
   em **Executar assim mesmo**.
3. Escolha se a ilha inicia junto com o Windows e conclua. Ela aparece no
   topo da tela; clique nela para abrir.

Para atualizar, rode o instalador da versão nova: agenda, tarefas e bandeja
são mantidas. Para remover, use Configurações > Aplicativos > Aplicativos
instalados > Ilha.

A versão COSMIC está pausada; o foco agora é o Windows. Ela é compilada a
partir do código: veja
[COSMIC: instalar / atualizar](#cosmic-instalar--atualizar).

## Windows: o que a ilha faz

A ilha fica no topo da tela, com o contorno e as molas da versão
COSMIC. Clique para abrir; Esc ou a perda de foco recolhem a ilha. Alt+F4
com ela aberta encerra. Não usa serviço de sistema Windows.
A tela inicial usa a composição da versão COSMIC, com faixa de dias e timer.
Clique na faixa de datas para abrir o calendário mensal: setas mudam o mês,
os dias podem ser selecionados e **Hoje** retorna à data atual. Na agenda ao
lado, **+ Novo compromisso** abre uma linha com título, relógio e **×**.
Sem clicar no relógio o compromisso é de dia todo; com ele, aparecem os
campos de hora e minuto e o chip de antecedência, que alterna entre 10, 15,
30 e 5 minutos antes ou sem aviso. Enter salva e Esc fecha o formulário; o
**×** de cada cartão remove o compromisso. Os compromissos ficam somente
neste computador, em `%LOCALAPPDATA%\Ilha\agenda.json`, e os dias marcados
recebem um ponto. Compromissos com horário avisam na antecedência escolhida
e na hora; os de dia todo avisam uma vez a partir das 9:00. Vários avisos
entram em fila, e o cursor sobre a ilha segura o aviso atual. Abrir a ilha
durante um aviso mostra o calendário no dia de hoje. A lista do dia ganha uma
barra fina quando há mais itens do que cabem. Falhas de leitura ou gravação
aparecem na tela e preservam os dados.
A aba **Tarefas** guarda uma lista simples: Enter no campo adiciona no topo,
o marcador conclui e o **×** remove. O resumo mostra pendentes e progresso;
**Limpar feitas** aparece com duas ou mais concluídas e as tira; sem elas,
**Limpar tudo** aparece com cinco ou mais tarefas e pede um segundo clique
para confirmar. A lista fica em `%LOCALAPPDATA%\Ilha\tarefas.json`.
O timer local permite pausar, retomar, cancelar e usar pomodoro; ao recolher,
a contagem permanece visível. O término usa o som de lembrete do Windows.
O player usa as sessões de mídia do Windows: faixa, artista, álbum, capa,
reproduzir/pausar, anterior/próxima e barra de posição. Controles não
oferecidos pelo aplicativo ficam desabilitados; streams sem duração não têm
seek. Com mais de uma sessão, clique no nome do aplicativo para trocar o
player. Na ilha recolhida, mídia tocando mostra capa e barras animadas;
o timer continua tendo prioridade e tela cheia mantém a ilha escondida.
Ao pausar ou avançar, o modo compacto tolera até 4 s de interrupção antes de
recolher, como no Linux, evitando encolhidas durante seek e troca de faixa.
No hover, a capa cresce de 24 para 28 px e a wave ganha 12% de altura,
acompanhando a mola da ilha. A wave usa a cor de destaque da capa, com azul
como fallback para imagens neutras. O novo hover respeita a preferência de
animação do Windows consultada ao iniciar; o ritmo das barras não muda.
Somente aplicativos que publicam controles de mídia no Windows aparecem.
As capas vêm do Windows; a ilha não busca imagens na internet.
A bandeja recebe arquivos e pastas arrastados do Explorador. Aproximar o
arquivo da ilha abre a aba **Bandeja**; cancelar o arrasto recolhe a abertura
automática. A entrada guarda somente referências: os originais continuam
nas suas pastas. A lista persiste em `%LOCALAPPDATA%\Ilha\bandeja.json`,
inclusive depois de reiniciar o PC, e não tem limite: os cartões ficam numa
fileira com rolagem lateral (a roda do mouse também rola). Arraste um item
da bandeja para uma pasta como no Explorador: no mesmo disco ele é movido,
em outro disco é copiado (Shift força mover; Ctrl, copiar). Depois disso o
item sai da lista, e cancelar o arrasto o mantém. Um clique marca o item; arrastar a partir
de um espaço vazio da bandeja desenha um retângulo e marca os cartões que ele
cobre, como na área de trabalho (clique no vazio desmarca); arrastar um item marcado leva todos os
marcados juntos. Depois de soltar, a ilha continua aberta enquanto sobrar
item e fecha com um clique fora dela. **×** e **Limpar** (que aparece com
cinco ou mais itens) retiram somente
referências, sem apagar os arquivos. Itens cujo
arquivo foi apagado ou movido fora da ilha saem da lista ao abri-la. Anexos
virtuais sem caminho de arquivo local ainda não são aceitos.
A aba **Mixer** mostra o volume geral, o nome da saída padrão e uma linha
por app tocando som agora, com slider e mudo. Sessões do mesmo app viram uma
linha só; os sons do sistema ficam de fora. A ilha relê o estado a cada
segundo, só com a aba aberta. Os chips de saída trocam o dispositivo de som
padrão do Windows.
A aba **Agents** aparece quando há logs do Claude Code ou do Codex neste
computador (`%USERPROFILE%\.claude` e `%USERPROFILE%\.codex`). Ela mostra o
mascote com o que o agente está fazendo, um pet por sessão quando há várias, os tokens de
hoje com as barras dos últimos 7 dias e, no Claude, a sessão e a semana do
plano (consultadas com `claude -p /usage`, sem janela de console). Clique no
mascote para um carinho. Com um agente trabalhando, a ilha fechada mostra o
mascote (um pet por sessão, até 3) com o tempo e os tokens do turno, ou
bolinhas quando várias sessões trabalham; clicar nela abre a aba Agents.
Quando um turno termina ou pede aprovação, a ilha fechada avisa por 6 s, a
menos que você já esteja no terminal/editor da sessão (ou no app, para
sessões do Claude Desktop e do Codex).
Leitores de tela ainda não têm suporte aos controles: habilitar `a11y` na
revisão atual falha no adaptador Windows de `accesskit_winit` com `E0782`.
Os botões podem ser percorridos por Tab; Esc recolhe a ilha.
Use `--release` para avaliar a fluidez: o renderer em modo de desenvolvimento
não representa o desempenho da versão distribuída.

## Windows: desenvolvimento

A versão Windows está em `apps/ilha-windows`, no mesmo workspace. O pacote
`ilha` e sua instalação no Pop!_OS continuam na raiz. Alvo inicial: Windows 11 x64.

Com Rust e as ferramentas C++ do Visual Studio Build Tools instalados:

```powershell
cd C:\Projetos\ilha
.\scripts\windows.ps1 install
```

O comando compila, instala ou atualiza em `%LOCALAPPDATA%\Programs\Ilha`,
cria o atalho **Ilha** no menu Iniciar e abre o aplicativo sem console.
No uso diário, abra pelo atalho; não precisa manter PowerShell ou Cargo
rodando. Depois de alterar o código, repita `install`, como a reinstalação
seguida de restart no Linux. A atualização reinicia a ilha e zera o timer
em memória; uma falha de compilação preserva a instalação anterior.

Para iniciar automaticamente ao entrar na conta, instale com:

```powershell
.\scripts\windows.ps1 install -StartOnLogin
```

Essa opção cria um atalho na pasta Inicializar do usuário. Atualizações
preservam a opção existente. Para desativar, remova o atalho Ilha dessa pasta.

```powershell
.\scripts\windows.ps1 start      # abrir a instalação existente
.\scripts\windows.ps1 stop       # encerrar versões deste projeto/instalação
.\scripts\windows.ps1 uninstall  # remover aplicativo e atalhos; manter dados
```

Instalador para distribuir (precisa do Inno Setup 6, `winget install JRSoftware.InnoSetup`):

```powershell
.\scripts\windows.ps1 release                  # versão atual
.\scripts\windows.ps1 release -Version 0.2.0   # muda a versão e gera
```

Gera `target\installer\IlhaSetup-<versão>.exe`. Quem já tem a ilha roda o
instalador novo para atualizar; os dados são mantidos.

O executável já inclui o runtime do Visual C++. O instalador não é assinado:
o Windows mostra "Fornecedor desconhecido" (Mais informações, Executar assim mesmo).

Para desenvolvimento, `cargo run --release -p ilha-windows --locked` ainda
funciona, mas não instala. Ctrl+C interrompe o comando no terminal; para
encerrar o aplicativo gráfico, use Alt+F4 com a ilha aberta ou
`.\scripts\windows.ps1 stop`. A ilha permite uma
instância por usuário, inclusive entre a versão instalada e a do projeto.

```powershell
cargo test -p ilha-windows --locked
cargo clippy -p ilha-windows --all-targets --locked -- -D warnings
cargo fmt --all --check
powershell.exe -NoProfile -File scripts/test_windows.ps1
```

Consulta opcional às sessões reais do Windows (somente leitura):

```powershell
cargo test -p ilha-windows --locked media::tests::live_session_snapshot -- --ignored --nocapture
```

Compile cada aplicativo no seu sistema, selecionando seu pacote; não use
`cargo build --workspace` para compilar simultaneamente os aplicativos Linux
e Windows. Etapas e critérios: [plano Windows](docs/plano-windows.md).

## COSMIC: instalar / atualizar

> Pausada: o foco atual é a versão Windows. O código segue aqui e a versão
> COSMIC volta no futuro, mas pode não compilar com as mudanças recentes.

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

## Licença

Código sob a [GPL-3.0](LICENSE): você pode usar, estudar, modificar e
redistribuir, inclusive versões alteradas, desde que elas sigam sob a GPL-3.0
com o código-fonte disponível. A fonte Poppins segue a própria licença, a
[OFL](data/fonts/poppins/OFL.txt).

O nome **Ilha** e o ícone do projeto não fazem parte da licença: versões
modificadas distribuídas por terceiros devem usar outro nome e outro ícone.
