# Roadmap

## Feito

- [x] Layer surface no topo, sobre o painel, no lugar do relógio
- [x] Modos compacto / mídia / evento / expandido
- [x] Controles MPRIS (anterior, play/pause, próxima)
- [x] Avisos de bateria (carregando, desconectado, cheia, fraca)
- [x] Animação de mola + fade, sem tremor
- [x] Silhueta presa ao topo com orelhas côncavas
- [x] D-Bus por sinais; ~0% CPU em repouso
- [x] Início automático (serviço systemd de usuário)
- [x] Capa do álbum (`file://`) no expandido e miniatura no modo mídia
- [x] Barra de progresso com tempo atual / duração
- [x] Tolerância de 4 s antes de sair do modo mídia (sem piscar em seek)
- [x] Abre com clique, fecha com clique fora (perda de foco) ou Esc
- [x] Aviso de volume e de troca de saída de áudio
- [x] Recolhe em tela cheia (avisos ainda aparecem por cima)
- [x] Notificações na ilha (fila, pausa no hover, respeita "Não perturbe")
- [x] Clicar na notificação abre o app (`desktop-entry`)
- [x] Mini calendário na ilha expandida
- [x] Compromissos locais no calendário (`~/.local/share/ilha/agenda.json`): clicar num dia escolhe, campo para marcar (título + hora opcional), pontinho nos dias marcados, próximo compromisso na tela inicial, lembrete na ilha fechada 10 min antes e na hora (com som)
- [ ] Compromissos: repetir (toda semana/mês), editar, importar `.ics`; sincronizar (Google etc.) só se decidir dar rede à ilha
- [x] Configurações de áudio no mixer: saída, microfone e volume do microfone
- [ ] "Sons do sistema" em outra saída (não há equivalente simples no PipeWire)
- [x] Ajustes de hardware da placa (alsamixer) e sincronização automática de PCM/PCM 1 (desbalanço do fone)
- [x] Mixer de volume (geral + por app) e navegação por abas no topo da ilha
- [ ] Volume da aba do YouTube em si: só com extensão de navegador (Chrome ignora `Volume` do MPRIS e mistura todas as abas num fluxo)
- [x] Arrastar a linha do tempo pula o vídeo/música (`SetPosition`, só se o player tiver `CanSeek`)
- [x] Player redesenhado: capa grande com contorno sutil, play em círculo branco, tempo restante; volume embaixo da capa e menu suspenso para trocar a saída de áudio
- [x] Consumo do Claude Code em cards (hoje com % do cache, agora/sessão, gráfico de 7 dias; ✳ quando trabalhando)

## Próximas features

### Próximos passos (em ordem)
1. [x] **Avisos no padrão da ilha fechada** (algo à esquerda, indicador à direita, nada no meio), na largura dela (320, hoje 260) e acompanhando o hover:
   - volume: ícone do alto-falante + barrinha fina com o nível, mexendo enquanto ajusta;
   - bateria: ícone + porcentagem (verde carregando, vermelha fraca);
   - troca de saída de áudio: ícone do dispositivo + nome curto.
2. [x] **Microfone/câmera em uso**: pontinho laranja (mic) / verde (câmera) na ilha fechada, como no iPhone (ver "Sistema").
3. [x] **Timer/pomodoro** com a contagem na ilha fechada (ver "Sistema").

### Mídia
- [ ] Capa via `http(s)://` (Spotify) — exige acesso à rede; decidir antes
- [x] Escolher entre vários players (botão na página do player; a escolha cai quando outro player começa a tocar)
- [x] Ondinhas animadas na cor da capa no modo mídia
- [ ] Ondinhas seguindo o som de verdade (exige capturar o áudio do monitor da saída)

### Sistema
- [ ] ~~Brilho como aviso transitório~~ (descartado: o OSD do COSMIC já mostra)
- [x] Convivência com o OSD de volume do COSMIC: o `cosmic-osd` não tem opção para desligar (e cuida do polkit e dos diálogos de sair), então a ilha não mostra aviso de volume
- [ ] Mixer com mais de 4 apps (rolagem) e acima de 100%
- [x] Convivência com os balões do `cosmic-notifications`: desligados com `max_notifications` = `0`; só a ilha mostra
- [x] Microfone/câmera em uso (indicador de privacidade)
- [x] Timer / pomodoro com contagem regressiva na ilha fechada

