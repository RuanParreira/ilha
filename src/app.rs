//! A ilha: superfície layer-shell no topo da tela que muda de forma.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike};
use cosmic::app::{Core, Settings, Task};
use cosmic::iced::advanced::text::{Ellipsize, EllipsizeHeightLimit};
use cosmic::iced::clipboard::dnd::DndAction;
use cosmic::iced::platform_specific::shell::commands::layer_surface::{
    Anchor, KeyboardInteractivity, Layer, get_layer_surface, set_input_zone,
    set_keyboard_interactivity,
};
use cosmic::iced::runtime::platform_specific::wayland::layer_surface::{
    IcedMargin, IcedOutput, SctkLayerSurfaceSettings,
};
use cosmic::iced::widget::progress_bar::{self, ProgressBar};
use cosmic::iced::widget::slider;
use cosmic::iced::widget::{Stack, canvas, image};
use cosmic::iced::window::Id as SurfaceId;
use cosmic::iced::{
    self, Alignment, Border, Color, Length, Padding, Rectangle, Subscription, event, keyboard,
    mouse,
};
use cosmic::widget::{self, button, container, icon, mouse_area, text};
use cosmic::{Application, Apply, Element};
use futures::SinkExt;

use crate::agenda::{self, Agenda, Reminder};
use crate::agents::{self, AgentStats, Provider};
use crate::alsa;
use crate::anim::{IslandAnim, Motion, smoothstep};
use crate::battery::{self, Battery};
use crate::calendar;
use crate::camera;
use crate::claude::{self, Limits, fmt_tokens};
use crate::codex;
use crate::fullscreen;
use crate::mascot::{self, Mascot, Pose};
use crate::media::{self, Command, Media};
use crate::meter::{self, Meter};
use crate::notifications::{self, Notification};
use crate::pets::{self, Busy, Pets};
use crate::shape::IslandShape;
use crate::timer::{self, Ring};
use crate::tray::{self, DragFiles, DropZone, Tray};
use crate::volume::{self, AppStream, Volume};
use crate::wave::{self, Wave};

/// A superfície tem tamanho fixo (o maior modo + folga para a mola passar do
/// alvo e para as orelhas); a ilha é desenhada dentro dela. Redimensionar a
/// superfície a cada quadro fazia o conteúdo tremer.
const SURFACE_W: u32 = 700;
const SURFACE_H: u32 = 430;
/// Ícone da aba dos agentes (estrela maior e estrelinha).
const AGENTS_ICON: &str = "ilha-agents-symbolic";
const AGENTS_ICON_SVG: &[u8] = include_bytes!("../data/icons/ilha-agents-symbolic.svg");
/// Largura da ilha aberta, igual em todas as páginas: trocando de aba, só a
/// altura anima e as abas não saem do lugar.
const PANEL_W: f32 = 672.0;
/// Altura da barra de abas no topo da ilha aberta e largura máxima do botão
/// que troca de player, ao lado dela.
const TAB_BAR: f32 = 40.0;
const PLAYER_SWITCH_MAX: f32 = 118.0;
/// Agents: largura da coluna do mascote e da dos tokens.
const AGENTS_NOW: f32 = 150.0;
const AGENTS_USAGE: f32 = 230.0;
/// Mixer: largura da coluna do volume geral.
const MIXER_GENERAL: f32 = 190.0;
/// Calendário: largura da grade e altura da divisória.
const MONTH_GRID: f32 = 330.0;
const MONTH_DIVIDER: f32 = 220.0;
/// Tela inicial: largura do player, altura das divisórias e lado do círculo.
const HOME_PLAYER: f32 = 280.0;
const HOME_DIVIDER: f32 = 96.0;
const HOME_CORNER: f32 = 96.0;
/// Quantos dias a faixa do calendário mostra de cada lado de hoje.
const HOME_DAYS_AROUND: i64 = 3;
/// Mixer: largura do nome do app, altura de cada linha, quantos apps cabem
/// sem rolar e o máximo do slider (o pactl permite passar de 100%).
const MIXER_APP_NAME: f32 = 110.0;
const MIXER_APP_ROW: f32 = 32.0;
const MIXER_APPS_SHOWN: usize = 4;
const MIXER_MAX_PERCENT: u8 = 100;
/// Ajustes do dispositivo: largura do nome de cada controle.
const HARDWARE_LABEL: f32 = 90.0;
/// Ajustes do dispositivo: controles que cabem sem rolar e a altura da lista.
const HARDWARE_SHOWN: usize = 2;
const HARDWARE_LIST: f32 = 92.0;
/// Quantos controles de hardware cabem na página de ajustes.
const ALSA_MAX_CONTROLS: usize = 3;
/// Altura máxima das barras do gráfico de tendência.
const TREND_HEIGHT: f32 = 40.0;
/// Ondinhas do modo mídia: intervalo entre quadros (~20 fps) e cor quando a
/// capa não tem cor.
const WAVE_FRAME: Duration = Duration::from_millis(50);
const WAVE_DEFAULT: Color = Color::from_rgb(0.35, 0.7, 1.0);
/// Laranja do Claude, para o indicador de atividade.
const CLAUDE_ORANGE: Color = mascot::body_color(Provider::Claude);
/// Tamanho do pixel de arte do mascote na ilha fechada e na página do Claude.
const MASCOT_SMALL: f32 = 2.0;
/// Com várias sessões, cada slime no card "Agora".
const MASCOT_MULTI: f32 = 3.0;
const MASCOT_BIG: f32 = 4.0;
/// Arrasto que saiu da ilha aberta por ele: espera isso antes de fechar
/// (abrir muda a região da superfície e pode gerar um sai/entra).
const TRAY_LEAVE_GRACE: Duration = Duration::from_millis(350);
/// Quantos arquivos aparecem na bandeja (o resto vira "+N").
const TRAY_SHOWN: usize = 5;
/// Largura de cada arquivo na bandeja.
const TRAY_TILE: f32 = 72.0;
/// Quanto dura o carinho depois de um clique no mascote.
const PETTED: Duration = Duration::from_millis(1500);
/// Parado há este tempo, o mascote senta e boceja; depois, cochila.
const BORED_AFTER: chrono::TimeDelta = chrono::TimeDelta::minutes(30);
const NAPPING_AFTER: chrono::TimeDelta = chrono::TimeDelta::hours(2);
/// Intervalo mínimo entre consultas de `claude /usage`, por situação.
/// Mascote esperando aprovação.
const WAITING_AMBER: Color = Color::from_rgb(1.0, 0.74, 0.22);
const LIMITS_WORKING: Duration = Duration::from_secs(3 * 60);
const LIMITS_EXHAUSTED: Duration = Duration::from_secs(10 * 60);
const LIMITS_PAGE: Duration = Duration::from_secs(60);
/// Depois de parar, continua consultando por este tempo (pega o limite
/// acabando no fim de um trabalho).
const LIMITS_TAIL: chrono::TimeDelta = chrono::TimeDelta::minutes(15);
/// Lado do círculo de cada dia no calendário.
const DAY_CELL: f32 = 26.0;
/// Capa no player expandido e o raio dos cantos dela.
const PLAYER_ART: f32 = 112.0;
const PLAYER_ART_RADIUS: f32 = 22.0;
/// Largura do menu de saídas de áudio.
const OUTPUT_MENU_WIDTH: f32 = 260.0;
/// Recuo do conteúdo das páginas até a borda da ilha (16 + 4).
const PAGE_INSET: f32 = 20.0;
/// Configurações: altura de cada linha e topo dos menus da linha "Saída" e
/// "Microfone" (logo abaixo do seletor).
const SETTINGS_ROW: f32 = 32.0;
const SETTINGS_ICON_SLOT: f32 = 18.0;
/// Máximo de caracteres no seletor antes de cortar com "…".
const SELECT_CHIP_CHARS: usize = 38;
const SETTINGS_OUTPUT_MENU_TOP: f32 = 74.0;
const SETTINGS_INPUT_MENU_TOP: f32 = 106.0;
/// No mixer, topo do menu (logo abaixo do botão do dispositivo).
const MIXER_MENU_TOP: f32 = 140.0;
/// Resolução em que a capa é guardada (2× para telas com escala).
const ART_PIXELS: u32 = 296;
/// Quanto tempo um aviso (ex.: carregador conectado) fica na ilha.
const EVENT_DURATION: Duration = Duration::from_secs(3);
/// Lembrete de compromisso fica mais tempo: é para ler.
const AGENDA_EVENT_DURATION: Duration = Duration::from_secs(8);
/// Som do lembrete na hora do compromisso.
const AGENDA_SOUND: &str = "/usr/share/sounds/freedesktop/stereo/message-new-instant.oga";
/// Compromissos listados ao lado do mês (o resto vira "+N").
const AGENDA_SHOWN: usize = 3;
const NOTIFICATION_DURATION: Duration = Duration::from_secs(4);
/// Com o mouse sobre a notificação, confere de novo depois deste tempo.
const NOTIFICATION_HOVER_RECHECK: Duration = Duration::from_millis(1500);
const MAX_QUEUED_NOTIFICATIONS: usize = 5;
/// Quanto tempo a ilha continua no modo mídia depois que a mídia para.
const MEDIA_LINGER: Duration = Duration::from_secs(4);
const LOW_BATTERY: u8 = 15;
/// Hoje, no calendário.
const TODAY_BLUE: Color = Color::from_rgb(0.25, 0.6, 1.0);
const BATTERY_GREEN: Color = Color::from_rgb(0.42, 0.85, 0.48);
const BATTERY_RED: Color = Color::from_rgb(0.95, 0.38, 0.33);
/// Indicador de privacidade, nas cores do iPhone: microfone e câmera em uso.
const MIC_ORANGE: Color = Color::from_rgb(1.0, 0.62, 0.04);
const CAMERA_GREEN: Color = Color::from_rgb(0.2, 0.84, 0.29);
const PRIVACY_DOT: f32 = 6.0;
/// Laranja do timer (como o do iPhone); a pausa do pomodoro é verde.
const TIMER_ORANGE: Color = Color::from_rgb(1.0, 0.58, 0.0);
/// Som do fim do timer.
const TIMER_SOUND: &str = "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga";
/// Tempos prontos da página do timer, em minutos, e a altura dos botões.
const TIMER_PRESETS: [u64; 4] = [1, 5, 15, 25];
const TIMER_TILE: f32 = 64.0;
const TIMER_POMODORO: f32 = 40.0;
/// Distância dos pontinhos até a borda direita da ilha fechada.
const PRIVACY_INSET: f32 = 12.0;
/// Largura máxima do nome da saída no aviso (cortado com "…").
const OUTPUT_NAME_MAX: f32 = 180.0;
/// Com o mouse em cima, a ilha fechada cresce este tanto (largura, altura).
/// O conteúdo (capa, ondinhas, mascote, bandeja) acompanha uma mola
/// própria, quadro a quadro, em pixels inteiros: desliza para as bordas e a
/// capa aumenta. Cresce metade da largura, então, com o padding, não vaza do
/// fundo. Texto longo não acompanharia: re-layout por quadro faz tremer.
const HOVER_GROW: (f32, f32) = (40.0, 6.0);
/// Quantos pixels o fundo pode ficar abaixo do tamanho do modo (balanço da
/// mola) sem esconder o conteúdo.
const COVERAGE_SLACK: f32 = 8.0;
/// Lado da capa na ilha fechada (normal, com o mouse em cima).
const MINI_ART: (f32, f32) = (20.0, 24.0);

const ONE_LINE: Ellipsize = Ellipsize::End(EllipsizeHeightLimit::Lines(1));
const TWO_LINES: Ellipsize = Ellipsize::End(EllipsizeHeightLimit::Lines(2));

pub fn run() -> cosmic::iced::Result {
    cosmic::app::run::<Ilha>(
        Settings::default()
            .antialiasing(true)
            .client_decorations(true)
            .no_main_window(true)
            .exit_on_close(false),
        (),
    )
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    /// Fechada sem nada para mostrar: só a pílula, sem relógio (minimalista,
    /// como a do iPhone; o relógio do painel fica na direita).
    Idle,
    /// Fechada com uma atividade (mascote do Claude, bandeja).
    Compact,
    Media,
    Event,
    Expanded,
    /// Mouse sobre a ilha sem mídia, ou na página do calendário.
    Calendar,
    /// Página de consumo do Claude Code.
    Claude,
    /// Mixer de volume.
    Mixer,
    /// Ajustes de hardware da placa de som.
    Hardware,
    /// Configurações de áudio.
    AudioSettings,
    /// Bandeja de arquivos.
    Tray,
    /// Notificação do sistema (a primeira da fila).
    Notification,
    /// Fechada com o timer correndo: aro à esquerda, tempo à direita.
    Countdown,
    /// Página do timer/pomodoro.
    Timer,
    /// Recolhida para dentro da borda: há uma janela em tela cheia.
    Hidden,
}

impl Mode {
    /// Ilha aberta com o mouse (uma das páginas), com as abas no topo.
    fn is_panel(self) -> bool {
        matches!(
            self,
            Mode::Expanded
                | Mode::Calendar
                | Mode::Claude
                | Mode::Mixer
                | Mode::Hardware
                | Mode::AudioSettings
                | Mode::Tray
                | Mode::Timer
        )
    }

    /// Ilha fechada: tem a altura do painel e cresce com o mouse em cima.
    fn is_closed(self) -> bool {
        matches!(
            self,
            Mode::Idle | Mode::Compact | Mode::Media | Mode::Event | Mode::Countdown
        )
    }

    /// Página correspondente, para destacar a aba dela.
    fn page(self) -> Option<Page> {
        match self {
            Mode::Expanded => Some(Page::Player),
            Mode::Calendar => Some(Page::Calendar),
            Mode::Claude => Some(Page::Claude),
            Mode::Mixer | Mode::Hardware | Mode::AudioSettings => Some(Page::Mixer),
            Mode::Tray => Some(Page::Tray),
            Mode::Timer => Some(Page::Timer),
            _ => None,
        }
    }

