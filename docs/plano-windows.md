# Portabilidade da Ilha para Windows

> Registro histórico do port. A versão COSMIC citada aqui foi removida do
> repositório e fica guardada na tag `cosmic-final`; os módulos que eram
> compartilhados agora estão em `src`.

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

Player Windows: adaptador GSMTC (`Windows.Media.Control`) observa mudanças de
sessão, metadados e reprodução. A thread do adaptador mantém o apartment
WinRT, executa comandos e decodifica capas; o loop da interface não espera
essas operações. Os handlers são removidos ao trocar/encerrar sessões.
Consulta de fallback a cada 10 s cobre eventos ausentes. A UI atualiza a
posição apenas enquanto a mídia toca e anima as barras do modo recolhido
somente quando visíveis. Reutiliza `wave.rs` sem alterar o código Linux.

Recursos: capa local fornecida pelo Windows, faixa/artista/álbum, play/pause,
anterior/próxima, seek quando suportado e seleção entre sessões. O destino
do comando é a sessão escolhida; seek valida os metadados novamente e rejeita
uma faixa diferente da que estava sendo arrastada. GSMTC não expõe um ID de
faixa universal; faixas com metadados idênticos permanecem uma limitação.
Capas têm limite de bytes e dimensões, são recortadas em quadrado e guardadas
em memória por sessão/faixa. Não há download de capas nem registro dos títulos.

Quando a sessão não fornece capa, o adaptador tenta a logo registrada no Windows
por `AppInfo::GetFromAppUserModelId().DisplayInfo().GetLogo()`, usando o mesmo
decodificador e limites da capa. Sem imagem válida, o ícone musical é embarcado
no executável e não depende de tema Linux. A consulta nativa encontrou uma
sessão do WhatsApp Desktop sem miniatura; a leitura da logo registrada foi
validada separadamente após o áudio terminar. O diagnóstico ignorado
`live_art_diagnostics` informa somente aplicativo, estado, tamanho, formato e
sucesso de decodificação, sem títulos ou conteúdo das conversas.

Logos de aplicativos têm as margens transparentes removidas e são centralizadas
sem alterar a proporção. O arquivo registrado do WhatsApp tinha grande margem,
deixando a marca pequena na ilha; o recorte foi conferido com a imagem local.
Capas de mídia mantêm o recorte anterior. Dois testes cobrem logos quadradas e
retangulares, imagens vazias, transparentes e opacas.

Acabamento do player aberto: área da imagem de 96 px; capas preenchem essa
área, enquanto logos de aplicativos ocupam 46% dela (cerca de 44 px),
centralizadas sobre fundo discreto e borda fina. No modo recolhido, a logo
continua preenchendo sua área de 20 px. Play/pause recebeu fundo circular;
os controles indisponíveis mantêm a indicação visual e não recebem comandos.
O seletor usa `AppDisplayInfo.DisplayName` em vez do AUMID técnico.

Player equilibrado com as seções laterais: título de 14 px e uma única linha
secundária de 11 px, priorizando artista e usando álbum quando não há artista.
Play/pause ocupa 30 px; anterior/próxima, 24 px cada. O seletor fica na mesma
linha dos controles, eliminando o rodapé separado e mantendo o conteúdo na
altura da capa de 96 px. Seu ícone de troca tem 10 px e o nome tem 11 px,
limitado ao espaço restante com reticências para nomes longos. Usa o estilo
transparente da interface, sem caixa ou borda fixa e sem tooltip. A composição
e a troca entre Chrome e WhatsApp foram conferidas na janela real, com e sem
artista; a seleção inicial foi restaurada e a captura encerrada. Clippy
aprovado; a suíte de lógica não foi repetida neste acabamento visual.

O calendário da tela inicial Windows mantém o visual original, conforme
preferência do usuário: mês abreviado, sete dias centrados na data atual,
dia atual em azul com número de 20 px e ponto de 4 px abaixo. A proposta de
mês por extenso, ano e fundo azul foi descartada. Não houve alteração nas
regras de datas.

Calendário mensal e agenda Windows (17/11/2026): clicar na faixa abre a página
de 672×296 px, mantendo a largura da ilha. A grade compartilhada de seis
semanas fica à esquerda; mês/ano, setas, botão Hoje e seleção de dia seguem a
composição COSMIC. À direita ficam o dia escolhido, a lista com rolagem e o
formulário de título e hora opcional. Enter ou + adiciona; × remove. O
calendário compacto preserva a composição anterior e marca os dias com agenda.
A região nativa acompanha a altura; o conteúdo é montado no tamanho final da
página, sem redimensionar a superfície por quadro.

O adaptador `calendar_panel.rs` reutiliza tipos, ordenação, parse de horários e
lembretes de `src/agenda.rs`. A agenda Windows é independente da Linux e fica
em `%LOCALAPPDATA%\Ilha\agenda.json`. Os métodos adicionais de leitura e
gravação por caminho são compilados somente no Windows; os métodos e caminhos
anteriores do Linux permanecem iguais. A gravação sincroniza um temporário
antes de substituir o arquivo. Alterações só entram na memória e limpam o
rascunho após sucesso. Arquivo inválido bloqueia gravações nessa execução para
evitar substituí-lo por uma agenda vazia, com erro visível na interface.
Serde, serde_json e tracing já existiam no workspace; não houve atualização de
versões no lockfile.