### Claude Code
- [x] % do limite do plano / tempo até resetar (via `claude -p /usage`; o mascote dorme quando acaba). Não está nos logs locais. O Vorssaint (GPL, macOS) obtém rodando o próprio `claude` no protocolo de controle estruturado (`get_usage`, o mesmo dado do `/usage`): o Claude Code consulta a conta com o login dele, sem o app tocar na credencial; janelas `five_hour`, `seven_day`, `seven_day_opus`, `seven_day_sonnet`. Ele também lê `~/.claude.json` → `cachedUsageUtilization` (aqui ausente). Exige rede (feita pelo Claude Code) e rodar `claude` periodicamente: decisão do usuário. Não copiar código (GPL).
- [ ] Consumo por projeto
- [ ] Se o parser de texto do `/usage` quebrar numa atualização do Claude Code: migrar para o `get_usage` do protocolo de controle (JSON estruturado).

### Mascote do Claude
Feito: pensando, ferramenta (notebook/lápis/lupa/globo/ajudantes), esperando aprovação (hooks), compactando (vassourinha, hooks), comemorando, carinho (clique), interrompido (sentado), erro (susto), cansado (≥90%), parado, de bobeira, cochilando, touquinha (noite), dormindo (limite). Ideias, em ordem de prioridade:
- [x] **Aviso de "pronto!"**: fim do turno ou pedido de aprovação com você fora do terminal (janela focada via `zcosmic_toplevel_info`, `is_terminal` pelo `app_id`) → notificação na ilha com o mascote. Clicar só dispensa.
- [x] Clicar no aviso (ou num slime, com várias sessões) foca o terminal da sessão: `zcosmic_toplevel_manager.activate` na janela de terminal cujo título contém o `aiTitle` da sessão (o Claude Code põe esse título no terminal); sem ela, algum terminal.
- [x] Troca de pose achata o mascote por um instante (squash).
- [x] **Sessão encerrada** (`/exit`, `/clear`): hook `SessionEnd` marca `<sessão>.ended` → para de contar como ativa e o slime acena e afunda no chão; no `/clear` (motivo gravado na marca), uma vassoura passa por cima, ele brilha de limpo e dá pulinhos.
- [x] **Erro de ferramenta**: `"is_error":true` no `tool_result` → gota de suor, olhos arregalados.
- [x] **Limite quase no fim** (≥90% na sessão ou semana, via `/usage`) → cansado: olheira, suando, pula mais devagar.
- [x] **Você interrompeu**: `"text":"[Request interrupted by user` → susto com "!" e cai sentado.
- [x] **Várias sessões**: duas ou mais sessões com algo acontecendo → um slime por sessão (até 3, tons de laranja diferentes), na ilha fechada e no card "Agora" com o projeto embaixo.
- [x] **Clique no mascote** (página do Claude): pulinho corado com coração subindo.
- [x] **Compactando o contexto** (`/compact`): hooks `PreCompact`/`PostCompact` marcam `<sessão>.compacting` (o log só ganha `compact_boundary` no fim) → varre com uma vassourinha, "compactando".
- [x] **Parado há muito tempo**: 30 min → senta e boceja ("de bobeira"); 2 h → cochila sentado ("cochilando"), sem o "z", que é do limite.
- [x] **De noite** (22h às 6h): touquinha azul com pompom no lugar do brotinho.
- [ ] Limitação conhecida: não há hook de "aprovado"; aprovado um comando longo, ele segue acenando até o comando terminar.

### Bandeja de arquivos
- [x] Arrastar arquivos para a ilha (abre na bandeja) e dela para outra pasta ou app; lista persistida
- [ ] Rolagem ou grade com mais de 5 itens (hoje o resto vira "+N")
- [ ] Arrastar vários itens de uma vez para fora

### Comportamento
- [ ] Suporte a múltiplos monitores (hoje `IcedOutput::Active`)

### Configuração
- [ ] Config via `cosmic-config` (tamanhos, cores, módulos ligados, duração dos avisos) com recarga ao vivo
- [ ] Tema claro/escuro ou seguir o tema do COSMIC

### Publicação (se um dia)
- [ ] Escolher licença
- [ ] Empacotamento (`.deb` / Flatpak) e `justfile` no padrão dos apps COSMIC
- [ ] Mais testes para a lógica pura (`Spring`, `on_battery`, `strip_markup`)