    fn size(self) -> (f32, f32) {
        match self {
            // Fechada, tem a altura do painel (32px).
            Mode::Idle => (160.0, 32.0),
            Mode::Compact | Mode::Media => (320.0, 32.0),
            Mode::Event => (320.0, 32.0),
            Mode::Expanded => (PANEL_W, 176.0),
            Mode::Calendar => (PANEL_W, 296.0),
            Mode::Claude => (PANEL_W, 176.0),
            Mode::Tray => (PANEL_W, 176.0),
            Mode::Timer => (PANEL_W, 176.0),
            Mode::Countdown => (320.0, 32.0),
            Mode::Mixer => (PANEL_W, 176.0),
            Mode::Hardware => (PANEL_W, 176.0),
            Mode::AudioSettings => (PANEL_W, 176.0),
            Mode::Notification => (380.0, 56.0),
            Mode::Hidden => (190.0, 0.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Page {
    Player,
    Calendar,
    Claude,
    /// Mixer: volume geral e por app.
    Mixer,
    /// Ajustes de hardware da placa (como o `alsamixer`).
    Hardware,
    /// Configurações de áudio: saída, microfone e volume dele.
    AudioSettings,
    /// Bandeja de arquivos (arrastar para a ilha e dela para fora).
    Tray,
    /// Timer e pomodoro.
    Timer,
}

/// Qual menu suspenso está aberto.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MenuKind {
    Output,
    Input,
}

/// O que um slider/botão do mixer controla.
#[derive(Debug, Clone, PartialEq)]
pub enum MixerTarget {
    System,
    /// App pelo nome (`application.name`).
    App(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Event {
    Charging(u8),
    Unplugged(u8),
    Full,
    Low(u8),
    /// Timer acabou (texto: "Tempo esgotado", "Hora da pausa"...).
    TimerDone(&'static str),
    /// Lembrete de compromisso: `now` na hora, senão `agenda::HEADS_UP` antes.
    Agenda {
        title: String,
        now: bool,
    },
    /// Saída de áudio padrão mudou (ex.: fone conectado): nome curto e ícone.
    Output {
        name: String,
        icon: &'static str,
    },
}

struct Ilha {
    core: Core,
    surface: SurfaceId,
    now: DateTime<Local>,
    media: Option<Media>,
    battery: Option<Battery>,
    volume: Option<Volume>,
    /// Posição (fração) enquanto a linha do tempo é arrastada.
    seek_drag: Option<f32>,
    /// Slider do mixer sendo arrastado e seu valor.
    mixer_drag: Option<(MixerTarget, u8)>,
    /// Menu suspenso das saídas de áudio aberto.
    output_menu: bool,
    /// Qual lista o menu suspenso mostra.
    menu_kind: MenuKind,
    /// Valor do slider do microfone enquanto é arrastado.
    mic_drag: Option<u8>,
    /// Tempo da animação das ondinhas (s) e quando ela começou.
    wave_t: f32,
    wave_start: Instant,
    /// Controles de hardware da placa da saída atual (página Ajustes).
    alsa: Vec<alsa::Control>,
    /// Igualar PCM e PCM 1 sozinho a cada mudança de volume (salvo em disco).
    hw_sync: bool,
    /// Debug: abre o menu de saídas na primeira vez que o player/mixer aparecer.
    debug_menu: bool,
    /// Posição da faixa; só é consultada enquanto a ilha está expandida.
    position: Option<Duration>,
    /// Capa já recortada, e o arquivo de onde veio.
    art: Option<(PathBuf, Art)>,
    /// Aviso atual e seu número de série (para ignorar expirações antigas).
    event: Option<(Event, u64)>,
    event_seq: u64,
    /// Último estado vindo do MPRIS. `media` é o que está na tela e pode
    /// ficar "atrasado" durante a tolerância.
    latest_media: Option<Media>,
    /// Todos os players, exceto os parados.
    players: Vec<Media>,
    /// Player escolhido à mão na página do player (nome no barramento).
    pinned_player: Option<String>,
    /// Tolerância ativa (número de série) depois que a mídia parou.
    linger: Option<u64>,
    linger_seq: u64,
    hovered: bool,
    /// Página da ilha expandida quando há mídia.
    page: Page,
    /// Consumo do Claude Code; `None` até a primeira leitura (ou sem logs).
    agents: Option<AgentStats>,
    claude_only: Option<AgentStats>,
    codex: Option<AgentStats>,
    codex_limits: Option<Limits>,
    selected_agent: Provider,
    /// Você escolheu a aba do agente: a ilha não troca mais sozinha.
    agent_chosen: bool,
    /// Limites do plano (via `claude /usage`), quando foram consultados por
    /// último e se há uma consulta rodando.
    limits: Option<Limits>,
    limits_at: Option<Instant>,
    limits_fetching: bool,
    /// Tempo da animação do mascote (s).
    mascot_t: f32,
    /// Quando o mascote foi clicado por último.
    petted: Option<Instant>,
    /// Bandeja de arquivos.
    tray: Tray,
    /// Apps usando a câmera agora.
    camera: Vec<String>,
    /// Timer/pomodoro em andamento (correndo ou pausado).
    timer: Option<timer::Timer>,
    /// Debug: indicador de privacidade fixo (`ILHA_DEBUG_PRIVACY`).
    debug_privacy: Option<(bool, bool)>,
    /// Um arrasto de arquivos está sobre a ilha.
    drag_over: bool,
    /// A ilha abriu sozinha por um arrasto (fecha quando ele sai, ou quando
    /// o mouse sai depois de soltar: sem clique, ela não tem o foco que a
    /// fecharia ao clicar fora).
    drag_opened: bool,
    /// Série da checagem de "o arrasto saiu mesmo".
    drag_seq: u64,
    /// Pose atual de cada pet (pela chave dele; `""` é o pet único) e
    /// quando começou, para o susto animar desde o começo.
    pose_changes: HashMap<String, (Pose, Instant)>,
    /// Debug: pose fixa do mascote (`ILHA_DEBUG_MASCOT`).
    debug_pose: Option<Pose>,
    /// Debug: `ILHA_DEBUG_MASCOT=tour` passa por todas as poses, a partir
    /// deste instante.
    debug_tour: Option<Instant>,
    /// Provedor fixo apenas para a demonstração (`ILHA_DEBUG_PROVIDER`).
    debug_provider: Option<Provider>,
    /// Debug: sessões fingidas, uma por pose (`ILHA_DEBUG_SESSIONS`).
    debug_sessions: Vec<Pose>,
    /// Cor e lugar de cada pet, estáveis enquanto a sessão existir.
    pets: Pets,
    /// Debug: mascote cansado (`ILHA_DEBUG_TIRED`).
    debug_tired: bool,
    /// Debug: touquinha de noite (`ILHA_DEBUG_NIGHT`).
    debug_night: bool,
    /// Mês exibido no calendário, relativo ao atual.
    month_offset: i32,
    /// Compromissos marcados no calendário.
    agenda: Agenda,
    /// Dia escolhido na página do calendário (`None`: hoje).
    picked_day: Option<NaiveDate>,
    /// Compromisso sendo digitado: título e hora.
    draft_title: String,
    draft_time: String,
    /// A hora digitada não deu para entender.
    draft_bad_time: bool,
    /// Até quando os lembretes já foram checados.
    reminded_until: chrono::NaiveDateTime,
    /// Fila de notificações; a da frente é a exibida.
    notifications: VecDeque<Notification>,
    /// Série do temporizador da notificação exibida.
    notification_seq: u64,
    /// Há janela em tela cheia na área de trabalho ativa.
    fullscreen: bool,
    /// `app_id` da janela focada.
    focused: Option<String>,
    /// Aberta por um clique; fecha ao perder o foco (clique fora) ou com Esc.
    open: bool,
    /// Modo cujo conteúdo está sendo mostrado.
    shown: Mode,
    /// Modo anterior, cujo conteúdo ainda some em crossfade.
    leaving: Option<Mode>,
    anim: IslandAnim,
}

#[derive(Debug, Clone)]
pub enum Message {
    MinuteTick,
    Frame(Instant),
    Hover(bool),
    Open,
    Close,
    PlayersChanged(Vec<Media>),
    /// Passa para o próximo player.
    NextPlayer,
    MediaCommand(Command),
    PositionTick,
    WaveTick,
    MascotTick,
    /// Arrasto de arquivos entrou na ilha / saiu / foi solto (dados em
    /// `text/uri-list`).
    TrayEnter,
    TrayLeave,
    TrayLeaveCheck(u64),
    TrayDrop(Vec<u8>),
    TrayRemove(PathBuf),
    TrayClear,
    PetMascot,
    /// Foca o terminal da sessão com esse título.
    FocusSession(Option<String>, Option<Provider>),
    LimitsFetched(Option<Limits>),
    ArtLoaded(PathBuf, Option<Art>),
    /// Arrastando a linha do tempo (fração 0–1).
    Seek(f32),
    SeekReleased,
    SelectOutput(String),
    ToggleOutputMenu,
    ToggleInputMenu,
    SelectInput(String),
    SetMic(u8),
    MicReleased,
    ToggleMicMute,
    AlsaLoaded(Vec<alsa::Control>),
    /// Controle, canal (0 = E/mono, 1 = D) e valor.
    AlsaSet(usize, usize, u8),
    /// Iguala todos os controles da placa (PCM, PCM 1, E e D).
    AlsaEqualize,
    /// Resultado de uma igualada automática (se mudou algo).
    AlsaSynced(bool),
    ToggleHwSync,
    AlsaTick,
    CloseOutputMenu,
    MixerVolume(MixerTarget, u8),
    MixerReleased,
    ToggleMute(MixerTarget),
    Position(Option<Duration>),
    BatteryChanged(Battery),
    ClaudeChanged(AgentStats),
    CodexChanged(codex::Update),
    SelectAgent(Provider),
    ShowPage(Page),
    /// Começa um timer (pomodoro: foco, depois pausa).
    TimerStart(timer::Kind, Duration),
    TimerToggle,
    TimerCancel,
    TimerTick,
    ShiftMonth(i32),
    /// Escolhe um dia no calendário (para ver e marcar compromissos).
    PickDay(NaiveDate),
    DraftTitle(String),
    DraftTime(String),
    AddEntry,
    RemoveEntry(agenda::Entry),
    NotificationClicked,
    NotificationReceived(Notification),
    NotificationExpired(u64),
    Fullscreen(fullscreen::Windows),
    VolumeChanged(Volume),
    CameraChanged(Vec<String>),
    EventExpired(u64),
    MediaLingerExpired(u64),
    Noop,
}

impl Ilha {
    /// Modo quando o mouse não está sobre a ilha.
    fn resting_mode(&self) -> Mode {
        if self.event.is_some() {
            Mode::Event
        } else if self.timer.is_some() {
            // O timer passa na frente da mídia: o tempo é o que importa.
            Mode::Countdown
        } else if self.media.as_ref().is_some_and(|m| m.playing) || self.linger.is_some() {
            Mode::Media
        } else if self.has_activity() {
            Mode::Compact
        } else {
            Mode::Idle
        }
    }

    /// Algo para a ilha fechada mostrar fora mídia e avisos: mascote do
    /// Claude ou arquivos na bandeja.
    fn has_activity(&self) -> bool {
        self.badge_pose().is_some() || !self.slimes().is_empty() || !self.tray.items.is_empty()
    }

    fn mode(&self) -> Mode {
        // Avisos (volume...) passam na frente; notificações vêm em seguida e
        // ficam paradas enquanto o mouse está sobre elas, sem expandir.
        if self.event.is_some() {
            Mode::Event
        } else if !self.notifications.is_empty() {
            Mode::Notification
        } else if self.fullscreen {
            Mode::Hidden
        } else if self.open {
            match self.page {
                Page::Player => Mode::Expanded,
                Page::Claude if self.agents.is_some() => Mode::Claude,
                Page::Mixer if self.volume.is_some() => Mode::Mixer,
                Page::Hardware if self.volume.is_some() => Mode::Hardware,
                Page::AudioSettings if self.volume.is_some() => Mode::AudioSettings,
                Page::Tray => Mode::Tray,
                Page::Timer => Mode::Timer,
                _ => Mode::Calendar,
            }
        } else {
            self.resting_mode()
        }
    }

    /// Ajusta animação e região de input ao modo atual.
    fn retarget(&mut self) -> Task<Message> {
        let mode = self.mode();
        if mode == self.shown {
            return Task::none();
        }
        // Abrir/fechar com o mouse responde com a mola rápida; trocas
        // sozinhas (mídia começou, aviso, tela cheia) com a suave.
        // Notificação "salta" como resposta a algo que chegou; mesma mola.
        let snappy = |m: Mode| m.is_panel() || m == Mode::Notification;
        let motion = if snappy(mode) || snappy(self.shown) {
            Motion::SNAPPY
        } else {
            Motion::SOFT
        };
        // Troca de página com a ilha aberta (início ↔ calendário): sem
        // crossfade. A aba clicada fica sob o cursor, ainda "acesa", e
        // aparecia sobreposta à página nova enquanto a antiga sumia.
        let page_switch = |m: Mode| m.is_panel();
        self.leaving = if page_switch(mode) && page_switch(self.shown) {
            None
        } else {
            Some(self.shown)
        };
        // Trocando de página com a ilha aberta, a região de mouse cobre a
        // página antiga e a nova: o cursor não pode "sair" da ilha só porque
        // ela encolheu.
        let zone = if self.shown.is_panel() && mode.is_panel() {
            bounding_box(input_zone(self.shown).into_iter().chain(input_zone(mode)))
        } else if self.hover_grown(mode) {
            vec![island_rect(self.target_size(mode))]
        } else {
            input_zone(mode)
        };
        // O menu de saídas pertence à página onde foi aberto.
        if self.shown.is_panel() {
            self.output_menu = false;
        }
        if self.debug_menu && matches!(mode, Mode::Mixer | Mode::AudioSettings) {
            self.debug_menu = false;
            self.output_menu = true;
        }
        self.shown = mode;
        self.anim.set_target(self.target_size(mode), motion);
        self.anim.set_hover(self.hover_grown(mode));
        self.anim.restart_fade();
        set_input_zone(self.surface, Some(zone))
    }

    /// O mouse está sobre a ilha fechada (vazia, mascote, mídia ou aviso).
    fn hover_grown(&self, mode: Mode) -> bool {
        self.hovered && mode.is_closed()
    }

    /// Tamanho para onde a ilha anima: o do modo, maior com o mouse sobre ela
    /// fechada.
    fn target_size(&self, mode: Mode) -> (f32, f32) {
        let (w, h) = mode.size();
        if self.hover_grown(mode) {
            (w + HOVER_GROW.0, h + HOVER_GROW.1)
        } else {
            (w, h)
        }
    }

    /// Tamanho em que o conteúdo é montado (ver `HOVER_GROW`).
    fn content_size(&self, mode: Mode) -> (f32, f32) {
        let (w, h) = mode.size();
        // A contagem da bandeja é um número curto, sem reticências; vazia,
        // não há o que acompanhar. Os pontinhos de privacidade ficam presos à
        // borda direita, então também acompanham.
        let (mic, cam) = self.privacy();
        let follows = matches!(mode, Mode::Media | Mode::Event | Mode::Countdown)
            || (mode.is_closed() && (mic || cam))
            || (mode == Mode::Compact
                && (self.badge_pose().is_some()
                    || !self.slimes().is_empty()
                    || !self.tray.items.is_empty()));
        if !follows {
            return (w, h);
        }
        // Pares: centralizado, o conteúdo (mascote de 22 px, capa) não cai em
        // meio pixel, o que borrava a pixel art e piscava quadro a quadro.
        let p = self.anim.hover();
        let even = |v: f32| (v / 2.0).round() * 2.0;
        (even(w + p * HOVER_GROW.0 / 2.0), even(h + p * HOVER_GROW.1))
    }

    /// Lista de players mudou.
    fn on_players(&mut self, players: Vec<Media>) -> Task<Message> {
        if let Some(pinned) = &self.pinned_player
            && media::other_started(&self.players, &players, pinned)
        {
            self.pinned_player = None;
        }
        self.players = players;
        self.on_media(self.picked_player())
    }

    fn picked_player(&self) -> Option<Media> {
        media::pick(&self.players, self.pinned_player.as_deref()).cloned()
    }

    /// Mídia parou de tocar (seek, troca de faixa, player reiniciando o
    /// MPRIS): segura o modo mídia por `MEDIA_LINGER` antes de voltar à
    /// ilha vazia, para ela não piscar.
    fn on_media(&mut self, media: Option<Media>) -> Task<Message> {
        self.latest_media = media.clone();
        let playing = media.as_ref().is_some_and(|m| m.playing);
        let was_playing = self.media.as_ref().is_some_and(|m| m.playing);

        if playing {
            self.linger = None;
            return self.show_media(media);
        }

        let mut tasks = Vec::new();
        if was_playing && self.linger.is_none() {
            self.linger_seq += 1;
            let seq = self.linger_seq;
            self.linger = Some(seq);
            tasks.push(cosmic::task::future(async move {
                tokio::time::sleep(MEDIA_LINGER).await;
                Message::MediaLingerExpired(seq)
            }));
        }

        // Se o player sumiu durante a tolerância, continua mostrando a
        // última faixa (pausada) em vez de esvaziar a ilha.
        let shown = match (media, &self.media) {
            (None, Some(old)) if self.linger.is_some() => Some(Media {
                playing: false,
                ..old.clone()
            }),
            (media, _) => media,
        };
        tasks.push(self.show_media(shown));
        Task::batch(tasks)
    }

    /// Troca a mídia exibida e carrega capa/posição se preciso.
    fn show_media(&mut self, media: Option<Media>) -> Task<Message> {
        let same_track = |a: &Media, b: &Media| a.bus_name == b.bus_name && a.title == b.title;
        if !matches!((&self.media, &media), (Some(a), Some(b)) if same_track(a, b)) {
            self.position = None;
        }
        self.media = media;

        let wanted = self.media.as_ref().and_then(|m| m.art.clone());
        let loaded = self.art.as_ref().map(|(p, _)| p);
        let load_art = match wanted {
            Some(path) if loaded != Some(&path) => cosmic::task::future(load_art(path)),
            Some(_) => Task::none(),
            None => {
                self.art = None;
                Task::none()
            }
        };
        let position = if self.open {
            self.fetch_position()
        } else {
            Task::none()
        };
        Task::batch([load_art, position])
    }

    /// Relê os controles de hardware da placa da saída atual.
    fn fetch_alsa(&self) -> Task<Message> {
        match self.volume.as_ref().and_then(|v| v.alsa_card) {
            Some(card) => {
                cosmic::task::future(async move { Message::AlsaLoaded(alsa::read(card).await) })
            }
            None => Task::none(),
        }
    }

    /// O menu pode sair da ilha: a região de mouse inclui o menu aberto.
    fn update_menu_zone(&self) -> Task<Message> {
        let mut zone = input_zone(self.shown);
        if self.output_menu {
            let items = self.volume.as_ref().map_or(0, |v| match self.menu_kind {
                MenuKind::Output => v.outputs.len() + 1,
                MenuKind::Input => v.inputs.len(),
            });
            zone.push(menu_rect(self.shown, self.menu_kind, items));
        }
        set_input_zone(self.surface, Some(bounding_box(zone.into_iter())))
    }

    /// Fecha a ilha aberta e devolve o foco do teclado (desligar e religar a
    /// interatividade faz o compositor tirar o foco dela; sem isso, depois
    /// de um Esc a pessoa ficaria digitando "no vazio").
    fn close(&mut self) -> Task<Message> {
        if !self.open {
            return Task::none();
        }
        self.open = false;
        self.output_menu = false;
        self.drag_opened = false;
        self.drag_over = false;
        // Na próxima abertura, volta ao player e ao mês atual.
        self.page = Page::Player;
        self.month_offset = 0;
        self.picked_day = None;
        self.draft_bad_time = false;
        // Escolha de um player pausado só vale enquanto está aberta: fechada,
        // a ilha mostra o que está tocando.
        let media = if self.media.as_ref().is_some_and(|m| !m.playing) {
            self.pinned_player = None;
            self.on_media(self.picked_player())
        } else {
            Task::none()
        };
        Task::batch([
            media,
            set_keyboard_interactivity(self.surface, KeyboardInteractivity::None),
            set_keyboard_interactivity(self.surface, KeyboardInteractivity::OnDemand),
        ])
    }

    fn fetch_position(&self) -> Task<Message> {
        match &self.media {
            Some(media) if media.length.is_some() => {
                let bus_name = media.bus_name.clone();
                cosmic::task::future(
                    async move { Message::Position(media::position(bus_name).await) },
                )
            }
            _ => Task::none(),
        }
    }

    fn show_event(&mut self, event: Event) -> Task<Message> {
        self.event_seq += 1;
        let seq = self.event_seq;
        let duration = if matches!(event, Event::Agenda { .. }) {
            AGENDA_EVENT_DURATION
        } else {
            EVENT_DURATION
        };
        self.event = Some((event, seq));
        cosmic::task::future(async move {
            tokio::time::sleep(duration).await;
            Message::EventExpired(seq)
        })
    }

    fn on_battery(&mut self, new: Battery) -> Task<Message> {
        let old = self.battery.replace(new);
        let Some(old) = old else {
            return Task::none();
        };
        let event = if new.charging && !old.charging {
            Event::Charging(new.percent)
        } else if !new.charging && !new.full && (old.charging || old.full) {
            Event::Unplugged(new.percent)
        } else if new.full && !old.full {
            Event::Full
        } else if !new.charging && new.percent <= LOW_BATTERY && old.percent > LOW_BATTERY {
            Event::Low(new.percent)
        } else {
            return Task::none();
        };
        self.show_event(event)
    }

    /// `alpha` vai para imagens, botões e barras, que não herdam a cor do
    /// container.
    fn view_content(&self, mode: Mode, alpha: f32) -> Element<'_, Message> {
        match mode {
            Mode::Expanded => self.view_expanded(alpha),
            Mode::Calendar => self.view_calendar(alpha),
            Mode::Claude => self.view_claude(alpha),
            Mode::Tray => self.view_tray(alpha),
            Mode::Timer => self.view_timer(alpha),
            Mode::Countdown => self.view_countdown(alpha),
            Mode::Mixer => self.view_mixer(alpha),
            Mode::Hardware => self.view_hardware(alpha),
            Mode::AudioSettings => self.view_audio_settings(alpha),
            Mode::Event => match &self.event {
                Some((event, _)) => self.view_event(event, alpha),
                None => self.view_compact(alpha),
            },
            Mode::Media => self.view_media(alpha),
            Mode::Compact => self.view_compact(alpha),
            Mode::Idle => widget::Space::new().into(),
            Mode::Notification => match self.notifications.front() {
                Some(n) => self.view_notification(n, alpha),
                None => self.view_compact(alpha),
            },
            Mode::Hidden => widget::Space::new().into(),
        }
    }

    fn view_notification<'a>(&self, n: &'a Notification, alpha: f32) -> Element<'a, Message> {
        let icon: Element<'_, Message> = match &n.icon {
            notifications::Icon::Image(handle) => album_art(handle, 36.0, 8.0, alpha),
            notifications::Icon::Named(name) => faded_icon(name.as_str(), 28, alpha).into(),
            notifications::Icon::Mascot(pose, provider, tint) => self.tinted_mascot(
                *pose,
                MASCOT_MULTI,
                alpha,
                (*provider, pets::tint(*provider, *tint)),
                None,
                "",
            ),
            notifications::Icon::None => {
                faded_icon("preferences-system-notifications-symbolic", 24, alpha).into()
            }
        };
        // O título vai até duas linhas quando não há corpo.
        let title = text::body(&n.summary).font(cosmic::iced::Font {
            weight: cosmic::iced::font::Weight::Medium,
            ..cosmic::font::default()
        });
        let mut lines: Vec<Element<'_, Message>> = Vec::new();
        if n.body.is_empty() {
            lines.push(title.ellipsize(TWO_LINES).into());
        } else {
            let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.55 * alpha);
            lines.push(title.ellipsize(ONE_LINE).into());
            lines.push(
                text::caption(&n.body)
                    .class(cosmic::theme::Text::Color(dim))
                    .ellipsize(ONE_LINE)
                    .into(),
            );
        }

        // O pet reserva espaço à direita para os acessórios (o "!", a
        // ferramenta): ocupa a largura toda dele, alinhado à esquerda.
        let icon_w = match n.icon {
            notifications::Icon::Mascot(..) => mascot::size(MASCOT_MULTI).0,
            _ => 36.0,
        };
        let row = widget::row::with_children(vec![
            container(icon)
                .width(Length::Fixed(icon_w))
                .align_x(Alignment::Center)
                .into(),
            widget::column::with_children(lines)
                .width(Length::Fill)
                .spacing(2)
                .into(),
        ])
        .spacing(12)
        .align_y(Alignment::Center);

        // Clicar abre o app (se a notificação disser qual) e dispensa.
        // Aqui o `mouse_area` só trata clique; o hover vem da superfície.
        mouse_area(row)
            .on_press(Message::NotificationClicked)
            .interaction(mouse::Interaction::Pointer)
            .into()
    }

    fn push_notification(&mut self, n: Notification) -> Task<Message> {
        self.notifications.push_back(n);
        // Fila longa demais: descarta as mais antigas ainda não vistas.
        while self.notifications.len() > MAX_QUEUED_NOTIFICATIONS {
            self.notifications.remove(1);
        }
        if self.notifications.len() == 1 {
            self.arm_notification(NOTIFICATION_DURATION)
        } else {
            Task::none()
        }
    }

    /// Aviso quando o Claude termina o turno ou pede aprovação com você em
    /// outra janela (no terminal você já está vendo).
    /// Vem com a chave do pet: a cor dele só é conhecida depois de
    /// `rebuild_agents` (sessão nova), então `pet_tinted` a põe depois.
    fn agent_notice(&self, stats: &AgentStats) -> Option<(Notification, String)> {
        let before = self.stats_for(stats.provider)?;
        // Por sessão: uma terminar enquanto outra trabalha também avisa.
        let was = |id: &str| before.sessions.iter().find(|s| s.id == id);
        let (summary, pose, session) = stats.sessions.iter().find_map(|s| {
            let prev = was(&s.id);
            if s.waiting && !prev.is_some_and(|p| p.waiting) {
                Some((
                    format!("{} precisa de você", stats.provider.label()),
                    Pose::Waiting,
                    s,
                ))
            } else if s.celebrating && !s.waiting && !prev.is_some_and(|p| p.celebrating) {
                Some((
                    format!("{} terminou", stats.provider.label()),
                    Pose::Celebrating,
                    s,
                ))
            } else {
                None
            }
        })?;
        if self.focused.as_deref().is_some_and(|id| {
            if session.desktop {
                fullscreen::is_agent_desktop(stats.provider, id)
            } else {
                fullscreen::is_terminal(id)
            }
        }) || notifications::do_not_disturb()
        {
            return None;
        }
        let key = pets::key(session).to_owned();
        Some((
            Notification {
                summary: summary.to_owned(),
                body: session.project.clone(),
                session_title: session.title.clone(),
                session_desktop: session.desktop.then_some(session.provider),
                icon: notifications::Icon::Mascot(pose, stats.provider, 0),
                desktop_entry: None,
            },
            key,
        ))
    }

    /// Notificação de agente com a cor do pet da sessão.
    fn pet_tinted(&self, (mut n, key): (Notification, String)) -> Notification {
        if let notifications::Icon::Mascot(_, provider, tint) = &mut n.icon {
            let visible = self.slimes().into_iter().find(|s| s.key == key);
            *tint = visible
                .and_then(|slime| {
                    (0..pets::MAX_SLIMES).find(|i| pets::tint(*provider, *i) == slime.tint)
                })
                .or_else(|| self.pets.tint(&key))
                .unwrap_or_default();
        }
        n
    }

    /// Agenda o fim da notificação da frente da fila.
    fn arm_notification(&mut self, duration: Duration) -> Task<Message> {
        self.notification_seq += 1;
        let seq = self.notification_seq;
        cosmic::task::future(async move {
            tokio::time::sleep(duration).await;
            Message::NotificationExpired(seq)
        })
    }

    fn view_compact(&self, alpha: f32) -> Element<'_, Message> {
        // Com o mascote na tela vira uma atividade ao vivo: ele à esquerda,
        // há quanto tempo trabalha à direita, nada no meio.
        let slimes = self.slimes();
        let poses: Vec<Pose> = if slimes.is_empty() {
            self.badge_pose().into_iter().collect()
        } else {
            slimes.iter().map(|s| s.pose).collect()
        };
        if !poses.is_empty() {
            let color = if poses.contains(&Pose::Waiting) {
                WAITING_AMBER
            } else {
                mascot::body_color(self.mascot_provider())
            };
            let mut items: Vec<Element<'_, Message>> = if slimes.is_empty() {
                vec![self.mascot(poses[0], MASCOT_SMALL, alpha)]
            } else {
                slimes
                    .iter()
                    .map(|s| {
                        self.tinted_mascot(
                            s.pose,
                            MASCOT_SMALL,
                            alpha,
                            (s.provider, s.tint),
                            s.ended,
                            &s.key,
                        )
                    })
                    .collect()
            };
            items.push(widget::Space::new().width(Length::Fill).into());
            // Dois ou mais trabalhando: bolinhas em onda nas cores dos
            // agentes, em vez de um tempo e uns tokens que não diriam de quem
            // são (o detalhe fica embaixo de cada pet, na página Agents).
            // Todas as sessões (não só os 3 pets que cabem); no debug, os
            // pets fingidos.
            let poses: Vec<(Provider, Pose)> = if self.debug_sessions.is_empty() {
                self.mascot_stats()
                    .into_iter()
                    .flat_map(|s| &s.sessions)
                    .map(|s| (s.provider, pets::session_pose(s)))
                    .collect()
            } else {
                slimes.iter().map(|s| (s.provider, s.pose)).collect()
            };
            let working: Vec<(Provider, bool)> = poses
                .into_iter()
                .filter(|(_, pose)| is_working(*pose))
                .map(|(provider, pose)| (provider, pose == Pose::Waiting))
                .collect();
            if let Some(colors) = pets::dot_colors(&working, WAITING_AMBER) {
                let (w, h) = mascot::dots_size();
                items.push(
                    canvas(mascot::Dots {
                        colors,
                        t: self.mascot_t,
                        alpha,
                    })
                    .width(Length::Fixed(w))
                    .height(Length::Fixed(h))
                    .into(),
                );
            } else if let Some(since) = self.turn_since() {
                let elapsed = claude::fmt_elapsed(since.elapsed().unwrap_or_default());
                let label = match self.turn_output() {
                    0 => elapsed,
                    output => format!("{elapsed} · ↓ {}", fmt_tokens(output)),
                };
                items.push(
                    text::caption(label)
                        .size(12)
                        .font(cosmic::font::mono())
                        .class(cosmic::theme::Text::Color(Color { a: alpha, ..color }))
                        .into(),
                );
            }
            return widget::row::with_children(items)
                .spacing(4)
                .width(Length::Fill)
                .align_y(Alignment::Center)
                .into();
        }
        // Arquivos na bandeja: ícone dela à esquerda, quantos à direita.
        if !self.tray.items.is_empty() {
            return widget::row::with_children(vec![
                faded_icon(tray::ICON, 14, alpha).into(),
                widget::Space::new().width(Length::Fill).into(),
                text::caption(self.tray.items.len().to_string()).into(),
                faded_icon("text-x-generic-symbolic", 12, alpha).into(),
            ])
            .spacing(4)
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .into();
        }
        widget::Space::new().into()
    }

    fn stats_for(&self, provider: Provider) -> Option<&AgentStats> {
        match provider {
            Provider::Claude => self.claude_only.as_ref(),
            Provider::Codex => self.codex.as_ref(),
        }
    }

    fn limits_for(&self, provider: Provider) -> Option<&Limits> {
        match provider {
            Provider::Claude => self.limits.as_ref(),
            Provider::Codex => self.codex_limits.as_ref(),
        }
    }

    fn mascot_stats(&self) -> Option<&AgentStats> {
        if self.shown == Mode::Claude {
            self.stats_for(self.selected_agent)
        } else {
            self.agents.as_ref()
        }
    }

    fn mascot_provider(&self) -> Provider {
        self.debug_provider
            .unwrap_or_else(|| self.mascot_stats().map(|s| s.provider).unwrap_or_default())
    }

    fn rebuild_agents(&mut self) {
        // Sem escolha sua, o Claude volta a ser o padrão assim que os dados
        // dele chegam (o Codex pode chegar antes, na partida).
        if !self.agent_chosen && self.claude_only.is_some() {
            self.selected_agent = Provider::Claude;
        } else if self.stats_for(self.selected_agent).is_none() {
            self.selected_agent = if self.claude_only.is_some() {
                Provider::Claude
            } else {
                Provider::Codex
            };
        }
        self.agents = agents::combine(self.claude_only.as_ref(), self.codex.as_ref());
        self.assign_tints();
    }

    fn assign_tints(&mut self) {
        let groups = [&self.claude_only, &self.codex].map(|stats| {
            stats
                .iter()
                .flat_map(|s| &s.sessions)
                .map(pets::key)
                .collect()
        });
        self.pets.update(groups, Instant::now());
    }

    /// Início do turno em andamento; com várias sessões, o mais antigo.
    fn turn_since(&self) -> Option<SystemTime> {
        self.agents
            .iter()
            .flat_map(|s| &s.sessions)
            .filter(|s| s.active || s.waiting || s.compacting)
            .filter_map(|s| s.since)
            .min()
    }

    /// Tokens de saída dos turnos em andamento.
    fn turn_output(&self) -> u64 {
        self.agents
            .iter()
            .flat_map(|s| &s.sessions)
            .filter(|s| s.active || s.waiting || s.compacting)
            .map(|s| s.turn_output)
            .sum()
    }

    /// Pose do mascote; `None` sem logs do Claude Code.
    fn mascot_pose(&self) -> Option<Pose> {
        if let Some(start) = self.debug_tour {
            return Some(tour_at(start.elapsed()).0);
        }
        let stats = self.mascot_stats()?;
        if self.debug_pose.is_some() {
            return self.debug_pose;
        }
        if self.petted.is_some_and(|at| at.elapsed() < PETTED) {
            return Some(Pose::Petted);
        }
        // Sessão encerrada: a despedida passa na frente (dura 1,5 s).
        if stats.leaving.is_some() {
            return Some(if stats.cleared {
                Pose::Cleared
            } else {
                Pose::Leaving
            });
        }
        if let Some(pose) = Busy::of_stats(stats).pose() {
            return Some(pose);
        }
        Some(
            if self
                .limits_for(stats.provider)
                .is_some_and(Limits::exhausted)
            {
                Pose::Sleeping
            } else {
                // Parado há quanto tempo (só muda a cada minuto, com `now`).
                let quiet = stats.last_activity.map(|t| self.now - t);
                if quiet.is_some_and(|d| d >= NAPPING_AFTER) {
                    Pose::Napping
                } else if quiet.is_some_and(|d| d >= BORED_AFTER) {
                    Pose::Bored
                } else {
                    Pose::Idle
                }
            },
        )
    }

    /// Com duas ou mais sessões em andamento, um slime para cada (pose,
    /// projeto, cor); senão, vazio e vale o mascote único.
    fn slimes(&self) -> Vec<Slime> {
        if self.debug_tour.is_some() {
            return Vec::new();
        }
        let mut list: Vec<Slime> = if self.debug_sessions.is_empty() {
            self.mascot_stats()
                .into_iter()
                .flat_map(|s| &s.sessions)
                .enumerate()
                .map(|(i, session)| Slime {
                    key: pets::key(session).to_owned(),
                    pose: pets::session_pose(session),
                    since: session.since,
                    output: session.turn_output,
                    provider: session.provider,
                    project: format!("{} · {}", session.provider.label(), session.project),
                    title: session.title.clone(),
                    ended: session.ended,
                    desktop: session.desktop.then_some(session.provider),
                    tint: pets::tint(
                        session.provider,
                        self.pets.tint(pets::key(session)).unwrap_or(i),
                    ),
                })
                .collect()
        } else {
            self.debug_sessions
                .iter()
                .enumerate()
                .map(|(i, pose)| Slime {
                    key: format!("debug-{i}"),
                    pose: *pose,
                    since: is_working(*pose)
                        .then(|| SystemTime::now() - Duration::from_secs(60 * (i as u64 + 1))),
                    output: 0,
                    provider: self.selected_agent,
                    project: format!("sessão {}", i + 1),
                    title: None,
                    ended: None,
                    desktop: None,
                    tint: pets::tint(self.selected_agent, i),
                })
                .collect()
        };
        if list.len() < 2 {
            return Vec::new();
        }
        // Cada pet no lugar em que chegou (não pula quando outro passa a
        // esperar); quem espera aprovação nunca fica de fora.
        list.sort_by_key(|s| self.pets.order(&s.key));
        let mut shown = pets::visible(list, pets::MAX_SLIMES, |s| s.pose == Pose::Waiting);
        let colors = pets::visible_colors(
            &shown
                .iter()
                .map(|s| (s.provider, s.tint))
                .collect::<Vec<_>>(),
        );
        for (slime, color) in shown.iter_mut().zip(colors) {
            slime.tint = color;
        }
        shown
    }

    /// Na ilha fechada o mascote só aparece quando não está parado.
    fn badge_pose(&self) -> Option<Pose> {
        self.mascot_pose()
            .filter(|p| !matches!(p, Pose::Idle | Pose::Bored | Pose::Napping))
    }

    fn mascot(&self, pose: Pose, scale: f32, alpha: f32) -> Element<'static, Message> {
        let ended = self.mascot_stats().and_then(|s| s.leaving);
        self.tinted_mascot(
            pose,
            scale,
            alpha,
            (
                self.mascot_provider(),
                mascot::body_color(self.mascot_provider()),
            ),
            ended,
            "",
        )
    }

    /// `ended`: quando a sessão encerrou, para a despedida contar dali.
    fn tinted_mascot(
        &self,
        pose: Pose,
        scale: f32,
        alpha: f32,
        appearance: (Provider, Color),
        ended: Option<SystemTime>,
        key: &str,
    ) -> Element<'static, Message> {
        let (provider, body) = appearance;
        let (w, h) = mascot::size(scale);
        canvas(Mascot {
            provider,
            pose,
            // O carinho conta do clique: o coração sempre sobe do começo.
            t: match (self.petted, ended) {
                // No tour, cada pose conta do começo dela.
                _ if self.debug_tour.is_some() => {
                    tour_at(self.debug_tour.unwrap().elapsed()).1.as_secs_f32()
                }
                (Some(at), _) if pose == Pose::Petted => at.elapsed().as_secs_f32(),
                (_, Some(at)) if matches!(pose, Pose::Leaving | Pose::Cleared) => {
                    at.elapsed().unwrap_or_default().as_secs_f32()
                }
                _ if pose == Pose::Startled => self
                    .pose_changes
                    .get(key)
                    .filter(|(p, _)| *p == pose)
                    .map_or(0.0, |(_, at)| at.elapsed().as_secs_f32()),
                _ => self.mascot_t,
            },
            body,
            alpha,
            tired: self.debug_tired || self.limits_for(provider).is_some_and(Limits::nearly_out),
            night: self.debug_night || is_night(self.now),
        })
        .width(Length::Fixed(w))
        .height(Length::Fixed(h))
        .into()
    }

    /// Consulta os limites do plano se a última consulta for mais velha que
    /// `max_age` (ou, sem ela, que o intervalo da situação atual). Parado há
    /// muito tempo e com limite sobrando, não consulta.
    fn refresh_limits(&mut self, max_age: Option<Duration>) -> Task<Message> {
        let Some(stats) = &self.claude_only else {
            return Task::none();
        };
        if self.limits_fetching {
            return Task::none();
        }
        let recent = stats.active
            || stats
                .last_activity
                .is_some_and(|t| Local::now() - t < LIMITS_TAIL);
        let expired = self.limits.as_ref().is_some_and(|limits| {
            [&limits.session, &limits.week]
                .into_iter()
                .flatten()
                .any(|window| !window.is_current(Local::now()))
        });
        let max_age = max_age.or(if expired {
            Some(LIMITS_PAGE)
        } else if recent {
            Some(LIMITS_WORKING)
        } else if self.limits.as_ref().is_some_and(Limits::exhausted) {
            Some(LIMITS_EXHAUSTED)
        } else {
            None
        });
        let due = match (self.limits_at, max_age) {
            (None, _) => true,
            (Some(at), Some(max)) => at.elapsed() >= max,
            (Some(_), None) => false,
        };
        if !due {
            return Task::none();
        }
        self.limits_fetching = true;
        self.limits_at = Some(Instant::now());
        cosmic::task::future(async { Message::LimitsFetched(claude::fetch_limits().await) })
    }

    fn view_claude(&self, alpha: f32) -> Element<'_, Message> {
        let Some(stats) = self.stats_for(self.selected_agent) else {
            return self.view_calendar(alpha);
        };
        let limits = self.limits_for(self.selected_agent);
        let today = self.now.date_naive();
        let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.55 * alpha);
        let orange = Color {
            a: alpha,
            ..mascot::body_color(self.selected_agent)
        };
        let caption = |t: String| text::caption(t).class(cosmic::theme::Text::Color(dim));

        // Plano: sessão e semana, com o tracinho do ritmo.
        let exhausted = limits.filter(|l| l.exhausted());
        let badge = exhausted.map(|_| pill("esgotado", Color::from_rgb(0.95, 0.38, 0.33), alpha));
        let mut plan: Vec<Element<'_, Message>> = badge.into_iter().collect();
        match limits {
            Some(limits) => {
                plan.push(self.limit_meter(
                    if self.selected_agent == Provider::Codex {
                        "Principal"
                    } else {
                        "Sessão"
                    },
                    limits.session.as_ref(),
                    alpha,
                ));
                plan.push(self.limit_meter(
                    if self.selected_agent == Provider::Codex {
                        "Adicional"
                    } else {
                        "Semana"
                    },
                    limits.week.as_ref(),
                    alpha,
                ));
            }
            None => {
                let note = if self.selected_agent == Provider::Claude
                    && (self.limits_fetching || self.limits_at.is_none())
                {
                    "consultando os limites…"
                } else {
                    "limites indisponíveis"
                };
                plan.push(caption(note.to_owned()).into());
            }
        }
        let plan = widget::column::with_children(plan)
            .spacing(if exhausted.is_some() { 4 } else { 14 })
            .width(Length::Fill);

        // Agora: o mascote e o que ele está fazendo.
        let ago = if stats.active || stats.waiting {
            "agora".to_owned()
        } else {
            stats
                .last_activity
                .map(|t| fmt_ago(self.now - t))
                .unwrap_or_else(|| "sem atividade".to_owned())
        };
        let pose = self.mascot_pose().unwrap_or(Pose::Idle);
        let status = if let Some(label) = pose_label(pose) {
            let color = if pose == Pose::Waiting {
                Color {
                    a: alpha,
                    ..WAITING_AMBER
                }
            } else {
                orange
            };
            text::body(label)
                .class(cosmic::theme::Text::Color(color))
                .ellipsize(ONE_LINE)
                .into()
        } else if let Some(limits) = exhausted {
            // Dormindo até a janela esgotada zerar.
            let until = [&limits.session, &limits.week]
                .into_iter()
                .flatten()
                .find(|w| w.percent >= 100)
                .and_then(|w| w.resets)
                .map_or_else(
                    || "dormindo".to_owned(),
                    |r| format!("dormindo até {}", claude::fmt_when(r, self.now)),
                );
            text::body(until).ellipsize(ONE_LINE).into()
        } else {
            text::body(match pose {
                Pose::Bored => "de bobeira",
                Pose::Napping => "cochilando",
                _ => "parado",
            })
            .into()
        };
        let project = stats.session.as_ref().map_or_else(
            || ago.clone(),
            |session| format!("{} · {ago}", session.project),
        );
        let slimes = self.slimes();
        let now: Element<'_, Message> = if slimes.is_empty() {
            let mut column = Vec::new();
            if let Some(pose) = self.mascot_pose() {
                // Clique: carinho (pulinho com coração).
                column.push(
                    mouse_area(
                        container(self.mascot(pose, MASCOT_BIG, alpha)).padding(Padding {
                            left: mascot::center_inset(MASCOT_BIG),
                            ..Padding::ZERO
                        }),
                    )
                    .on_press(Message::PetMascot)
                    .interaction(mouse::Interaction::Pointer)
                    .into(),
                );
            }
            column.push(status);
            column.push(caption(project).ellipsize(ONE_LINE).into());
            widget::column::with_children(column)
                .spacing(4)
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .into()
        } else {
            // Várias sessões: um slime por sessão, com o projeto embaixo
            // (âmbar se ela espera você). Clicar foca o terminal dela.
            widget::row::with_children(
                slimes
                    .into_iter()
                    .map(|slime| {
                        let label = caption(slime.project).ellipsize(ONE_LINE);
                        let label = if slime.pose == Pose::Waiting {
                            label.class(cosmic::theme::Text::Color(Color {
                                a: alpha,
                                ..WAITING_AMBER
                            }))
                        } else {
                            label
                        };
                        let mut column = vec![
                            self.tinted_mascot(
                                slime.pose,
                                MASCOT_MULTI,
                                alpha,
                                (slime.provider, slime.tint),
                                slime.ended,
                                &slime.key,
                            ),
                            label.into(),
                        ];
                        // O tempo e os tokens desta sessão (na ilha fechada,
                        // com várias, ficam só as bolinhas).
                        if let Some(since) = slime.since {
                            let elapsed = claude::fmt_elapsed(since.elapsed().unwrap_or_default());
                            let turn = match slime.output {
                                0 => elapsed,
                                output => format!("{elapsed} · ↓ {}", fmt_tokens(output)),
                            };
                            column.push(
                                caption(turn)
                                    .font(cosmic::font::mono())
                                    .ellipsize(ONE_LINE)
                                    .into(),
                            );
                        }
                        let column = widget::column::with_children(column)
                            .spacing(4)
                            .width(Length::Fill)
                            .align_x(Alignment::Center);
                        mouse_area(column)
                            .on_press(Message::FocusSession(slime.title, slime.desktop))
                            .interaction(mouse::Interaction::Pointer)
                            .into()
                    })
                    .collect::<Vec<Element<'_, Message>>>(),
            )
            .spacing(4)
            .width(Length::Fill)
            .into()
        };

        // Tendência: barras dos últimos 7 dias, hoje em laranja.
        let days: Vec<NaiveDate> = (0..7u64)
            .rev()
            .map(|back| today - chrono::Days::new(back))
            .collect();
        let max = days
            .iter()
            .map(|d| stats.day(*d).total())
            .max()
            .unwrap_or(0)
            .max(1);
        let bars = widget::row::with_children(
            days.iter()
                .map(|d| {
                    let fraction = stats.day(*d).total() as f32 / max as f32;
                    let color = if *d == today {
                        orange
                    } else {
                        Color::from_rgba(1.0, 1.0, 1.0, 0.22 * alpha)
                    };
                    trend_bar(fraction, color, weekday_letter(*d), dim)
                })
                .collect::<Vec<Element<'_, Message>>>(),
        );
        let usage = widget::column::with_children(vec![
            widget::row::with_children(vec![
                text::title3(fmt_tokens(stats.day(today).total())).into(),
                caption("hoje".to_owned()).into(),
            ])
            .spacing(6)
            .align_y(Alignment::Center)
            .into(),
            bars.into(),
        ])
        .spacing(10)
        .width(Length::Fill);

        let details = widget::row::with_children(vec![
            container(now).width(Length::Fixed(AGENTS_NOW)).into(),
            divider(HOME_DIVIDER, alpha),
            plan.into(),
            divider(HOME_DIVIDER, alpha),
            container(usage).width(Length::Fixed(AGENTS_USAGE)).into(),
        ])
        .spacing(14)
        .align_y(Alignment::Center);
        let selector = widget::row::with_children(
            [Provider::Claude, Provider::Codex]
                .into_iter()
                .map(|provider| {
                    let selected = provider == self.selected_agent;
                    button::custom(text::caption(provider.label()).class(
                        cosmic::theme::Text::Color(Color {
                            a: if selected { alpha } else { 0.55 * alpha },
                            ..mascot::body_color(provider)
                        }),
                    ))
                    .padding([2, 8])
                    .on_press_maybe(
                        self.stats_for(provider)
                            .is_some()
                            .then_some(Message::SelectAgent(provider)),
                    )
                    .class(cosmic::theme::Button::Custom {
                        active: Box::new(move |_, _| icon_button_style(alpha, selected)),
                        disabled: Box::new(move |_| icon_button_style(0.35 * alpha, false)),
                        hovered: Box::new(move |_, _| icon_button_style(alpha, true)),
                        pressed: Box::new(move |_, _| icon_button_style(alpha, true)),
                    })
                    .into()
                })
                .collect::<Vec<Element<'_, Message>>>(),
        )
        .spacing(4);
        widget::column::with_children(vec![selector.into(), details.into()])
            .spacing(8)
            .into()
    }

    /// Uma janela do plano: nome, tempo até zerar, % e a barra com o ritmo.
    fn limit_meter(
        &self,
        label: &'static str,
        window: Option<&claude::Window>,
        alpha: f32,
    ) -> Element<'static, Message> {
        let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.55 * alpha);
        let Some(window) = window.filter(|window| window.is_current(Local::now())) else {
            let head = widget::row::with_children(vec![
                text::body(label).into(),
                widget::Space::new().width(Length::Fill).into(),
                text::caption("aguardando dados")
                    .class(cosmic::theme::Text::Color(dim))
                    .into(),
            ])
            .spacing(4)
            .align_y(Alignment::Center);
            let bar = Meter::single(
                0.0,
                Color::TRANSPARENT,
                Color::from_rgba(1.0, 1.0, 1.0, 0.12 * alpha),
            );
            return widget::column::with_children(vec![
                head.into(),
                canvas(bar)
                    .width(Length::Fill)
                    .height(Length::Fixed(meter::HEIGHT))
                    .into(),
            ])
            .into();
        };
        let mut head = widget::row::with_capacity(4)
            .spacing(4)
            .align_y(Alignment::Center)
            .push(text::body(label));
        if let Some(left) = window.left(self.now) {
            head = head
                .push(faded_icon("view-refresh-symbolic", 11, 0.55 * alpha))
                .push(text::caption(claude::fmt_left(left)).class(cosmic::theme::Text::Color(dim)));
        }
        let color = if window.percent >= 90 {
            Color::from_rgba(0.95, 0.38, 0.33, alpha)
        } else {
            Color {
                a: alpha,
                ..mascot::body_color(self.selected_agent)
            }
        };
        let head = head
            .push(widget::Space::new().width(Length::Fill))
            .push(text::heading(format!("{}%", window.percent)));
        let bar = Meter {
            marker: window
                .pace(self.now)
                .map(|p| (p, Color::from_rgba(1.0, 1.0, 1.0, 0.85 * alpha))),
            ..Meter::single(
                f32::from(window.percent.min(100)) / 100.0,
                color,
                Color::from_rgba(1.0, 1.0, 1.0, 0.12 * alpha),
            )
        };
        widget::column::with_children(vec![
            head.into(),
            canvas(bar)
                .width(Length::Fill)
                .height(Length::Fixed(meter::HEIGHT))
                .into(),
        ])
        .into()
    }

    fn view_media(&self, alpha: f32) -> Element<'_, Message> {
        let Some(media) = &self.media else {
            return self.view_compact(alpha);
        };
        let art: Element<'_, Message> = match &self.art {
            Some((_, art)) => {
                let p = self.anim.hover().min(1.0);
                // Lado par, pelo mesmo motivo do `content_size`.
                let side = ((MINI_ART.0 + p * (MINI_ART.1 - MINI_ART.0)) / 2.0).round() * 2.0;
                album_art(&art.handle, side, side / 4.0, alpha)
            }
            None => faded_icon("audio-x-generic-symbolic", 14, alpha).into(),
        };
        // Como o mascote: capa à esquerda, ondinhas à direita, nada no meio
        // (o título aparece com a ilha aberta).
        widget::row::with_children(vec![
            art,
            widget::Space::new().width(Length::Fill).into(),
            // Ondinhas na cor da capa à direita.
            canvas(Wave {
                t: self.wave_t,
                playing: media.playing,
                color: Color {
                    a: alpha,
                    ..self.art.as_ref().map_or(WAVE_DEFAULT, |(_, a)| a.accent)
                },
            })
            .width(Length::Fixed(wave::WIDTH))
            .height(Length::Fixed(wave::HEIGHT))
            .into(),
        ])
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    }

    /// Timer acabou: toca o som, avisa e, no pomodoro, emenda a pausa.
    fn timer_tick(&mut self) -> Task<Message> {
        let now = SystemTime::now();
        let Some(t) = self.timer.filter(|t| t.done(now)) else {
            return Task::none();
        };
        self.timer = t.next(now);
        let mut cmd = std::process::Command::new("pw-play");
        cmd.arg(TIMER_SOUND);
        if let Err(err) = crate::spawn_detached(&mut cmd) {
            tracing::warn!(?err, "não consegui tocar o som do timer");
        }
        // Aberta, a página já mostra; o aviso a fecharia por uns segundos.
        if self.open {
            return Task::none();
        }
        self.show_event(Event::TimerDone(match t.kind {
            timer::Kind::Plain => "Tempo esgotado",
            timer::Kind::Focus => "Hora da pausa",
            timer::Kind::Break => "Pausa acabou",
        }))
    }

    /// Lembretes de compromisso que deram a hora desde a última checagem.
    fn check_agenda(&mut self) -> Task<Message> {
        let now = self.now.naive_local();
        // Voltando de uma suspensão, lembrete velho não vale mais.
        let since = self.reminded_until.max(now - chrono::TimeDelta::minutes(5));
        self.reminded_until = now;
        let Some(reminder) = self.agenda.due(since, now).pop() else {
            return Task::none();
        };
        let (title, now) = match reminder {
            Reminder::Soon(title) => (title, false),
            Reminder::Now(title) => (title, true),
        };
        if now {
            let mut cmd = std::process::Command::new("pw-play");
            cmd.arg(AGENDA_SOUND);
            if let Err(err) = crate::spawn_detached(&mut cmd) {
                tracing::warn!(?err, "não consegui tocar o som do lembrete");
            }
        }
        // Aberta, o aviso a fecharia por uns segundos; fica só o som.
        if self.open {
            return Task::none();
        }
        self.show_event(Event::Agenda { title, now })
    }

    fn timer_color(t: &timer::Timer) -> Color {
        if t.kind == timer::Kind::Break {
            BATTERY_GREEN
        } else {
            TIMER_ORANGE
        }
    }

    /// Fechada: aro à esquerda, tempo à direita (apagado se pausado).
    fn view_countdown(&self, alpha: f32) -> Element<'_, Message> {
        let Some(t) = &self.timer else {
            return self.view_compact(alpha);
        };
        let now = SystemTime::now();
        let color = Self::timer_color(t);
        let a = if t.paused() { 0.5 * alpha } else { alpha };
        widget::row::with_children(vec![
            canvas(Ring {
                fraction: t.fraction_left(now),
                color: Color { a, ..color },
                track: Color {
                    a: 0.25 * a,
                    ..color
                },
                width: 2.5,
            })
            .width(Length::Fixed(16.0))
            .height(Length::Fixed(16.0))
            .into(),
            widget::Space::new().width(Length::Fill).into(),
            text::body(timer::fmt(t.left(now)))
                .class(cosmic::theme::Text::Color(Color { a, ..color }))
                .into(),
        ])
        .spacing(10)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .into()
    }

    /// Página do timer: aro com o tempo, controles e tempos prontos.
    /// Mesmo desenho da tela inicial: à esquerda o aro e o estado, à direita
    /// os tempos prontos, com o que está correndo aceso.
    fn view_timer(&self, alpha: f32) -> Element<'_, Message> {
        let now = SystemTime::now();
        let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.55 * alpha);
        let (fraction, color) = match &self.timer {
            Some(t) => (t.fraction_left(now), Self::timer_color(t)),
            None => (0.0, TIMER_ORANGE),
        };
        let inside: Element<'_, Message> = match &self.timer {
            Some(t) => text::title3(timer::fmt(t.left(now))).into(),
            None => faded_icon("alarm-symbolic", 32, 0.45 * alpha).into(),
        };
        let ring = Stack::with_children(vec![
            canvas(Ring {
                fraction,
                color: Color { a: alpha, ..color },
                track: Color::from_rgba(1.0, 1.0, 1.0, 0.1 * alpha),
                width: 5.0,
            })
            .width(Length::Fixed(PLAYER_ART))
            .height(Length::Fixed(PLAYER_ART))
            .into(),
            container(inside)
                .width(Length::Fixed(PLAYER_ART))
                .height(Length::Fixed(PLAYER_ART))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into(),
        ]);

        let mut info: Vec<Element<'_, Message>> = match &self.timer {
            Some(t) => {
                let (title, detail) = match t.kind {
                    timer::Kind::Plain => ("Timer", ""),
                    timer::Kind::Focus => ("Foco", "Pomodoro"),
                    timer::Kind::Break => ("Pausa", "Pomodoro"),
                };
                vec![
                    text::heading(title)
                        .size(15)
                        .class(cosmic::theme::Text::Color(Color { a: alpha, ..color }))
                        .into(),
                    text::caption(if t.paused() { "Pausado" } else { detail })
                        .class(cosmic::theme::Text::Color(dim))
                        .into(),
                ]
            }
            None => vec![
                text::heading("Timer").size(15).into(),
                text::caption("Escolha um tempo")
                    .class(cosmic::theme::Text::Color(dim))
                    .into(),
            ],
        };
        if let Some(t) = &self.timer {
            let toggle = if t.paused() {
                "media-playback-start-symbolic"
            } else {
                "media-playback-pause-symbolic"
            };
            info.push(
                widget::row::with_children(vec![
                    icon_button_sized(toggle, Message::TimerToggle, alpha, 20),
                    icon_button_sized("process-stop-symbolic", Message::TimerCancel, alpha, 20),
                ])
                .spacing(2)
                .into(),
            );
        }
        let left = widget::row::with_children(vec![
            ring.into(),
            widget::column::with_children(info)
                .width(Length::Fill)
                .spacing(2)
                .into(),
        ])
        .spacing(14)
        .align_y(Alignment::Center);

        let running = |kinds: &[timer::Kind], total: Duration| {
            self.timer
                .as_ref()
                .is_some_and(|t| kinds.contains(&t.kind) && t.total == total)
        };
        let presets = TIMER_PRESETS
            .iter()
            .map(|&minutes| {
                let total = Duration::from_secs(minutes * 60);
                timer_tile(
                    widget::column::with_children(vec![
                        text::title4(minutes.to_string()).into(),
                        text::caption("min")
                            .size(10)
                            .class(cosmic::theme::Text::Color(dim))
                            .into(),
                    ])
                    .align_x(Alignment::Center)
                    .into(),
                    Message::TimerStart(timer::Kind::Plain, total),
                    running(&[timer::Kind::Plain], total),
                    TIMER_TILE,
                    alpha,
                )
            })
            .collect::<Vec<_>>();
        let pomodoro = timer_tile(
            widget::row::with_children(vec![
                text::heading("Pomodoro").width(Length::Fill).into(),
                text::caption("25 + 5 min")
                    .class(cosmic::theme::Text::Color(dim))
                    .into(),
            ])
            .padding([0, 12])
            .align_y(Alignment::Center)
            .into(),
            Message::TimerStart(timer::Kind::Focus, timer::POMODORO_FOCUS),
            running(&[timer::Kind::Focus], timer::POMODORO_FOCUS)
                || running(&[timer::Kind::Break], timer::POMODORO_BREAK),
            TIMER_POMODORO,
            alpha,
        );
        let right = widget::column::with_children(vec![
            widget::row::with_children(presets).spacing(8).into(),
            pomodoro,
        ])
        .spacing(8)
        .width(Length::Fill);

        widget::row::with_children(vec![
            container(left).width(Length::Fixed(HOME_PLAYER)).into(),
            divider(HOME_DIVIDER, alpha),
            right.into(),
        ])
        .spacing(14)
        .align_y(Alignment::Center)
        .into()
    }

    /// No padrão da ilha fechada: o que é à esquerda, o indicador à direita,
    /// nada no meio.
    fn view_event<'a>(&self, event: &'a Event, alpha: f32) -> Element<'a, Message> {
        let tint = |c: Color| Color { a: alpha, ..c };
        let white = tint(Color::WHITE);
        let (icon_name, indicator): (&str, Element<'a, Message>) = match event {
            Event::TimerDone(label) => ("alarm-symbolic", text::body(*label).into()),
            Event::Agenda { title, now } => (
                "x-office-calendar-symbolic",
                widget::row::with_children(vec![
                    container(text::body(title.as_str()).ellipsize(ONE_LINE))
                        .max_width(OUTPUT_NAME_MAX)
                        .into(),
                    text::body(if *now {
                        "agora".to_owned()
                    } else {
                        format!("em {} min", agenda::HEADS_UP.num_minutes())
                    })
                    .class(cosmic::theme::Text::Color(tint(TODAY_BLUE)))
                    .into(),
                ])
                .spacing(6)
                .into(),
            ),
            Event::Output { name, icon } => (
                icon,
                container(text::body(name.as_str()).ellipsize(ONE_LINE))
                    .max_width(OUTPUT_NAME_MAX)
                    .into(),
            ),
            Event::Charging(p) => (
                "battery-good-charging-symbolic",
                percent_text(*p, tint(BATTERY_GREEN)),
            ),
            Event::Unplugged(p) => ("battery-good-symbolic", percent_text(*p, white)),
            Event::Full => (
                "battery-full-charged-symbolic",
                percent_text(100, tint(BATTERY_GREEN)),
            ),
            Event::Low(p) => (
                "battery-caution-symbolic",
                percent_text(*p, tint(BATTERY_RED)),
            ),
        };
        widget::row::with_children(vec![
            faded_icon(icon_name, 16, alpha).into(),
            widget::Space::new().width(Length::Fill).into(),
            indicator,
        ])
        .spacing(10)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .into()
    }

    fn on_volume(&mut self, new: Volume) -> Task<Message> {
        let event = self.volume_event(new);
        Task::batch([event, self.sync_hardware()])
    }

    /// O PipeWire, ao mudar o volume do sistema, mexe só no "PCM" da placa;
    /// o "PCM 1" fica para trás e o fone desbalanceia. Com a opção ligada,
    /// iguala os dois a cada mudança.
    fn sync_hardware(&self) -> Task<Message> {
        match self.volume.as_ref().and_then(|v| v.alsa_card) {
            Some(card) if self.hw_sync => {
                cosmic::task::future(async move { Message::AlsaSynced(alsa::equalize(card).await) })
            }
            _ => Task::none(),
        }
    }

    fn volume_event(&mut self, new: Volume) -> Task<Message> {
        let Some(old) = self.volume.replace(new.clone()) else {
            // Primeiro valor é só o estado inicial.
            return Task::none();
        };
        if new.sink != old.sink || new.port != old.port {
            let port = new.port.as_deref();
            self.show_event(Event::Output {
                name: volume::short_name(&new.sink, &new.description, port),
                icon: volume::output_icon(&new.sink, &new.description, port),
            })
        } else {
            // Mudança de volume não vira aviso: o OSD do COSMIC já mostra
            // (e não dá para desligar), os dois juntos poluíam a tela.
            Task::none()
        }
    }

    /// Microfone e câmera em uso.
    fn privacy(&self) -> (bool, bool) {
        if let Some(debug) = self.debug_privacy {
            return debug;
        }
        (
            self.volume
                .as_ref()
                .is_some_and(|v| !v.recording.is_empty()),
            !self.camera.is_empty(),
        )
    }

    /// Pontinhos do indicador de privacidade (laranja: microfone; verde:
    /// câmera), um embaixo do outro.
    fn privacy_dots(&self, alpha: f32) -> Option<Element<'_, Message>> {
        let (mic, cam) = self.privacy();
        let dots: Vec<Element<'_, Message>> = [(mic, MIC_ORANGE), (cam, CAMERA_GREEN)]
            .into_iter()
            .filter(|(on, _)| *on)
            .map(|(_, color)| privacy_dot(color, alpha))
            .collect();
        (!dots.is_empty()).then(|| widget::column::with_children(dots).spacing(3).into())
    }

    /// Bandeja: arquivos soltos na ilha, para arrastar dela para outro lugar,
    /// numa área tracejada (acesa com um arrasto em cima).
    fn view_tray(&self, alpha: f32) -> Element<'_, Message> {
        let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.55 * alpha);
        let count = self.tray.items.len();
        // A borda só aparece com um arrasto por cima.
        let zone_color = if self.drag_over {
            Color {
                a: alpha,
                ..CLAUDE_ORANGE
            }
        } else {
            Color::TRANSPARENT
        };
        // Com itens, um arrasto por cima só acende a borda: trocar os itens
        // pelo aviso tirava da tela o item sendo arrastado para fora (o
        // cursor começa sobre a ilha), e o fim do arrasto se perdia.
        let inside: Element<'_, Message> = if count == 0 {
            widget::column::with_children(vec![
                faded_icon(tray::ICON, 28, 0.45 * alpha).into(),
                text::caption(if self.drag_over {
                    "Solte para guardar aqui"
                } else {
                    "Arraste arquivos até a ilha"
                })
                .class(cosmic::theme::Text::Color(dim))
                .into(),
            ])
            .spacing(6)
            .align_x(Alignment::Center)
            .into()
        } else {
            let mut tiles: Vec<Element<'_, Message>> = self
                .tray
                .items
                .iter()
                // Os mais recentes primeiro.
                .rev()
                .take(TRAY_SHOWN)
                .map(|path| tray_tile(path, alpha))
                .collect();
            if count > TRAY_SHOWN {
                tiles.push(
                    text::body(format!("+{}", count - TRAY_SHOWN))
                        .class(cosmic::theme::Text::Color(dim))
                        .into(),
                );
            }
            widget::row::with_children(tiles)
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
        };
        let inside = container(inside)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding([0, 8])
            .align_x(if count == 0 {
                Alignment::Center
            } else {
                Alignment::Start
            })
            .align_y(Alignment::Center);
        container(
            Stack::with_children(vec![
                canvas(DropZone {
                    color: zone_color,
                    radius: 14.0,
                })
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
                inside.into(),
            ])
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .padding(cosmic::iced::padding::bottom(14))
        .into()
    }

    /// Mês: a grade à esquerda e, à direita, o dia de hoje em destaque.
    fn view_calendar(&self, alpha: f32) -> Element<'_, Message> {
        let today = self.now.date_naive();
        let picked = self.picked_day.unwrap_or(today);
        let start = calendar::month_start(today, self.month_offset);
        let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.45 * alpha);

        let mut nav: Vec<Element<'_, Message>> = vec![
            text::title3(format!("{}.", calendar::short_month(start)))
                .font(cosmic::font::bold())
                .into(),
            text::caption(start.year().to_string())
                .class(cosmic::theme::Text::Color(dim))
                .width(Length::Fill)
                .into(),
        ];
        if self.month_offset != 0 {
            nav.push(ghost_button(
                text::caption("Hoje").into(),
                Message::ShiftMonth(-self.month_offset),
                alpha,
            ));
        }
        nav.push(icon_button_sized(
            "go-previous-symbolic",
            Message::ShiftMonth(-1),
            0.6 * alpha,
            14,
        ));
        nav.push(icon_button_sized(
            "go-next-symbolic",
            Message::ShiftMonth(1),
            0.6 * alpha,
            14,
        ));
        let nav = widget::row::with_children(nav)
            .spacing(6)
            .align_y(Alignment::Center);

        let weekdays = widget::row::with_children(
            calendar::WEEKDAYS
                .iter()
                .map(|d| {
                    container(text::caption(*d).class(cosmic::theme::Text::Color(dim)))
                        .width(Length::Fill)
                        .align_x(Alignment::Center)
                        .into()
                })
                .collect::<Vec<Element<'_, Message>>>(),
        );

        let mut rows = vec![nav.into(), weekdays.into()];
        for week in calendar::grid(start) {
            rows.push(
                widget::row::with_children(
                    week.iter()
                        .map(|day| {
                            day_cell(
                                *day,
                                DayLook {
                                    in_month: day.month() == start.month(),
                                    today: *day == today,
                                    picked: *day == picked,
                                    marked: self.agenda.has(*day),
                                },
                                alpha,
                            )
                        })
                        .collect::<Vec<Element<'_, Message>>>(),
                )
                .into(),
            );
        }
        let grid = widget::column::with_children(rows)
            .spacing(3)
            .width(Length::Fixed(MONTH_GRID));

        let side = self.day_agenda(picked, picked == today, alpha);

        widget::row::with_children(vec![grid.into(), divider(MONTH_DIVIDER, alpha), side])
            .spacing(14)
            .align_y(Alignment::Center)
            .into()
    }

    /// Ao lado do mês: o dia escolhido, os compromissos dele e o campo para
    /// marcar um novo.
    fn day_agenda(&self, day: NaiveDate, today: bool, alpha: f32) -> Element<'_, Message> {
        let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.45 * alpha);
        let number_color = if today { TODAY_BLUE } else { Color::WHITE };
        let head = widget::row::with_children(vec![
            text::title1(day.day().to_string())
                .size(40)
                .font(cosmic::font::bold())
                .class(cosmic::theme::Text::Color(Color {
                    a: alpha,
                    ..number_color
                }))
                .into(),
            widget::column::with_children(vec![
                text::heading(calendar::weekday_name(day)).size(15).into(),
                text::caption(format!(
                    "{} de {}",
                    calendar::MONTHS[day.month0() as usize],
                    day.year()
                ))
                .class(cosmic::theme::Text::Color(dim))
                .into(),
            ])
            .into(),
        ])
        .spacing(10)
        .align_y(Alignment::Center);

        let entries: Vec<&agenda::Entry> = self.agenda.on(day).collect();
        let mut list: Vec<Element<'_, Message>> = entries
            .iter()
            .take(AGENDA_SHOWN)
            .map(|e| agenda_row(e, alpha))
            .collect();
        if entries.is_empty() {
            list.push(
                text::caption("Nada marcado")
                    .class(cosmic::theme::Text::Color(dim))
                    .into(),
            );
        } else if entries.len() > AGENDA_SHOWN {
            list.push(
                text::caption(format!("+{}", entries.len() - AGENDA_SHOWN))
                    .class(cosmic::theme::Text::Color(dim))
                    .into(),
            );
        }

        let form = widget::row::with_children(vec![
            agenda_field(
                "Novo compromisso",
                &self.draft_title,
                Message::DraftTitle,
                false,
                alpha,
            )
            .width(Length::Fill)
            .into(),
            agenda_field(
                "hora",
                &self.draft_time,
                Message::DraftTime,
                self.draft_bad_time,
                alpha,
            )
            .width(Length::Fixed(58.0))
            .into(),
            small_icon_button("list-add-symbolic", Message::AddEntry, alpha),
        ])
        .spacing(6)
        .align_y(Alignment::Center);

        widget::column::with_children(vec![
            head.into(),
            widget::column::with_children(list).spacing(4).into(),
            form.into(),
        ])
        .spacing(12)
        .width(Length::Fill)
        .into()
    }

    /// Tela inicial: player, faixa do calendário e, no canto, um círculo com
    /// o timer ou o Claude, separados por divisórias finas.
    fn view_expanded(&self, alpha: f32) -> Element<'_, Message> {
        widget::row::with_children(vec![
            container(self.home_player(alpha))
                .width(Length::Fixed(HOME_PLAYER))
                .into(),
            divider(HOME_DIVIDER, alpha),
            self.home_calendar(alpha),
            divider(HOME_DIVIDER, alpha),
            self.home_corner(alpha),
        ])
        .spacing(14)
        .align_y(Alignment::Center)
        .into()
    }

    fn home_player(&self, alpha: f32) -> Element<'_, Message> {
        let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.55 * alpha);
        let art: Element<'_, Message> = match (&self.media, &self.art) {
            (Some(_), Some((_, art))) => framed_art(art, alpha),
            _ => container(faded_icon("audio-x-generic-symbolic", 36, alpha))
                .width(Length::Fixed(PLAYER_ART))
                .height(Length::Fixed(PLAYER_ART))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .class(cosmic::theme::Container::custom(move |_| {
                    container::Style {
                        background: Some(Color::from_rgba(1.0, 1.0, 1.0, 0.1 * alpha).into()),
                        border: Border {
                            radius: PLAYER_ART_RADIUS.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }))
                .into(),
        };
        let Some(media) = &self.media else {
            return widget::row::with_children(vec![
                art,
                text::body("Nada tocando")
                    .class(cosmic::theme::Text::Color(dim))
                    .into(),
            ])
            .spacing(14)
            .align_y(Alignment::Center)
            .into();
        };

        let mut details: Vec<Element<'_, Message>> = vec![
            text::heading(&media.title)
                .size(15)
                .ellipsize(ONE_LINE)
                .into(),
        ];
        for line in [&media.artist, &media.album] {
            if !line.is_empty() {
                details.push(
                    text::caption(line)
                        .class(cosmic::theme::Text::Color(dim))
                        .ellipsize(ONE_LINE)
                        .into(),
                );
            }
        }
        let play_icon = if media.playing {
            "media-playback-pause-symbolic"
        } else {
            "media-playback-start-symbolic"
        };
        details.push(
            widget::row::with_children(vec![
                icon_button_sized(
                    "media-skip-backward-symbolic",
                    Message::MediaCommand(Command::Previous),
                    alpha,
                    16,
                ),
                icon_button_sized(
                    play_icon,
                    Message::MediaCommand(Command::PlayPause),
                    alpha,
                    20,
                ),
                icon_button_sized(
                    "media-skip-forward-symbolic",
                    Message::MediaCommand(Command::Next),
                    alpha,
                    16,
                ),
            ])
            .spacing(2)
            .align_y(Alignment::Center)
            .into(),
        );
        if let Some(length) = media.length {
            // Arrastando, mostra a posição do dedo; senão, a do player.
            let position = match self.seek_drag {
                Some(frac) => length.mul_f32(frac),
                None => self.position.unwrap_or_default().min(length),
            };
            let frac = position.as_secs_f32() / length.as_secs_f32();
            details.push(if media.seek_id.is_some() {
                white_slider(
                    0.0..=1.0f32,
                    frac,
                    0.001,
                    Message::Seek,
                    Message::SeekReleased,
                    alpha,
                    4.0,
                )
            } else {
                bar(frac, alpha, 4)
            });
        }

        widget::row::with_children(vec![
            art,
            widget::column::with_children(details)
                .width(Length::Fill)
                .spacing(2)
                .into(),
        ])
        .spacing(14)
        .align_y(Alignment::Center)
        .into()
    }

    /// Mês e os dias em volta de hoje, sumindo para as pontas. Abre o mês
    /// inteiro ao clicar.
    fn home_calendar(&self, alpha: f32) -> Element<'_, Message> {
        let today = self.now.date_naive();
        let month = calendar::short_month(today);
        let days = (-HOME_DAYS_AROUND..=HOME_DAYS_AROUND)
            .map(|offset| {
                let day = today + chrono::TimeDelta::days(offset);
                home_day(
                    day,
                    offset.unsigned_abs() as usize,
                    self.agenda.has(day),
                    alpha,
                )
            })
            .collect::<Vec<Element<'_, Message>>>();
        let mut title: Vec<Element<'_, Message>> = vec![
            text::title3(format!("{month}."))
                .font(cosmic::font::bold())
                .into(),
        ];
        // Próximo compromisso ao lado do mês.
        if let Some(entry) = self.agenda.next(self.now.naive_local()) {
            let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.55 * alpha);
            title.push(
                text::caption(format!("{} · {}", entry.title, when(entry, today)))
                    .class(cosmic::theme::Text::Color(dim))
                    .ellipsize(ONE_LINE)
                    .width(Length::Fill)
                    .align_x(Alignment::End)
                    .into(),
            );
        }
        mouse_area(
            widget::column::with_children(vec![
                widget::row::with_children(title)
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .into(),
                widget::row::with_children(days)
                    .align_y(Alignment::Start)
                    .into(),
            ])
            .spacing(10)
            .width(Length::Fill),
        )
        .on_press(Message::ShowPage(Page::Calendar))
        .interaction(mouse::Interaction::Pointer)
        .into()
    }

    /// Círculo do canto: timer correndo; senão, o Claude; senão, atalho para
    /// o timer.
    fn home_corner(&self, alpha: f32) -> Element<'_, Message> {
        let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.55 * alpha);
        let (inside, page): (Element<'_, Message>, Page) = if let Some(t) = &self.timer {
            let now = SystemTime::now();
            let color = Self::timer_color(t);
            let time = text::heading(timer::fmt(t.left(now)));
            (
                Stack::with_children(vec![
                    canvas(Ring {
                        fraction: t.fraction_left(now),
                        color: Color { a: alpha, ..color },
                        track: Color::from_rgba(1.0, 1.0, 1.0, 0.12 * alpha),
                        width: 4.0,
                    })
                    .width(Length::Fixed(HOME_CORNER))
                    .height(Length::Fixed(HOME_CORNER))
                    .into(),
                    centered(time),
                ])
                .into(),
                Page::Timer,
            )
        } else if self.agents.is_some() {
            let pose = self.mascot_pose().unwrap_or(Pose::Idle);
            (
                widget::column::with_children(vec![
                    container(self.mascot(pose, MASCOT_MULTI, alpha))
                        .padding(Padding {
                            left: mascot::center_inset(MASCOT_MULTI),
                            ..Padding::ZERO
                        })
                        .into(),
                    text::caption("Agents")
                        .class(cosmic::theme::Text::Color(dim))
                        .into(),
                ])
                .spacing(6)
                .align_x(Alignment::Center)
                .into(),
                Page::Claude,
            )
        } else {
            (
                widget::column::with_children(vec![
                    faded_icon("alarm-symbolic", 24, alpha).into(),
                    text::caption("Timer")
                        .class(cosmic::theme::Text::Color(dim))
                        .into(),
                ])
                .spacing(6)
                .align_x(Alignment::Center)
                .into(),
                Page::Timer,
            )
        };
        mouse_area(
            container(inside)
                .width(Length::Fixed(HOME_CORNER))
                .height(Length::Fixed(HOME_CORNER))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .class(cosmic::theme::Container::custom(move |_| {
                    container::Style {
                        background: Some(Color::from_rgba(1.0, 1.0, 1.0, 0.07 * alpha).into()),
                        border: Border {
                            radius: (HOME_CORNER / 2.0).into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                })),
        )
        .on_press(Message::ShowPage(page))
        .interaction(mouse::Interaction::Pointer)
        .into()
    }

    /// Abas no topo da ilha aberta, à esquerda. Na tela inicial, com mais de
    /// um player, o botão de troca fica no canto direito.
    fn tab_layer(&self, mode: Mode, alpha: f32) -> Element<'_, Message> {
        let (w, _) = mode.size();
        let current = mode.page();
        let tab = |icon_name, label, page, available: bool| -> Option<Element<'static, Message>> {
            // O mês inteiro faz parte do início.
            let active =
                current == Some(page) || (page == Page::Player && current == Some(Page::Calendar));
            available.then(|| tab_button(icon_name, label, page, active, alpha))
        };
        let tabs = widget::row::with_children(
            [
                tab("go-home-symbolic", "Início", Page::Player, true),
                tab(AGENTS_ICON, "Agents", Page::Claude, self.agents.is_some()),
                tab("alarm-symbolic", "Timer", Page::Timer, true),
                tab(
                    "audio-volume-high-symbolic",
                    "Mixer",
                    Page::Mixer,
                    self.volume.is_some(),
                ),
                tab(tray::ICON, "Bandeja", Page::Tray, true),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>(),
        )
        .spacing(4)
        .align_y(Alignment::Center);

        let bar = |content: Element<'static, Message>, align| -> Element<'static, Message> {
            container(content)
                .width(Length::Fixed(w))
                .height(Length::Fixed(TAB_BAR))
                .padding([8, 16, 0, 16])
                .align_x(align)
                .align_y(Alignment::Center)
                .into()
        };
        let mut layers = vec![bar(tabs.into(), Alignment::Start)];
        if mode == Mode::Expanded
            && let Some(next) = self.media.as_ref().and_then(|m| {
                media::next_player(&self.players, &m.bus_name)
                    .filter(|next| next.bus_name != m.bus_name)
            })
        {
            layers.push(bar(
                container(player_switch(next.identity.clone(), alpha))
                    .max_width(PLAYER_SWITCH_MAX)
                    .into(),
                Alignment::End,
            ));
        }
        // Engrenagem do mixer; dentro dos ajustes, o botão de voltar.
        let corner = match mode {
            Mode::Mixer => Some(("emblem-system-symbolic", Page::AudioSettings)),
            Mode::AudioSettings | Mode::Hardware => Some(("window-close-symbolic", Page::Mixer)),
            _ => None,
        };
        if let Some((icon_name, page)) = corner {
            layers.push(bar(
                small_icon_button(icon_name, Message::ShowPage(page), 0.6 * alpha),
                Alignment::End,
            ));
        }
        if mode == Mode::Tray && !self.tray.items.is_empty() {
            layers.push(bar(
                ghost_button(text::caption("Limpar").into(), Message::TrayClear, alpha),
                Alignment::End,
            ));
        }
        container(Stack::with_children(layers))
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .into()
    }

    /// Menu suspenso das saídas de áudio, aberto pelo botão do dispositivo.
    fn view_output_menu(&self, alpha: f32) -> Element<'_, Message> {
        let Some(volume) = &self.volume else {
            return widget::Space::new().into();
        };
        if self.menu_kind == MenuKind::Input {
            let current = volume.mic.as_ref().map(|m| m.name.as_str());
            let items = volume
                .inputs
                .iter()
                .map(|i| {
                    menu_item(
                        current == Some(i.name.as_str()),
                        None,
                        &i.description,
                        Message::SelectInput(i.name.clone()),
                        alpha,
                    )
                })
                .collect::<Vec<_>>();
            return menu_box(items, alpha);
        }
        let items = volume
            .outputs
            .iter()
            .map(|o| {
                menu_item(
                    o.name == volume.sink,
                    None,
                    &o.description,
                    Message::SelectOutput(o.name.clone()),
                    alpha,
                )
            })
            .collect::<Vec<_>>();
        menu_box(items, alpha)
    }

    /// Ajustes de hardware: cada controle de reprodução da placa, com E e D
    /// separados e um botão para igualar (o desbalanço do fone).
    fn view_hardware(&self, alpha: f32) -> Element<'_, Message> {
        let Some(volume) = &self.volume else {
            return self.view_calendar(alpha);
        };
        let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.55 * alpha);
        // Sincronizar sozinho + igualar agora (só aparece se estiver diferente).
        let mut sync_row = widget::row::with_children(vec![
            check_button(
                "Manter PCM e PCM 1 iguais",
                self.hw_sync,
                Message::ToggleHwSync,
                alpha,
            ),
            widget::Space::new().width(Length::Fill).into(),
        ])
        .spacing(10)
        .align_y(Alignment::Center);
        if !alsa::equalized(&self.alsa).is_empty() {
            sync_row = sync_row.push(chip_button("Igualar agora", Message::AlsaEqualize, alpha));
        }
        sync_row = sync_row.push(
            text::caption(short_output(&volume.description).to_owned())
                .class(cosmic::theme::Text::Color(dim))
                .ellipsize(ONE_LINE),
        );
        let mut controls: Vec<Element<'_, Message>> = Vec::new();
        if volume.alsa_card.is_none() || self.alsa.is_empty() {
            controls.push(
                text::caption("Esta saída não tem controles de hardware.")
                    .class(cosmic::theme::Text::Color(dim))
                    .into(),
            );
        }
        for (ci, control) in self.alsa.iter().enumerate().take(ALSA_MAX_CONTROLS) {
            let names: &[&'static str] = if control.is_stereo() {
                &["E", "D"]
            } else {
                &[""]
            };
            let sliders = control.channels.iter().zip(names).enumerate().map(
                |(ch, (&value, name))| -> Element<'_, Message> {
                    widget::row::with_children(vec![
                        text::caption(*name)
                            .class(cosmic::theme::Text::Color(dim))
                            .width(Length::Fixed(12.0))
                            .into(),
                        white_slider(
                            0..=100u8,
                            value.min(100),
                            1,
                            move |v| Message::AlsaSet(ci, ch, v),
                            Message::Noop,
                            alpha,
                            4.0,
                        ),
                        text::caption(format!("{value}%"))
                            .width(Length::Fixed(36.0))
                            .align_x(Alignment::End)
                            .into(),
                    ])
                    .spacing(10)
                    .align_y(Alignment::Center)
                    .into()
                },
            );
            controls.push(
                widget::row::with_children(vec![
                    text::body(control.label())
                        .width(Length::Fixed(HARDWARE_LABEL))
                        .ellipsize(ONE_LINE)
                        .into(),
                    widget::column::with_children(sliders.collect::<Vec<_>>())
                        .spacing(2)
                        .width(Length::Fill)
                        .into(),
                ])
                .spacing(10)
                .align_y(Alignment::Center)
                .into(),
            );
        }
        let controls = widget::column::with_children(controls).spacing(8);
        // Dois controles cabem; a partir daí, rola.
        let controls: Element<'_, Message> = if self.alsa.len() > HARDWARE_SHOWN {
            widget::scrollable(controls.padding([0, 10, 0, 0]))
                .height(Length::Fixed(HARDWARE_LIST))
                .into()
        } else {
            controls.into()
        };
        widget::column::with_children(vec![sync_row.into(), controls])
            .spacing(10)
            .into()
    }

    /// Configurações de áudio (como no Vorssaint): saída, microfone e o
    /// volume dele, mais o atalho para os ajustes de hardware.
    fn view_audio_settings(&self, alpha: f32) -> Element<'_, Message> {
        let Some(volume) = &self.volume else {
            return self.view_calendar(alpha);
        };
        let mic_name = volume
            .mic
            .as_ref()
            .and_then(|m| volume.inputs.iter().find(|i| i.name == m.name))
            .map_or("Nenhum", |i| i.description.as_str());

        let mut rows = vec![
            setting_row(
                "audio-speakers-symbolic",
                "Saída",
                select_chip(&volume.description, Message::ToggleOutputMenu, alpha),
                alpha,
            ),
            setting_row(
                "audio-input-microphone-symbolic",
                "Microfone",
                select_chip(mic_name, Message::ToggleInputMenu, alpha),
                alpha,
            ),
        ];
        if let Some(mic) = &volume.mic {
            let percent = self.mic_drag.unwrap_or(mic.percent);
            let mic_icon = if mic.muted {
                "microphone-sensitivity-muted-symbolic"
            } else {
                "audio-input-microphone-symbolic"
            };
            rows.push(
                widget::row::with_children(vec![
                    // Mesma coluna de ícone das linhas acima: o slider começa
                    // alinhado com "Saída" e "Microfone".
                    icon_slot(
                        button::custom(faded_icon(mic_icon, 14, alpha))
                            .padding(0)
                            .on_press(Message::ToggleMicMute)
                            .class(cosmic::theme::Button::Custom {
                                active: Box::new(move |_, _| icon_button_style(alpha, false)),
                                disabled: Box::new(move |_| icon_button_style(alpha, false)),
                                hovered: Box::new(move |_, _| icon_button_style(alpha, true)),
                                pressed: Box::new(move |_, _| icon_button_style(alpha, true)),
                            }),
                    ),
                    white_slider(
                        0..=100u8,
                        percent.min(100),
                        1,
                        Message::SetMic,
                        Message::MicReleased,
                        alpha,
                        4.0,
                    ),
                    text::caption(format!("{percent}%"))
                        .width(Length::Fixed(36.0))
                        .align_x(Alignment::End)
                        .into(),
                ])
                .spacing(10)
                .height(Length::Fixed(SETTINGS_ROW))
                .align_y(Alignment::Center)
                .into(),
            );
        }
        rows.push(setting_row(
            "audio-card-symbolic",
            "Ajustes do dispositivo",
            chip_button("Abrir", Message::ShowPage(Page::Hardware), alpha),
            alpha,
        ));
        widget::column::with_children(rows).into()
    }

    fn mixer_app(&self, name: &str) -> Option<&AppStream> {
        self.volume.as_ref()?.apps.iter().find(|a| a.name == name)
    }

    /// Mixer: à esquerda o volume geral e a saída, à direita uma linha por app.
    fn view_mixer(&self, alpha: f32) -> Element<'_, Message> {
        let Some(volume) = &self.volume else {
            return self.view_calendar(alpha);
        };
        let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.55 * alpha);
        let dragged = |target: &MixerTarget, percent: u8| match &self.mixer_drag {
            Some((t, p)) if t == target => *p,
            _ => percent,
        };

        let system = dragged(&MixerTarget::System, volume.percent);
        let general = widget::column::with_children(vec![
            widget::row::with_children(vec![
                text::title3(format!("{system}%"))
                    .width(Length::Fill)
                    .into(),
                mute_button(volume.muted, MixerTarget::System, alpha),
            ])
            .align_y(Alignment::Center)
            .into(),
            mixer_slider(MixerTarget::System, system, 6.0, alpha),
            output_chip(&volume.description, alpha),
        ])
        .spacing(6)
        .width(Length::Fixed(MIXER_GENERAL));

        let apps: Element<'_, Message> = if volume.apps.is_empty() {
            container(
                text::caption("Nenhum app tocando som").class(cosmic::theme::Text::Color(dim)),
            )
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .into()
        } else {
            let rows = volume
                .apps
                .iter()
                .map(|app| {
                    let target = MixerTarget::App(app.name.clone());
                    let icon = match &app.icon {
                        Some(name) => faded_icon(name.as_str(), 18, alpha),
                        None => faded_icon("application-x-executable-symbolic", 16, alpha),
                    };
                    let percent = dragged(&target, app.percent);
                    widget::row::with_children(vec![
                        icon_slot(icon),
                        text::body(&app.name)
                            .size(13)
                            .width(Length::Fixed(MIXER_APP_NAME))
                            .ellipsize(ONE_LINE)
                            .into(),
                        mixer_slider(target.clone(), percent, 4.0, alpha),
                        text::caption(format!("{percent}%"))
                            .width(Length::Fixed(32.0))
                            .align_x(Alignment::End)
                            .into(),
                        mute_button(app.muted, target, alpha),
                    ])
                    .spacing(8)
                    .height(Length::Fixed(MIXER_APP_ROW))
                    .align_y(Alignment::Center)
                    .into()
                })
                .collect::<Vec<Element<'_, Message>>>();
            let list = widget::column::with_children(rows).padding([0, 10, 0, 0]);
            // Até 4 apps cabem; a partir daí, rola.
            if volume.apps.len() > MIXER_APPS_SHOWN {
                widget::scrollable(list)
                    .height(Length::Fixed(MIXER_APP_ROW * MIXER_APPS_SHOWN as f32))
                    .width(Length::Fill)
                    .into()
            } else {
                list.width(Length::Fill).into()
            }
        };

        widget::row::with_children(vec![general.into(), divider(HOME_DIVIDER, alpha), apps])
            .spacing(14)
            .align_y(Alignment::Center)
            .into()
    }

    /// Quanto o fundo atual cobre o conteúdo de `mode` (que tem layout fixo
    /// no tamanho do modo), suavizado: 0 = o conteúdo vazaria, 1 = cabe.
    /// Faz o conteúdo novo só aparecer quando o fundo chega e o antigo sumir
    /// antes de o fundo encolher por baixo dele.
    fn coverage(&self, mode: Mode) -> f32 {
        let (w, h) = self.anim.size();
        let (mw, mh) = mode.size();
        if mh <= 0.0 {
            return 0.0;
        }
        // Folga para o balanço da mola: fechando o player (262 → 32 px), ela
        // passa uns 5 px abaixo do alvo, e o conteúdo da ilha fechada piscava.
        let (w, h) = (w + COVERAGE_SLACK, h + COVERAGE_SLACK);
        smoothstep(0.85, 1.0, (w / mw).min(h / mh))
    }

    /// Conteúdo de `mode` centralizado no topo, no tamanho final do modo
    /// (o texto não se reorganiza enquanto o fundo anima), com opacidade
    /// `alpha`.
    /// Menu de saídas como camada própria, em coordenadas da superfície: não
    /// muda a estrutura da página (mudar fazia o iced recriar o estado dela e
    /// a ilha "engasgava"). Abre para baixo do botão do dispositivo. Por baixo, uma
    /// camada transparente fecha o menu ao clicar fora dele.
    fn menu_layer(&self, alpha: f32) -> Element<'_, Message> {
        let (left, top) = menu_origin(self.shown, self.menu_kind);
        let menu = container(self.view_output_menu(alpha))
            .padding([top as u16, 0, 0, left as u16])
            .width(Length::Fill)
            .height(Length::Fill);
        let dismiss = mouse_area(
            widget::Space::new()
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .on_press(Message::CloseOutputMenu);
        Stack::with_children(vec![dismiss.into(), menu.into()])
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn content_layer(&self, mode: Mode, alpha: f32) -> Element<'_, Message> {
        let (mw, mh) = self.content_size(mode);
        let fg = Color {
            a: alpha,
            ..Color::WHITE
        };
        // Fechada, os pontinhos de privacidade ficam na direita, um pouco
        // para dentro da curva da borda; o conteúdo abre espaço dos dois
        // lados (simétrico, o conteúdo continua centralizado).
        let dots = if mode.is_closed() {
            self.privacy_dots(alpha)
        } else {
            None
        };
        let side = if dots.is_some() {
            PRIVACY_INSET + PRIVACY_DOT + 8.0
        } else {
            16.0
        };
        let content = container(self.view_content(mode, alpha))
            .width(Length::Fixed(mw))
            .height(Length::Fixed(mh))
            .padding(Padding {
                top: if mode.is_panel() { TAB_BAR } else { 0.0 },
                right: side,
                bottom: 0.0,
                left: side,
            })
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .class(cosmic::theme::Container::custom(move |_| {
                container::Style {
                    text_color: Some(fg),
                    icon_color: Some(fg),
                    ..Default::default()
                }
            }));
        let content: Element<'_, Message> = match dots {
            Some(dots) => Stack::with_children(vec![
                content.into(),
                container(dots)
                    .width(Length::Fixed(mw))
                    .height(Length::Fixed(mh))
                    .padding([0.0, PRIVACY_INSET])
                    .align_x(Alignment::End)
                    .align_y(Alignment::Center)
                    .into(),
            ])
            .into(),
            _ => content.into(),
        };
        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .into()
    }
}