Lembretes são verificados a cada minuto enquanto houver compromissos pendentes,
ou no tique já existente do timer. O primeiro aviso vem 10 min antes; na hora
há som do Windows e aviso na ilha recolhida. Aberta, só o som é emitido na
hora. Compromissos sem horário não têm alarme. A janela de recuperação após
suspensão é de 5 min, como no COSMIC; quando vários vencem juntos, o aviso
visual mostra o último. O aviso do timer tem prioridade e tela cheia continua
escondendo a ilha.

Validação: 55 testes aprovados, quatro diagnósticos nativos ignorados, Clippy e
formatação aprovados. Testes cobrem virada de ano, limites de navegação,
seleção, troca de tamanho, preservação de rascunho, gravação/substituição,
leitura após salvar, remoção, hora inválida, arquivo danificado e falha de
gravação, além de lembretes sem repetição e eventos antigos após suspensão.
Na janela real foram conferidos abertura pela faixa, navegação, seleção, Hoje
e retorno ao início; o problema inicial de largura da faixa foi corrigido.
A instalação release foi atualizada e a captura encerrada. Não foram criados
compromissos na agenda pessoal durante a conferência. Alarme ao vivo,
suspensão física e regressão Linux/COSMIC ainda não foram executados.

Acabamento da área de compromissos: o cabeçalho usa número de 32 px e dia da
semana de 14 px, alinhado ao topo da grade. Sem registros, a lista ocupa só
26 px e mostra "Nenhum compromisso". O título do compromisso ocupa uma linha
inteira; abaixo ficam "Hora (opcional)" e o botão Adicionar, que substitui o +
e só fica disponível com título preenchido e agenda apta a salvar. Campos têm
fundo mais discreto, contorno fino e foco azul. A janela real foi conferida
vazia e com foco no formulário; Clippy e formatação aprovados. Instalação
release atualizada. Não foram inseridos dados na agenda pessoal nem repetida
a suíte de lógica neste acabamento visual.

Seletor de horário: o campo de texto foi substituído por "Sem horário" com
ícone de relógio. Ao clicar, ativa o horário local atual em `HH : MM`, sem
segundos, com dois campos digitáveis para horas e minutos. As setas foram
removidas a pedido do usuário. O × desse controle limpa
somente o horário do rascunho, mantendo o compromisso como dia todo; não remove
um item salvo. Cada campo aceita até dois dígitos, de 00 a 23 para hora e de
00 a 59 para minutos. Apagar temporariamente uma parte não esconde os campos
nem permite salvar horário incompleto. O formato persistido permanece igual.
Foram aprovados 56 testes e Clippy; o teste cobre preenchimento atual, edição
parcial, valores inválidos e retorno a dia todo. A instalação release foi atualizada
e conferida por hash, com uma instância ativa. Depois que o usuário abriu o
calendário, foram conferidos na janela real a ativação, a digitação separada
de hora e minutos e o retorno a "Sem horário" pelo ×. O formulário
foi restaurado sem salvar compromisso; a captura foi encerrada após o teste.

Simplificação posterior do calendário: o ano deixa de se repetir no cabeçalho
quando já aparece no detalhe do dia. Se o mês navegado pertence a outro ano,
o cabeçalho mantém a referência necessária, sem alterar a seleção de data.
O formulário reúne "Novo compromisso", horário opcional e Adicionar em um
único contorno discreto. A ação Adicionar não tem caixa permanente, e os campos
de hora e minutos continuam digitáveis, com contorno azul somente no foco.
A composição foi conferida na janela real nos estados sem horário, com horário
e com foco; o formulário foi restaurado sem salvar compromisso e a captura
encerrada. Clippy e formatação aprovados, instalação release atualizada. A
suíte de lógica não foi repetida nesta alteração de apresentação.

As dicas do player usam texto de 11 px, fundo cinza escuro, contorno discreto
e cantos de 5 px. Aparecem após 450 ms, acima do controle com intervalo de
6 px, para preservar a barra de progresso. A dica de duração ainda não
disponível e a dica "Trocar player" no seletor de aplicativo seguem o mesmo
estilo. As dicas de anterior, pausa e próxima foram
conferidas na janela real; a captura foi encerrada após a checagem. Clippy
aprovado e instalação release atualizada. A suíte de lógica não foi repetida
para esta mudança visual.

O título do player usa rolagem dentro da própria linha ao passar o mouse,
substituindo o balão de texto completo. O widget mede o texto com o renderer
existente; títulos que cabem não rolam. Aguarda 700 ms, desloca a 28 px/s e
para no fim para leitura. Ao sair com o mouse, trocar o título ou mudar a
largura, volta ao início. Usa recorte na linha e solicita quadros somente
enquanto há deslocamento, sem acrescentar um tique global. Reutiliza o texto
e a fonte existentes, sem novas dependências. Respeita a preferência de
animações do Windows consultada ao criar o widget; com animações desativadas,
a roda do mouse permite ler o restante manualmente. Esse caminho de movimento
reduzido ainda não foi conferido visualmente.

