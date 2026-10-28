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
- [x] Atraso de 150 ms no hover
- [x] Aviso de volume e de troca de saída de áudio
- [x] Recolhe em tela cheia (avisos ainda aparecem por cima)
- [x] Notificações na ilha (fila, pausa no hover, respeita "Não perturbe")

## Próximas features

### Mídia
- [ ] Capa via `http(s)://` (Spotify) — exige acesso à rede; decidir antes
- [ ] Clicar/arrastar na barra de progresso para pular (`SetPosition`)
- [ ] Escolher entre vários players
- [ ] Visualizador/ondas simples enquanto toca

### Sistema
- [ ] Brilho como aviso transitório
- [ ] Decidir convivência com o OSD de volume do COSMIC (hoje os dois aparecem)
- [ ] Clicar na notificação abre o app (só via `desktop-entry`; ações reais exigem ser o servidor)
- [ ] Decidir convivência com os balões do `cosmic-notifications` (hoje os dois aparecem)
- [ ] Microfone/câmera em uso (indicador de privacidade)
- [ ] Timer / pomodoro com contagem regressiva na ilha fechada
- [ ] Clique no relógio abre calendário (o painel perdeu o do applet de tempo)

### Comportamento
- [ ] Suporte a múltiplos monitores (hoje `IcedOutput::Active`)

### Configuração
- [ ] Config via `cosmic-config` (tamanhos, cores, módulos ligados, duração dos avisos) com recarga ao vivo
- [ ] Tema claro/escuro ou seguir o tema do COSMIC

### Publicação (se um dia)
- [ ] Escolher licença
- [ ] Empacotamento (`.deb` / Flatpak) e `justfile` no padrão dos apps COSMIC
- [ ] Testes para a lógica pura (`Spring`, `on_battery`, `date_pt_br`)