/// Região que recebe o mouse.
fn input_zone(mode: Mode) -> Vec<Rectangle> {
    match mode {
        Mode::Hidden => vec![],
        _ => vec![island_rect(mode.size())],
    }
}

/// Menor retângulo que contém todos (nenhum = região vazia).
fn bounding_box(rects: impl Iterator<Item = Rectangle>) -> Vec<Rectangle> {
    rects.reduce(|a, b| a.union(&b)).into_iter().collect()
}

/// Retângulo da ilha em coordenadas da superfície (centralizada, no topo).
fn island_rect((w, h): (f32, f32)) -> Rectangle {
    Rectangle {
        x: (SURFACE_W as f32 - w) / 2.0,
        y: 0.0,
        width: w,
        height: h,
    }
}

/// Como um dia aparece na grade do mês.
#[derive(Clone, Copy)]
struct DayLook {
    in_month: bool,
    today: bool,
    /// Escolhido para ver/marcar compromissos.
    picked: bool,
    /// Tem compromisso.
    marked: bool,
}

/// Dia do calendário: hoje num círculo azul, o escolhido num anel, fim de
/// semana apagado, pontinho embaixo se tem compromisso. Dias de outros meses
/// ficam em branco (a grade continua com 6 semanas). Clicar escolhe o dia.
fn day_cell(day: NaiveDate, look: DayLook, alpha: f32) -> Element<'static, Message> {
    let DayLook {
        in_month,
        today,
        picked,
        marked,
    } = look;
    if !in_month {
        return widget::Space::new()
            .width(Length::Fill)
            .height(Length::Fixed(DAY_CELL))
            .into();
    }
    let weekend = day.weekday().num_days_from_sunday().is_multiple_of(6);
    let fg = Color::from_rgba(
        1.0,
        1.0,
        1.0,
        if weekend && !today { 0.5 } else { 1.0 } * alpha,
    );
    let dot_color = if today {
        Color::from_rgba(1.0, 1.0, 1.0, alpha)
    } else {
        Color {
            a: alpha,
            ..TODAY_BLUE
        }
    };
    let dot = container(
        container(widget::Space::new())
            .width(Length::Fixed(3.0))
            .height(Length::Fixed(3.0))
            .class(cosmic::theme::Container::custom(move |_| {
                container::Style {
                    background: marked.then(|| dot_color.into()),
                    border: Border {
                        radius: 1.5.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            })),
    )
    .width(Length::Fixed(DAY_CELL))
    .height(Length::Fixed(DAY_CELL))
    .padding(cosmic::iced::padding::bottom(3))
    .align_x(Alignment::Center)
    .align_y(Alignment::End);
    let number =
        container(text::caption(day.day().to_string()).class(cosmic::theme::Text::Color(fg)))
            .width(Length::Fixed(DAY_CELL))
            .height(Length::Fixed(DAY_CELL))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .class(cosmic::theme::Container::custom(move |_| {
                container::Style {
                    background: today.then(|| {
                        Color {
                            a: alpha,
                            ..TODAY_BLUE
                        }
                        .into()
                    }),
                    border: Border {
                        radius: (DAY_CELL / 2.0).into(),
                        width: if picked && !today { 1.0 } else { 0.0 },
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.5 * alpha),
                    },
                    ..Default::default()
                }
            }));
    container(
        mouse_area(Stack::with_children(vec![number.into(), dot.into()]))
            .on_press(Message::PickDay(day))
            .interaction(mouse::Interaction::Pointer),
    )
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .into()
}