As demais dicas aceitam texto dinâmico, limitado a 320 px de largura com
quebra de linha. A barra mostra posição atual e duração no formato `8:07 / 58:50`, incluindo
horas quando necessário. Durante o arrasto, informa a posição escolhida;
quando o app não fornece duração, mantém a dica de espera existente. A
formatação trunca frações de segundo e limita a posição à duração, com teste
para início, frações, horas e fim. Usa o mesmo tique já existente para mídia
tocando, sem consultas adicionais ao Windows. Validação: 40 testes aprovados,
quatro diagnósticos nativos ignorados, Clippy e formatação aprovados. O teste
de rolagem cobre espera, velocidade e parada no fim. Na janela real foram
conferidos o recorte, o deslocamento até o fim e o retorno ao início ao tirar
o mouse. A dica de tempo foi conferida na entrega anterior, com o vídeo tocando.
A captura foi encerrada após a checagem e a instalação release foi atualizada.
O arrasto real não foi repetido nesta conferência.

Ajuste posterior: com seek disponível, a dica mostra o tempo sob o cursor
(como no YouTube), fica acima da barra para o cursor não cobrir o texto e,
durante o arrasto, aparece na hora e continua visível com o cursor fora da
faixa de 12 px da barra (x preso às bordas). Sem seek, mostra a posição atual.
O contador "(3) …" de abas virou uma função só (`without_counter`), usada pelo
Instagram e pelo WhatsApp. Validação: 43 testes, Clippy e formatação
aprovados; o arrasto real não foi conferido.

Segunda camada: a escolha de player só era refeita no próximo aviso do Windows.
Com um player pausado escolhido à mão, a ilha fechada perdia o que tocava (some
após 4 s e volta em até 10 s) e, ao reabrir, a escolha voltava só depois. Agora
`set_open` refaz a escolha ao abrir e ao fechar, com teste. Como no COSMIC,
fechar apaga a escolha manual de um player pausado; a regra automática (áudio
pausado continua na ilha, áudio encerrado volta à música após 1 s) segue valendo.

Seek: ao soltar a barra, a ilha esquecia o ponto do arrasto e a leitura feita
logo após o comando ainda trazia a posição antiga, então a barra piscava para
trás. Agora, como no COSMIC, mostra a posição pedida (andando, se tocando) até
o player informar uma a menos de 1,5 s dela ou passarem 2 s, com teste.
Enquanto espera, o tique de 100 ms fica ligado e encerra a espera aos 2 s:
pausado não há outro tique, e um seek recusado deixava a barra no ponto
pedido até a próxima leitura (até ~10 s).

Conferência do seek: o slider do iced aceita ↑/↓ e Ctrl+roda sem soltar, e o
seek nunca saía (barra parada no ponto); a dica de tempo não repassa mais esses
eventos à barra. O passo do slider caiu de 0,001 para 0,0001, para o seek cair
no segundo que a dica mostra (0,001 de 58 min são 3,5 s). Testado na ilha
instalada com uma faixa de 5 min: dica no hover (3:08), dica mantida ao
arrastar fora da faixa, seek para 3:45 com o player indo a 3:46 sem a barra
voltar, e setas/Ctrl+roda sem efeito.

Primeira abertura: o primeiro desenho do painel (fontes, glifos e ícones)
levava ~46 ms e engasgava a animação só na primeira vez. Nos primeiros 500 ms
após iniciar, o painel é desenhado com alfa 1/255 com a ilha fechada (a região
da janela recorta o que fica fora da ilha). Medido com o intervalo entre
quadros na ilha instalada: pior quadro da primeira abertura caiu de 46 ms para
7,8–8,5 ms (duas medições), igual às aberturas seguintes. Páginas que só são
abertas depois (Timer, Bandeja) e capas novas não passam por esse aquecimento
(medido: aquecê-las não mudou nada; o Calendário fica em ~11 ms por quadro
pelo tamanho, não pelo primeiro desenho).

Troca de página como no COSMIC: as abas ficam numa camada própria, paradas e
acesas; a página antiga sai com `fade_out` (0,22 s) enquanto a nova entra com
`fade_in` (0,42 s). As abas usam a cobertura da menor página, para não sumirem
enquanto a ilha cresce até o calendário. Abrir a ilha (inclusive pela bandeja
ao arrastar arquivo) não esmaece página antiga. Sem deslize lateral: deslocar
texto em frações de pixel no tiny-skia faz as letras tremerem.

Novo compromisso em uma linha: fechado, o painel do dia mostra só
"+ Novo compromisso". Ao clicar, vira título (focado), relógio que liga o
horário (HH:MM ao lado), ↵ e ×. Enter ou ↵ salva e fecha; × ou Esc cancelam e
descartam o rascunho (o primeiro Esc fecha o formulário, o segundo a ilha).
Campos ganharam fundo sutil, sem ele pareciam texto solto.