/// Quando é o compromisso, curto: "15h", "amanhã 9h", "sex 6".
fn when(entry: &agenda::Entry, today: NaiveDate) -> String {
    let day = match (entry.date - today).num_days() {
        0 => None,
        1 => Some("amanhã".to_owned()),
        2..7 => Some(calendar::weekday_name(entry.date).chars().take(3).collect()),
        _ => Some(format!(
            "{} {}",
            entry.date.day(),
            calendar::short_month(entry.date)
        )),
    };
    let time = entry.time.map(agenda::fmt_time);
    match (day, time) {
        (Some(d), Some(t)) => format!("{d} {t}"),
        (Some(d), None) => d,
        (None, Some(t)) => t,
        (None, None) => "hoje".to_owned(),
    }
}

/// Um compromisso na lista do dia: hora, título e um "x" para apagar.
fn agenda_row(entry: &agenda::Entry, alpha: f32) -> Element<'static, Message> {
    let time = entry
        .time
        .map_or_else(|| "dia".to_owned(), agenda::fmt_time);
    widget::row::with_children(vec![
        text::caption(time)
            .font(cosmic::font::mono())
            .class(cosmic::theme::Text::Color(Color {
                a: alpha,
                ..TODAY_BLUE
            }))
            .width(Length::Fixed(42.0))
            .into(),
        text::body(entry.title.clone())
            .ellipsize(ONE_LINE)
            .width(Length::Fill)
            .into(),
        button::custom(faded_icon("window-close-symbolic", 10, 0.6 * alpha))
            .padding(4)
            .on_press(Message::RemoveEntry(entry.clone()))
            .class(cosmic::theme::Button::Custom {
                active: Box::new(move |_, _| icon_button_style(alpha, false)),
                disabled: Box::new(move |_| icon_button_style(alpha, false)),
                hovered: Box::new(move |_, _| icon_button_style(alpha, true)),
                pressed: Box::new(move |_, _| icon_button_style(alpha, true)),
            })
            .into(),
    ])
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}