Aba Tarefas (`todo.rs`): campo "Nova tarefa" (Enter adiciona no topo), lista
com marcador redondo que alterna feita/pendente, × apaga, contador de
pendentes e "Limpar concluídas" nas abas quando há tarefa feita. Salva em
`%LOCALAPPDATA%\Ilha\tarefas.json` com gravação atômica; lista ilegível não é
sobrescrita e o texto digitado é mantido. Testes cobrem adicionar, alternar,
apagar, recarregar e arquivo danificado.

Acabamento: campos de texto viraram uma "pílula" única (`pill`) com o campo
sem fundo dentro, e ↵ é um botão redondo azul quando dá para salvar
(`submit`). No calendário, a lista de compromissos tem a altura dos itens (sem
vão) e o aviso "Nenhum compromisso" sai com o formulário aberto. Tarefas ganhou
resumo à esquerda (pendentes em destaque, barra de progresso, "x de y feitas"),
marcador com ✓ azul, pendentes antes das feitas e rolagem sem a barra larga
padrão (ela não esmaece com a ilha). Espaçamento: a página Tarefas tem altura
própria (`TODO`, 220 px, como o calendário tem a dele), folga de 10 px abaixo
das abas e 18 px da borda, colunas alinhadas pelo topo e linhas mais altas.

Rolagem das tarefas: a lista mostra exatamente 3 linhas (32 px) e, quando há
mais, uma barra fina (3 px) desenhada à mão ao lado, que esmaece com a ilha e
segue `on_scroll`. Sob o contador ficam "Limpar feitas" e "Limpar tudo"; este
pede confirmação ("Confirmar?" em vermelho) no primeiro clique, e qualquer
outra ação desfaz o pedido. Compromissos viraram cartões (faixa azul, título,
horário à direita, ×), e o × de cancelar foi para dentro da pílula. Sem botão
↵: Enter salva (compromisso e tarefa). O horário fica colado ao relógio
(⏰ 11:42) e "Limpar feitas/tudo" alinha à esquerda com o texto acima.

Lembretes de compromisso:
- Antecedência por compromisso (`Entry::lead`, opcional no JSON, então
  agendas antigas e a do COSMIC continuam válidas): chip no formulário com
  10 (padrão, não gravado), 15, 30, 5 min ou "sem aviso".
- Horário exato: `calendar_panel::State::next_alert` diz o próximo instante;
  a 61 s dele o tique passa a 1 s, longe dele fica a 60 s.
- Avisos em fila (`Ilha::notices`): nenhum se perde com a ilha aberta ou com
  vários no mesmo minuto; aparecem um por vez ao fechar. Timer passa na frente
  e o aviso de agenda volta para a fila.
- Duração: "em N min" 6 s, "hoje" 8 s, "agora" 10 s (com som); com o mouse em
  cima o aviso não sai.
- Dia todo: aviso "hoje" às 9h ou ao iniciar depois disso, uma vez por dia
  (em memória: reiniciar a ilha repete o aviso do dia).
- Testado na ilha instalada: compromisso para dali a 2 min, "sem aviso",
  avisou "agora" no minuto certo e saiu sozinho; o teste foi apagado.

Navegação: as abas viraram só texto (ativa 95%, demais 45%) com um tracinho
azul de 16×2 px embaixo da ativa, sem a pílula de fundo. O tracinho fica fora
do botão e o botão tem 4 px de respiro vertical: com mais, a coluna passava
dos 32 px da faixa das abas e o tracinho era cortado (não aparecia). "Limpar"
da bandeja usa uma pílula própria (`chip_action`). Tracinho a 1 px do título;
a bandeja tem 6 px de respiro sob as abas (o tracejado encostava no tracinho).
Cartões da bandeja: tipo como etiqueta discreta e × redondo de 18 px, os dois
a 8 px do canto e alinhados. Depois o × foi para a mesma linha da etiqueta,
dentro do cartão (alinhado por construção); `file_drag::source` repassa os
eventos ao conteúdo antes do arrasto, para o × receber o clique. Ícones de
arquivo próprios (`data/icons/tray/`): traço fino com a cor do tipo, com o
desenho do tipo (imagem, PDF, áudio, vídeo, compactado, código, documento,
planilha, apresentação) e pasta amarela; os do tema tinham cara de Linux. Nome
numa linha só, com reticências.
O × dos cartões é um SVG (`ilha-close-symbolic.svg`, 14 px, sem fundo): o
caractere "×" fica fora do centro na fonte e parecia torto no círculo.

Bandeja sem limite visível: antes só os 5 mais recentes apareciam e o resto
virava um "+N" inacessível. Agora todos ficam numa fileira com rolagem lateral
(a roda vertical do mouse rola para o lado via `mouse_area::on_scroll` +
`scrollable::scroll_by`, porque o scrollable horizontal do iced só aceita
Shift+roda) e uma barra fina de 3 px embaixo quando não cabem. Arquivos
apagados ou movidos pelo Explorer saem da lista ao carregar, ao abrir a ilha e
ao entrar na bandeja (`tray::State::prune`, como o COSMIC). Testado com 12
itens (um apagado do disco antes de abrir): o apagado sumiu, a roda rolou e a
barra acompanhou; a lista do usuário foi restaurada depois.