/// Campo de texto do formulário de compromisso; Enter marca. `bad`: borda
/// vermelha (hora que não deu para entender).
fn agenda_field<'a>(
    placeholder: &'a str,
    value: &'a str,
    on_input: fn(String) -> Message,
    bad: bool,
    alpha: f32,
) -> widget::TextInput<'a, Message> {
    let look = move |focused: bool| widget::text_input::Appearance {
        background: Color::from_rgba(1.0, 1.0, 1.0, 0.08 * alpha).into(),
        border_radius: 8.0.into(),
        border_offset: None,
        border_width: if bad || focused { 1.0 } else { 0.0 },
        border_color: if bad {
            Color {
                a: alpha,
                ..BATTERY_RED
            }
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.3 * alpha)
        },
        label_color: Color::from_rgba(1.0, 1.0, 1.0, alpha),
        placeholder_color: Color::from_rgba(1.0, 1.0, 1.0, 0.4 * alpha),
        selected_text_color: Color::from_rgba(1.0, 1.0, 1.0, alpha),
        icon_color: None,
        text_color: Some(Color::from_rgba(1.0, 1.0, 1.0, alpha)),
        selected_fill: Color {
            a: 0.5 * alpha,
            ..TODAY_BLUE
        },
    };
    widget::text_input(placeholder, value)
        .on_input(on_input)
        .on_submit(|_| Message::AddEntry)
        .size(13)
        .padding([5, 8])
        .style(cosmic::theme::TextInput::Custom {
            active: Box::new(move |_| look(false)),
            error: Box::new(move |_| look(false)),
            hovered: Box::new(move |_| look(false)),
            focused: Box::new(move |_| look(true)),
            disabled: Box::new(move |_| look(false)),
        })
}