"Limpar feitas"/"Limpar tudo" das tarefas usam a mesma pílula do "Limpar" da
bandeja (`chip_action`, com `danger` para o "Confirmar?" vermelho); o botão de
texto sem respiro (`small_action`) saiu. O tracejado da bandeja ao arrastar
arquivo passou de laranja para o azul da navegação.

Revisão geral (correções):
- Arrastar da bandeja para fora segue o Explorador (`DROPEFFECT_COPY | DROPEFFECT_MOVE`):
  no mesmo disco move, em outro copia. Antes só copiava, e o original ficava
  duplicado em Downloads.
- Depois de arrastar para fora, a pasta de destino fica com o foco e o Windows
  não o devolve à ilha (pegar o foco de volta não funcionou). Com item sobrando, a
  ilha ignora a perda de foco e fecha com um clique fora, visto por um gancho
  `WH_MOUSE_LL` ligado só nesse estado. Um clique marca itens; arrastar um
  marcado leva a seleção num `IShellItemArray` (`BHID_DataObject`).
- Abrir a ilha com um aviso de compromisso na tela leva ao Calendário de hoje.
- Lista de compromissos do dia com a barra fina quando há mais do que cabe.
- Uma barra de rolagem só (`view::scroll_bar`, vertical ou horizontal) para
  tarefas, bandeja e calendário; campo, pílula e rolagem sem barra saíram de
  `calendar_panel.rs` para `view.rs`, que é quem os compartilha.
- Cartões da bandeja redesenham só quando o destaque muda, não a cada
  movimento do mouse.

Mixer (`audio.rs`, aba **Mixer**, 672×176 como a tela inicial): volume e mudo
da saída padrão (`IAudioEndpointVolume`), nome dela (`PKEY_Device_FriendlyName`)
e uma linha por app com sessão ativa (`IAudioSessionManager2`,
`ISimpleAudioVolume`), sem os sons do sistema. O nome do app vem do nome da
sessão; sem ele, da descrição do executável ou do nome do `.exe`. Sessões do
mesmo nome viram uma linha (volume da primeira, mudo só se todas estiverem
mudas) e o slider/mudo vale para todas. Sem callbacks COM: a ilha relê a cada
1 s só com a aba aberta, como o `Position` do MPRIS no Linux; a escrita é
síncrona na thread da interface. Mais de 4 apps rolam com a barra fina.
Testado com um WAV silencioso tocando: slider foi a 49% e o mudo ficou no
Windows depois da releitura. Fora deste incremento: trocar a saída padrão
(o Windows não tem API pública para isso), microfone e ícone do app.

Ilha acima de tudo, com a barra de tarefas no topo: um monitor da ordem das
janelas (amostras a cada 100 ms, só a área da pílula) rodou 75 s com cliques na
barra, nos ícones, no Iniciar e na ilha, e nada ficou acima dela; a barra só
sobe por um instante e o gancho de reordenação a devolve. Clique perdido: com o
Iniciar (ou a pesquisa) aberto, o Windows consome o clique que o fecha, mesmo
sobre a ilha (ela só recebia `WM_MOUSELEAVE`), e era preciso clicar duas vezes.
Enquanto uma `Windows.UI.Core.CoreWindow` está em primeiro plano, um gancho
`WH_MOUSE_LL` anota o clique sobre a região da ilha; quando o painel fecha, a
ilha repete o clique com `SendInput` 80 ms depois (mensagem simulada abria a
ilha, mas o Windows recusava o foco e o clique fora não a fechava). Central de
notificações e configurações rápidas não consomem o clique.

Animações medidas quadro a quadro (monitor de 180 Hz, 5,5 ms): hover, abrir,
trocar de aba e fechar sem quadros atrasados, exceto um de 11,7 ms na primeira
vez que o calendário aparece. O primeiro quadro após o repouso supunha 1/60 s
e, a 180 Hz, andava três quadros de uma vez: o fechamento começava com um salto
de 14 px e a opacidade caía três vezes mais. `anim::frame_dt` usa o último
intervalo medido (até 1/60 s), na mola (`IslandAnim`) e no `reveal`; a 60 Hz,
como no Linux, nada muda.

Miniaturas recebidas como capa também usam o enquadramento de logo quando a
imagem original é quase quadrada e pelo menos 20% dos pixels da miniatura são
transparentes. A classificação ocorre na imagem reduzida de 224 px, fora da
thread da interface, sem consultas de rede. As margens transparentes são
recortadas antes de aplicar o mesmo tamanho de logo usado para aplicativos
registrados. Capas opacas, cantos discretamente transparentes e imagens largas
preservam o tamanho de capa. Dois testes verificam essas distinções.
Limitação: uma capa quase quadrada com muita transparência pode ser enquadrada
como logo; logos opacas enviadas como miniatura não são identificadas por essa
regra.

Quando nem a mídia nem `AppInfo` fornecem imagem, a thread de mídia consulta
o ícone registrado em `AppsFolder` pelo identificador do aplicativo. Isso
recupera a logo do Chrome para stories mesmo sem miniatura de mídia. A imagem
é mantida no cache existente e recebe o enquadramento de logo de cerca de
44 px. A consulta aceita somente identificadores de aplicativos, rejeitando
caminhos e URLs; bitmaps e contexto GDI são liberados após a cópia. O teste
nativo recuperou a logo original do Chrome, cuja imagem foi conferida; testes
unitários cobrem cores, transparência e identificadores inválidos. O usuário
confirmou a logo menor em stories, feed, reels e vídeo aberto nas mensagens.
Validação: 37 testes automáticos aprovados, teste nativo adicional da logo do
Chrome aprovado, Clippy e formatação sem falhas. Instalação release atualizada
e conferida por hash, com uma única instância ativa. Nenhuma logo foi baixada.

Aplicativos web instalados pelo Chrome podem publicar a identidade interna
`Chrome._crx_...` sem nome disponível via `AppInfo`. Nesse caso, o nome é
consultado no mesmo registro `AppsFolder` usado para as logos e mantido no
cache por sessão. A string alocada pelo Shell é liberada após a conversão;
identificadores com caminhos ou URLs são rejeitados. A consulta real confirmou
`YouTube Music`, sem depender de um identificador fixo. A suíte aprovou 38
testes; testes nativos adicionais confirmaram o nome do app instalado e a
recuperação da logo do Chrome.

O título enviado pelo WhatsApp incluía um contador no padrão `(3) WhatsApp`.
A apresentação oculta somente esse padrão quando o aplicativo identificado
é WhatsApp. Os metadados originais permanecem intactos para comandos e seek;
nomes de músicas com parênteses não são removidos. Um teste cobre essa
distinção. Consulta nativa confirmou a normalização na sessão local; a janela
real foi conferida com capa do navegador e logo do WhatsApp. Foram aprovados
26 testes automáticos, Clippy e formatação; instalação release atualizada e
conferida por hash. A sessão de captura foi encerrada após a inspeção.

Títulos genéricos do Instagram também omitem o contador numérico inicial:
`(6) Instagram` vira `Instagram`, e `(5) Instagram • Mensagens` vira
`Instagram • Mensagens`. Stories e seções de mensagens permanecem no título
quando enviados pelo navegador; não há inferência da página nem do conteúdo
do vídeo. A normalização só aceita títulos de página conhecidos e sem artista
ou álbum; os metadados originais e títulos de músicas permanecem intactos.
Um teste cobre contadores, nomes das seções e os casos que não devem mudar.

Proteção contra capa de outra aba: títulos genéricos do Instagram sem artista
ou álbum usam somente a logo do aplicativo/navegador, ignorando a miniatura de
mídia. Uma consulta nova ao Windows durante o diagnóstico ainda retornou a
imagem de um vídeo do YouTube. A API pode fornecer dados inconsistentes durante
a troca de mídia do navegador; a logo evita associar esse retrato a uma página
genérica do Instagram. O reconhecimento dos títulos é compartilhado com a
limpeza dos contadores. Faixas com artista/álbum e títulos específicos continuam
aceitando capas de mídia. 38 testes aprovados e Clippy sem avisos; a falha exata
deixou de se reproduzir antes da validação final pelo usuário.

Áudio em DM do Instagram: durante o áudio que o usuário deixou tocando, a
consulta nativa retornou uma sessão e zero sessões em reprodução, sem erro.
Nesse teste o navegador não anunciou o áudio como mídia ativa ao Windows;
a ilha não recebe uma sessão reproduzível para ele. Não foram abertas abas
ou conversas nem registrados títulos ou conteúdo da DM.

Barra de progresso: enquanto uma sessão está tocando sem duração válida, a
interface já reserva os mesmos 12 px e exibe o trilho neutro, sem preenchimento
estimado nem seek. O tooltip informa que a duração ainda está sendo aguardada.
Quando o aplicativo fornece a duração, a barra passa ao progresso real. O
usuário confirmou que isso resolveu o atraso visual ao iniciar o áudio.

Diagnóstico de áudios ignorados do WhatsApp Desktop: nas falhas reproduzidas,
a sessão do WhatsApp desapareceu de `GetSessions()` e restou somente o Chrome
pausado. Não houve erro de leitura nem descarte de uma sessão válida pelo
seletor. Consultas a cada 250 ms durante a transição continuaram sem receber
essa sessão. Em áudios reconhecidos, a duração chegou cerca de 1,5 s após a
sessão aparecer. O usuário também reproduziu a ausência iniciando manualmente
o mesmo áudio. Isso aponta para a integração do WhatsApp com os controles de
mídia do Windows; a ilha não tem duração nem comandos para uma sessão ausente.
As consultas extras e o registro temporário foram removidos após o diagnóstico.