/// O que o mascote está fazendo, em palavras; `None` parado ou dormindo
/// (o texto deles depende de mais coisa).
fn pose_label(pose: Pose) -> Option<&'static str> {
    Some(match pose {
        Pose::Thinking => "pensando",
        Pose::Working(agents::Tool::Build) => "rodando comandos",
        Pose::Working(agents::Tool::Write) => "editando",
        Pose::Working(agents::Tool::Search) => "lendo o código",
        Pose::Working(agents::Tool::Web) => "na internet",
        Pose::Working(agents::Tool::Team) => "com ajudantes",
        Pose::Waiting => "esperando você",
        Pose::Sweeping => "compactando",
        Pose::Celebrating => "pronto!",
        Pose::Oops => "ops, deu erro",
        Pose::Startled => "interrompido",
        Pose::Petted => "oi!",
        Pose::Leaving => "tchau!",
        Pose::Cleared => "limpinho",
        Pose::Idle | Pose::Bored | Pose::Napping | Pose::Sleeping => return None,
    })
}

/// Etiqueta arredondada (ex.: "esgotado") na cor `color`.
fn pill(label: &'static str, color: Color, alpha: f32) -> Element<'static, Message> {
    container(text::caption(label).class(cosmic::theme::Text::Color(Color { a: alpha, ..color })))
        .padding([1, 8])
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(
                    Color {
                        a: 0.18 * alpha,
                        ..color
                    }
                    .into(),
                ),
                border: Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }))
        .into()
}

/// Uma barra do gráfico de tendência, alinhada por baixo, com a letra do dia.
fn trend_bar(
    fraction: f32,
    color: Color,
    label: &'static str,
    dim: Color,
) -> Element<'static, Message> {
    let height = (TREND_HEIGHT * fraction).max(3.0).round();
    let bar = container(widget::Space::new())
        .width(Length::Fixed(20.0))
        .height(Length::Fixed(height))
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(color.into()),
                border: Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }));
    widget::column::with_children(vec![
        container(bar)
            .height(Length::Fixed(TREND_HEIGHT))
            .align_y(Alignment::End)
            .into(),
        text::caption(label)
            .class(cosmic::theme::Text::Color(dim))
            .into(),
    ])
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .spacing(2)
    .into()
}

fn weekday_letter(day: NaiveDate) -> &'static str {
    calendar::WEEKDAYS[day.weekday().num_days_from_sunday() as usize]
}

/// "agora", "há 5 min", "há 2 h", "há 3 dias".
fn fmt_ago(elapsed: chrono::TimeDelta) -> String {
    let minutes = elapsed.num_minutes().max(0);
    match minutes {
        0 => "agora".to_owned(),
        1..60 => format!("há {minutes} min"),
        60..1440 => format!("há {} h", minutes / 60),
        _ => format!("há {} dias", minutes / 1440),
    }
}

/// Barra branca de espessura `girth`, com opacidade `alpha`.
fn privacy_dot(color: Color, alpha: f32) -> Element<'static, Message> {
    container(widget::Space::new())
        .width(Length::Fixed(PRIVACY_DOT))
        .height(Length::Fixed(PRIVACY_DOT))
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(Color { a: alpha, ..color }.into()),
                border: Border {
                    radius: (PRIVACY_DOT / 2.0).into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }))
        .into()
}

/// Porcentagem da bateria no aviso, na cor do estado.
fn percent_text(percent: u8, color: Color) -> Element<'static, Message> {
    text::body(format!("{percent}%"))
        .class(cosmic::theme::Text::Color(color))
        .into()
}

fn bar(frac: f32, alpha: f32, girth: u16) -> Element<'static, Message> {
    tinted_bar(frac, Color::from_rgba(1.0, 1.0, 1.0, alpha), alpha, girth)
}

/// Barra na cor `color` (já com o alpha), trilho branco com opacidade `alpha`.
fn tinted_bar(frac: f32, color: Color, alpha: f32, girth: u16) -> Element<'static, Message> {
    ProgressBar::new(0.0..=1.0, frac)
        .length(Length::Fill)
        .girth(girth)
        .class(cosmic::theme::ProgressBar::custom(move |_| {
            progress_bar::Style {
                background: Color::from_rgba(1.0, 1.0, 1.0, 0.2 * alpha).into(),
                bar: color.into(),
                border: Border {
                    radius: (f32::from(girth) / 2.0).into(),
                    ..Default::default()
                },
            }
        }))
        .into()
}

/// Ícone com opacidade `alpha`. O renderer pinta SVGs com a cor do tema mas
/// descarta a transparência dela; só o `opacity` do ícone funciona. Sem isso
/// os ícones aparecem antes da ilha abrir (e ficam depois de ela fechar).
fn faded_icon(name: &str, size: u16, alpha: f32) -> icon::Icon {
    if name == tray::ICON {
        let mut handle = icon::from_svg_bytes(tray::ICON_SVG);
        handle.symbolic = true;
        return handle.icon().size(size).opacity(alpha);
    }
    if name == AGENTS_ICON {
        let mut handle = icon::from_svg_bytes(AGENTS_ICON_SVG);
        handle.symbolic = true;
        return handle.icon().size(size).opacity(alpha);
    }
    icon::from_name(name).size(size).icon().opacity(alpha)
}

/// Centraliza o conteúdo de um botão de tamanho fixo.
fn centered<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .into()
}

/// Imagens e botões não herdam a cor do container, então recebem a opacidade
/// do conteúdo explicitamente (senão surgem antes do fundo chegar).
fn album_art(
    handle: &image::Handle,
    size: f32,
    radius: f32,
    alpha: f32,
) -> Element<'static, Message> {
    widget::image(handle.clone())
        .opacity(alpha)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .border_radius(radius)
        .into()
}

/// Lê a capa, corta o centro em quadrado e reduz para `ART_PIXELS`.
/// O widget de imagem não recorta com `ContentFit::Cover`: uma miniatura 16:9
/// (YouTube) vazava para fora da ilha.
async fn load_art(path: PathBuf) -> Message {
    let decode_path = path.clone();
    let handle = tokio::task::spawn_blocking(move || {
        let img = ::image::ImageReader::open(&decode_path)
            .ok()?
            .with_guessed_format()
            .ok()?
            .decode()
            .ok()?;
        let side = img.width().min(img.height());
        let square = img
            .crop_imm(
                (img.width() - side) / 2,
                (img.height() - side) / 2,
                side,
                side,
            )
            .resize_exact(
                ART_PIXELS,
                ART_PIXELS,
                ::image::imageops::FilterType::Triangle,
            )
            .into_rgba8();
        let accent = accent_color(&square);
        Some(Art {
            handle: image::Handle::from_rgba(ART_PIXELS, ART_PIXELS, square.into_raw()),
            accent,
        })
    })
    .await
    .ok()
    .flatten();
    Message::ArtLoaded(path, handle)
}

/// Cor de destaque da capa: média puxando para os pixels mais saturados e
/// clareada, para aparecer sobre o preto. Capa sem cor (cinza) = azul padrão.
fn accent_color(img: &::image::RgbaImage) -> Color {
    let (mut sum, mut weight) = ([0.0f32; 3], 0.0f32);
    for px in img.pixels().step_by(5) {
        let [r, g, b, _] = px.0.map(|c| f32::from(c) / 255.0);
        let chroma = r.max(g).max(b) - r.min(g).min(b);
        let w = chroma * chroma;
        sum[0] += r * w;
        sum[1] += g * w;
        sum[2] += b * w;
        weight += w;
    }
    if weight < 1.0 {
        return WAVE_DEFAULT;
    }
    let [r, g, b] = sum.map(|c| c / weight);
    let scale = 0.95 / r.max(g).max(b).max(0.01);
    Color::from_rgb(r * scale, g * scale, b * scale)
}

/// Capa já recortada.
#[derive(Debug, Clone)]
pub struct Art {
    handle: image::Handle,
    /// Cor de destaque da capa (para as ondinhas do modo mídia).
    accent: Color,
}

/// Capa com contorno branco bem sutil por cima.
fn framed_art(art: &Art, alpha: f32) -> Element<'static, Message> {
    let frame = container(widget::Space::new())
        .width(Length::Fixed(PLAYER_ART))
        .height(Length::Fixed(PLAYER_ART))
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                border: Border {
                    radius: PLAYER_ART_RADIUS.into(),
                    width: 1.0,
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.14 * alpha),
                },
                ..Default::default()
            }
        }));
    Stack::with_children(vec![
        album_art(&art.handle, PLAYER_ART, PLAYER_ART_RADIUS, alpha),
        frame.into(),
    ])
    .width(Length::Fixed(PLAYER_ART))
    .height(Length::Fixed(PLAYER_ART))
    .into()
}

/// Saída de áudio com o nome curto e ▾, só texto; abre a lista de saídas.
fn output_chip(name: &str, alpha: f32) -> Element<'static, Message> {
    let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.6 * alpha);
    let content = widget::row::with_children(vec![
        text::caption(short_output(name).to_owned())
            .class(cosmic::theme::Text::Color(dim))
            .ellipsize(ONE_LINE)
            .into(),
        faded_icon("pan-down-symbolic", 10, 0.6 * alpha).into(),
    ])
    .spacing(4)
    .align_y(Alignment::Center);
    let style = move |highlighted: bool| button::Style {
        background: highlighted.then(|| Color::from_rgba(1.0, 1.0, 1.0, 0.1 * alpha).into()),
        border_radius: 8.0.into(),
        ..Default::default()
    };
    button::custom(content)
        .padding([4, 6])
        .on_press(Message::ToggleOutputMenu)
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| style(false)),
            disabled: Box::new(move |_| style(false)),
            hovered: Box::new(move |_, _| style(true)),
            pressed: Box::new(move |_, _| style(true)),
        })
        .into()
}

/// Só o aparelho: "Fuxi-H3  Estéreo analógico" vira "Fuxi-H3".
fn short_output(description: &str) -> &str {
    description.split("  ").next().unwrap_or(description)
}

/// Um arquivo da bandeja: ícone e nome; arraste para fora (cópia ou
/// movido, como o destino decidir) e ele sai da bandeja; o × também tira.
fn tray_tile(path: &std::path::Path, alpha: f32) -> Element<'static, Message> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let icon_name = tray::icon_name(path);
    let tile = widget::column::with_children(vec![
        faded_icon(icon_name, 40, alpha).into(),
        text::caption(name).size(11).ellipsize(ONE_LINE).into(),
    ])
    .spacing(4)
    .width(Length::Fixed(TRAY_TILE))
    .align_x(Alignment::Center);
    let uris = tray::to_uri_list(&[path.to_owned()]);
    let drag = widget::dnd_source::<Message, DragFiles>(tile)
        .drag_content(move || DragFiles(uris.clone()))
        .drag_icon(move |offset| {
            (
                icon::from_name(icon_name).size(40).icon().into(),
                cosmic::iced::core::widget::tree::State::None,
                offset,
            )
        })
        // Solto num destino (copiado ou movido), sai da bandeja; cancelado,
        // fica.
        .on_finish(Some(Message::TrayRemove(path.to_owned())));
    let remove = ghost_button(
        faded_icon("window-close-symbolic", 10, alpha).into(),
        Message::TrayRemove(path.to_owned()),
        alpha,
    );
    Stack::with_children(vec![
        drag.into(),
        container(remove)
            .width(Length::Fixed(TRAY_TILE))
            .align_x(Alignment::End)
            .into(),
    ])
    .into()
}

/// Botão discreto: só o conteúdo, com fundo leve no hover.
fn ghost_button(
    content: Element<'static, Message>,
    on_press: Message,
    alpha: f32,
) -> Element<'static, Message> {
    let style = move |highlighted: bool| button::Style {
        text_color: Some(Color::from_rgba(1.0, 1.0, 1.0, 0.7 * alpha)),
        icon_color: Some(Color::from_rgba(1.0, 1.0, 1.0, 0.7 * alpha)),
        background: highlighted.then(|| Color::from_rgba(1.0, 1.0, 1.0, 0.12 * alpha).into()),
        border_radius: 6.0.into(),
        ..Default::default()
    };
    button::custom(content)
        .padding([3, 6])
        .on_press(on_press)
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| style(false)),
            disabled: Box::new(move |_| style(false)),
            hovered: Box::new(move |_, _| style(true)),
            pressed: Box::new(move |_, _| style(true)),
        })
        .into()
}

/// Caixa escura do menu suspenso.
fn menu_box(items: Vec<Element<'_, Message>>, alpha: f32) -> Element<'_, Message> {
    container(widget::column::with_children(items).spacing(1))
        .width(Length::Fixed(OUTPUT_MENU_WIDTH))
        .padding(5)
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(Color::from_rgba(0.13, 0.13, 0.14, 0.98 * alpha).into()),
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.12 * alpha),
                },
                ..Default::default()
            }
        }))
        .into()
}

/// Seletor com o nome atual e ▾ (abre um menu suspenso).
fn select_chip(label: &str, on_press: Message, alpha: f32) -> Element<'static, Message> {
    // Corta o nome aqui: com reticências do layout, nomes longos empurravam
    // o ▾ para fora do botão.
    let label = if label.chars().count() > SELECT_CHIP_CHARS {
        let cut: String = label.chars().take(SELECT_CHIP_CHARS - 1).collect();
        format!("{}…", cut.trim_end())
    } else {
        label.to_owned()
    };
    let content = widget::row::with_children(vec![
        text::caption(label).size(11).into(),
        faded_icon("pan-down-symbolic", 10, alpha).into(),
    ])
    .spacing(6)
    .align_y(Alignment::Center);
    let style = move |highlighted: bool| button::Style {
        text_color: Some(Color::from_rgba(1.0, 1.0, 1.0, 0.7 * alpha)),
        background: highlighted.then(|| Color::from_rgba(1.0, 1.0, 1.0, 0.08 * alpha).into()),
        border_radius: 6.0.into(),
        ..Default::default()
    };
    button::custom(content)
        .padding([4, 8])
        .on_press(on_press)
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| style(false)),
            disabled: Box::new(move |_| style(false)),
            hovered: Box::new(move |_, _| style(true)),
            pressed: Box::new(move |_, _| style(true)),
        })
        .apply(container)
        .max_width(OUTPUT_MENU_WIDTH)
        .into()
}

/// Coluna de largura fixa para o ícone de cada linha (alinha as linhas).
fn icon_slot<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .width(Length::Fixed(SETTINGS_ICON_SLOT))
        .align_x(Alignment::Center)
        .into()
}

/// Linha de configuração: ícone, nome e o controle à direita.
fn setting_row<'a>(
    icon_name: &'static str,
    label: &'static str,
    control: Element<'a, Message>,
    alpha: f32,
) -> Element<'a, Message> {
    widget::row::with_children(vec![
        icon_slot(faded_icon(icon_name, 14, alpha)),
        text::body(label).width(Length::Fill).into(),
        control,
    ])
    .spacing(10)
    .height(Length::Fixed(SETTINGS_ROW))
    .align_y(Alignment::Center)
    .into()
}

/// Item do menu suspenso: ✓ (ou ícone) à esquerda e o texto.
fn menu_item(
    checked: bool,
    icon_name: Option<&'static str>,
    label: &str,
    on_press: Message,
    alpha: f32,
) -> Element<'static, Message> {
    let lead: Element<'static, Message> = match (checked, icon_name) {
        (true, _) => faded_icon("object-select-symbolic", 12, alpha).into(),
        (false, Some(name)) => faded_icon(name, 12, alpha).into(),
        (false, None) => widget::Space::new().width(Length::Fixed(12.0)).into(),
    };
    let row = widget::row::with_children(vec![
        lead,
        text::body(label.to_owned())
            .size(12)
            .width(Length::Fill)
            .ellipsize(ONE_LINE)
            .into(),
    ])
    .spacing(8)
    .align_y(Alignment::Center);
    let style = move |highlighted: bool| button::Style {
        text_color: Some(Color {
            a: alpha,
            ..Color::WHITE
        }),
        background: Some(
            Color::from_rgba(1.0, 1.0, 1.0, if highlighted { 0.12 } else { 0.0 } * alpha).into(),
        ),
        border_radius: 6.0.into(),
        ..Default::default()
    };
    button::custom(row)
        .width(Length::Fill)
        .padding([5, 8])
        .on_press(on_press)
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| style(false)),
            disabled: Box::new(move |_| style(false)),
            hovered: Box::new(move |_, _| style(true)),
            pressed: Box::new(move |_, _| style(true)),
        })
        .into()
}

/// Canto de cima à esquerda do menu de saídas, em coordenadas da superfície,
/// logo abaixo do botão do dispositivo de cada página.
fn menu_origin(mode: Mode, kind: MenuKind) -> (f32, f32) {
    let (w, _) = mode.size();
    let island_left = (SURFACE_W as f32 - w) / 2.0;
    let right_aligned = island_left + w - PAGE_INSET - OUTPUT_MENU_WIDTH;
    match mode {
        // Configurações: menu sob o seletor da linha (saída ou microfone).
        Mode::AudioSettings => (
            right_aligned,
            match kind {
                MenuKind::Output => SETTINGS_OUTPUT_MENU_TOP,
                MenuKind::Input => SETTINGS_INPUT_MENU_TOP,
            },
        ),
        // Botão no topo à esquerda.
        _ => (island_left + 16.0, MIXER_MENU_TOP),
    }
}