Essa alternativa identifica o aplicativo de origem, não o site de uma aba.
Uma sessão identificada apenas como Chrome não permite escolher com segurança
a logo do Instagram ou WhatsApp Web. A imagem específica continua dependendo
dos metadados publicados pelo site/navegador; não há detecção por título da
faixa nem consulta ao conteúdo das abas.

As correções de compositor, foco, fade e tela cheia dos commits `3d4d759` e
`4ac35cf` foram preservadas; `native.rs` não foi modificado nesta etapa.

Validação do player: 19 testes automáticos aprovados, Clippy sem avisos e
consulta às sessões reais aprovada fora do sandbox (o sandbox bloqueia a API
com `0x80070005`). A sessão real forneceu capa e suporte a seek. Na interface
instalada, faixa/capa foram exibidas, pausa e retomada funcionaram e a ilha
voltou ao modo compacto com barras animadas. O estado de reprodução inicial
foi restaurado após o teste. Anterior/próxima estavam desabilitados pela
sessão disponível; troca de faixa, seleção entre vários players e arrasto
real do seek ainda precisam de validação com aplicativos que os ofereçam.
A sessão de captura foi reiniciada após o teste visual para liberar a borda.

Seek e trocas de faixa: o modo compacto agora preserva tamanho e última capa
por até 4 s após uma interrupção da reprodução, como `MEDIA_LINGER` no Linux.
Retomar cancela a expiração; metadados repetidos não prolongam uma pausa
real. Dois testes cobrem a lacuna transitória, sessão que desaparece, retomada
e expiração. O player expandido continua mostrando o estado real da sessão.

Quando um áudio termina e o Windows volta a selecionar um vídeo antigo já
pausado, a tolerância mantém somente a última sessão/faixa que estava tocando.
Metadados pausados de outra sessão ou de outra faixa na mesma sessão do
navegador não substituem essa imagem nem prolongam o prazo. Um teste reproduz
ambos os casos e confirma o recolhimento e a retomada posterior do vídeo.

O painel aberto preserva a última mídia quando ela está pausada e a sessão
continua disponível, permitindo retomá-la. Quando a sessão termina (`Stopped`
ou `Closed`) ou desaparece, aguarda 1 s antes de selecionar outro player
disponível, como o vídeo pausado do YouTube. Sem outro player, mostra "Nada tocando". A seleção
não inicia o vídeo: ele continua pausado. Essa distinção foi solicitada pelo
usuário após validar a preservação do áudio pausado. A tolerância da ilha
recolhida continua em 4 s e não troca a capa pelo vídeo pausado nesse intervalo.
Durante a espera de 1 s, conserva a última imagem com controles desabilitados.
Novo áudio em reprodução ou escolha manual cancela a espera imediatamente;
atualizações repetidas não estendem o prazo. O vencimento usa o `MediaTick`
existente, sem consultas adicionais ao Windows nem bloqueio da interface.

Se o WhatsApp deixar de publicar uma sessão enquanto algum áudio ainda está
tocando, o adaptador não consegue distinguir essa omissão de um encerramento:
também retorna ao outro player. A barra neutra evita esperar a duração para
aparecer, mas não cria metadados nem controles para sessões ausentes.
Testes cobrem pausa, fim, desaparecimento, falta de outro player, retomada,
seleção manual, troca de faixa no mesmo navegador e os estados nativos.
Validação: 32 testes aprovados, Clippy e formatação sem falhas. A instalação
release foi atualizada e conferida por hash, com uma única instância ativa.
A validação pelo usuário do intervalo entre áudios após o atraso está pendente.
Após atualizar a instalação, o usuário confirmou que avançar o vídeo manteve
o tamanho da ilha. Estado final: 21 testes automáticos aprovados e Clippy sem
avisos; a instalação foi conferida por hash contra o build release atual.

Hover do player compacto: a ilha expande e o conteúdo fica parado. A capa
tem 20 px fixos e a wave a altura original; a linha mantém 320 px e a faixa
32 px, então no hover a ilha cresce em volta sem mover nada. Cor da capa
calculada na thread de mídia e guardada com a imagem; o algoritmo de cor do
Linux foi movido para `wave.rs` e reutilizado nas duas plataformas.
Cache por sessão (faixa, capa e nome do app): a mesma faixa reaproveita
tudo, inclusive "sem capa" (antes cada aviso de play/posição relia e
decodificava a capa ausente ou inválida e consultava o nome de novo), e
`MediaPropertiesChanged` remove só a entrada da sessão que mudou (antes
limpava o cache de todas, redecodificando as capas de todas as abas).
Conferido com uma sessão de teste trocando de faixa: o título acompanha.
Segunda revisão: o cache só descarta sessões que sumiram da lista do
Windows (paradas continuam listadas e, descartadas, reliam a capa a cada
atualização); avisos que chegam em rajada (troca de faixa manda vários)
viram uma releitura só, com comandos ainda tratados um a um; erro de comando
fica 5 s (`COMMAND_ERROR_SHOWN`) em vez de sumir no aviso seguinte; no
COSMIC, `src/app.rs` chama `wave::accent_color` direto. Conferido com 5
trocas de faixa seguidas: a ilha termina na última. Linux não compilado
aqui.

Tentativas descartadas, por que não usar de novo: capa e wave crescendo e
deslizando junto com a borda. Em pixels pares a capa andava em degraus de
1 px; contínuo, descompassava do fundo (arredondado em `IslandAnim::size`);
com o fundo também contínuo, o renderer, que só repinta o que mudou em
retângulos de pixel inteiro, deixava a linha parcial da borda antiga sob a
ilha depois de encolher. O fundo segue em pixels inteiros e `shape.rs`
continua arredondando `x0`. A preferência de animações do Windows, lida só
para esse movimento, saiu junto.
Conferido na tela: repouso, hover e depois do hover sem rebarba.

Tela de bloqueio: a ilha registra `WTSRegisterSessionNotification` e, em
`WM_WTSSESSION_CHANGE`, bloqueio esconde pelo mesmo caminho da tela cheia;
desbloqueio volta com o atraso de 250 ms. Conferido enviando as mensagens
de bloqueio/desbloqueio à janela; o bloqueio real (Win+L) não foi testado.
Atenção: o motivo original (ilha vista sobre a tela de bloqueio) veio de uma
captura com fundo rosa que depois se mostrou ser uma janela do Chrome atrás
da ilha, não a LockApp; não está comprovado que a ilha aparecia no bloqueio.

Página do timer igual à do COSMIC. Lógica: ao acabar, toca o som de
lembrete do Windows (`PlaySoundW` com `Notification.Reminder`; no COSMIC,
o alarme do freedesktop), mostra por 3 s na ilha fechada "Tempo esgotado",
"Hora da pausa" ou "Pausa acabou" e encerra o timer simples (o foco do
pomodoro emenda a pausa). Aberta, não há aviso, a página já mostra. Antes
o Windows deixava "Concluído" parado até cancelar. Visual: laranja no timer
e no foco, verde na pausa; título "Timer/Foco/Pausa" na cor do tipo com
"Pausado"/"Pomodoro" embaixo; botões de ícone pausar/retomar e parar (SVGs
embarcados, `ilha-media-stop-symbolic.svg` novo); blocos de 1, 5, 15 e
25 min e "Pomodoro · 25 + 5 min" com o que está correndo aceso; contador
fechado na cor do tipo. Conferido na tela: página parada, rodando, contador
fechado e o aviso de 3 s voltando ao player; teste cobre fim do timer
simples, emenda do pomodoro e ausência de aviso com a ilha aberta.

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

### Bandeja Windows — incremento de 17/11/2026

A entrada usa os eventos nativos de arquivos do Winit (`CF_HDROP`), abre a
aba Bandeja sem tomar foco do Explorador e guarda apenas referências. A
abertura automática é recolhida após 350 ms ao sair/cancelar o arrasto. A
lista é gravada por arquivo temporário e renomeação em
`%LOCALAPPDATA%\Ilha\bandeja.json`; falhas preservam o estado anterior.
Referências indisponíveis são mantidas para unidades desconectadas. Remover
um item ou limpar a bandeja nunca apaga os arquivos originais.

A saída usa `IShellItem::BindToHandler(BHID_DataObject)` e `SHDoDragDrop`,
com Unicode nativo e os efeitos COPY e MOVE permitidos. O Explorador escolhe
a operação, incluindo os modificadores Ctrl/Shift. A Ilha nunca exclui o
original para completar uma movimentação. Após a saída aceita, retira só a
referência; uma movimentação otimizada pode retornar NONE, então também
verifica se o caminho original deixou de existir. Cancelar mantém o item.
O protocolo está descrito na documentação de
[movimentações otimizadas do Shell](https://learn.microsoft.com/en-us/windows/win32/shell/datascenarios#handling-optimized-move-operations).
A interface reutiliza o ícone e o contorno de destino da versão Linux;
contador compacto respeita as prioridades de timer, avisos e mídia.
O visual da lista provisória foi substituído pela composição original do
Linux: até cinco itens recentes lado a lado, ícones de 40 px por tipo de
arquivo, nomes abaixo, remoção discreta no canto e indicador `+N` para os
demais. **Limpar** fica na barra superior. O destaque do arrasto usa a
mesma cor da bandeja original. Os ícones COSMIC já são embarcados pela
revisão fixada de libcosmic, sem arquivos de tema externos ou dependências
novas. A transferência continua usando o arrasto nativo do Windows.

Validação: 64 testes passaram, cinco diagnósticos ficaram ignorados na suíte
normal; o diagnóstico adicional do objeto Shell passou separadamente com
um caminho contendo espaços e acentos. Clippy e formatação passaram. O
usuário confirmou entrada, saída e movimentação real entre pastas no mesmo
disco. Após a correção do retorno NONE, o usuário também confirmou que o
arquivo movido desaparece da bandeja.
O teste automatizado do arrasto entre janelas foi bloqueado pela ferramenta.
Unidades diferentes, compartilhamentos e anexos virtuais sem caminho local
não foram validados; anexos virtuais não são implementados neste incremento.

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