/// Retângulo do menu de saídas aberto (para a região de mouse).
fn menu_rect(mode: Mode, kind: MenuKind, items: usize) -> Rectangle {
    let (x, y) = menu_origin(mode, kind);
    Rectangle {
        x,
        y,
        width: OUTPUT_MENU_WIDTH,
        // ~31 px por item + separador + bordas.
        height: items as f32 * 31.0 + 24.0,
    }
}

/// Slider de volume do mixer (geral ou de um app).
fn mixer_slider(
    target: MixerTarget,
    percent: u8,
    rail: f32,
    alpha: f32,
) -> Element<'static, Message> {
    white_slider(
        0..=MIXER_MAX_PERCENT,
        percent.min(MIXER_MAX_PERCENT),
        1,
        move |p| Message::MixerVolume(target.clone(), p),
        Message::MixerReleased,
        alpha,
        rail,
    )
}

/// Botão de mudo do mixer; mudo, o ícone fica apagado.
fn mute_button(muted: bool, target: MixerTarget, alpha: f32) -> Element<'static, Message> {
    let (icon_name, fade) = if muted {
        ("audio-volume-muted-symbolic", 0.5 * alpha)
    } else {
        ("audio-volume-high-symbolic", alpha)
    };
    button::custom(faded_icon(icon_name, 14, fade))
        .padding(4)
        .on_press(Message::ToggleMute(target))
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| icon_button_style(alpha, false)),
            disabled: Box::new(move |_| icon_button_style(alpha, false)),
            hovered: Box::new(move |_, _| icon_button_style(alpha, true)),
            pressed: Box::new(move |_, _| icon_button_style(alpha, true)),
        })
        .into()
}

/// Botão de ícone pequeno e discreto.
fn small_icon_button(
    icon_name: &'static str,
    on_press: Message,
    alpha: f32,
) -> Element<'static, Message> {
    button::custom(faded_icon(icon_name, 16, alpha))
        .padding(6)
        .on_press(on_press)
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| icon_button_style(alpha, false)),
            disabled: Box::new(move |_| icon_button_style(alpha, false)),
            hovered: Box::new(move |_, _| icon_button_style(alpha, true)),
            pressed: Box::new(move |_, _| icon_button_style(alpha, true)),
        })
        .into()
}

/// Caixinha de marcar com texto.
fn check_button(
    label: &'static str,
    checked: bool,
    on_press: Message,
    alpha: f32,
) -> Element<'static, Message> {
    let mark: Element<'static, Message> = if checked {
        faded_icon("object-select-symbolic", 12, alpha).into()
    } else {
        widget::Space::new().width(Length::Fixed(12.0)).into()
    };
    let boxed = container(mark)
        .width(Length::Fixed(18.0))
        .height(Length::Fixed(18.0))
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: checked.then(|| Color::from_rgba(1.0, 1.0, 1.0, 0.18 * alpha).into()),
                border: Border {
                    radius: 5.0.into(),
                    width: 1.0,
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.4 * alpha),
                },
                ..Default::default()
            }
        }));
    let style = move |_highlighted: bool| button::Style {
        text_color: Some(Color {
            a: alpha,
            ..Color::WHITE
        }),
        ..Default::default()
    };
    button::custom(
        widget::row::with_children(vec![boxed.into(), text::caption(label).size(12).into()])
            .spacing(8)
            .align_y(Alignment::Center),
    )
    .padding([4, 0])
    .on_press(on_press)
    .class(cosmic::theme::Button::Custom {
        active: Box::new(move |_, _| style(false)),
        disabled: Box::new(move |_| style(false)),
        hovered: Box::new(move |_, _| style(true)),
        pressed: Box::new(move |_, _| style(true)),
    })
    .into()
}

/// Arquivo da preferência "manter PCM e PCM 1 iguais" (`1`/`0`).
fn hw_sync_path() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(std::path::Path::new(&home).join(".config/ilha/sync-hardware"))
}

/// Ligado por padrão (é o problema que a opção resolve).
fn load_hw_sync() -> bool {
    hw_sync_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .is_none_or(|s| s.trim() != "0")
}

fn save_hw_sync(on: bool) {
    let Some(path) = hw_sync_path() else {
        return;
    };
    let result = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, if on { "1" } else { "0" }));
    if let Err(err) = result {
        tracing::warn!(?err, "não consegui salvar a preferência");
    }
}

/// Botão-pílula com texto, como "Lyrics" no Vorssaint.
fn chip_button(label: &'static str, on_press: Message, alpha: f32) -> Element<'static, Message> {
    let style = move |highlighted: bool| button::Style {
        text_color: Some(Color {
            a: alpha,
            ..Color::WHITE
        }),
        background: Some(
            Color::from_rgba(1.0, 1.0, 1.0, if highlighted { 0.18 } else { 0.1 } * alpha).into(),
        ),
        border_radius: 8.0.into(),
        ..Default::default()
    };
    button::custom(text::caption(label).size(11))
        .padding([4, 10])
        .on_press(on_press)
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| style(false)),
            disabled: Box::new(move |_| style(false)),
            hovered: Box::new(move |_, _| style(true)),
            pressed: Box::new(move |_, _| style(true)),
        })
        .into()
}

/// Slider branco de 8px, sem bolinha (a barra inteira é arrastável), no
/// estilo do Vorssaint. Usado no volume e na linha do tempo.
fn white_slider<T>(
    range: std::ops::RangeInclusive<T>,
    value: T,
    step: T,
    on_change: impl Fn(T) -> Message + 'static,
    on_release: Message,
    alpha: f32,
    rail: f32,
) -> Element<'static, Message>
where
    T: Copy + From<u8> + PartialOrd + Into<f64> + num_traits::FromPrimitive + 'static,
{
    let style = move |_: &cosmic::Theme| slider::Style {
        rail: slider::Rail {
            backgrounds: (
                Color {
                    a: alpha,
                    ..Color::WHITE
                }
                .into(),
                Color::from_rgba(1.0, 1.0, 1.0, 0.2 * alpha).into(),
            ),
            width: rail,
            border: Border {
                radius: (rail / 2.0).into(),
                ..Default::default()
            },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: 0.0 },
            background: Color {
                a: alpha,
                ..Color::WHITE
            }
            .into(),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
        breakpoint: slider::Breakpoint {
            color: Color::TRANSPARENT,
        },
    };
    widget::slider(range, value, on_change)
        .step(step)
        // Sem bolinha: sem o recuo de meia bolinha que o trilho teria nas pontas.
        .handle_width(0.0)
        .height(14.0)
        .on_release(on_release)
        .width(Length::Fill)
        .class(cosmic::theme::iced::Slider::Custom {
            active: Rc::new(style),
            hovered: Rc::new(style),
            dragging: Rc::new(style),
        })
        .into()
}

/// Botão da página do timer; o tempo que está correndo fica aceso.
fn timer_tile(
    content: Element<'_, Message>,
    on_press: Message,
    active: bool,
    height: f32,
    alpha: f32,
) -> Element<'_, Message> {
    let style = move |hovered: bool| button::Style {
        background: Some(
            if active {
                Color {
                    a: 0.22 * alpha,
                    ..TIMER_ORANGE
                }
            } else {
                Color::from_rgba(1.0, 1.0, 1.0, if hovered { 0.13 } else { 0.07 } * alpha)
            }
            .into(),
        ),
        border_radius: 14.0.into(),
        ..Default::default()
    };
    button::custom(centered(content))
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .padding(0)
        .on_press(on_press)
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| style(false)),
            disabled: Box::new(move |_| style(false)),
            hovered: Box::new(move |_, _| style(true)),
            pressed: Box::new(move |_, _| style(true)),
        })
        .into()
}

/// Aba da ilha aberta: ícone e nome; a atual fica numa cápsula clara.
fn tab_button(
    icon_name: &'static str,
    label: &'static str,
    page: Page,
    active: bool,
    alpha: f32,
) -> Element<'static, Message> {
    let fade = if active { alpha } else { 0.45 * alpha };
    let fg = Color::from_rgba(1.0, 1.0, 1.0, fade);
    let style = move |hovered: bool| button::Style {
        icon_color: Some(fg),
        background: (active || hovered).then(|| {
            let a = if active { 0.13 } else { 0.06 };
            Color::from_rgba(1.0, 1.0, 1.0, a * alpha).into()
        }),
        border_radius: 15.0.into(),
        ..Default::default()
    };
    button::custom(
        widget::row::with_children(vec![
            faded_icon(icon_name, 15, fade).into(),
            text::heading(label)
                .size(13)
                .class(cosmic::theme::Text::Color(fg))
                .into(),
        ])
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([6, 12])
    .on_press(Message::ShowPage(page))
    .class(cosmic::theme::Button::Custom {
        active: Box::new(move |_, _| style(false)),
        disabled: Box::new(move |_| style(false)),
        hovered: Box::new(move |_, _| style(true)),
        pressed: Box::new(move |_, _| style(true)),
    })
    .into()
}

/// Divisória fina entre as partes de uma página.
fn divider(height: f32, alpha: f32) -> Element<'static, Message> {
    container(widget::Space::new())
        .width(Length::Fixed(1.0))
        .height(Length::Fixed(height))
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(Color::from_rgba(1.0, 1.0, 1.0, 0.1 * alpha).into()),
                ..Default::default()
            }
        }))
        .into()
}

/// Um dia da faixa do calendário, apagando conforme a `distance` até hoje.
/// Hoje é azul e sempre tem o pontinho; nos outros, ele marca compromisso.
fn home_day(
    day: NaiveDate,
    distance: usize,
    marked: bool,
    alpha: f32,
) -> Element<'static, Message> {
    const FADE: [f32; 4] = [1.0, 0.75, 0.5, 0.25];
    let today = distance == 0;
    let color = if today {
        Color {
            a: alpha,
            ..TODAY_BLUE
        }
    } else {
        Color::from_rgba(1.0, 1.0, 1.0, FADE[distance.min(3)] * alpha)
    };
    let dot = container(widget::Space::new())
        .width(Length::Fixed(4.0))
        .height(Length::Fixed(4.0))
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: (today || marked).then(|| color.into()),
                border: Border {
                    radius: 2.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }));
    let number = text::body(day.day().to_string())
        .size(if today { 20 } else { 14 })
        .font(if today {
            cosmic::font::bold()
        } else {
            cosmic::font::default()
        })
        .class(cosmic::theme::Text::Color(color));
    widget::column::with_children(vec![
        text::caption(weekday_letter(day))
            .size(10)
            .class(cosmic::theme::Text::Color(color))
            .into(),
        container(number)
            .height(Length::Fixed(26.0))
            .align_y(Alignment::Center)
            .into(),
        dot.into(),
    ])
    .spacing(2)
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .into()
}

/// Botão pequeno que troca de player: ícone e o nome do próximo.
fn player_switch(next: String, alpha: f32) -> Element<'static, Message> {
    let dim = Color::from_rgba(1.0, 1.0, 1.0, 0.7 * alpha);
    button::custom(
        widget::row::with_children(vec![
            faded_icon("media-playlist-repeat-symbolic", 12, 0.7 * alpha).into(),
            text::caption(next)
                .size(11)
                .class(cosmic::theme::Text::Color(dim))
                .ellipsize(ONE_LINE)
                .into(),
        ])
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding([3, 8])
    .width(Length::Shrink)
    .on_press(Message::NextPlayer)
    .class(cosmic::theme::Button::Custom {
        active: Box::new(move |_, _| icon_button_style(alpha, false)),
        disabled: Box::new(move |_| icon_button_style(alpha, false)),
        hovered: Box::new(move |_, _| icon_button_style(alpha, true)),
        pressed: Box::new(move |_, _| icon_button_style(alpha, true)),
    })
    .into()
}

fn icon_button_sized(
    icon_name: &'static str,
    on_press: Message,
    alpha: f32,
    size: u16,
) -> Element<'static, Message> {
    button::custom(faded_icon(icon_name, size, alpha))
        .padding(8)
        .on_press(on_press)
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| icon_button_style(alpha, false)),
            disabled: Box::new(move |_| icon_button_style(alpha, false)),
            hovered: Box::new(move |_, _| icon_button_style(alpha, true)),
            pressed: Box::new(move |_, _| icon_button_style(alpha, true)),
        })
        .into()
}

/// Abre o app de uma notificação pelo nome do `.desktop`. O nome vem de
/// outro processo, então só aceita caracteres de id de app.
/// Um slime de uma sessão, com várias rodando.
struct Slime {
    pose: Pose,
    provider: Provider,
    project: String,
    /// Título da sessão, para focar o terminal dela.
    title: Option<String>,
    /// Quando encerrou (despedida).
    ended: Option<SystemTime>,
    tint: Color,
    desktop: Option<Provider>,
    /// Identidade do pet (`pets::key`).
    key: String,
    /// Turno em andamento: desde quando e tokens de saída.
    since: Option<SystemTime>,
    output: u64,
}

/// Pose de quem está no meio de um turno (conta para as bolinhas).
fn is_working(pose: Pose) -> bool {
    matches!(
        pose,
        Pose::Thinking | Pose::Working(_) | Pose::Waiting | Pose::Sweeping | Pose::Oops
    )
}

/// Pose pelo nome usado nas variáveis de debug.
fn pose_named(name: &str) -> Option<Pose> {
    match name {
        "thinking" => Some(Pose::Thinking),
        "working" => Some(Pose::Working(agents::Tool::Build)),
        "writing" => Some(Pose::Working(agents::Tool::Write)),
        "searching" => Some(Pose::Working(agents::Tool::Search)),
        "web" => Some(Pose::Working(agents::Tool::Web)),
        "team" => Some(Pose::Working(agents::Tool::Team)),
        "waiting" => Some(Pose::Waiting),
        "compacting" => Some(Pose::Sweeping),
        "celebrating" => Some(Pose::Celebrating),
        "oops" => Some(Pose::Oops),
        "startled" => Some(Pose::Startled),
        "petted" => Some(Pose::Petted),
        "leaving" => Some(Pose::Leaving),
        "cleared" => Some(Pose::Cleared),
        "idle" => Some(Pose::Idle),
        "bored" => Some(Pose::Bored),
        "napping" => Some(Pose::Napping),
        "sleeping" => Some(Pose::Sleeping),
        _ => None,
    }
}

/// Debug (`ILHA_DEBUG_MASCOT=tour`): todas as poses uma por vez, quanto
/// tempo cada uma fica, começando e terminando pensando.
const TOUR: [(&str, u64); 19] = [
    ("thinking", 5),
    ("working", 5),
    ("writing", 5),
    ("searching", 5),
    ("web", 5),
    ("team", 5),
    ("waiting", 5),
    ("compacting", 5),
    ("celebrating", 4),
    ("oops", 4),
    ("startled", 4),
    ("petted", 3),
    ("leaving", 3),
    ("cleared", 4),
    ("idle", 5),
    // Boceja uns 4 s depois de sentar.
    ("bored", 7),
    ("napping", 5),
    ("sleeping", 6),
    ("thinking", 5),
];

/// Pose do tour depois de `elapsed` e há quanto tempo ela começou; no fim,
/// fica pensando.
fn tour_at(elapsed: Duration) -> (Pose, Duration) {
    let mut rest = elapsed;
    for (name, secs) in TOUR {
        let span = Duration::from_secs(secs);
        if rest < span {
            return (pose_named(name).unwrap_or(Pose::Thinking), rest);
        }
        rest -= span;
    }
    (Pose::Thinking, rest)
}

/// Tempo das animações (s), dando a volta a cada hora: em `f32`, segundos
/// desde a partida perdem precisão com o serviço semanas no ar (depois de um
/// mês, o passo passa de um quadro). A volta causa um soluço por hora.
fn anim_clock(start: Instant) -> f32 {
    (start.elapsed().as_secs_f64() % 3600.0) as f32
}

/// Horário da touquinha: das 22h às 6h.
fn is_night(now: DateTime<Local>) -> bool {
    !(6..22).contains(&now.hour())
}

fn launch_app(desktop_entry: &str) {
    let valid = !desktop_entry.is_empty()
        && !desktop_entry.starts_with('-')
        && desktop_entry
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if !valid {
        return;
    }
    let entry = desktop_entry
        .strip_suffix(".desktop")
        .unwrap_or(desktop_entry);
    if let Err(err) = crate::spawn_detached(std::process::Command::new("gtk-launch").arg(entry)) {
        tracing::warn!(?err, entry, "não consegui abrir o app da notificação");
    }
}

fn icon_button_style(alpha: f32, highlighted: bool) -> button::Style {
    button::Style {
        icon_color: Some(Color {
            a: alpha,
            ..Color::WHITE
        }),
        background: highlighted.then(|| Color::from_rgba(1.0, 1.0, 1.0, 0.12 * alpha).into()),
        border_radius: 16.0.into(),
        ..Default::default()
    }
}

/// Emite uma vez a cada virada de minuto (em vez de acordar todo segundo).
fn minute_ticks() -> impl futures::Stream<Item = ()> {
    cosmic::iced::stream::channel(1, |mut tx: futures::channel::mpsc::Sender<()>| async move {
        loop {
            let now = Local::now();
            let into_minute =
                Duration::new(u64::from(now.second()), now.nanosecond().min(999_999_999));
            let wait = Duration::from_secs(60).saturating_sub(into_minute);
            tokio::time::sleep(wait + Duration::from_millis(5)).await;
            if tx.send(()).await.is_err() {
                return;
            }
        }
    })
}

impl Application for Ilha {
    type Message = Message;
    type Executor = cosmic::executor::Default;
    type Flags = ();
    const APP_ID: &'static str = "io.github.ruanparreira.Ilha";

    fn init(mut core: Core, _flags: ()) -> (Self, Task<Message>) {
        // Com o vidro fosco do tema, o libcosmic borraria a superfície inteira,
        // que é bem maior que a ilha e quase toda transparente.
        core.set_auto_blur(Default::default());
        let surface = SurfaceId::unique();
        let app = Ilha {
            core,
            surface,
            now: Local::now(),
            media: None,
            battery: None,
            volume: None,
            seek_drag: None,
            mixer_drag: None,
            output_menu: false,
            alsa: Vec::new(),
            menu_kind: MenuKind::Output,
            mic_drag: None,
            wave_t: 0.0,
            wave_start: Instant::now(),
            hw_sync: load_hw_sync(),
            // Debug: `ILHA_DEBUG_MENU=1` abre o menu de saídas (player ou mixer).
            debug_menu: std::env::var_os("ILHA_DEBUG_MENU").is_some(),
            position: None,
            art: None,
            // Debug: `ILHA_DEBUG_EVENT=output|charging|unplugged|full|low|agenda`
            // fixa esse aviso (sem expirar).
            event: match std::env::var("ILHA_DEBUG_EVENT").as_deref() {
                Ok("output") => Some(Event::Output {
                    name: "Fuxi-H3".to_owned(),
                    icon: "audio-headphones-symbolic",
                }),
                Ok("charging") => Some(Event::Charging(72)),
                Ok("unplugged") => Some(Event::Unplugged(72)),
                Ok("full") => Some(Event::Full),
                Ok("low") => Some(Event::Low(12)),
                Ok("agenda") => Some(Event::Agenda {
                    title: "Dentista".to_owned(),
                    now: false,
                }),
                _ => None,
            }
            .map(|e| (e, 0)),
            event_seq: 0,
            // Debug: `ILHA_DEBUG_EXPANDED=calendar|claude|mixer|tray` abre já nessa página.
            page: match std::env::var("ILHA_DEBUG_EXPANDED").as_deref() {
                Ok("calendar") => Page::Calendar,
                Ok("claude") => Page::Claude,
                Ok("mixer") => Page::Mixer,
                Ok("hardware") => Page::Hardware,
                Ok("settings") => Page::AudioSettings,
                Ok("tray") => Page::Tray,
                Ok("timer") => Page::Timer,
                _ => Page::Player,
            },
            month_offset: 0,
            agenda: Agenda::load(),
            picked_day: None,
            draft_title: String::new(),
            draft_time: String::new(),
            draft_bad_time: false,
            reminded_until: Local::now().naive_local(),
            agents: None,
            claude_only: None,
            codex: None,
            codex_limits: None,
            selected_agent: Provider::Claude,
            agent_chosen: false,
            limits: None,
            limits_at: None,
            limits_fetching: false,
            mascot_t: 0.0,
            petted: None,
            tray: Tray::load(),
            camera: Vec::new(),
            // Debug: `ILHA_DEBUG_TIMER=<segundos>` começa o foco de um pomodoro
            // com essa duração (sem número, os 25 min).
            timer: std::env::var("ILHA_DEBUG_TIMER").ok().map(|secs| {
                let total = secs
                    .parse()
                    .map_or(timer::POMODORO_FOCUS, Duration::from_secs);
                timer::Timer::start(timer::Kind::Focus, total, SystemTime::now())
            }),
            // Debug: `ILHA_DEBUG_PRIVACY=mic|camera|both` acende os pontinhos.
            debug_privacy: match std::env::var("ILHA_DEBUG_PRIVACY").as_deref() {
                Ok("mic") => Some((true, false)),
                Ok("camera") => Some((false, true)),
                Ok("both") => Some((true, true)),
                _ => None,
            },
            drag_over: false,
            drag_opened: false,
            drag_seq: 0,
            pose_changes: HashMap::new(),
            // Debug: `ILHA_DEBUG_MASCOT=thinking|working|writing|searching|web|team|
            // waiting|compacting|celebrating|oops|startled|petted|idle|bored|
            // napping|sleeping` fixa a pose.
            debug_tour: (std::env::var("ILHA_DEBUG_MASCOT").as_deref() == Ok("tour"))
                .then(Instant::now),
            debug_pose: std::env::var("ILHA_DEBUG_MASCOT")
                .ok()
                .and_then(|name| pose_named(&name)),
            // Debug: `ILHA_DEBUG_SESSIONS=thinking,waiting,...` finge uma
            // sessão por pose (vários slimes).
            pets: Pets::default(),
            debug_sessions: std::env::var("ILHA_DEBUG_SESSIONS")
                .ok()
                .map(|v| v.split(',').filter_map(pose_named).collect())
                .unwrap_or_default(),
            debug_provider: match std::env::var("ILHA_DEBUG_PROVIDER").as_deref() {
                Ok("claude") => Some(Provider::Claude),
                Ok("codex") => Some(Provider::Codex),
                _ => None,
            },
            debug_tired: std::env::var_os("ILHA_DEBUG_TIRED").is_some(),
            debug_night: std::env::var_os("ILHA_DEBUG_NIGHT").is_some(),
            // Debug: `ILHA_DEBUG_EVENT=claude|codex` fixa o aviso de "terminou"
            // com o pet (sem expirar).
            notifications: match std::env::var("ILHA_DEBUG_EVENT").as_deref() {
                Ok(name @ ("claude" | "codex")) => {
                    let provider = if name == "codex" {
                        Provider::Codex
                    } else {
                        Provider::Claude
                    };
                    VecDeque::from([Notification {
                        summary: format!("{} terminou", provider.label()),
                        body: "ilha".to_owned(),
                        icon: notifications::Icon::Mascot(Pose::Celebrating, provider, 0),
                        desktop_entry: None,
                        session_title: None,
                        session_desktop: None,
                    }])
                }
                _ => VecDeque::new(),
            },
            notification_seq: 0,
            fullscreen: false,
            focused: None,
            latest_media: None,
            players: Vec::new(),
            // Debug: `ILHA_DEBUG_PLAYER=<nome no barramento>` escolhe o player.
            pinned_player: std::env::var("ILHA_DEBUG_PLAYER").ok(),
            linger: None,
            linger_seq: 0,
            hovered: false,
            // Debug: abre já expandida, para validar o layout por screenshot.
            open: std::env::var_os("ILHA_DEBUG_EXPANDED").is_some(),
            shown: Mode::Idle,
            leaving: None,
            anim: IslandAnim::new(Mode::Idle.size()),
        };

        let task = get_layer_surface(SctkLayerSurfaceSettings {
            id: surface,
            // Acima do painel, que também usa a camada Top.
            layer: Layer::Overlay,
            // Clicar na ilha dá o foco a ela; clicar em outra janela tira, e
            // é assim que ela sabe que deve fechar (cliques fora da superfície
            // não chegam até ela).
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
            anchor: Anchor::TOP,
            namespace: "ilha".into(),
            // Encostada na borda de cima, sobre o painel do COSMIC.
            margin: IcedMargin::default(),
            size: Some((Some(SURFACE_W), Some(SURFACE_H))),
            // Só a ilha recebe o mouse; o resto da superfície deixa passar.
            input_zone: Some(vec![island_rect(Mode::Idle.size())]),
            // Ignora a zona exclusiva do painel para poder ficar sobre ele.
            exclusive_zone: -1,
            output: IcedOutput::Active,
            ..Default::default()
        });

        (app, task)
    }

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = match message {
            Message::MinuteTick => {
                self.now = Local::now();
                let reminder = self.check_agenda();
                Task::batch([reminder, self.refresh_limits(None)])
            }
            Message::Frame(now) => {
                self.anim.step(now);
                Task::none()
            }
            // O cursor sobre a ilha só segura notificações; abrir é no clique.
            Message::Hover(hovered) => {
                self.hovered = hovered;
                // Aberta por um arrasto: depois de soltar, fecha quando o
                // mouse sai (sem clique, não há foco para perder).
                if !hovered && self.drag_opened && !self.drag_over {
                    return Task::batch([self.close(), self.retarget()]);
                }
                self.anim
                    .set_target(self.target_size(self.shown), Motion::HOVER);
                self.anim.set_hover(self.hover_grown(self.shown));
                // A região do mouse acompanha a ilha crescida: senão passar
                // pela borda nova contaria como sair.
                if self.shown.is_closed() {
                    set_input_zone(
                        self.surface,
                        Some(vec![island_rect(self.target_size(self.shown))]),
                    )
                } else {
                    Task::none()
                }
            }
            Message::Open => {
                if self.open || self.fullscreen {
                    return Task::none();
                }
                self.open = true;
                // Abre na tela inicial, que mostra música, timer e mascote; os
                // arquivos da bandeja não estão lá, então a ilha fechada
                // mostrando só eles abre na bandeja.
                let tray_only = self.shown == Mode::Compact
                    && self.badge_pose().is_none()
                    && self.slimes().is_empty()
                    && !self.tray.items.is_empty();
                self.page = if tray_only { Page::Tray } else { Page::Player };
                // Atualiza a barra já na abertura.
                self.fetch_position()
            }
            Message::Close => self.close(),
            Message::PlayersChanged(players) => self.on_players(players),
            Message::NextPlayer => {
                let next = self
                    .media
                    .as_ref()
                    .and_then(|m| media::next_player(&self.players, &m.bus_name));
                self.pinned_player = next.map(|m| m.bus_name.clone());
                self.on_media(self.picked_player())
            }
            Message::MediaLingerExpired(seq) => {
                if self.linger == Some(seq) {
                    self.linger = None;
                    self.show_media(self.latest_media.clone())
                } else {
                    Task::none()
                }
            }
            Message::ArtLoaded(path, handle) => {
                // Ignora resultado atrasado de uma faixa que já mudou.
                if self.media.as_ref().and_then(|m| m.art.as_ref()) == Some(&path) {
                    self.art = handle.map(|art| (path, art));
                }
                Task::none()
            }
            Message::PositionTick => self.fetch_position(),
            Message::TimerStart(kind, total) => {
                self.timer = Some(timer::Timer::start(kind, total, SystemTime::now()));
                Task::none()
            }
            Message::TimerToggle => {
                if let Some(t) = &mut self.timer {
                    t.toggle(SystemTime::now());
                }
                Task::none()
            }
            Message::TimerCancel => {
                self.timer = None;
                Task::none()
            }
            Message::TimerTick => self.timer_tick(),
            Message::WaveTick => {
                self.wave_t = anim_clock(self.wave_start);
                Task::none()
            }
            Message::FocusSession(title, desktop) => {
                fullscreen::focus(title, desktop);
                Task::none()
            }
            Message::TrayEnter => {
                self.drag_over = true;
                if !self.open && !self.fullscreen {
                    self.open = true;
                    self.drag_opened = true;
                }
                self.page = Page::Tray;
                Task::none()
            }
            Message::TrayLeave => {
                self.drag_over = false;
                if !self.drag_opened {
                    return Task::none();
                }
                // Abrir muda a região da superfície e pode gerar um sai/entra
                // em seguida: só fecha se não voltou logo.
                self.drag_seq += 1;
                let seq = self.drag_seq;
                cosmic::task::future(async move {
                    tokio::time::sleep(TRAY_LEAVE_GRACE).await;
                    Message::TrayLeaveCheck(seq)
                })
            }
            Message::TrayLeaveCheck(seq) => {
                if seq == self.drag_seq && !self.drag_over && self.drag_opened {
                    self.close()
                } else {
                    Task::none()
                }
            }
            Message::TrayDrop(data) => {
                self.drag_over = false;
                if self.tray.add(tray::parse_uri_list(&data)) {
                    self.tray.save();
                }
                Task::none()
            }
            Message::TrayRemove(path) => {
                self.tray.items.retain(|p| *p != path);
                self.tray.save();
                Task::none()
            }
            Message::TrayClear => {
                self.tray.items.clear();
                self.tray.save();
                Task::none()
            }
            Message::PetMascot => {
                self.petted = Some(Instant::now());
                Task::none()
            }
            Message::MascotTick => {
                self.mascot_t = anim_clock(self.wave_start);
                // Registra o começo da ação sem fazer o corpo saltar na troca.
                // Por pet: trocar de lugar não recomeça a animação.
                let slimes = self.slimes();
                let poses: Vec<(String, Pose)> = if slimes.is_empty() {
                    self.mascot_pose()
                        .map(|p| (String::new(), p))
                        .into_iter()
                        .collect()
                } else {
                    slimes.into_iter().map(|s| (s.key, s.pose)).collect()
                };
                let now = Instant::now();
                self.pose_changes
                    .retain(|key, _| poses.iter().any(|(k, _)| k == key));
                for (key, pose) in poses {
                    if self.pose_changes.get(&key).map(|(p, _)| *p) != Some(pose) {
                        self.pose_changes.insert(key, (pose, now));
                    }
                }
                Task::none()
            }
            Message::LimitsFetched(limits) => {
                self.limits_fetching = false;
                // Falhou: mantém o último valor conhecido.
                if limits.is_some() {
                    self.limits = limits;
                }
                Task::none()
            }
            Message::Position(position) => {
                self.position = position;
                Task::none()
            }
            Message::MediaCommand(cmd) => match &self.media {
                Some(media) => {
                    let bus_name = media.bus_name.clone();
                    cosmic::task::future(async move {
                        media::send(bus_name, cmd).await;
                        Message::Noop
                    })
                }
                None => Task::none(),
            },
            Message::BatteryChanged(b) => self.on_battery(b),
            Message::MixerVolume(target, percent) => {
                if self.mixer_drag.as_ref() == Some(&(target.clone(), percent)) {
                    return Task::none();
                }
                match &target {
                    MixerTarget::System => volume::set(percent),
                    MixerTarget::App(name) => {
                        if let Some(app) = self.mixer_app(name) {
                            volume::set_app(&app.streams, percent);
                        }
                    }
                }
                self.mixer_drag = Some((target, percent));
                Task::none()
            }
            Message::MixerReleased => {
                self.mixer_drag = None;
                Task::none()
            }
            Message::ToggleMute(target) => {
                match &target {
                    MixerTarget::System => volume::toggle_mute(),
                    MixerTarget::App(name) => {
                        if let Some(app) = self.mixer_app(name) {
                            volume::toggle_app_mute(&app.streams);
                        }
                    }
                }
                Task::none()
            }
            Message::SelectOutput(name) => {
                volume::set_default(&name);
                self.output_menu = false;
                Task::none()
            }
            Message::AlsaTick => self.fetch_alsa(),
            Message::AlsaLoaded(controls) => {
                self.alsa = controls;
                Task::none()
            }
            Message::AlsaSet(control, channel, value) => {
                let card = self.volume.as_ref().and_then(|v| v.alsa_card);
                if let (Some(card), Some(c)) = (card, self.alsa.get_mut(control))
                    && let Some(slot) = c.channels.get_mut(channel)
                    && *slot != value
                {
                    *slot = value;
                    alsa::set(card, c, &c.channels);
                }
                Task::none()
            }
            Message::AlsaEqualize => {
                let card = self.volume.as_ref().and_then(|v| v.alsa_card);
                if let Some(card) = card {
                    for (i, channels) in alsa::equalized(&self.alsa) {
                        alsa::set(card, &self.alsa[i], &channels);
                        self.alsa[i].channels = channels;
                    }
                }
                Task::none()
            }
            Message::AlsaSynced(changed) => {
                if changed && self.shown == Mode::Hardware {
                    self.fetch_alsa()
                } else {
                    Task::none()
                }
            }
            Message::ToggleHwSync => {
                self.hw_sync = !self.hw_sync;
                save_hw_sync(self.hw_sync);
                self.sync_hardware()
            }
            Message::ToggleOutputMenu => {
                self.output_menu = !(self.output_menu && self.menu_kind == MenuKind::Output);
                self.menu_kind = MenuKind::Output;
                self.update_menu_zone()
            }
            Message::ToggleInputMenu => {
                self.output_menu = !(self.output_menu && self.menu_kind == MenuKind::Input);
                self.menu_kind = MenuKind::Input;
                self.update_menu_zone()
            }
            Message::SelectInput(name) => {
                volume::set_default_source(&name);
                self.output_menu = false;
                self.update_menu_zone()
            }
            Message::SetMic(percent) => {
                if self.mic_drag != Some(percent) {
                    self.mic_drag = Some(percent);
                    volume::set_mic(percent);
                }
                Task::none()
            }
            Message::MicReleased => {
                self.mic_drag = None;
                Task::none()
            }
            Message::ToggleMicMute => {
                volume::toggle_mic_mute();
                Task::none()
            }
            Message::CloseOutputMenu => {
                self.output_menu = false;
                self.update_menu_zone()
            }
            Message::Seek(frac) => {
                self.seek_drag = Some(frac);
                Task::none()
            }
            Message::SeekReleased => {
                let Some(frac) = self.seek_drag.take() else {
                    return Task::none();
                };
                let target = self.media.as_ref().and_then(|m| {
                    Some((
                        m.bus_name.clone(),
                        m.seek_id.clone()?,
                        m.length?.mul_f32(frac),
                    ))
                });
                match target {
                    Some((bus_name, track_id, position)) => {
                        // Mostra já a nova posição; o próximo tick confirma.
                        self.position = Some(position);
                        cosmic::task::future(async move {
                            media::seek(bus_name, track_id, position).await;
                            Message::Noop
                        })
                    }
                    None => Task::none(),
                }
            }
            Message::ClaudeChanged(stats) => {
                let notice = self.agent_notice(&stats);
                self.claude_only = Some(stats);
                self.rebuild_agents();
                let notify = notice.map_or_else(Task::none, |n| {
                    let n = self.pet_tinted(n);
                    self.push_notification(n)
                });
                Task::batch([notify, self.refresh_limits(None)])
            }
            Message::CodexChanged(update) => {
                let notice = self.agent_notice(&update.stats);
                self.codex = Some(update.stats);
                self.codex_limits = update.limits;
                self.rebuild_agents();
                notice.map_or_else(Task::none, |n| {
                    let n = self.pet_tinted(n);
                    self.push_notification(n)
                })
            }
            Message::SelectAgent(provider) => {
                self.selected_agent = provider;
                self.agent_chosen = true;
                if provider == Provider::Claude {
                    self.refresh_limits(Some(LIMITS_PAGE))
                } else {
                    Task::none()
                }
            }
            Message::ShowPage(page) => {
                self.page = page;
                self.month_offset = 0;
                if page == Page::Hardware {
                    self.fetch_alsa()
                } else if page == Page::Claude {
                    self.refresh_limits(Some(LIMITS_PAGE))
                } else {
                    Task::none()
                }
            }
            Message::ShiftMonth(delta) => {
                self.month_offset += delta;
                Task::none()
            }
            Message::PickDay(day) => {
                self.picked_day = Some(day);
                self.draft_bad_time = false;
                Task::none()
            }
            Message::DraftTitle(title) => {
                self.draft_title = title;
                Task::none()
            }
            Message::DraftTime(time) => {
                self.draft_time = time;
                self.draft_bad_time = false;
                Task::none()
            }
            Message::AddEntry => {
                let title = self.draft_title.trim();
                if !title.is_empty() {
                    match agenda::parse_time(&self.draft_time) {
                        Some(time) => {
                            self.agenda.add(agenda::Entry {
                                date: self.picked_day.unwrap_or(self.now.date_naive()),
                                time,
                                title: title.to_owned(),
                            });
                            self.agenda.save();
                            self.draft_title.clear();
                            self.draft_time.clear();
                        }
                        None => self.draft_bad_time = true,
                    }
                }
                Task::none()
            }
            Message::RemoveEntry(entry) => {
                self.agenda.remove(&entry);
                self.agenda.save();
                Task::none()
            }
            Message::NotificationClicked => {
                if let Some(n) = self.notifications.pop_front() {
                    if matches!(n.icon, notifications::Icon::Mascot(..)) {
                        // Aviso do Claude: volta para o terminal da sessão.
                        fullscreen::focus(n.session_title, n.session_desktop);
                    } else if let Some(entry) = n.desktop_entry {
                        launch_app(&entry);
                    }
                }
                if self.notifications.is_empty() {
                    Task::none()
                } else {
                    self.arm_notification(NOTIFICATION_DURATION)
                }
            }
            Message::NotificationReceived(n) => self.push_notification(n),
            Message::NotificationExpired(seq) if seq == self.notification_seq => {
                if self.hovered {
                    // Mouse em cima: a pessoa está lendo.
                    self.arm_notification(NOTIFICATION_HOVER_RECHECK)
                } else {
                    self.notifications.pop_front();
                    if self.notifications.is_empty() {
                        Task::none()
                    } else {
                        self.arm_notification(NOTIFICATION_DURATION)
                    }
                }
            }
            Message::NotificationExpired(_) => Task::none(),
            Message::Fullscreen(windows) => {
                self.focused = windows.focused;
                let fullscreen = windows.fullscreen;
                self.fullscreen = fullscreen;
                self.hovered &= !fullscreen;
                if fullscreen {
                    self.close()
                } else {
                    Task::none()
                }
            }
            Message::VolumeChanged(v) => self.on_volume(v),
            Message::CameraChanged(apps) => {
                self.camera = apps;
                Task::none()
            }
            Message::EventExpired(seq) => {
                if self.event.as_ref().is_some_and(|(_, s)| *s == seq) {
                    self.event = None;
                }
                Task::none()
            }
            Message::Noop => Task::none(),
        };
        Task::batch([task, self.retarget()])
    }

    fn view(&self) -> Element<'_, Message> {
        // Sem janela principal; tudo acontece em `view_window`.
        widget::Space::new().into()
    }

    fn view_window(&self, id: SurfaceId) -> Element<'_, Message> {
        if id != self.surface {
            return widget::Space::new().into();
        }

        let (w, h) = self.anim.size();
        let background = canvas(IslandShape {
            width: w,
            height: h,
        })
        .width(Length::Fill)
        .height(Length::Fill);

        let mut layers = vec![background.into()];
        // Crossfade: o conteúdo antigo sai enquanto o novo entra.
        if let Some(old) = self.leaving {
            let alpha = self.anim.fade_out() * self.coverage(old);
            if alpha > 0.0 {
                layers.push(self.content_layer(old, alpha));
                if old.is_panel() {
                    layers.push(self.tab_layer(old, alpha));
                }
            }
        }
        let alpha = self.anim.fade_in() * self.coverage(self.shown);
        layers.push(self.content_layer(self.shown, alpha));
        if self.shown.is_panel() {
            // Trocando de página, as abas ficam acesas e paradas: só a página
            // faz o fade.
            let tabs = if self.leaving.is_none() { 1.0 } else { alpha };
            layers.push(self.tab_layer(self.shown, tabs));
        }
        if self.output_menu && matches!(self.shown, Mode::Mixer | Mode::AudioSettings) {
            layers.push(self.menu_layer(alpha));
        }

        let layers = Stack::with_children(layers)
            .width(Length::Fill)
            .height(Length::Fill);
        // Fechada: um clique em qualquer parte abre. (Notificações têm o
        // próprio clique, que abre o app.)
        let island: Element<'_, Message> = if self.open || self.shown == Mode::Notification {
            layers.into()
        } else {
            mouse_area(layers)
                .on_press(Message::Open)
                .interaction(mouse::Interaction::Pointer)
                .into()
        };
        // Arrastar arquivos para a ilha abre a bandeja. Pede cópia: a ilha só
        // guarda o caminho, e "mover" deixaria a origem apagar o arquivo.
        widget::dnd_destination(island, vec![tray::URI_LIST.into()])
            .action(DndAction::Copy)
            .preferred_action(DndAction::Copy)
            .on_enter(|_, _, _| Message::TrayEnter)
            .on_leave(|| Message::TrayLeave)
            .on_finish(|_, data, _, _, _| Message::TrayDrop(data))
            .into()
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run(minute_ticks).map(|()| Message::MinuteTick),
            Subscription::run(media::watch).map(Message::PlayersChanged),
            Subscription::run(battery::watch).map(Message::BatteryChanged),
            Subscription::run(volume::watch).map(Message::VolumeChanged),
            Subscription::run(camera::watch).map(Message::CameraChanged),
            Subscription::run(fullscreen::watch).map(Message::Fullscreen),
            Subscription::run(notifications::watch).map(Message::NotificationReceived),
            Subscription::run(claude::watch).map(Message::ClaudeChanged),
            Subscription::run(codex::watch).map(Message::CodexChanged),
            // A região de input da superfície é exatamente a ilha, então
            // entrar/sair da superfície = entrar/sair da ilha. (O `mouse_area`
            // do iced não detecta a saída quando o cursor deixa a superfície.)
            event::listen_with(|event, _, _| match event {
                iced::Event::Mouse(mouse::Event::CursorEntered) => Some(Message::Hover(true)),
                iced::Event::Mouse(mouse::Event::CursorLeft) => Some(Message::Hover(false)),
                // Foco foi para outra janela (clique fora) ou Esc: fecha.
                // (Superfícies layer-shell emitem o evento de layer, não o de
                // janela.)
                iced::Event::PlatformSpecific(event::PlatformSpecific::Wayland(
                    event::wayland::Event::Layer(event::wayland::LayerEvent::Unfocused, ..),
                )) => Some(Message::Close),
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::Close),
                _ => None,
            }),
        ];
        // Timer: um tique por segundo, só enquanto corre.
        if self.timer.is_some_and(|t| !t.paused()) {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::TimerTick));
        }
        // Ondinhas: só redesenha enquanto o modo mídia mostra algo tocando.
        if self.shown == Mode::Media && self.media.as_ref().is_some_and(|m| m.playing) {
            subs.push(iced::time::every(WAVE_FRAME).map(|_| Message::WaveTick));
        }
        // Mascote: só anima enquanto aparece.
        let mascot_shown = match self.shown {
            Mode::Claude => self.mascot_pose().is_some(),
            // Círculo do canto da tela inicial.
            Mode::Expanded => self.timer.is_none() && self.agents.is_some(),
            Mode::Compact => self.badge_pose().is_some() || !self.slimes().is_empty(),
            Mode::Notification => self
                .notifications
                .front()
                .is_some_and(|n| matches!(n.icon, notifications::Icon::Mascot(..))),
            _ => false,
        };
        if mascot_shown {
            subs.push(iced::time::every(mascot::FRAME).map(|_| Message::MascotTick));
        }
        // Ajustes de hardware: relê para refletir mudanças feitas por fora
        // (ex.: no `alsamixer`).
        if self.shown == Mode::Hardware {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::AlsaTick));
        }
        // `Position` não emite sinal: consulta só enquanto a barra está visível.
        if self.open && self.media.as_ref().is_some_and(|m| m.length.is_some()) {
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::PositionTick));
        }
        if self.anim.running() {
            subs.push(iced::window::frames().map(|(_, now)| Message::Frame(now)));
        }
        Subscription::batch(subs)
    }
}
