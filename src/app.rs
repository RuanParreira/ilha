use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use chrono::{Local, NaiveDate};

use cosmic::iced::widget::stack;
use cosmic::iced::{self, Color, Event, Length, Size, Subscription, Task, keyboard, mouse, window};
use cosmic::widget::{container, mouse_area};

use crate::anim::{IslandAnim, Motion};
use crate::media::{self, Action, Player, Track};
use crate::native::NativeWindow;
use crate::native::pill_height;
use crate::shape::IslandShape;
use crate::timer::{Kind, Timer};

pub const SURFACE: Size = Size::new(720.0, 374.0);
const CLOSED: (f32, f32) = (160.0, 32.0);
/// Com o mouse em cima, a ilha fechada cresce este tanto.
const HOVER_GROW: (f32, f32) = (12.0, 4.0);
/// Altura em que a flutuante, abrindo, já desceu o que o hover a levantou.
const LIFT_END: f32 = 64.0;
const LIFT_SECS: f32 = 0.15;
/// Escondida em tela cheia: encolhe para o centro do topo. (Alargando, a ilha
/// passava os últimos quadros como uma faixa fina.)
const HIDDEN: (f32, f32) = (120.0, 0.0);
/// Abaixo desta altura a ilha esmaece junto com a altura; acima do balanço
/// da mola ao fechar (~29 px), então só a entrada/saída de tela cheia usa.
const FADE_HEIGHT: f32 = 24.0;
/// Com um app maximizado ocupando o topo (barra de tarefas embaixo), a ilha
/// fechada vira uma linha fina que não cobre as abas; o mouse nela a traz de
/// volta.
const TUCKED: (f32, f32) = (140.0, 10.0);
/// As mesmas medidas na ilha flutuante: recolhida, uma pílula pequena, e
/// fechada sem nada a mostrar.
const FLOAT_LINE: (f32, f32) = (72.0, 10.0);
/// A recolhida numa barra de tarefas de altura padrão: a outra sumia nela.
const FLOAT_LINE_TALL: (f32, f32) = (96.0, 14.0);
const FLOAT_EMPTY_W: f32 = 150.0;
/// Na barra de tarefas compacta, na proporção da altura menor.
const FLOAT_EMPTY_THIN_W: f32 = 124.0;
/// A que distância da beira a flutuante sobe ao recolher, para cobrir menos das
/// abas, e quanto precisa encolher para começar: mais que o balanço da mola.
const FLOAT_TUCKED_TOP: f32 = 2.0;
const FLOAT_RISE_AFTER: f32 = 4.0;
/// Mola da ponta: firme e sem passar do lugar (a `SOFT` levava ~0,6 s).
const TUCK_MOTION: Motion = Motion {
    stiffness: 220.0,
    damping: 29.5,
};
/// Sobre um app maximizado, quanto o mouse pode ficar fora antes de a ilha
/// recolher: atravessando o vão até a bolinha, ele sai da janela por um
/// instante, e recolher na hora fazia a bolinha grudar e desgrudar.
const TUCK_DELAY: Duration = Duration::from_millis(300);
/// Espera ao sair da tela cheia antes de a ilha voltar.
const RESTORE_DELAY: Duration = Duration::from_millis(250);
/// Quanto o aviso de timer concluído fica na ilha fechada.
const NOTICE_DURATION: Duration = Duration::from_secs(3);
/// Quanto o painel fica sendo desenhado invisível depois de iniciar.
const WARM_UP: Duration = Duration::from_millis(500);
const TRAY_LEAVE_DELAY: Duration = Duration::from_millis(350);
/// Depois de arrastar um item para fora, quanto os avisos de arquivo da
/// própria ilha são eco desse arrasto (chegam logo em seguida, enfileirados).
const OWN_DRAG_ECHO: Duration = Duration::from_millis(250);
/// Depois de um seek, a barra mostra o ponto escolhido até o player confirmar
/// (posição a menos de `SEEK_MATCH` dele) ou passar este tempo.
const SEEK_CONFIRM: Duration = Duration::from_secs(2);
const SEEK_MATCH: Duration = Duration::from_millis(1500);

/// Contorno opcional: opaco, para o tom não depender do papel de parede, e um
/// nada frio (o cinza neutro parecia marrom sobre o azul).
const BORDER: Color = Color::from_rgb(0.28, 0.3, 0.33);
/// Com 1 px, as pontas redondas pareciam serrilhadas: cada degrau da curva
/// ficava com um pixel só.
const BORDER_WIDTH: f32 = 1.5;

/// Silhueta com opacidade: some esmaecendo em vez de virar uma linha.
struct Island {
    shape: IslandShape,
    /// Bolinha da segunda atividade (`x0`, lado).
    bubble: Option<(f32, f32)>,
    /// Ponte líquida entre a ilha e a bolinha, enquanto ela viaja.
    neck: Option<iced::widget::canvas::Path>,
    /// A mesma ponte sem a borda (só com ela ligada).
    neck_inner: Option<iced::widget::canvas::Path>,
    border: bool,
    /// O corpo da ilha, com a bolinha, é o vidro da janela de trás.
    glass: bool,
    /// Quanto o desenho fica abaixo do alto da janela.
    top: f32,
    alpha: f32,
    /// Traços da linha recolhida (o da pílula e, menor, o da bolinha), com a
    /// opacidade de cada um.
    marks: [Marked; 2],
    /// Altura da ilha recolhida, em que os traços ficam centrados.
    line: f32,
}

/// O que a linha recolhida mostra: um traço curto no meio ou, no timer, uma
/// barra que esvazia. Sem ele, quem não sabe do hover acha que a ilha parou.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Mark {
    color: Color,
    /// Parte que ainda falta do timer; `None` é o traço curto.
    fraction: Option<f32>,
}

/// Traço com a opacidade dele agora (o pulso do agente).
type Marked = Option<(Mark, f32)>;

/// Traço da linha recolhida (largura e altura) e, maior, o da `FLOAT_LINE_TALL`.
const MARK: (f32, f32) = (28.0, 2.0);
const MARK_TALL: (f32, f32) = (36.0, 4.0);
/// Traço da segunda atividade, na ponta direita (onde fica a bolinha), e o
/// vão entre ele e a barra do timer.
const MARK_SMALL: f32 = 8.0;
const MARK_GAP: f32 = 6.0;
/// Recuo da barra do timer nas pontas da linha.
const MARK_INSET: f32 = 8.0;
/// Pulso do traço: devagar trabalhando, mais rápido pedindo aprovação.
const MARK_PULSE: f32 = 1.6;
const MARK_PULSE_WAITING: f32 = 0.9;

/// Segunda atividade da ilha fechada, numa bolinha ao lado (como no HyperOS).
/// A pílula fica com timer, depois agents, depois mídia (a música, longa,
/// vai para a bolinha quando há outra atividade).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bubble {
    Media,
    Agents,
}

/// A pílula fica com timer, depois agents, depois mídia; a bolinha, com a
/// segunda. Com as três, a mídia some.
fn bubble_for(timer: bool, agents: bool, media: bool) -> Option<Bubble> {
    match (timer, agents, media) {
        (true, true, _) => Some(Bubble::Agents),
        (true, false, true) | (false, true, true) => Some(Bubble::Media),
        _ => None,
    }
}

/// O que a pílula mostra; trocando, o novo conteúdo entra esmaecendo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Notice,
    Timer,
    Agents,
    Media,
    Tray,
}

impl From<Bubble> for Slot {
    fn from(bubble: Bubble) -> Self {
        match bubble {
            Bubble::Media => Slot::Media,
            Bubble::Agents => Slot::Agents,
        }
    }
}

/// Entrada do conteúdo novo da pílula.
const PILL_SWAP_SECS: f32 = 0.35;
/// Quanto a pílula incha enquanto a bolinha sai dela ou volta (largura, altura).
const SWELL: (f32, f32) = (4.0, 2.0);

/// Mola da bolinha (razão ≈ 0,69): sai devagar, como uma gota esticando a
/// ponte, passa uns 5% do lugar e assenta. Virando no meio, mantém a
/// velocidade. Escala 0..100 (`BUBBLE_SPAN`) para o arredondamento da mola.
const BUBBLE_MOTION: Motion = Motion {
    stiffness: 110.0,
    damping: 14.5,
};
const BUBBLE_SPAN: f32 = 100.0;
pub(crate) const BUBBLE_GAP: f32 = 8.0;
/// Folga da região clicável da bolinha, para o antialias da borda.
pub(crate) const BUBBLE_MARGIN: f32 = 2.0;
/// Com o cursor em cima, a bolinha cresce como a ilha no hover.
const BUBBLE_GROW: f32 = 4.0;
const BUBBLE_HOVER_SECS: f32 = 0.15;

impl Island {
    /// Retângulo invisível, em pixels inteiros e com folga, em volta de tudo. O
    /// renderer só repinta os limites do que é desenhado: com o contorno em
    /// frações de pixel, a linha parcial da borda antiga ficava para trás.
    fn repaint(&self, surface_width: f32) -> iced::widget::canvas::Path {
        // Folga para as orelhas e o antialias.
        let left = (surface_width - self.shape.width) / 2.0 - 8.0;
        let right = self
            .bubble
            .map_or(0.0, |(x0, side)| x0 + side + 2.0)
            .max(surface_width - left);
        let (x, y) = (left.floor(), (-self.shape.lift - 2.0).floor());
        let bottom = (self.shape.height - self.shape.lift).max(pill_height() + BUBBLE_GROW) + 2.0;
        iced::widget::canvas::Path::rectangle(
            iced::Point::new(x, y),
            iced::Size::new(right.ceil() - x, bottom.ceil() - y),
        )
    }
}

impl<Message> iced::widget::canvas::Program<Message, cosmic::Theme, cosmic::Renderer> for Island {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &cosmic::Renderer,
        _theme: &cosmic::Theme,
        bounds: iced::Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry<cosmic::Renderer>> {
        if self.shape.height < 1.0 || self.alpha <= 0.0 {
            return vec![];
        }
        let mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
        frame.translate(iced::Vector::new(0.0, self.top));
        frame.fill(&self.repaint(bounds.width), Color::TRANSPARENT);
        let color = Color::from_rgba(0.0, 0.0, 0.0, self.alpha);
        let mut fill = |inset: f32, neck: &Option<iced::widget::canvas::Path>, color: Color| {
            frame.fill(&self.shape.inset_path(bounds.width, inset), color);
            if let Some((x0, side)) = self.bubble {
                let y = crate::native::bubble_center(side, self.shape.floating);
                frame.fill(&crate::native::bubble_path(x0, side, y, -inset), color);
            }
            if let Some(neck) = neck {
                frame.fill(neck, color);
            }
        };
        if self.glass {
            // A janela de trás desenha tudo, com a borda.
        } else if self.border {
            // Tudo na cor da borda e, por cima, tudo em preto para dentro dela:
            // sobra só o contorno do conjunto, sem linha onde as peças se
            // juntam. Sem `stroke`: o renderer não conta a espessura dele na
            // área que repinta.
            let line = Color {
                a: self.alpha,
                ..BORDER
            };
            fill(0.0, &self.neck, line);
            fill(BORDER_WIDTH, &self.neck_inner, color);
        } else {
            fill(0.0, &self.neck, color);
        }
        let center = bounds.width / 2.0;
        let right = center + self.shape.width / 2.0 - MARK_INSET;
        let (short, thick) = if self.line > FLOAT_LINE.1 {
            MARK_TALL
        } else {
            MARK
        };
        let [first, second] = self.marks.map(|m| m.filter(|(_, alpha)| *alpha > 0.0));
        let bar = |frame: &mut iced::widget::canvas::Frame, mark: Mark, x: f32, w: f32, a: f32| {
            frame.fill(
                &iced::widget::canvas::Path::rounded_rectangle(
                    iced::Point::new(x, (self.line - thick) / 2.0 - self.shape.lift),
                    iced::Size::new(w, thick),
                    (thick / 2.0).into(),
                ),
                Color {
                    a: mark.color.a * a,
                    ..mark.color
                },
            );
        };
        if let Some((mark, alpha)) = second {
            bar(&mut frame, mark, right - MARK_SMALL, MARK_SMALL, alpha);
        }
        if let Some((mark, alpha)) = first {
            match mark.fraction {
                Some(fraction) => {
                    // Com o segundo traço, a barra termina antes dele.
                    let end = if second.is_some() {
                        right - MARK_SMALL - MARK_GAP
                    } else {
                        right
                    };
                    let x0 = center - self.shape.width / 2.0 + MARK_INSET;
                    let full = end - x0;
                    bar(&mut frame, mark, x0, full, 0.22 * alpha);
                    bar(&mut frame, mark, x0, (full * fraction).round(), alpha);
                }
                None => bar(&mut frame, mark, center - short / 2.0, short, alpha),
            }
        }
        vec![frame.into_geometry()]
    }
}
/// Aberta: o conteúdo mais alto é o aro do timer e seus blocos (112).
pub const OPEN: (f32, f32) = (PAGE_W, TABS + PAGE_TOP + 124.0 + PAGE_BOTTOM);
/// Faixa das abas no topo do painel.
pub const TABS: f32 = 40.0;
/// Margens do conteúdo de toda página: 8 sob as abas, 16 na base (as mesmas
/// das laterais). A altura de cada página é o conteúdo mais essas margens.
pub const PAGE_TOP: f32 = 8.0;
pub const PAGE_BOTTOM: f32 = 16.0;
const PAGE_W: f32 = 672.0;
/// Tarefas: o cartão da lista (campo, três linhas e o PAD).
pub const TODO: (f32, f32) = (
    PAGE_W,
    TABS + PAGE_TOP + crate::view::TODO_HEIGHT + PAGE_BOTTOM,
);

#[derive(Debug, Clone, PartialEq)]
enum Notice {
    Timer(&'static str),
    Agenda(crate::calendar_panel::Alert),
    Agent(crate::agents_panel::Notice),
}

impl Notice {
    /// Quanto fica na ilha fechada: o "agora" fica mais, para não passar
    /// despercebido (com o mouse em cima, não sai; ver `NoticeExpired`).
    fn duration(&self) -> Duration {
        use crate::calendar_panel::Alert;
        match self {
            Notice::Timer(_) => NOTICE_DURATION,
            Notice::Agenda(Alert::Soon { .. }) => Duration::from_secs(6),
            Notice::Agenda(Alert::Today(_)) => Duration::from_secs(8),
            Notice::Agenda(Alert::Now(_)) => Duration::from_secs(10),
            Notice::Agent(_) => Duration::from_secs(6),
        }
    }
}
/// Mesmos tempos do crossfade de `anim.rs`: entra devagar, sai rápido.
const REVEAL_IN_SECS: f32 = 0.42;
const REVEAL_OUT_SECS: f32 = 0.22;

pub fn run() -> iced::Result {
    // Poppins embutida em todo texto: os widgets de texto do libcosmic pegam a
    // família da fonte da interface dessa configuração global.
    cosmic::config::COSMIC_TK
        .write()
        .unwrap()
        .interface_font
        .family = crate::ds::FONT_FAMILY.to_owned();
    let app = iced::daemon(Ilha::new, Ilha::update, Ilha::view);
    crate::ds::FONTS
        .iter()
        .fold(app, |app, font| app.font(*font))
        .title(|ilha: &Ilha, id| {
            if ilha.settings.window == Some(id) {
                "Configurações da Ilha".to_owned()
            } else {
                "Ilha".to_owned()
            }
        })
        .theme(|_: &Ilha, _| cosmic::Theme::dark())
        .style(|_, _| iced::theme::Style {
            background_color: Color::TRANSPARENT,
            text_color: Color::WHITE,
            icon_color: Color::WHITE,
        })
        .subscription(Ilha::subscription)
        .antialiasing(true)
        .run()
}

/// O que um evento da janela pede (a ilha e as configurações usam o mesmo).
fn window_event(event: Event) -> Option<Message> {
    match event {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Escape),
            ..
        }) => Some(Message::Escape),
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Tab),
            modifiers,
            ..
        }) => Some(Message::Focus(modifiers.shift())),
        Event::Window(window::Event::Unfocused) => Some(Message::Unfocused),
        Event::Window(window::Event::CloseRequested) => Some(Message::Quit),
        Event::Window(window::Event::FileHovered(_)) => Some(Message::TrayEnter),
        Event::Window(window::Event::FilesHoveredLeft) => Some(Message::TrayLeave),
        Event::Window(window::Event::FileDropped(paths)) => Some(Message::TrayDrop(paths)),
        Event::Window(
            window::Event::Rescaled(_) | window::Event::Resized(_) | window::Event::Moved(_),
        ) => Some(Message::Layout),
        Event::Mouse(mouse::Event::CursorEntered) => Some(Message::Hover(true)),
        Event::Mouse(mouse::Event::CursorLeft) => Some(Message::Hover(false)),
        _ => None,
    }
}

pub(crate) struct Ilha {
    /// Janela da ilha (a outra possível é a de configurações).
    id: window::Id,
    pub settings: crate::settings::State,
    /// Uma janela ocupa o topo sob a ilha, recolha ela ou não (ver `Hide`).
    covered: bool,
    native: Option<NativeWindow>,
    anim: IslandAnim,
    open: bool,
    hovered: bool,
    /// Quanto do crescer com o mouse já levanta o topo, de 0 a 1 (ver `lift`).
    lifted: f32,
    fullscreen: bool,
    /// Recolhe: um app ocupa o topo sob a ilha ou o usuário quer sempre
    /// (ver `TUCKED` e `config::Hide`).
    blocked: bool,
    /// Saiu da tela cheia; a ilha volta no próximo `Restore`.
    restoring: bool,
    /// O mouse saiu de cima da ilha sobre um app maximizado; ela recolhe
    /// depois de `TUCK_DELAY`, se ele não voltar.
    hover_leaving: bool,
    /// Logo após iniciar, o painel é desenhado invisível uma vez: o primeiro
    /// desenho (fontes, glifos, ícones) levava ~45 ms e engasgava a 1ª abertura.
    warm_up: bool,
    /// Página que sai esmaecendo na troca (ver `IslandAnim::fade_out`).
    leaving: Option<Page>,
    /// Progresso linear do conteúdo da ilha aberta (0 = sumiu, 1 = visível).
    /// Inverte a partir do valor atual: abrir/fechar rápido não pisca.
    reveal: f32,
    /// Mola da bolinha (0 = dentro da ilha, `BUBBLE_SPAN` = no lugar dela) e o
    /// que ela mostra; o tipo fica até ela terminar de sumir.
    bubble: crate::anim::Spring,
    bubble_kind: Option<Bubble>,
    /// Cursor sobre a bolinha (ela cresce, a pílula não) e o progresso disso.
    on_bubble: bool,
    bubble_hover: f32,
    /// A bolinha está em movimento (toda entrada e saída dela é uma viagem).
    bubble_travel: bool,
    /// Viagem pela borda direita da ilha (nascer, sumir, abrir, fechar); senão,
    /// pelo canto esquerdo da pílula, trocando de lugar com ela.
    travel_edge: bool,
    /// Viagem de abrir/fechar: mira o lugar final (largura da ilha fechada),
    /// não a borda que ainda balança na mola, e não pulsa a pílula.
    travel_open: bool,
    /// "Reduzir animações" do Windows: a bolinha cresce no lugar, sem viagem,
    /// ponte, pulso nem a capa voando para a página.
    reduced_motion: bool,
    /// Capa voando da bolinha (ou da pílula) até a capa grande da Música, ao
    /// abrir: centro e lado de onde saiu.
    art_morph: Option<(f32, f32, f32)>,
    /// O que a pílula mostra e o progresso da entrada (1 = parada).
    pill_shown: Option<Slot>,
    pill_fade: f32,
    last_frame: Option<Instant>,
    frame_period: f32,
    pub page: Page,
    pub calendar: crate::calendar_panel::State,
    pub tray: crate::tray::State,
    /// Aberta depois de arrastar itens da bandeja para fora: a pasta onde eles
    /// caíram fica com o foco, então a ilha fecha com um clique fora dela
    /// (gancho de mouse), não pela perda de foco.
    keep_open: bool,
    /// Fim do último arrasto de itens da bandeja (ver `OWN_DRAG_ECHO`).
    drag_out_end: Option<Instant>,
    /// Quando a ilha perdeu o foco: o clique no ícone da bandeja tira o foco
    /// antes de chegar, e sem isso fechar pelo ícone a reabria.
    unfocused_at: Option<Instant>,
    pub todo: crate::todo::State,
    /// Último estado lido do mixer; `None` antes da primeira leitura.
    pub mixer: Option<Result<crate::audio::Mixer, String>>,
    /// Slider do mixer sendo arrastado e seu valor.
    pub mixer_drag: Option<(MixerTarget, u8)>,
    pub mixer_scroll: f32,
    /// Altura de todos os chips de saída e a rolagem deles (0..1).
    pub outputs_height: f32,
    pub outputs_scroll: f32,
    /// Ícones dos apps do mixer por executável (`None`: sem ícone), lidos uma vez.
    pub mixer_icons: std::collections::HashMap<String, Option<cosmic::iced::widget::image::Handle>>,
    pub timer: Option<Timer>,
    /// Aviso de timer concluído na ilha fechada ("Tempo esgotado"...).
    /// Também contém lembretes de compromisso, sem substituir um aviso de timer.
    notice: Option<Notice>,
    /// Avisos de agenda esperando a vez (ilha aberta ou outro aviso na tela).
    notices: std::collections::VecDeque<crate::calendar_panel::Alert>,
    /// Aviso de agent que chegou com outro aviso na tela; sai na vez dele.
    agent_notice: Option<crate::agents_panel::Notice>,
    pub media: Option<media::Update>,
    media_linger: media::Linger,
    media_selection: media::Selection,
    pinned: Option<String>,
    pub seek_drag: Option<(String, Track, f32)>,
    /// Seek enviado: sessão, faixa, posição pedida e quando.
    seek_sent: Option<(String, Track, Duration, Instant)>,
    pub wave_start: Instant,
    pub agents: crate::agents_panel::State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Media,
    Calendar,
    Timer,
    Todo,
    Tray,
    Mixer,
    Agents,
}

/// O que um slider ou botão de mudo do mixer controla.
#[derive(Debug, Clone, PartialEq)]
pub enum MixerTarget {
    System,
    App(String),
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    Ready(Result<NativeWindow, String>),
    /// Evento de uma das janelas: o mesmo aviso vale diferente em cada uma.
    Window(window::Id, Box<Message>),
    Settings(crate::settings::Action),
    /// Monitor ligado, desligado ou com outra resolução.
    Displays,
    Toggle,
    /// Clique na bolinha: abre direto na página dela.
    OpenAt(Page),
    Close,
    /// A janela perdeu o foco do teclado.
    Unfocused,
    Quit,
    Frame,
    Layout,
    Hover(bool),
    /// Cursor sobre a janela: separa o hover da pílula do da bolinha.
    Cursor(iced::Point),
    Focus(bool),
    Page(Page),
    CalendarMonth(i32),
    CalendarToday,
    CalendarPick(NaiveDate),
    CalendarTitle(String),
    CalendarTimeToggle,
    CalendarCompose(bool),
    CalendarLead,
    CalendarScrolled(f32),
    Escape,
    CalendarHour(String),
    CalendarMinute(String),
    CalendarAdd,
    CalendarRemove(crate::agenda::Entry),
    TrayEnter,
    TrayLeave,
    TrayLeaveExpired,
    TrayDrop(Vec<PathBuf>),
    TrayRemove(PathBuf),
    TrayClear,
    TrayScrolled(f32),
    /// Roda do mouse sobre os cartões: rola para o lado.
    TrayWheel(f32),
    TodoDraft(String),
    TodoAdd,
    TodoToggle(usize),
    TodoRemove(usize),
    TodoClearDone,
    TodoClearAll,
    TodoScrolled(f32),
    TrayDrag(PathBuf),
    /// Clique sem arrastar num item da bandeja: marca ou desmarca.
    TraySelect(PathBuf),
    /// Seleção por área: trecho horizontal coberto na fileira de cartões.
    TrayLasso(f32, f32),
    /// Clique fora da ilha visto pelo gancho de mouse (ver `keep_open`).
    OutsideClick,
    /// Clique (ou Enter) no ícone da bandeja do sistema.
    TrayIcon,
    Start(Kind, Duration),
    Pause,
    Cancel,
    Tick,
    NoticeExpired,
    Fullscreen(bool),
    Blocked(bool),
    Restore,
    /// Passou o `TUCK_DELAY` com o mouse fora da ilha.
    Leave,
    Media(media::Update),
    MediaCommand(Action),
    NextPlayer,
    Seek(f32),
    SeekReleased,
    MediaTick,
    WarmedUp,
    /// Relê o mixer (a cada 1 s, só com a aba aberta).
    MixerTick,
    MixerVolume(MixerTarget, u8),
    MixerReleased,
    MixerMute(MixerTarget),
    MixerScrolled(f32),
    OutputsResized(f32),
    OutputsScrolled(f32),
    /// Torna padrão a saída com esse id.
    MixerOutput(String),
    Claude(crate::agents::AgentStats),
    Codex(crate::codex::Update),
    LimitsFetched(Result<crate::claude::Limits, crate::claude::Unavailable>),
    SelectAgent(crate::agents::Provider),
    /// Cursor entrou (`true`) ou saiu da barra desse dia na tendência de uso.
    TrendHover(chrono::NaiveDate, bool),
    PetMascot,
    MascotTick,
}

impl Ilha {
    fn new() -> (Self, Task<Message>) {
        let (id, task) = window::open(window::Settings {
            size: SURFACE,
            visible: false,
            decorations: false,
            transparent: true,
            resizable: false,
            exit_on_close_request: false,
            resize_border: 0,
            level: window::Level::AlwaysOnTop,
            platform_specific: window::settings::PlatformSpecific {
                skip_taskbar: true,
                drag_and_drop: true,
                corner_preference: window::settings::platform::CornerPreference::DoNotRound,
                ..Default::default()
            },
            ..Default::default()
        });
        (
            Self {
                id,
                settings: Default::default(),
                covered: false,
                native: None,
                anim: IslandAnim::new(CLOSED),
                open: false,
                hovered: false,
                lifted: 0.0,
                fullscreen: false,
                blocked: false,
                restoring: false,
                hover_leaving: false,
                warm_up: true,
                leaving: None,
                reveal: 0.0,
                bubble: crate::anim::Spring::new(0.0),
                bubble_kind: None,
                on_bubble: false,
                bubble_hover: 0.0,
                bubble_travel: false,
                travel_edge: false,
                travel_open: false,
                reduced_motion: !crate::native::animations_enabled(),
                art_morph: None,
                pill_shown: None,
                pill_fade: 1.0,
                last_frame: None,
                frame_period: 1.0 / 60.0,
                page: Page::Home,
                calendar: crate::calendar_panel::State::new(Local::now().date_naive()),
                tray: crate::tray::State::default(),
                keep_open: false,
                unfocused_at: None,
                drag_out_end: None,
                todo: crate::todo::State::default(),
                mixer: None,
                mixer_drag: None,
                mixer_scroll: 0.0,
                outputs_height: 0.0,
                outputs_scroll: 0.0,
                mixer_icons: Default::default(),
                timer: None,
                notice: None,
                notices: Default::default(),
                agent_notice: None,
                media: None,
                media_linger: media::Linger::default(),
                media_selection: media::Selection::default(),
                pinned: None,
                seek_drag: None,
                seek_sent: None,
                wave_start: Instant::now(),
                agents: Default::default(),
            },
            task.then(|id| window::run_with_handle(id, NativeWindow::new).map(Message::Ready)),
        )
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        if let Message::Window(id, message) = message {
            return if id == self.id {
                self.update(*message)
            } else if self.settings.window == Some(id) {
                self.settings_event(id, *message)
            } else {
                Task::none()
            };
        }
        // Qualquer outra ação na ilha desfaz o "confirmar limpeza" pendente.
        if matches!(
            message,
            Message::TodoDraft(_)
                | Message::TodoAdd
                | Message::TodoToggle(_)
                | Message::TodoRemove(_)
                | Message::TodoClearDone
                | Message::Page(_)
                | Message::Close
                | Message::Escape
        ) {
            self.todo.confirm_clear = false;
        }
        let task = if matches!(
            message,
            Message::Page(Page::Agents) | Message::OpenAt(Page::Agents)
        ) {
            self.agents
                .refresh_limits(Some(crate::agents_panel::LIMITS_PAGE))
        } else {
            Task::none()
        };
        let result = match message {
            Message::Window(..) => Ok(()),
            Message::Settings(action) => return self.settings_action(action),
            Message::Displays => {
                if self.settings.window.is_some() {
                    self.settings.refresh();
                }
                self.apply_glass();
                return self.reposition();
            }
            Message::Ready(Ok(native)) => {
                self.settings.load();
                crate::ds::set_accent(self.settings.config.accent);
                crate::native::set_monitor(self.settings.config.monitor.clone());
                crate::native::set_floating(self.settings.config.floating);
                if let Err(err) = native.position() {
                    crate::native::show_error(&format!(
                        "Não foi possível posicionar a ilha: {err}"
                    ));
                    return iced::exit();
                }
                crate::native::refresh_cover();
                self.native = Some(native);
                self.apply_hide();
                self.apply_glass();
                self.calendar.load();
                self.tray.load();
                self.todo.load();
                // Tela cheia já avisada antes da janela existir: invisível ela
                // não tem quadros, então nasce escondida em vez de piscar.
                if self.fullscreen {
                    self.anim = IslandAnim::new(HIDDEN);
                }
                // Mostra a janela (criada invisível), salvo se escondida.
                self.layout()
            }
            Message::Ready(Err(err)) => Err(err),
            // Alt+F4 só fecha o painel: a ilha fechada pode estar com o foco
            // depois de outro app fechar, e encerrá-la ali era um acidente.
            Message::Quit if !crate::native::quit_requested() => self.set_open(false),
            Message::Quit => {
                crate::native::remove_tray_icon();
                return iced::exit();
            }
            Message::Media(update) => {
                let old_size = self.target_size();
                if let (Some(pinned), Some(old)) = (&self.pinned, &self.media)
                    && media::other_started(&old.players, &update.players, pinned)
                {
                    self.pinned = None;
                }
                self.media = Some(update);
                self.update_media_selection(Instant::now());
                let player = self.player().cloned();
                self.media_linger.update(player.as_ref(), Instant::now());
                if self.seek_drag.as_ref().is_some_and(|(id, track, _)| {
                    !self.player().is_some_and(|player| {
                        player.id == *id && player.track == *track && player.seek
                    })
                }) {
                    self.seek_drag = None;
                }
                // A leitura logo após o seek costuma vir com a posição antiga.
                let confirmed = self.player().is_none_or(|player| {
                    self.seek_position(player)
                        .is_none_or(|shown| player.position().abs_diff(shown) < SEEK_MATCH)
                });
                if confirmed {
                    self.seek_sent = None;
                }
                if old_size != self.target_size() {
                    self.anim.set_target(self.target_size(), Motion::SOFT);
                }
                Ok(())
            }
            Message::MediaCommand(action) => {
                if let Some(update) = &self.media
                    && let Some(player) = self.player()
                {
                    let result = update.controller.send(&player.id, &player.track, action);
                    if let Some(update) = &mut self.media {
                        update.error = result.err();
                    }
                }
                Ok(())
            }
            Message::NextPlayer => {
                if let Some(update) = &self.media {
                    let next = self
                        .player()
                        .and_then(|player| {
                            update
                                .players
                                .iter()
                                .position(|other| other.id == player.id)
                        })
                        .map_or(0, |index| (index + 1) % update.players.len());
                    self.pinned = update.players.get(next).map(|player| player.id.clone());
                    self.media_selection
                        .choose(update.players.get(next).cloned());
                    self.seek_drag = None;
                }
                Ok(())
            }
            Message::Seek(fraction) => {
                if fraction.is_finite()
                    && let Some(player) = self.player()
                    && player.seek
                {
                    self.seek_drag = Some((
                        player.id.clone(),
                        player.track.clone(),
                        fraction.clamp(0.0, 1.0),
                    ));
                }
                Ok(())
            }
            Message::SeekReleased => {
                if let Some((id, track, fraction)) = self.seek_drag.take()
                    && let Some(update) = &mut self.media
                {
                    let result = update.controller.send(&id, &track, Action::Seek(fraction));
                    update.error = result.as_ref().err().cloned();
                    // Mostra já a nova posição, sem voltar à antiga.
                    let length = self
                        .player()
                        .filter(|player| player.id == id && player.track == track)
                        .and_then(|player| player.length);
                    self.seek_sent = length.filter(|_| result.is_ok()).map(|length| {
                        (
                            id,
                            track,
                            length.mul_f64(f64::from(fraction)),
                            Instant::now(),
                        )
                    });
                }
                Ok(())
            }
            Message::WarmedUp => {
                self.warm_up = false;
                Ok(())
            }
            Message::MixerTick => {
                self.read_mixer();
                Ok(())
            }
            Message::MixerVolume(target, percent) => {
                if self.mixer_drag.as_ref() != Some(&(target.clone(), percent)) {
                    match &target {
                        MixerTarget::System => crate::audio::set_system(Some(percent), None),
                        MixerTarget::App(name) => crate::audio::set_app(name, Some(percent), None),
                    }
                    // Soltar antes da próxima leitura não volta ao valor antigo.
                    if let Some(Ok(mixer)) = &mut self.mixer {
                        match &target {
                            MixerTarget::System => mixer.percent = percent,
                            MixerTarget::App(name) => {
                                for app in mixer.apps.iter_mut().filter(|app| &app.name == name) {
                                    app.percent = percent;
                                }
                            }
                        }
                    }
                    self.mixer_drag = Some((target, percent));
                }
                Ok(())
            }
            Message::MixerScrolled(offset) => {
                self.mixer_scroll = offset;
                Ok(())
            }
            Message::OutputsResized(height) => {
                self.outputs_height = height;
                Ok(())
            }
            Message::OutputsScrolled(offset) => {
                self.outputs_scroll = offset;
                Ok(())
            }
            Message::MixerReleased => {
                self.mixer_drag = None;
                Ok(())
            }
            Message::MixerOutput(id) => {
                crate::audio::set_output(&id);
                self.read_mixer();
                Ok(())
            }
            Message::MixerMute(target) => {
                if let Some(Ok(mixer)) = &mut self.mixer {
                    match &target {
                        MixerTarget::System => {
                            mixer.muted = !mixer.muted;
                            crate::audio::set_system(None, Some(mixer.muted));
                        }
                        MixerTarget::App(name) => {
                            if let Some(app) = mixer.apps.iter_mut().find(|app| &app.name == name) {
                                app.muted = !app.muted;
                                crate::audio::set_app(name, None, Some(app.muted));
                            }
                        }
                    }
                }
                Ok(())
            }
            Message::MediaTick => {
                if self.media_selection.pending() {
                    self.update_media_selection(Instant::now());
                }
                if self.media_linger.expire(Instant::now()) {
                    self.anim.set_target(self.target_size(), Motion::SOFT);
                }
                // Sem confirmação (seek recusado, pausado): volta à posição real.
                if self
                    .seek_sent
                    .as_ref()
                    .is_some_and(|(.., at)| at.elapsed() >= SEEK_CONFIRM)
                {
                    self.seek_sent = None;
                }
                Ok(())
            }
            // Tela cheia recolhe e esconde a ilha.
            Message::Fullscreen(on) => {
                // Saindo, a volta espera `RESTORE_DELAY` (ver `Restore`).
                self.restoring = !on && self.fullscreen;
                if !on || self.fullscreen {
                    return Task::none();
                }
                self.fullscreen = true;
                self.hovered = false;
                let closed = self.set_open(false);
                self.anim.set_target(self.target_size(), Motion::SOFT);
                closed
            }
            // O app que sai da tela cheia ainda cobre o topo por alguns
            // quadros (antes de a barra voltar); voltando já, a ilha meio
            // transparente aparecia sobre ele, com borda clara num vídeo ou
            // página branca.
            Message::Restore => {
                if !self.restoring {
                    return Task::none();
                }
                self.restoring = false;
                self.fullscreen = false;
                self.anim.set_target(self.target_size(), Motion::SOFT);
                // Mostra já: escondida, a janela não teria quadros.
                self.layout()
            }
            Message::Blocked(on) => {
                self.covered = on;
                self.apply_hide();
                Ok(())
            }
            Message::Toggle if self.fullscreen => Ok(()),
            // A bolinha ainda encolhendo ao esconder para a tela cheia.
            Message::OpenAt(_) if self.fullscreen => Ok(()),
            Message::Page(page) => {
                self.art_morph = None;
                if page == Page::Tray {
                    self.tray.prune();
                }
                if matches!(page, Page::Mixer | Page::Media) {
                    self.read_mixer();
                }
                self.tray.auto_opened = false;
                self.tray.close_pending = false;
                if self.page != page {
                    self.leaving = Some(self.page);
                    self.page = page;
                    if page == Page::Calendar {
                        self.calendar.month =
                            crate::calendar::month_start(Local::now().date_naive(), 0);
                    }
                    self.anim.set_target(self.target_size(), Motion::SOFT);
                    self.anim.restart_fade();
                }
                Ok(())
            }
            // Eco do nosso próprio arrasto: a ilha também é alvo de arquivos e
            // recebe esses avisos só depois que o arrasto termina; tratados, ela
            // reabria vazia ou guardava de novo o item solto sobre ela.
            Message::TrayEnter | Message::TrayLeave | Message::TrayDrop(_)
                if self
                    .drag_out_end
                    .is_some_and(|end| end.elapsed() < OWN_DRAG_ECHO) =>
            {
                Ok(())
            }
            Message::TrayEnter => {
                if !self.fullscreen {
                    self.tray.enter();
                    self.tray.prune();
                    let was_open = self.open;
                    if !self.open {
                        self.tray.auto_opened = true;
                        self.open = true;
                        self.notice = None;
                    }
                    if self.page != Page::Tray {
                        // Abrindo agora, não há página antiga na tela para esmaecer.
                        self.leaving = was_open.then_some(self.page);
                        self.page = Page::Tray;
                        self.anim.restart_fade();
                    }
                    self.anim.set_target(self.target_size(), Motion::SNAPPY);
                }
                Ok(())
            }
            Message::TrayLeave => {
                self.tray.leave();
                Ok(())
            }
            Message::TrayLeaveExpired => {
                if self.tray.close_pending && !self.tray.hovered {
                    self.set_open(false)
                } else {
                    Ok(())
                }
            }
            Message::TrayDrop(paths) => {
                self.tray.hovered = false;
                self.tray.close_pending = false;
                self.tray.add(paths);
                self.anim.set_target(self.target_size(), Motion::SOFT);
                Ok(())
            }
            Message::TrayRemove(path) => {
                self.tray.remove(&path);
                Ok(())
            }
            Message::TodoDraft(text) => {
                self.todo.draft = text;
                Ok(())
            }
            Message::TodoAdd => {
                self.todo.add();
                Ok(())
            }
            Message::TodoToggle(index) => {
                self.todo.toggle(index);
                Ok(())
            }
            Message::TodoRemove(index) => {
                self.todo.remove(index);
                Ok(())
            }
            Message::TodoClearDone => {
                self.todo.clear_done();
                Ok(())
            }
            Message::TodoClearAll => {
                if self.todo.confirm_clear {
                    self.todo.clear_all();
                } else {
                    self.todo.confirm_clear = true;
                }
                Ok(())
            }
            Message::TodoScrolled(offset) => {
                self.todo.scroll = offset;
                Ok(())
            }
            Message::TrayScrolled(offset) => {
                self.tray.scroll = offset;
                Ok(())
            }
            Message::TrayWheel(dx) => {
                return cosmic::iced::widget::scrollable::scroll_by(
                    crate::view::tray_scroll_id(),
                    cosmic::iced::widget::scrollable::AbsoluteOffset { x: dx, y: 0.0 },
                );
            }
            Message::TrayClear => {
                self.tray.clear();
                Ok(())
            }
            Message::TrayDrag(path) => {
                // Um marcado apagado por fora recusaria o arrasto de todos.
                self.tray.prune();
                if self.tray.files.items.contains(&path)
                    && let Some(native) = &self.native
                {
                    let paths = self.tray.drag_set(&path);
                    let result = native.drag_files(&paths);
                    self.drag_out_end = Some(Instant::now());
                    match result {
                        Ok(true) => {
                            self.tray.remove_all(&paths);
                            self.tray.selected.clear();
                            // Bandeja vazia: acabou. Sobrou item: fica aberta para
                            // o próximo, mesmo sem o foco, que a pasta tomou.
                            if self.tray.files.items.is_empty() {
                                return self.update(Message::Close);
                            }
                            self.keep_open = true;
                            crate::native::watch_outside_clicks(true);
                        }
                        Ok(false) => {}
                        Err(error) => self.tray.error = Some(error),
                    }
                }
                Ok(())
            }
            Message::CalendarMonth(delta) => {
                self.calendar.shift(delta);
                self.retarget_calendar();
                Ok(())
            }
            Message::CalendarToday => {
                self.calendar.today(Local::now().date_naive());
                self.retarget_calendar();
                Ok(())
            }
            Message::CalendarPick(day) => {
                self.calendar.picked = day;
                self.calendar.bad_time = false;
                Ok(())
            }
            Message::CalendarTitle(title) => {
                self.calendar.draft_title = title;
                Ok(())
            }
            Message::CalendarScrolled(offset) => {
                self.calendar.scroll = offset;
                Ok(())
            }
            Message::CalendarLead => {
                self.calendar.cycle_lead();
                Ok(())
            }
            Message::CalendarCompose(on) => {
                self.calendar.composing = on;
                self.calendar.bad_time = false;
                if !on {
                    self.calendar.cancel();
                }
                if on {
                    return cosmic::widget::text_input::focus(crate::calendar_panel::title_id());
                }
                Ok(())
            }
            // Esc fecha primeiro o formulário do calendário; depois, a ilha.
            Message::Escape if self.page == Page::Calendar && self.calendar.composing => {
                return self.update(Message::CalendarCompose(false));
            }
            Message::Escape => return self.update(Message::Close),
            Message::CalendarTimeToggle => {
                self.calendar.toggle_time(Local::now().time());
                Ok(())
            }
            Message::CalendarHour(value) => {
                self.calendar.edit_time(true, value);
                Ok(())
            }
            Message::CalendarMinute(value) => {
                self.calendar.edit_time(false, value);
                Ok(())
            }
            Message::CalendarAdd => {
                self.calendar.add();
                Ok(())
            }
            Message::CalendarRemove(entry) => {
                self.calendar.remove(&entry);
                Ok(())
            }
            Message::Start(kind, duration) => {
                self.timer = Some(Timer::start(kind, duration, SystemTime::now()));
                Ok(())
            }
            Message::Pause => {
                if let Some(timer) = &mut self.timer {
                    timer.toggle(SystemTime::now());
                }
                Ok(())
            }
            Message::Cancel => {
                self.timer = None;
                if !self.open {
                    self.anim.set_target(self.target_size(), Motion::SOFT);
                }
                Ok(())
            }
            // Ao acabar: som, aviso na ilha fechada e, no
            // pomodoro, a pausa emendada; o timer simples se encerra.
            Message::Tick => {
                let now = SystemTime::now();
                if let Some(timer) = self.timer.filter(|timer| timer.done(now)) {
                    self.timer = timer.next(now);
                    crate::native::alert();
                    // Aberta, a página já mostra; o aviso só fecharia ela.
                    if !self.open {
                        // O timer passa na frente; o aviso que estava volta para a fila.
                        match self.notice.take() {
                            Some(Notice::Agenda(alert)) => self.notices.push_front(alert),
                            Some(Notice::Agent(notice)) => {
                                self.agent_notice.get_or_insert(notice);
                            }
                            _ => {}
                        }
                        self.notice = Some(Notice::Timer(match timer.kind {
                            Kind::Plain => "Tempo esgotado",
                            Kind::Focus => "Hora da pausa",
                            Kind::Break => "Pausa acabou",
                        }));
                        self.anim.set_target(self.target_size(), Motion::SOFT);
                    }
                }
                let alerts = self.calendar.reminders(Local::now().naive_local());
                if alerts
                    .iter()
                    .any(|alert| matches!(alert, crate::calendar_panel::Alert::Now(_)))
                {
                    crate::native::alert();
                }
                // Nenhum se perde: vão para a fila e aparecem um de cada vez.
                self.notices.extend(alerts);
                self.show_next_notice();
                Ok(())
            }
            // Com o mouse em cima o aviso fica: sai no tique seguinte ao tirar.
            Message::NoticeExpired if self.hovered => Ok(()),
            Message::NoticeExpired => {
                self.notice = None;
                self.show_next_notice();
                if !self.open {
                    let motion = if self.tucked() {
                        TUCK_MOTION
                    } else {
                        Motion::SOFT
                    };
                    self.anim.set_target(self.target_size(), motion);
                }
                Ok(())
            }
            Message::Focus(backwards) if self.open => {
                return if backwards {
                    iced::widget::operation::focus_previous()
                } else {
                    iced::widget::operation::focus_next()
                };
            }
            Message::Focus(_) => Ok(()),
            Message::Toggle => self.set_open(!self.open),
            Message::OpenAt(page) => self.set_open(true).map(|()| {
                if self.page != page {
                    self.page = page;
                    if page == Page::Media {
                        self.read_mixer();
                    }
                    self.anim.set_target(self.target_size(), Motion::SNAPPY);
                }
                self.start_art_morph();
            }),
            Message::Unfocused if self.keep_open => Ok(()),
            Message::Unfocused => {
                // Só aberta: fechada, ela também pode ter o foco (outro app
                // fechou), e o clique no ícone logo depois seria ignorado.
                if self.open {
                    self.unfocused_at = Some(Instant::now());
                }
                return self.update(Message::Close);
            }
            Message::TrayIcon if self.fullscreen || self.open => Ok(()),
            // O clique veio logo depois de a ilha perder o foco para a barra:
            // ela estava aberta e o usuário quis fechar.
            Message::TrayIcon
                if self
                    .unfocused_at
                    .is_some_and(|at| at.elapsed() < Duration::from_millis(500)) =>
            {
                Ok(())
            }
            Message::TrayIcon => self.set_open(true),
            Message::OutsideClick if self.keep_open => return self.update(Message::Close),
            Message::OutsideClick => Ok(()),
            Message::TraySelect(path) => {
                self.tray.toggle(&path);
                Ok(())
            }
            Message::TrayLasso(from, to) => {
                // Exibidos do mais recente para o mais antigo (ver `tray_page`).
                let count = self.tray.files.items.len();
                self.tray.selected = crate::view::lasso_hits(count, self.tray.scroll, from, to)
                    .into_iter()
                    .map(|shown| self.tray.files.items[count - 1 - shown].clone())
                    .collect();
                Ok(())
            }
            Message::Close if self.tray.hovered => Ok(()),
            Message::Close => self.set_open(false),
            Message::Frame => {
                if let Some(native) = &self.native {
                    native.wait_for_compositor();
                }
                // Instante depois da espera: o quadro é calculado para a
                // composição em que vai aparecer.
                self.step(Instant::now());
                self.layout()
            }
            Message::Layout => {
                let before = self.target_size();
                if let Some(native) = &self.native
                    && let Err(err) = native.position()
                {
                    crate::native::show_error(&format!(
                        "Não foi possível posicionar a ilha: {err}"
                    ));
                    return iced::exit();
                }
                // Outra barra de tarefas (ou monitor) pode pedir outro tamanho.
                if !self.open && self.target_size() != before {
                    self.anim.set_target(self.target_size(), TUCK_MOTION);
                }
                self.layout()
            }
            // Já na fila quando os agents foram desligados.
            Message::Claude(_) | Message::Codex(_) if !self.settings.config.agents => Ok(()),
            Message::Claude(stats) => {
                let notice = self.agents.set_claude(stats);
                self.agent_changed(notice);
                return self.agents.refresh_limits(None);
            }
            Message::Codex(update) => {
                let notice = self.agents.set_codex(update);
                self.agent_changed(notice);
                Ok(())
            }
            Message::LimitsFetched(limits) => {
                self.agents.limits_fetched(limits);
                // Esgotado, o mascote dormindo passa a ocupar a ilha fechada.
                if !self.open {
                    self.anim.set_target(self.target_size(), Motion::SOFT);
                }
                Ok(())
            }
            Message::SelectAgent(provider) => {
                self.agents.select(provider);
                if provider == crate::agents::Provider::Claude {
                    return self
                        .agents
                        .refresh_limits(Some(crate::agents_panel::LIMITS_PAGE));
                }
                Ok(())
            }
            Message::TrendHover(day, entered) => {
                // Passando à barra vizinha, a entrada nela pode chegar antes
                // da saída da anterior: a saída só limpa o próprio dia.
                if entered {
                    self.agents.trend_hover = Some(day);
                } else if self.agents.trend_hover == Some(day) {
                    self.agents.trend_hover = None;
                }
                Ok(())
            }
            Message::PetMascot => {
                self.agents.pet();
                Ok(())
            }
            Message::MascotTick => {
                self.agents.tick();
                Ok(())
            }
            Message::Cursor(at) => {
                // Com a bolinha, a pílula não cresce para os lados (ver
                // `target_size`): a bolinha não sai de baixo do cursor.
                self.on_bubble = !self.open
                    && self.bubble_rect().is_some_and(|(x0, side)| {
                        // O mesmo raio da região da bolinha (`NativeWindow::layout`):
                        // a janela só tem pílula e bolinha, então fora deste raio
                        // o cursor está na pílula.
                        let r = side / 2.0 + BUBBLE_MARGIN;
                        let (dx, dy) = (
                            at.x - (x0 + side / 2.0),
                            // Flutuante, o vão acima da bolinha também é dela.
                            match at.y - self.top() - self.bubble_y(side) {
                                dy if self.settings.config.floating => dy.max(0.0),
                                dy => dy,
                            },
                        );
                        dx * dx + dy * dy <= r * r
                    });
                // Também decide o hover da entrada (ver `Hover`).
                if !self.open {
                    self.anim.set_target(self.target_size(), Motion::HOVER);
                }
                Ok(())
            }
            // Já esperando (`Leave`), segue para o recolher de verdade.
            Message::Hover(false)
                if self.blocked && !self.open && !self.fullscreen && !self.hover_leaving =>
            {
                self.hover_leaving = true;
                Ok(())
            }
            Message::Leave => {
                if !self.hover_leaving {
                    return Task::none();
                }
                return self.update(Message::Hover(false));
            }
            Message::Hover(on) => {
                self.hover_leaving = false;
                // Encolhendo para esconder, o cursor pode cruzar a ilha.
                self.hovered = on && !self.fullscreen;
                if !on {
                    self.on_bubble = false;
                }
                if !on && self.tray.auto_opened && !self.tray.hovered {
                    self.tray.close_pending = true;
                }
                if !self.open {
                    if on && let Some(native) = &mut self.native {
                        native.remember_focus();
                    }
                    // Entrando com a bolinha na tela, quem decide é o `Cursor`
                    // (na bolinha, a pílula não cresce); senão a pílula começava
                    // a crescer antes de saber onde o cursor está.
                    if !on || self.bubble_kind.is_none() {
                        let motion = if self.target_size() == self.line_size() {
                            TUCK_MOTION
                        } else {
                            Motion::HOVER
                        };
                        self.anim.set_target(self.target_size(), motion);
                    }
                }
                Ok(())
            }
        };
        if let Err(err) = result {
            crate::native::show_error(&format!(
                "Não foi possível configurar a janela da ilha: {err}"
            ));
            return iced::exit();
        }
        task
    }

    fn apply_hide(&mut self) {
        self.blocked = self.settings.config.hide.tucks(self.covered);
        if !self.open {
            self.anim.set_target(self.target_size(), TUCK_MOTION);
        }
    }

    /// Põe a ilha no monitor escolhido e reavalia o que está embaixo dela lá.
    fn reposition(&mut self) -> Task<Message> {
        let task = self.update(Message::Layout);
        crate::native::refresh_cover();
        task
    }

    fn apply_glass(&self) {
        let config = &self.settings.config;
        crate::glass::set(config.floating && config.glass && crate::native::transparency());
    }

    fn settings_action(&mut self, action: crate::settings::Action) -> Task<Message> {
        use crate::settings::Action;
        match action {
            Action::Open => return self.open_settings(),
            Action::Hide(hide) => {
                self.settings.config.hide = hide;
                self.apply_hide();
            }
            Action::Monitor(id) => {
                crate::native::set_monitor(id.clone());
                self.settings.config.monitor = id;
                self.settings.save();
                return self.reposition();
            }
            Action::Accent(accent) => {
                crate::ds::set_accent(accent);
                self.settings.config.accent = accent;
            }
            Action::Border(on) => {
                self.settings.config.border = on;
                self.settings.save();
                // No vidro, quem desenha a borda é a janela de trás.
                return self.reposition();
            }
            Action::Floating(on) => {
                self.settings.config.floating = on;
                crate::native::set_floating(on);
                self.apply_glass();
                if !self.open {
                    self.anim.set_target(self.target_size(), TUCK_MOTION);
                }
                self.settings.save();
                // Do mesmo tamanho nos dois estilos, a ilha não anima: a região
                // da janela precisa descer (ou subir) com ela agora.
                return self.reposition();
            }
            Action::Glass(on) => {
                self.settings.config.glass = on;
                self.apply_glass();
            }
            Action::Agents(on) => {
                self.settings.config.agents = on;
                if !on {
                    self.forget_agents();
                }
            }
            Action::Startup(on) => {
                let result = crate::startup::set(on);
                self.settings.startup = crate::startup::read();
                self.settings.error = result
                    .err()
                    .map(|err| format!("Não foi possível mudar o início com o Windows: {err}"));
                return Task::none();
            }
        }
        self.settings.save();
        Task::none()
    }

    /// Abre a janela de configurações ou traz a que já está aberta. A ilha
    /// aberta se fecha ao perder o foco para ela.
    fn open_settings(&mut self) -> Task<Message> {
        self.keep_open = false;
        crate::native::watch_outside_clicks(false);
        self.settings.refresh();
        if let Some(id) = self.settings.window {
            return Task::batch([window::minimize(id, false), window::gain_focus(id)]);
        }
        let (id, task) = window::open(crate::settings::window_settings());
        self.settings.window = Some(id);
        task.then(|id| window::run_with_handle(id, crate::native::dress_settings).discard())
    }

    fn settings_event(&mut self, id: window::Id, message: Message) -> Task<Message> {
        match message {
            Message::Quit | Message::Escape => {
                self.settings.window = None;
                window::close(id)
            }
            Message::Focus(true) => iced::widget::operation::focus_previous(),
            Message::Focus(false) => iced::widget::operation::focus_next(),
            Message::Layout => {
                crate::native::refresh_cover();
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// Agents desligados: nada deles fica na ilha.
    fn forget_agents(&mut self) {
        self.agents = Default::default();
        self.agent_notice = None;
        if matches!(self.notice, Some(Notice::Agent(_))) {
            self.notice = None;
            self.show_next_notice();
        }
        if self.leaving == Some(Page::Agents) {
            self.leaving = None;
        }
        if self.page == Page::Agents {
            self.page = Page::Home;
        }
        self.anim.set_target(self.target_size(), Motion::SOFT);
    }

    /// Relê o mixer e carrega o ícone dos apps novos.
    fn read_mixer(&mut self) {
        let mixer = crate::audio::snapshot();
        if let Ok(mixer) = &mixer {
            for path in mixer.apps.iter().filter_map(|app| app.path.as_ref()) {
                if !self.mixer_icons.contains_key(path) {
                    let icon = crate::media::exe_icon(path);
                    self.mixer_icons.insert(path.clone(), icon);
                }
            }
        }
        self.mixer = Some(mixer);
    }

    fn set_open(&mut self, open: bool) -> Result<(), String> {
        if self.open == open {
            return Ok(());
        }
        // Sem o movimento do mouse (aberta ou sem bolinha), não vale mais.
        self.on_bubble = false;
        self.agents.trend_hover = None;
        // Abrindo, a bolinha entra na ilha que cresce; fechando, sai dela.
        // No meio de uma troca com a pílula, ela segue pelo canto: trocar a
        // origem para a borda direita a fazia saltar uns 130 px.
        let swapping = self.bubble_travel && !self.travel_edge;
        self.reduced_motion = !crate::native::animations_enabled();
        if !swapping {
            self.bubble_travel = !self.reduced_motion;
            self.travel_edge = true;
            self.travel_open = true;
        }
        self.art_morph = None;
        if let Some(native) = &mut self.native {
            native.set_open(open)?;
        }
        self.open = open;
        if !open {
            self.tray.auto_opened = false;
            self.tray.selected.clear();
            self.keep_open = false;
            crate::native::watch_outside_clicks(false);
            self.tray.hovered = false;
            self.tray.close_pending = false;
        }
        // A escolha de um player pausado acaba ao fechar.
        if !open && !self.player().is_some_and(|player| player.playing) {
            self.pinned = None;
        }
        // A escolha manual só vale aberta: refaz já, sem esperar outro aviso do Windows.
        self.update_media_selection(Instant::now());
        // Abrir com um aviso de compromisso na tela leva ao dia dele.
        let agenda_notice = open && matches!(self.notice, Some(Notice::Agenda(_)));
        let agent_notice =
            open && (matches!(self.notice, Some(Notice::Agent(_))) || self.agent_notice.is_some());
        if open {
            // Aberta, a página do timer mostra o estado; o aviso sai.
            self.notice = None;
            self.agent_notice = None;
        } else {
            self.seek_drag = None;
            self.mixer_drag = None;
            let player = self.player().cloned();
            self.media_linger.update(player.as_ref(), Instant::now());
        }
        if open {
            self.leaving = None;
            // Ao abrir, some da bandeja o que foi apagado ou movido pelo Explorer.
            self.tray.prune();
            // Abre no que a ilha fechada mostrava.
            self.page = if agent_notice || self.compact_agents() {
                Page::Agents
            } else if self.timer.is_some() {
                Page::Timer
            } else if self.pill_media() {
                Page::Media
            } else if !self.tray.files.items.is_empty()
                && self.timer.is_none()
                && self.compact_media().is_none()
            {
                Page::Tray
            } else {
                Page::Home
            };
            if agenda_notice {
                self.page = Page::Calendar;
                self.calendar.today(Local::now().date_naive());
            }
            // O volume do app na aba Música vem do mixer.
            if self.page == Page::Media {
                self.read_mixer();
            }
        }
        self.start_art_morph();
        // Fechou: avisos que chegaram com ela aberta aparecem agora.
        self.show_next_notice();
        self.anim.set_target(self.target_size(), Motion::SNAPPY);
        Ok(())
    }

    /// Tamanho para onde a ilha anima; fechada, maior com o mouse em cima.
    fn target_size(&self) -> (f32, f32) {
        if self.fullscreen {
            return if self.settings.config.floating {
                (self.line_size().0, 0.0)
            } else {
                HIDDEN
            };
        }
        // Recolhendo, a bolinha se funde antes; só então a pílula sobe.
        if self.tucked() && self.bubble_kind.is_none() {
            return self.line_size();
        }
        if self.open {
            return self.panel_size();
        }
        let (w, h) = self.closed_size();
        // Sobre um app maximizado, o mouse só traz a pílula de volta: inchar
        // cobriria ainda mais as abas e a barra de título.
        if self.blocked {
            return (w, h);
        }
        // Na bolinha, só ela cresce. Com a bolinha na tela, a pílula cresce só
        // para baixo: crescendo para os lados, empurraria a bolinha.
        if self.hovered && !(self.on_bubble && self.bubble_kind.is_some()) {
            let grow = if self.bubble_kind.is_some() {
                0.0
            } else {
                HOVER_GROW.0
            };
            (w + grow, h + HOVER_GROW.1)
        } else {
            (w, h)
        }
    }

    /// Tamanho da ilha recolhida.
    fn line_size(&self) -> (f32, f32) {
        if self.settings.config.floating {
            if crate::native::in_tall_taskbar() {
                FLOAT_LINE_TALL
            } else {
                FLOAT_LINE
            }
        } else {
            TUCKED
        }
    }

    /// Quanto a ilha fica abaixo do topo da tela.
    fn top(&self) -> f32 {
        if self.settings.config.floating {
            crate::native::float_top()
        } else {
            0.0
        }
    }

    fn bubble_y(&self, side: f32) -> f32 {
        crate::native::bubble_center(side, self.settings.config.floating)
    }

    /// Com o mouse em cima, a flutuante cresce do centro: metade para cima.
    /// Abrindo, volta ao topo dela logo no começo. Recolhendo, sobe (na barra de
    /// tarefas, fica no centro).
    fn lift(&self) -> f32 {
        let height = self.anim.exact_size().1;
        let up = HOVER_GROW.1 / 2.0;
        let closed = pill_height();
        let full = closed + HOVER_GROW.1;
        let rise_from = closed - FLOAT_RISE_AFTER;
        if !self.settings.config.floating {
            0.0
        } else if height < rise_from {
            let line = self.line_size().1;
            let shrunk = (rise_from - height) / (rise_from - line);
            let up = if crate::native::in_taskbar() {
                // Não há abas a liberar: encolhe para o centro da barra.
                (line - closed) / 2.0
            } else {
                self.top() - FLOAT_TUCKED_TOP
            };
            up * shrunk.min(1.0)
        } else if height <= full {
            self.lifted * ((height - closed) / 2.0).max(0.0)
        } else {
            self.lifted * up * (1.0 - crate::anim::smoothstep(full, LIFT_END, height))
        }
    }

    /// Fechada sobre um app maximizado, sem aviso nem mouse em cima: vira a
    /// linha fina, que não cobre as abas nem pega os cliques delas.
    fn tucked(&self) -> bool {
        self.blocked && !self.open && !self.hovered && !self.fullscreen && self.notice.is_none()
    }

    /// Voltando da ponta (mouse, aviso ou o app que deixou de atrapalhar) ou da
    /// tela cheia, a bolinha espera a pílula descer: nascendo antes, ficava
    /// pendurada embaixo dela. Só segura o nascimento, não uma bolinha à vista.
    fn rising(&self) -> bool {
        self.bubble_kind.is_none() && !self.open && self.anim.size().1 < pill_height() - 4.0
    }

    /// Traços da linha recolhida, com a opacidade de cada um: o da atividade
    /// que a pílula mostraria e, menor, o da que iria para a bolinha.
    fn tucked_marks(&self) -> [Marked; 2] {
        if !self.blocked || self.fullscreen || self.open {
            return [None, None];
        }
        let second = match self.bubble_for_now() {
            Some(Bubble::Agents) => self.agent_mark(),
            Some(Bubble::Media) => self.media_mark(),
            None => None,
        };
        let first = if let Some(timer) = self.timer {
            let mark = Mark {
                color: crate::view::timer_color(timer.kind),
                fraction: Some(timer.fraction_left(SystemTime::now()).clamp(0.0, 1.0)),
            };
            Some((mark, if timer.paused() { 0.5 } else { 1.0 }))
        } else {
            self.agent_mark().or_else(|| self.media_mark())
        };
        [first, second]
    }

    /// Traço do agente: pulsa enquanto o mascote anima.
    fn agent_mark(&self) -> Option<(Mark, f32)> {
        let (color, waiting, pulse) = self.agents.tucked_mark()?;
        let period = if waiting {
            MARK_PULSE_WAITING
        } else {
            MARK_PULSE
        };
        let wave = (self.agents.clock() / period * std::f32::consts::TAU).cos();
        let alpha = if pulse {
            0.35 + 0.65 * (0.5 - 0.5 * wave)
        } else {
            1.0
        };
        let mark = Mark {
            color,
            fraction: None,
        };
        Some((mark, alpha))
    }

    /// Traço da música, na cor da capa; pausada, nenhum.
    fn media_mark(&self) -> Option<(Mark, f32)> {
        let player = self.compact_media().filter(|player| player.playing)?;
        let color = player
            .art
            .as_ref()
            .map_or(crate::wave::DEFAULT_COLOR, |art| art.accent);
        let mark = Mark {
            color,
            fraction: None,
        };
        Some((mark, 1.0))
    }

    /// A pílula mostra os agents (só o timer passa na frente; a mídia vai
    /// para a bolinha).
    fn compact_agents(&self) -> bool {
        self.timer.is_none() && self.agents.compact_active()
    }

    /// O que a pílula mostra agora; o aviso passa na frente de tudo.
    fn pill_slot(&self) -> Option<Slot> {
        if self.notice.is_some() {
            Some(Slot::Notice)
        } else if self.timer.is_some() {
            Some(Slot::Timer)
        } else if self.compact_agents() {
            Some(Slot::Agents)
        } else if self.pill_media() {
            Some(Slot::Media)
        } else if !self.tray.files.items.is_empty() {
            Some(Slot::Tray)
        } else {
            None
        }
    }

    /// Opacidade do conteúdo da pílula, entrando depois de uma troca.
    fn pill_alpha(&self) -> f32 {
        // Trocando de lugar com a bolinha, segue o movimento dela: o conteúdo
        // aparece quando ela encosta, ou quando ela abre espaço saindo.
        if self.bubble_travel && !self.travel_edge {
            let s = crate::anim::smoothstep;
            return if self.bubble_kind.map(Slot::from) == self.pill_shown {
                1.0 - s(0.0, 0.3, self.bubble_progress())
            } else {
                s(0.15, 0.6, self.bubble_progress())
            };
        }
        crate::anim::smoothstep(0.4, 1.0, self.pill_fade)
    }

    /// A pílula mostra a mídia: sem timer nem agents.
    fn pill_media(&self) -> bool {
        self.timer.is_none() && !self.agents.compact_active() && self.compact_media().is_some()
    }

    /// Dados novos de um agente: mostra o aviso (se você não está olhando a
    /// sessão) e ajusta a largura da ilha fechada.
    fn agent_changed(&mut self, notice: Option<crate::agents_panel::Notice>) {
        // Aberta, a aba Agents já mostra o estado.
        if let Some(notice) = notice
            && !self.open
            && !self.fullscreen
            && !crate::native::foreground_exe()
                .is_some_and(|exe| crate::agents_panel::watching(&notice, &exe))
        {
            // Com outro aviso na tela, espera a vez (fica só o mais novo).
            self.agent_notice = Some(notice);
            self.show_next_notice();
        }
        if !self.open {
            self.anim.set_target(self.target_size(), Motion::SOFT);
        }
    }

    /// Mostra o próximo aviso da fila se a ilha está fechada e livre.
    fn show_next_notice(&mut self) {
        if self.open || self.notice.is_some() {
            return;
        }
        if let Some(alert) = self.notices.pop_front() {
            self.notice = Some(Notice::Agenda(alert));
        } else if let Some(notice) = self.agent_notice.take() {
            self.notice = Some(Notice::Agent(notice));
        } else {
            return;
        }
        self.anim.set_target(self.target_size(), Motion::SOFT);
    }

    /// Mês com outro número de semanas muda a altura do calendário.
    fn retarget_calendar(&mut self) {
        if self.open && self.page == Page::Calendar {
            self.anim.set_target(self.target_size(), Motion::SOFT);
        }
    }

    pub fn panel_size(&self) -> (f32, f32) {
        self.page_size(self.page)
    }

    /// Camada do painel no tamanho da página, centrada no topo.
    fn centered(
        content: cosmic::Element<'_, Message>,
        (w, h): (f32, f32),
    ) -> cosmic::Element<'_, Message> {
        container(container(content).width(w).height(h))
            .width(Length::Fill)
            .align_x(iced::Alignment::Center)
            .into()
    }

    /// Tamanho da página; o calendário acompanha as semanas do mês.
    pub fn page_size(&self, page: Page) -> (f32, f32) {
        match page {
            Page::Calendar => (
                PAGE_W,
                TABS + PAGE_TOP
                    + crate::calendar_panel::content_height(&self.calendar)
                    + PAGE_BOTTOM,
            ),
            Page::Todo => TODO,
            Page::Agents => (
                PAGE_W,
                TABS + PAGE_TOP + crate::agents_panel::HEIGHT + PAGE_BOTTOM,
            ),
            Page::Mixer => (
                PAGE_W,
                TABS + PAGE_TOP + crate::view::MIXER_HEIGHT + PAGE_BOTTOM,
            ),
            _ => OPEN,
        }
    }

    /// Fechada, sem o hover.
    fn closed_size(&self) -> (f32, f32) {
        if !self.idle() {
            (crate::ds::pill_width(), pill_height())
        } else if self.settings.config.floating {
            let width = if crate::ds::thin_pill() {
                FLOAT_EMPTY_THIN_W
            } else {
                FLOAT_EMPTY_W
            };
            (width, pill_height())
        } else {
            (CLOSED.0, pill_height())
        }
    }

    /// Nada a mostrar na ilha fechada.
    fn idle(&self) -> bool {
        self.timer.is_none()
            && self.notice.is_none()
            && self.compact_media().is_none()
            && self.tray.files.items.is_empty()
            && !self.agents.compact_active()
    }

    pub fn player(&self) -> Option<&Player> {
        self.media_selection.player()
    }

    fn update_media_selection(&mut self, now: Instant) {
        if let Some(update) = &self.media {
            self.media_selection.update(
                &update.players,
                if self.open {
                    self.pinned.as_deref()
                } else {
                    None
                },
                update.current.as_deref(),
                now,
            );
        }
    }

    /// Posição pedida no último seek enquanto o player não confirma.
    pub fn seek_position(&self, player: &Player) -> Option<Duration> {
        let (id, track, target, at) = self.seek_sent.as_ref()?;
        let elapsed = at.elapsed();
        if *id != player.id || *track != player.track || elapsed >= SEEK_CONFIRM {
            return None;
        }
        let position = if player.playing {
            *target + elapsed
        } else {
            *target
        };
        Some(
            player
                .length
                .map_or(position, |length| position.min(length)),
        )
    }

    pub fn compact_media(&self) -> Option<&Player> {
        self.media_linger.player()
    }

    fn running(&self) -> bool {
        self.anim.running()
            || self.reveal != if self.open { 1.0 } else { 0.0 }
            || !self.bubble.settled()
            || self.bubble.value != self.bubble_target() * BUBBLE_SPAN
            || self.pill_slot() != self.pill_shown
            || self.pill_fade < 1.0
            || self.bubble_hover != if self.on_bubble { 1.0 } else { 0.0 }
    }

    /// Para onde a bolinha anima. Trocando de conteúdo, ela some antes e volta
    /// com o novo (a troca no mesmo quadro era um salto).
    fn bubble_target(&self) -> f32 {
        let wanted = self.bubble_wanted();
        if wanted.is_some() && (self.bubble_kind.is_none() || self.bubble_kind == wanted) {
            1.0
        } else {
            0.0
        }
    }

    /// O que vai na bolinha: a segunda atividade, quando há duas.
    fn bubble_wanted(&self) -> Option<Bubble> {
        if self.open || self.fullscreen || self.tucked() || self.rising() {
            return None;
        }
        // Com um aviso na pílula, a bolinha fica como está: quando ele passa,
        // ela desliza para a pílula se o conteúdo dela for o próximo (ex.: o
        // agent terminou e a música volta). Sumindo junto, ela não voltava.
        if self.notice.is_some() {
            return self.bubble_kind.filter(|kind| match kind {
                Bubble::Media => self.compact_media().is_some(),
                Bubble::Agents => self.agents.compact_active(),
            });
        }
        self.bubble_for_now()
    }

    /// A segunda atividade agora, esteja a bolinha na tela ou não.
    fn bubble_for_now(&self) -> Option<Bubble> {
        bubble_for(
            self.timer.is_some(),
            self.agents.compact_active(),
            self.compact_media().is_some(),
        )
    }

    /// Abrindo na Música com a capa na bolinha ou na pílula, ela voa até a capa
    /// grande da página em vez de sumir num lugar e surgir no outro. Ícones de
    /// app (moldura própria na página) e "reduzir animações" ficam de fora.
    fn start_art_morph(&mut self) {
        self.art_morph = None;
        if !self.open || self.page != Page::Media || self.reduced_motion {
            return;
        }
        let Some(player) = self.player() else {
            return;
        };
        // Com outro player escolhido na página, a capa que voaria não é a da
        // ilha fechada (`compact_media`).
        let same = self
            .compact_media()
            .is_some_and(|shown| shown.id == player.id && shown.track == player.track);
        if !same || player.art.as_ref().is_none_or(|art| art.is_app_icon) {
            return;
        }
        self.art_morph = if self.bubble_kind == Some(Bubble::Media) {
            // Capa no centro da bolinha (`view::bubble_media`).
            self.bubble_rect().map(|(x0, side)| {
                (
                    x0 + side / 2.0,
                    self.bubble_y(side),
                    crate::view::bubble_art(),
                )
            })
        } else if self.pill_shown == Some(Slot::Media) && self.anim.size().1 >= pill_height() - 4.0
        {
            // O que a pílula mostrava (não um aviso por cima da música).
            // Capa na pílula: faixa da largura dela, centrada.
            let art = crate::view::pill_art();
            Some((
                (SURFACE.width - crate::ds::pill_width()) / 2.0
                    + crate::ds::pill_inset(art)
                    + art / 2.0,
                pill_height() / 2.0,
                art,
            ))
        } else {
            None
        };
    }

    /// A capa voando ocupa o lugar da capa grande da Música (que fica oculta).
    pub fn art_morphing(&self) -> bool {
        self.art_morph.is_some()
    }

    /// Onde a capa voando está agora (canto e lado, em frações de pixel), pelo
    /// quanto a ilha já abriu. Para no lugar: seguindo a passada da mola, ela
    /// crescia além da capa e voltava, tremendo com a página já parada.
    fn art_morph_rect(&self) -> Option<(f32, f32, f32)> {
        let (fx, fy, fs) = self.art_morph?;
        let (_, height) = self.anim.exact_size();
        let m = ((height - pill_height()) / (OPEN.1 - pill_height())).clamp(0.0, 1.0);
        // Capa da Música: dentro do cartão (PAD), 16 de recuo na página
        // centrada, abaixo das abas.
        let ts = crate::view::MEDIA_ART;
        let inset = f32::from(crate::ds::PAD);
        let (tx, ty) = (
            (SURFACE.width - PAGE_W) / 2.0 + 16.0 + inset + ts / 2.0,
            TABS + PAGE_TOP + inset + ts / 2.0,
        );
        let lerp = |from: f32, to: f32| from + (to - from) * m;
        Some((
            lerp(fx - fs / 2.0, tx - ts / 2.0),
            lerp(fy - fs / 2.0, ty - ts / 2.0),
            lerp(fs, ts),
        ))
    }

    /// Quanto a bolinha já andou de dentro da ilha até o lugar dela (0..~1,
    /// passando um pouco na mola).
    fn bubble_progress(&self) -> f32 {
        self.bubble.value / BUBBLE_SPAN
    }

    /// Posição (`x0`) e lado da bolinha agora, colada à direita da ilha, em
    /// frações de pixel como o contorno dela.
    fn bubble_rect(&self) -> Option<(f32, f32)> {
        let kind = self.bubble_kind?;
        let p = self.bubble_progress();
        // Sobre um app maximizado, nem a pílula nem a bolinha incham.
        let grow = if self.blocked {
            0.0
        } else {
            BUBBLE_GROW * crate::anim::smoothstep(0.0, 1.0, self.bubble_hover)
        };
        // Fica inteira quase todo o caminho e só some já dentro da ilha.
        let scale = if self.bubble_travel {
            crate::anim::smoothstep(0.0, 0.35, p)
        } else {
            // Parada ou sem viagem ("reduzir animações"): cresce no lugar.
            crate::anim::smoothstep(0.0, 1.0, p)
        };
        let side = (pill_height() + grow) * scale;
        if side < 1.0 {
            return None;
        }
        let (width, _) = self.anim.exact_size();
        // Abrindo/fechando, a borda passa um pouco do tamanho final e volta;
        // seguindo-a, a bolinha tremia 1 px para lá e para cá.
        let rest = if self.travel_open {
            self.closed_size().0
        } else {
            width
        };
        let home = SURFACE.width / 2.0 + rest / 2.0 + BUBBLE_GAP + pill_height() / 2.0;
        // Sai de onde o conteúdo fica na pílula (recuo + metade do ícone) ou,
        // pela borda, do mesmo recuo a partir da borda direita.
        let inset = match kind {
            Bubble::Media => {
                let art = crate::view::pill_art();
                crate::ds::pill_inset(art) + art / 2.0
            }
            Bubble::Agents => crate::agents_panel::pill_pet_inset() + 20.0,
        };
        // Abrindo/fechando, sai da borda da pílula fechada (fixa), não da borda
        // animada: seguindo-a, ia e vinha em zigue-zague.
        let spot = if self.travel_edge {
            SURFACE.width / 2.0 + rest / 2.0 - inset
        } else {
            SURFACE.width / 2.0 - width / 2.0 + inset
        };
        let center = if self.bubble_travel {
            spot + (home - spot) * p
        } else {
            home
        };
        Some((center - side / 2.0, side))
    }

    /// Ponte líquida da bolinha viajando até a borda direita da ilha.
    fn bubble_neck(&self, inset: f32) -> Option<iced::widget::canvas::Path> {
        if !self.bubble_travel {
            return None;
        }
        let (x0, side) = self.bubble_rect()?;
        let shape = self.shape();
        let edge = (SURFACE.width + shape.width) / 2.0;
        crate::native::bubble_neck(edge, x0, side, self.bubble_y(side), BUBBLE_GAP, inset)
    }

    fn step(&mut self, now: Instant) {
        let dt = crate::anim::frame_dt(self.last_frame, &mut self.frame_period, now);
        // Só o hover levanta: fechando sem o mouse, a altura também passa por
        // aqui, e o topo subiria e desceria.
        let height = self.anim.exact_size().1;
        if !self.open && self.target_size().1 > pill_height() {
            // O mouse chegando no meio do caminho levanta aos poucos.
            self.lifted = if height <= pill_height() {
                1.0
            } else {
                (self.lifted + dt / LIFT_SECS).min(1.0)
            };
        } else if height <= pill_height() || (self.open && height >= LIFT_END) {
            self.lifted = 0.0;
        }
        self.anim.step(now);
        // A ilha assentou: a capa da página assume.
        if self.open && !self.anim.running() {
            self.art_morph = None;
        }
        self.reveal = if self.open {
            (self.reveal + dt / REVEAL_IN_SECS).min(1.0)
        } else {
            (self.reveal - dt / REVEAL_OUT_SECS).max(0.0)
        };
        let slot = self.pill_slot();
        if slot != self.pill_shown {
            // Fechada, o conteúdo que troca de lugar com a pílula viaja em vez
            // de sumir num lugar e surgir no outro.
            // Nunca desliga uma viagem em curso: a bolinha saltaria.
            let wanted = self.bubble_wanted().map(Slot::from);
            let swap = !self.open
                && ((slot.is_some() && self.bubble_kind.map(Slot::from) == slot)
                    || (self.bubble_kind.is_none()
                        && wanted.is_some()
                        && wanted == self.pill_shown));
            if swap && !self.bubble_travel {
                // Fechada, a opção pode ter mudado desde a última abertura.
                self.reduced_motion = !crate::native::animations_enabled();
                self.bubble_travel = !self.reduced_motion;
                self.travel_edge = false;
                self.travel_open = false;
            }
            self.pill_shown = slot;
            self.pill_fade = if slot.is_some() { 0.0 } else { 1.0 };
        }
        self.pill_fade = (self.pill_fade + dt / PILL_SWAP_SECS).min(1.0);
        // Surgindo ou sumindo sem trocar de lugar, a bolinha nasce da borda
        // direita da pílula (ou volta para ela), como uma gota se dividindo.
        let target = self.bubble_target() * BUBBLE_SPAN;
        let resting = self.bubble.settled();
        if !self.bubble_travel && resting && self.bubble.value != target {
            // Fechada, a opção pode ter mudado desde a última abertura.
            self.reduced_motion = !crate::native::animations_enabled();
            self.bubble_travel = !self.reduced_motion;
            self.travel_edge = true;
        }
        // Sem "reduzir animações", a mola passa um pouco; com ele, assenta direto.
        let motion = if self.reduced_motion {
            Motion::SOFT
        } else {
            BUBBLE_MOTION
        };
        self.bubble.set_target(target, motion);
        self.bubble.step(dt);
        if target > 0.0 {
            self.bubble_kind = self.bubble_wanted();
        } else if self.bubble.settled() {
            self.bubble_kind = None;
            // Fundiu-se: agora a pílula recolhida sobe até a ponta.
            if self.tucked() {
                self.anim.set_target(self.line_size(), TUCK_MOTION);
            }
        }
        if self.bubble.settled() {
            self.bubble_travel = false;
            self.travel_open = false;
        }
        self.bubble_hover = if self.on_bubble {
            (self.bubble_hover + dt / BUBBLE_HOVER_SECS).min(1.0)
        } else {
            (self.bubble_hover - dt / BUBBLE_HOVER_SECS).max(0.0)
        };
        self.last_frame = self.running().then_some(now);
    }

    fn reveal_alpha(&self) -> f32 {
        crate::anim::smoothstep(0.0, 1.0, self.reveal)
    }

    /// O que a pílula mostra sai no começo da abertura e volta no fim do
    /// fechamento: junto com a página, ficava por cima das abas.
    fn pill_reveal(&self) -> f32 {
        1.0 - crate::anim::smoothstep(0.0, 0.4, self.reveal)
    }

    /// Em frações de pixel, para se mover sem saltos (ver `Island::repaint`).
    fn shape(&self) -> IslandShape {
        let (width, height) = self.anim.exact_size();
        let swell = self.swell();
        let width = width + SWELL.0 * swell;
        let height = height + SWELL.1 * swell;
        IslandShape {
            width,
            height,
            floating: self.settings.config.floating,
            // Solta, incha metade para cima.
            lift: self.lift()
                + if self.settings.config.floating {
                    SWELL.1 * swell / 2.0
                } else {
                    0.0
                },
        }
    }

    /// A pílula fechada incha enquanto a bolinha sai dela (ou volta), no
    /// ritmo da bolinha: cheia no meio do caminho, normal quando ela se solta.
    fn swell(&self) -> f32 {
        if !self.bubble_travel || self.travel_open || self.open {
            return 0.0;
        }
        (std::f32::consts::PI * self.bubble_progress().clamp(0.0, 1.0)).sin()
    }

    /// Sobre um app maximizado, o vão entre a pílula e a bolinha entra na
    /// região da janela (invisível): com o mouse parado nele, a ilha recolhia,
    /// a ponte passava debaixo do cursor e a bolinha grudava e desgrudava.
    fn gap_bridge(&self) -> Option<iced::widget::canvas::Path> {
        if !self.blocked || self.open || self.bubble_travel {
            return None;
        }
        let (x0, _) = self.bubble_rect()?;
        let (width, height) = self.anim.size();
        let edge = SURFACE.width / 2.0 + width / 2.0;
        (x0 > edge).then(|| {
            iced::widget::canvas::Path::rectangle(
                iced::Point::new(edge - 1.0, 0.0),
                iced::Size::new(x0 - edge + 2.0, height),
            )
        })
    }

    /// Recolhida, a linha fina fica inteira; escondendo para a tela cheia,
    /// esmaece junto com a altura.
    fn background_alpha(&self, height: f32) -> f32 {
        let full = if self.settings.config.floating {
            // Recolhida tem 10 px ou mais: a mola passando do lugar não a apaga.
            FLOAT_LINE.1 / 2.0
        } else if self.blocked && !self.fullscreen {
            TUCKED.1
        } else {
            FADE_HEIGHT
        };
        crate::anim::smoothstep(0.0, full, height)
    }

    fn layout(&mut self) -> Result<(), String> {
        let shape = self.shape();
        let bubble = self.bubble_rect();
        // 1 px mais grossa que o desenho: a mesma folga do resto da região.
        let neck = self.bubble_neck(-1.0).or_else(|| self.gap_bridge());
        let hide = self.fullscreen && shape.height < 1.0;
        let opacity = if hide {
            0.0
        } else {
            self.background_alpha(shape.height)
        };
        let top = self.top();
        if let Some(native) = &mut self.native {
            let scale = crate::native::scale();
            let body = crate::glass::Body {
                shape,
                bubble,
                joining: self.bubble_travel,
                top,
                border: self.settings.config.border,
                opacity,
            };
            crate::glass::layout(&body, scale);
            native.layout(shape, bubble, neck, hide)?;
        }
        Ok(())
    }

    fn subscription(&self) -> Subscription<Message> {
        let events = iced::event::listen_with(|event, _, id| {
            window_event(event).map(|message| Message::Window(id, Box::new(message)))
        });
        let mut subscriptions = vec![
            events,
            Subscription::run(crate::native::fullscreen_events).map(Message::Fullscreen),
            Subscription::run(crate::native::blocked_events).map(Message::Blocked),
            Subscription::run(crate::native::outside_clicks).map(|()| Message::OutsideClick),
            Subscription::run(crate::native::tray_events).map(|event| match event {
                crate::native::Tray::Click => Message::TrayIcon,
                crate::native::Tray::Settings => Message::Settings(crate::settings::Action::Open),
            }),
            Subscription::run(crate::native::display_changes).map(|()| Message::Displays),
            Subscription::run(media::watch).map(Message::Media),
        ];
        // Só depois das preferências lidas (em `Ready`): desligados, os logs
        // não são abertos nem uma vez.
        if self.native.is_some() && self.settings.config.agents {
            subscriptions.push(Subscription::run(crate::claude::watch).map(Message::Claude));
            subscriptions.push(Subscription::run(crate::codex::watch).map(Message::Codex));
        }
        // Só com a bolinha: cada movimento remonta a tela, e sem ela não há o
        // que separar.
        if !self.open && self.bubble_kind.is_some() {
            subscriptions.push(iced::event::listen_with(|event, _, id| match event {
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::Window(id, Box::new(Message::Cursor(position))))
                }
                _ => None,
            }));
        }
        // Recolhida, o pulso do traço do agente.
        let mark_pulse =
            self.tucked() && self.agents.tucked_mark().is_some_and(|(_, _, pulse)| pulse);
        let agents_shown = mark_pulse
            || if self.open {
                self.page == Page::Agents && self.agents.pose().is_some()
            } else {
                !self.fullscreen
                    && !self.tucked()
                    && (matches!(self.notice, Some(Notice::Agent(_)))
                        || (self.notice.is_none()
                            && (self.compact_agents() || self.bubble_kind == Some(Bubble::Agents))
                            && self.agents.compact_animating()))
            };
        if agents_shown {
            subscriptions
                .push(iced::time::every(crate::mascot::FRAME).map(|_| Message::MascotTick));
        }
        if self.hover_leaving {
            subscriptions.push(iced::time::every(TUCK_DELAY).map(|_| Message::Leave));
        }
        if self.restoring {
            subscriptions.push(iced::time::every(RESTORE_DELAY).map(|_| Message::Restore));
        }
        if self.warm_up {
            subscriptions.push(iced::time::every(WARM_UP).map(|_| Message::WarmedUp));
        }
        // O Windows não avisa a ilha sem callbacks COM: relê só com a aba à vista.
        if self.open && matches!(self.page, Page::Mixer | Page::Media) {
            subscriptions
                .push(iced::time::every(Duration::from_secs(1)).map(|_| Message::MixerTick));
        }
        if self.tray.close_pending {
            subscriptions
                .push(iced::time::every(TRAY_LEAVE_DELAY).map(|_| Message::TrayLeaveExpired));
        }
        if self.running() {
            subscriptions.push(window::frames().map(|_| Message::Frame));
        }
        if self.media_linger.pending() || self.media_selection.pending() || self.seek_sent.is_some()
        {
            subscriptions
                .push(iced::time::every(Duration::from_millis(100)).map(|_| Message::MediaTick));
        } else if !self.fullscreen && self.player().is_some_and(|player| player.playing) {
            // Rápido só com a onda à vista (mídia na pílula).
            let interval = if !self.open && !self.tucked() && self.pill_media() {
                Duration::from_millis(33)
            } else {
                Duration::from_secs(1)
            };
            subscriptions.push(iced::time::every(interval).map(|_| Message::MediaTick));
        }
        if let Some(notice) = &self.notice {
            subscriptions
                .push(iced::time::every(notice.duration()).map(|_| Message::NoticeExpired));
        }
        // Um tique por segundo, só enquanto corre (o fim se encerra no tique).
        if self.timer.is_some_and(|timer| !timer.paused()) {
            subscriptions.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick));
        } else if let Some(at) = self.calendar.next_alert(Local::now().naive_local()) {
            // Perto do próximo aviso, um tique por segundo; longe, um por minuto.
            let close = at - Local::now().naive_local() <= chrono::TimeDelta::seconds(61);
            let every = Duration::from_secs(if close { 1 } else { 60 });
            subscriptions.push(iced::time::every(every).map(|_| Message::Tick));
        } else if self.open {
            subscriptions.push(iced::time::every(Duration::from_secs(60)).map(|_| Message::Tick));
        }
        Subscription::batch(subscriptions)
    }

    fn view(&self, id: window::Id) -> cosmic::Element<'_, Message> {
        if self.settings.window == Some(id) {
            return crate::settings::view(&self.settings);
        }
        let (width, height) = self.anim.size();
        let line = self.line_size().1;
        let background = iced::widget::canvas(Island {
            line,
            shape: self.shape(),
            bubble: self.bubble_rect(),
            neck: self.bubble_neck(0.0),
            neck_inner: self.bubble_neck(BORDER_WIDTH),
            border: self.settings.config.border,
            top: self.top(),
            alpha: self.background_alpha(height),
            glass: self.settings.config.floating && crate::glass::active(),
            // Só na linha: somem enquanto ela cresce de volta à pílula.
            marks: {
                let fade = 1.0 - crate::anim::smoothstep(line, line + 4.0, height);
                self.tucked_marks()
                    .map(|m| m.map(|(mark, alpha)| (mark, alpha * fade)))
            },
        })
        .width(Length::Fill)
        .height(Length::Fill);
        let mut layers: Vec<cosmic::Element<'_, Message>> = Vec::new();
        // Conteúdo só aparece com a ilha quase do tamanho da página: antes, ele
        // surge parado e cortado pela borda, e o movimento parece travar.
        let coverage = |page: Page| {
            let (w, h) = self.page_size(page);
            crate::anim::smoothstep(0.85, 1.0, ((width + 8.0) / w).min((height + 8.0) / h))
        };
        let reveal = self.reveal_alpha();
        let pill = self.pill_reveal();
        // Fechada, a região da janela recorta o painel; 1/255 não aparece.
        // Abrindo, o painel é desenhado assim desde o clique: o renderer
        // esquece os textos e glifos sem uso, e refazê-los quando o conteúdo
        // surgia parava a ilha uns 15 ms no meio do movimento.
        let warm = |alpha: f32| {
            if (self.warm_up || self.open) && alpha == 0.0 {
                1.0 / 255.0
            } else {
                alpha
            }
        };
        // Troca de página: a antiga sai (fade_out) enquanto a
        // nova entra (fade_in); as abas ficam paradas.
        if let Some(old) = self.leaving {
            let alpha = reveal * self.anim.fade_out() * coverage(old);
            if alpha > 0.0 {
                layers.push(Self::centered(
                    crate::view::page(self, old, alpha),
                    self.page_size(old),
                ));
            }
        }
        let alpha = warm(reveal * coverage(self.page) * self.anim.fade_in());
        if alpha > 0.0 {
            layers.push(Self::centered(
                crate::view::page(self, self.page, alpha),
                self.panel_size(),
            ));
        }
        // Abas pela menor página: crescendo para o calendário, elas não somem.
        let tabs = warm(reveal * coverage(Page::Home));
        if tabs > 0.0 {
            layers.push(Self::centered(
                crate::view::tabs(self, tabs),
                self.panel_size(),
            ));
        }
        // Conteúdo da pílula conforme ela desce da linha. A flutuante também
        // cresce muito para os lados: ele espera a largura para não aparecer
        // cortado nas pontas redondas.
        let grown = crate::anim::smoothstep(line, pill_height(), height)
            * if self.settings.config.floating {
                crate::anim::smoothstep(0.85, 1.0, (width + 8.0) / self.closed_size().0)
            } else {
                1.0
            };
        // O aviso passa na frente do contador e do player.
        if let Some(notice) = self.notice.as_ref().filter(|_| pill > 0.0) {
            let opacity = pill * grown * self.pill_alpha();
            let content = match notice {
                Notice::Timer(text) => crate::view::timer_notice(text, opacity),
                Notice::Agenda(alert) => crate::view::agenda_notice(alert, opacity),
                Notice::Agent(notice) => {
                    crate::agents_panel::notice_view(&self.agents, notice, opacity)
                }
            };
            layers.push(
                container(content)
                    .width(Length::Fill)
                    .height(pill_height())
                    .align_x(iced::Alignment::Center)
                    .align_y(iced::Alignment::Center)
                    .into(),
            );
        } else if pill > 0.0 && self.timer.is_some() {
            layers.push(
                container(crate::view::countdown(
                    self,
                    pill * grown * self.pill_alpha(),
                ))
                .width(Length::Fill)
                // Altura atual: no hover (38 px) continua centrado.
                .height((self.anim.exact_size().1 - 2.0 * self.lift()).round())
                .align_x(iced::Alignment::Center)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }
        if pill > 0.0 && self.notice.is_none() && self.pill_media() {
            layers.push(
                container(crate::view::compact_player(
                    self,
                    pill * grown * self.pill_alpha(),
                ))
                .width(Length::Fill)
                // Faixa fixa da ilha fechada: no hover ela cresce para baixo e
                // o conteúdo não se mexe.
                .height(pill_height())
                .align_x(iced::Alignment::Center)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }
        if pill > 0.0 && self.notice.is_none() && self.compact_agents() {
            layers.push(
                container(crate::agents_panel::compact(
                    &self.agents,
                    pill * grown * self.pill_alpha(),
                ))
                .width(Length::Fill)
                .height(pill_height())
                .align_x(iced::Alignment::Center)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }
        if pill > 0.0
            && self.timer.is_none()
            && self.notice.is_none()
            && self.compact_media().is_none()
            && !self.agents.compact_active()
            && !self.tray.files.items.is_empty()
        {
            layers.push(
                container(crate::view::compact_tray(
                    self,
                    pill * grown * self.pill_alpha(),
                ))
                .width(Length::Fill)
                .height(pill_height())
                .align_x(iced::Alignment::Center)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }
        if let (Some(kind), Some((x0, side))) = (self.bubble_kind, self.bubble_rect()) {
            // Pelo canto, o conteúdo vai junto e some só ao chegar.
            let alpha = if self.bubble_travel && self.travel_open {
                // Aparece conforme fica para fora da ilha.
                let shape = self.shape();
                let edge = (SURFACE.width + shape.width) / 2.0;
                crate::anim::smoothstep(0.3, 1.0, (x0 + side - edge) / side)
            } else if self.travel_edge {
                // Saindo da borda da ilha: aparece conforme sai de dentro dela.
                crate::anim::smoothstep(0.4, 0.9, self.bubble_progress())
            } else {
                crate::anim::smoothstep(0.0, 0.3, self.bubble_progress())
            };
            let alpha = if self.art_morph.is_some() { 0.0 } else { alpha };
            let (content, page) = match kind {
                Bubble::Media => (crate::view::bubble_media(self, alpha), Page::Media),
                Bubble::Agents => (
                    crate::agents_panel::bubble(&self.agents, alpha),
                    Page::Agents,
                ),
            };
            // Em pixels inteiros, para não tremer. Crescendo no hover, fica do
            // mesmo tamanho; a sobra em volta é da superfície, que leva o
            // clique à mesma página.
            let inner = side.min(pill_height()).round();
            let content = container(content).center(inner);
            // Aberta, ela só está entrando na ilha: o clique é das abas embaixo.
            let content: cosmic::Element<'_, Message> = if self.open {
                content.into()
            } else {
                mouse_area(content)
                    .on_press(Message::OpenAt(page))
                    .interaction(mouse::Interaction::Pointer)
                    .into()
            };
            layers.push(
                container(content)
                    .padding(
                        iced::Padding::ZERO
                            .left((x0 + (side - inner) / 2.0).round())
                            .top((self.bubble_y(side) - inner / 2.0).round()),
                    )
                    .into(),
            );
        }
        if let Some((x0, y0, side)) = self.art_morph_rect() {
            layers.push(crate::view::morph_art(self, (x0, y0), side));
        }
        // Só o desenho desce: o vão de cima continua na área do mouse.
        // A pilha preenche a janela: por padrão ela toma o tamanho da primeira
        // camada, e na troca de aba a página antiga, mais baixa, espremia a nova.
        let layers = stack(layers).width(Length::Fill).height(Length::Fill);
        let content = container(layers)
            .padding(iced::Padding::ZERO.top(self.top()))
            .width(Length::Fill)
            .height(Length::Fill);
        let mut surface = vec![background.into(), content.into()];
        if self.open && self.settings.config.floating {
            // O vão acima do painel parece fora da ilha: o clique a fecha.
            let gap = iced::widget::Space::new()
                .width(Length::Fill)
                .height(self.top());
            surface.push(mouse_area(gap).on_press(Message::Close).into());
        }
        if self.open && reveal * coverage(self.page) == 0.0 {
            // Ainda invisível: o segundo clique de um duplo não troca de aba.
            surface.push(iced::widget::opaque(
                iced::widget::Space::new()
                    .width(Length::Fill)
                    .height(Length::Fill),
            ));
        }
        let surface = mouse_area(stack(surface));
        if self.open {
            surface.into()
        } else {
            surface
                // No vão acima da bolinha, o clique é dela.
                .on_press(match self.bubble_kind.filter(|_| self.on_bubble) {
                    Some(Bubble::Media) => Message::OpenAt(Page::Media),
                    Some(Bubble::Agents) => Message::OpenAt(Page::Agents),
                    None => Message::Toggle,
                })
                .interaction(mouse::Interaction::Pointer)
                .into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn opening_over_an_agenda_notice_shows_the_calendar() {
        let (mut ilha, _) = Ilha::new();
        ilha.notice = Some(Notice::Agenda(crate::calendar_panel::Alert::Now(
            "Dentista".into(),
        )));
        ilha.set_open(true).unwrap();
        assert_eq!(ilha.page, Page::Calendar);
        assert_eq!(ilha.calendar.picked, Local::now().date_naive());
        ilha.set_open(false).unwrap();
        ilha.set_open(true).unwrap();
        assert_ne!(ilha.page, Page::Calendar, "sem aviso, abre como sempre");
    }

    #[test]
    fn events_of_the_settings_window_do_not_reach_the_island() {
        let (mut ilha, _) = Ilha::new();
        let settings = window::Id::unique();
        ilha.settings.window = Some(settings);
        ilha.set_open(true).unwrap();
        let send = |ilha: &mut Ilha, id, message| {
            let _ = ilha.update(Message::Window(id, Box::new(message)));
        };
        send(&mut ilha, settings, Message::Unfocused);
        send(&mut ilha, settings, Message::Hover(true));
        send(&mut ilha, settings, Message::TrayEnter);
        assert!(ilha.open && !ilha.hovered && !ilha.tray.hovered);
        send(&mut ilha, settings, Message::Escape);
        assert!(ilha.open && ilha.settings.window.is_none());
        send(&mut ilha, settings, Message::Unfocused);
        assert!(ilha.open, "eco da janela já fechada");
        let id = ilha.id;
        send(&mut ilha, id, Message::Unfocused);
        assert!(!ilha.open);
    }

    #[test]
    fn the_hiding_choice_applies_at_once() {
        use crate::config::Hide;
        use crate::settings::Action;
        let (mut ilha, _) = Ilha::new();
        let mut size = |message| {
            let _ = ilha.update(message);
            ilha.target_size()
        };
        assert_eq!(size(Message::Blocked(true)), TUCKED);
        assert_eq!(size(Message::Settings(Action::Hide(Hide::Never))), CLOSED);
        assert_eq!(size(Message::Settings(Action::Hide(Hide::Covered))), TUCKED);
        assert_eq!(size(Message::Blocked(false)), CLOSED);
        assert_eq!(size(Message::Settings(Action::Hide(Hide::Always))), TUCKED);
        assert_eq!(size(Message::Hover(true)), CLOSED);
    }

    /// O topo sobe com o mouse e nem a base nem o conteúdo voltam no caminho;
    /// fechando o painel sem o mouse, o topo não se mexe.
    #[test]
    fn hovering_a_floating_island_grows_it_from_the_center() {
        use crate::settings::Action;
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Settings(Action::Floating(true)));
        let mut now = Instant::now();
        let mut run = |ilha: &mut Ilha| {
            (0..240)
                .map(|_| {
                    now += Duration::from_millis(16);
                    ilha.step(now);
                    let shape = ilha.shape();
                    (shape.lift, shape.height - shape.lift)
                })
                .collect::<Vec<_>>()
        };
        run(&mut ilha);
        let _ = ilha.update(Message::Hover(true));
        let grown = run(&mut ilha);
        assert_eq!(grown.last(), Some(&(2.0, 34.0)));
        assert!(
            grown.windows(2).all(|w| w[1].1 >= w[0].1 - 0.1),
            "{grown:?}"
        );
        let _ = ilha.update(Message::Hover(false));
        assert_eq!(run(&mut ilha).last(), Some(&(0.0, 32.0)));
        ilha.set_open(true).unwrap();
        run(&mut ilha);
        ilha.set_open(false).unwrap();
        assert!(run(&mut ilha).iter().all(|(lift, _)| *lift == 0.0));
        // Recolhendo, sobe até 2 px da beira, sem a base voltar no caminho.
        let _ = ilha.update(Message::Blocked(true));
        let tucked = run(&mut ilha);
        assert_eq!(tucked.last(), Some(&(4.0, FLOAT_LINE.1 - 4.0)));
        assert!(
            tucked.windows(2).all(|w| w[1].1 <= w[0].1 + 0.1),
            "{tucked:?}"
        );
    }

    /// Numa barra de tarefas fina, a pílula cresce e recolhe sem sair da tela.
    #[test]
    fn a_floating_island_fits_a_thin_taskbar() {
        use crate::settings::Action;
        let (mut ilha, _) = Ilha::new();
        crate::native::set_test_bar(32);
        let _ = ilha.update(Message::Settings(Action::Floating(true)));
        let mut now = Instant::now();
        let mut settle = |ilha: &mut Ilha| {
            for _ in 0..240 {
                now += Duration::from_millis(16);
                ilha.step(now);
                assert!(ilha.top() - ilha.shape().lift >= 0.9);
            }
            let shape = ilha.shape();
            let top = ilha.top() - shape.lift;
            (top, top + shape.height)
        };
        assert_eq!(settle(&mut ilha), (3.0, 29.0));
        let _ = ilha.update(Message::Hover(true));
        assert_eq!(settle(&mut ilha), (1.0, 31.0));
        let _ = ilha.update(Message::Hover(false));
        assert_eq!(settle(&mut ilha), (3.0, 29.0));
        let _ = ilha.update(Message::Blocked(true));
        assert_eq!(settle(&mut ilha), (11.0, 21.0));
        assert_eq!(ilha.closed_size(), (124.0, 26.0));
        ilha.notice = Some(Notice::Timer("Foco concluído"));
        assert_eq!(ilha.closed_size(), (288.0, 26.0));
        ilha.notice = None;
        // Na barra padrão, a recolhida é maior e continua no centro.
        crate::native::set_test_bar(48);
        let _ = ilha.update(Message::Blocked(true));
        assert_eq!(settle(&mut ilha), (17.0, 31.0));
        assert_eq!(ilha.target_size(), FLOAT_LINE_TALL);
        // Presa ao topo, volta à altura de sempre.
        let _ = ilha.update(Message::Blocked(false));
        let _ = ilha.update(Message::Settings(Action::Floating(false)));
        assert_eq!(ilha.target_size(), CLOSED);
        // Numa barra ainda mais fina, para na base dela.
        crate::native::set_test_bar(30);
        assert_eq!(ilha.target_size(), (CLOSED.0, 30.0));
    }

    #[test]
    fn a_floating_island_shrinks_only_when_it_hides() {
        use crate::media::tests::{player, update};
        use crate::settings::Action;
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Settings(Action::Floating(true)));
        assert_eq!(ilha.target_size(), (150.0, 32.0));
        let _ = ilha.update(Message::Blocked(true));
        assert_eq!(ilha.target_size(), FLOAT_LINE);
        let _ = ilha.update(Message::Hover(true));
        assert_eq!(ilha.target_size(), (150.0, 32.0));
        let _ = ilha.update(Message::Hover(false));
        let _ = ilha.update(Message::Leave);
        let _ = ilha.update(Message::Blocked(false));
        assert_eq!(ilha.target_size(), (150.0, 32.0));
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        assert_eq!(ilha.target_size(), (320.0, 32.0));
        let _ = ilha.update(Message::Blocked(true));
        assert_eq!(ilha.target_size(), FLOAT_LINE);
        let _ = ilha.update(Message::Fullscreen(true));
        assert_eq!(ilha.target_size(), (FLOAT_LINE.0, 0.0));
        let _ = ilha.update(Message::Settings(Action::Floating(false)));
        assert_eq!(ilha.target_size(), HIDDEN);
    }

    /// O mouse chegando com o painel ainda fechando levanta a ilha sem salto, e
    /// a bolinha cresce no lugar, sem o centro nem o conteúdo andarem.
    #[test]
    fn a_floating_island_never_jumps() {
        use crate::media::tests::{player, update};
        use crate::settings::Action;
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Settings(Action::Floating(true)));
        let mut now = Instant::now();
        let mut step = |ilha: &mut Ilha| {
            now += Duration::from_millis(7);
            let before = ilha.shape().lift;
            ilha.step(now);
            assert!((ilha.shape().lift - before).abs() < 0.2);
        };
        ilha.set_open(true).unwrap();
        (0..300).for_each(|_| step(&mut ilha));
        ilha.set_open(false).unwrap();
        while ilha.anim.size().1 > 50.0 {
            step(&mut ilha);
        }
        let _ = ilha.update(Message::Hover(true));
        (0..300).for_each(|_| step(&mut ilha));
        assert_eq!(ilha.shape().lift, 2.0);
        let _ = ilha.update(Message::Hover(false));
        (0..300).for_each(|_| step(&mut ilha));
        assert_eq!(ilha.shape().lift, 0.0);

        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        ilha.timer = Some(Timer::start(
            Kind::Plain,
            Duration::from_secs(900),
            SystemTime::now(),
        ));
        (0..600).for_each(|_| step(&mut ilha));
        let (x0, side) = ilha.bubble_rect().unwrap();
        let center = x0 + side / 2.0;
        // No vão acima dela, junto da beira da tela, o mouse também é dela.
        let _ = ilha.update(Message::Cursor(iced::Point::new(center, 0.0)));
        assert!(ilha.on_bubble);
        for _ in 0..60 {
            step(&mut ilha);
            let (x0, side) = ilha.bubble_rect().unwrap();
            assert!((x0 + side / 2.0 - center).abs() < 0.001);
        }
        assert_eq!(ilha.bubble_rect().unwrap().1, pill_height() + BUBBLE_GROW);
        let _ = ilha.update(Message::Cursor(iced::Point::new(SURFACE.width / 2.0, 0.0)));
        assert!(!ilha.on_bubble);
    }

    /// Desenhada pelo renderer, a capa segue o lugar pedido: arredondando nele,
    /// oscilava 1 px a cada quadro.
    #[test]
    fn the_flying_cover_lands_where_it_should_in_every_frame() {
        use crate::media::tests::{player, update};
        use iced::advanced::{layout, renderer, widget::Tree};
        use renderer::Headless;
        let mut canvas = futures::executor::block_on(<cosmic::Renderer as Headless>::new(
            iced::Font::DEFAULT,
            iced::Pixels(14.0),
            Some("tiny-skia"),
        ))
        .expect("tiny-skia");
        let mut song = player("a", true);
        song.art = Some(media::Art {
            handle: iced::widget::image::Handle::from_rgba(
                224,
                224,
                [255, 0, 0, 255].repeat(224 * 224),
            ),
            accent: Color::WHITE,
            is_app_icon: false,
        });
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![song])));
        for step in 0..=30 {
            let height = CLOSED.1 + (OPEN.1 - CLOSED.1) * step as f32 / 30.0;
            ilha.anim = IslandAnim::new((PAGE_W, height));
            ilha.art_morph = Some((544.0, 16.0, 18.0));
            let (x0, y0, side) = ilha.art_morph_rect().unwrap();
            let mut view = crate::view::morph_art(&ilha, (x0, y0), side);
            let mut tree = Tree::new(&view);
            let limits = layout::Limits::new(Size::ZERO, SURFACE);
            let node = view.as_widget_mut().layout(&mut tree, &canvas, &limits);
            let bounds = iced::Rectangle::with_size(SURFACE);
            renderer::Renderer::reset(&mut canvas, bounds);
            view.as_widget().draw(
                &tree,
                &mut canvas,
                &cosmic::Theme::dark(),
                &renderer::Style {
                    icon_color: Color::WHITE,
                    text_color: Color::WHITE,
                    scale_factor: 1.0,
                },
                layout::Layout::new(&node),
                mouse::Cursor::Unavailable,
                &bounds,
            );
            let size = Size::new(SURFACE.width as u32, SURFACE.height as u32);
            let shot = canvas.screenshot(size, 1.0, Color::BLACK);
            let (mut sum, mut cx, mut cy) = (0.0f64, 0.0, 0.0);
            for (i, [red, ..]) in shot.as_chunks::<4>().0.iter().enumerate() {
                let red = f64::from(*red);
                sum += red;
                cx += red * (f64::from(i as u32 % size.width) + 0.5);
                cy += red * (f64::from(i as u32 / size.width) + 0.5);
            }
            let off = (
                cx / sum - f64::from(x0 + side / 2.0),
                cy / sum - f64::from(y0 + side / 2.0),
            );
            assert!(off.0.abs() < 0.1 && off.1.abs() < 0.1, "{step}: {off:?}");
        }
    }

    /// A página que sai, mais baixa, não espreme a que entra.
    #[test]
    fn the_incoming_page_has_its_full_height_from_the_first_frame() {
        use iced::advanced::{layout, renderer::Headless, widget::Tree};
        let renderer = futures::executor::block_on(<cosmic::Renderer as Headless>::new(
            iced::Font::DEFAULT,
            iced::Pixels(14.0),
            Some("tiny-skia"),
        ))
        .expect("tiny-skia");
        let (mut ilha, _) = Ilha::new();
        ilha.set_open(true).unwrap();
        let _ = ilha.update(Message::Page(Page::Timer));
        let start = Instant::now();
        (0..200).for_each(|i| ilha.step(start + Duration::from_millis(i * 16)));
        let _ = ilha.update(Message::Page(Page::Agents));
        assert_eq!(ilha.leaving, Some(Page::Timer));
        // Já quase do tamanho novo, com a antiga ainda sumindo.
        ilha.anim.h = crate::anim::Spring::new(ilha.page_size(Page::Agents).1);
        let mut view = ilha.view(ilha.id);
        let mut tree = Tree::new(&view);
        let node = view.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, SURFACE),
        );
        fn heights(node: &layout::Node, width: f32, found: &mut Vec<f32>) {
            if node.size().width == width {
                found.push(node.size().height);
            }
            node.children()
                .iter()
                .for_each(|child| heights(child, width, found));
        }
        let mut found = Vec::new();
        heights(&node, PAGE_W, &mut found);
        for page in [Page::Timer, Page::Agents] {
            assert!(
                found.contains(&ilha.page_size(page).1),
                "{page:?}: {found:?}"
            );
        }
    }

    /// Seis semanas é a página mais alta: descida, ainda cabe na janela.
    #[test]
    fn the_tallest_page_fits_the_window_when_floating() {
        let (mut ilha, _) = Ilha::new();
        ilha.calendar =
            crate::calendar_panel::State::new(NaiveDate::from_ymd_opt(2026, 8, 1).unwrap());
        for page in [Page::Calendar, Page::Agents, Page::Todo, Page::Mixer] {
            let height = ilha.page_size(page).1;
            assert!(
                height + crate::shape::FLOAT_TOP_MAX + 4.0 <= SURFACE.height,
                "{height}"
            );
        }
    }

    #[test]
    fn turning_agents_off_clears_them_and_ignores_late_updates() {
        use crate::settings::Action;
        let (mut ilha, _) = Ilha::new();
        ilha.agents.set_claude(Default::default());
        ilha.page = Page::Agents;
        assert!(ilha.agents.available());
        let _ = ilha.update(Message::Settings(Action::Agents(false)));
        assert!(!ilha.agents.available());
        assert_eq!(ilha.page, Page::Home);
        let _ = ilha.update(Message::Claude(Default::default()));
        assert!(!ilha.agents.available());
    }

    #[test]
    fn escape_closes_the_event_form_before_the_island() {
        let (mut ilha, _) = Ilha::new();
        ilha.set_open(true).unwrap();
        let _ = ilha.update(Message::Page(Page::Calendar));
        let _ = ilha.update(Message::CalendarCompose(true));
        let _ = ilha.update(Message::CalendarTitle("Rascunho".into()));
        let _ = ilha.update(Message::Escape);
        assert!(ilha.open && !ilha.calendar.composing);
        assert!(
            ilha.calendar.draft_title.is_empty(),
            "cancelar descarta o rascunho"
        );
        let _ = ilha.update(Message::Escape);
        assert!(!ilha.open);
    }

    #[test]
    fn page_switch_crossfades_from_the_old_page_only_while_open() {
        let (mut ilha, _) = Ilha::new();
        ilha.set_open(true).unwrap();
        let _ = ilha.update(Message::Page(Page::Timer));
        assert_eq!(ilha.leaving, Some(Page::Home));
        assert_eq!(ilha.anim.fade_out(), 1.0);
        ilha.set_open(false).unwrap();
        ilha.set_open(true).unwrap();
        assert_eq!(ilha.leaving, None, "abrir não esmaece página antiga");
        let _ = ilha.update(Message::Close);
        let _ = ilha.update(Message::TrayEnter);
        assert_eq!(ilha.page, Page::Tray);
        assert_eq!(ilha.leaving, None, "bandeja aberta pelo arrasto");
    }

    #[test]
    fn the_second_activity_goes_to_the_bubble() {
        use Bubble::{Agents, Media};
        // (timer, agents, mídia) -> bolinha
        for (timer, agents, media, bubble) in [
            (false, false, false, None),
            (true, false, false, None),
            (false, true, false, None),
            (false, false, true, None),
            (true, true, false, Some(Agents)),
            (true, false, true, Some(Media)),
            (false, true, true, Some(Media)),
            (true, true, true, Some(Agents)),
        ] {
            assert_eq!(
                bubble_for(timer, agents, media),
                bubble,
                "{timer} {agents} {media}"
            );
        }
    }

    #[test]
    fn bubble_travels_into_the_pill_when_its_content_takes_the_pill() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        // Ilha parada no tamanho fechado, como na tela.
        ilha.anim = crate::anim::IslandAnim::new(ilha.closed_size());
        // O timer acabou: a música, que estava na bolinha, volta para a pílula.
        ilha.pill_shown = Some(Slot::Timer);
        ilha.bubble_kind = Some(Bubble::Media);
        ilha.bubble = crate::anim::Spring::new(BUBBLE_SPAN);
        let start = Instant::now();
        ilha.step(start);
        assert_eq!(
            ilha.pill_alpha(),
            0.0,
            "a música só entra quando a bolinha encosta"
        );
        let home = ilha
            .bubble_rect()
            .map(|(x0, side)| x0 + side / 2.0)
            .unwrap();
        let (width, _) = ilha.anim.size();
        let spot = SURFACE.width / 2.0 - width / 2.0 + 26.0;
        let mut last = home;
        for frame in 1..40 {
            ilha.step(start + Duration::from_millis(frame * 16));
            assert!(ilha.bubble_travel || ilha.bubble_kind.is_none());
            match ilha.bubble_rect() {
                Some((x0, side)) => {
                    let center = x0 + side / 2.0;
                    // Toma impulso (recua um pouco) e então vai para a pílula.
                    assert!(
                        center <= home + 0.08 * (home - spot),
                        "recua pouco: {center} (de {home})"
                    );
                    last = center;
                }
                None => break,
            }
        }
        let (width, _) = ilha.anim.size();
        let spot = SURFACE.width / 2.0 - width / 2.0 + 26.0;
        assert!(
            last > spot - 1.0 && last < SURFACE.width / 2.0 + width / 2.0 - pill_height() / 2.0,
            "some dentro da pílula: {last} (canto {spot})"
        );
        for frame in 40..80 {
            ilha.step(start + Duration::from_millis(frame * 16));
        }
        assert_eq!(ilha.bubble_kind, None);
        assert!(!ilha.bubble_travel);
        assert_eq!(ilha.pill_alpha(), 1.0, "a capa entra na pílula");
    }

    #[test]
    fn a_leaving_bubble_melts_into_the_pill_edge_and_the_pill_swells() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        ilha.anim = crate::anim::IslandAnim::new(ilha.closed_size());
        // Sem segunda atividade, a bolinha sobra e sai sem trocar de lugar.
        ilha.pill_shown = ilha.pill_slot();
        ilha.bubble_kind = Some(Bubble::Media);
        ilha.bubble = crate::anim::Spring::new(BUBBLE_SPAN);
        let start = Instant::now();
        ilha.step(start);
        assert!(ilha.bubble_travel && ilha.travel_edge, "volta pela borda");
        let home = ilha
            .bubble_rect()
            .map(|(x0, side)| x0 + side / 2.0)
            .unwrap();
        let mut swelled = false;
        for frame in 1..120 {
            ilha.step(start + Duration::from_millis(frame * 16));
            swelled |= ilha.swell() > 0.5;
            if let Some((x0, side)) = ilha.bubble_rect() {
                assert!(x0 + side / 2.0 <= home + 3.0, "não se afasta");
            }
        }
        assert_eq!(ilha.bubble_kind, None);
        assert!(swelled, "a pílula reage");
        assert_eq!(ilha.swell(), 0.0, "e assenta");
    }

    #[test]
    fn turning_back_mid_way_or_a_pill_change_does_not_make_the_bubble_jump() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        ilha.anim = crate::anim::IslandAnim::new(ilha.closed_size());
        ilha.pill_shown = ilha.pill_slot();
        // Saindo pela borda, até a metade; agora ela não é mais pedida e volta.
        ilha.bubble_kind = Some(Bubble::Media);
        ilha.bubble = crate::anim::Spring::new(BUBBLE_SPAN / 2.0);
        ilha.bubble_travel = true;
        ilha.travel_edge = true;
        let center = |ilha: &Ilha| {
            ilha.bubble_rect()
                .map(|(x0, side)| x0 + side / 2.0)
                .unwrap()
        };
        let before = center(&ilha);
        let start = Instant::now();
        // Quadro sem tempo: só a virada, que não pode mover a bolinha (antes, ~14 px).
        ilha.last_frame = Some(start);
        ilha.step(start);
        assert!((center(&ilha) - before).abs() <= 1.0, "virou sem saltar");
        // O conteúdo da pílula muda sem troca de lugar: a viagem continua.
        ilha.bubble_kind = Some(Bubble::Agents);
        ilha.pill_shown = Some(Slot::Timer);
        ilha.step(start + Duration::from_millis(16));
        assert!(ilha.bubble_travel && ilha.travel_edge, "segue pela borda");
    }

    #[test]
    fn reduced_motion_grows_the_bubble_in_place() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        ilha.anim = crate::anim::IslandAnim::new(ilha.closed_size());
        crate::native::TEST_ANIMATIONS.set(false);
        ilha.pill_shown = ilha.pill_slot();
        ilha.bubble_kind = Some(Bubble::Media);
        ilha.bubble = crate::anim::Spring::new(BUBBLE_SPAN);
        let home = ilha
            .bubble_rect()
            .map(|(x0, side)| x0 + side / 2.0)
            .unwrap();
        let start = Instant::now();
        for frame in 0..120 {
            ilha.step(start + Duration::from_millis(frame * 16));
            assert!(!ilha.bubble_travel && ilha.bubble_neck(0.0).is_none());
            assert_eq!(ilha.swell(), 0.0, "sem pulso");
            if let Some((x0, side)) = ilha.bubble_rect() {
                assert!((x0 + side / 2.0 - home).abs() <= 1.0, "no lugar");
            }
        }
        assert_eq!(ilha.bubble_kind, None);
    }

    #[test]
    fn the_flying_art_goes_from_the_bubble_to_the_music_cover() {
        let (mut ilha, _) = Ilha::new();
        ilha.anim = crate::anim::IslandAnim::new(CLOSED);
        ilha.art_morph = Some((900.0, 16.0, 16.0));
        assert_eq!(ilha.art_morph_rect(), Some((892.0, 8.0, 16.0)));
        ilha.anim = crate::anim::IslandAnim::new(OPEN);
        let (x0, y0, side) = ilha.art_morph_rect().unwrap();
        assert_eq!(side, crate::view::MEDIA_ART);
        // Canto da capa da página: dentro do cartão, na página centrada.
        let inset = f32::from(crate::ds::PAD);
        assert_eq!(x0, (SURFACE.width - PAGE_W) / 2.0 + 16.0 + inset);
        assert_eq!(y0, TABS + PAGE_TOP + inset);
        // Abrindo pela mola: só cresce e anda para o lugar, sem passar e voltar.
        ilha.anim = crate::anim::IslandAnim::new(CLOSED);
        ilha.anim.set_target(OPEN, Motion::SNAPPY);
        let start = Instant::now();
        let mut last = ilha.art_morph_rect().unwrap();
        for frame in 1..120 {
            ilha.anim.step(start + Duration::from_millis(frame * 16));
            let now = ilha.art_morph_rect().unwrap();
            assert!(
                now.0 <= last.0 && now.1 >= last.1 && now.2 >= last.2,
                "{last:?} -> {now:?}"
            );
            assert!(now.2 <= crate::view::MEDIA_ART);
            last = now;
        }
    }

    #[test]
    fn closing_brings_the_bubble_back_without_shaking() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        ilha.open = true;
        ilha.reveal = 1.0;
        ilha.anim = crate::anim::IslandAnim::new(OPEN);
        ilha.bubble_kind = Some(Bubble::Media);
        let _ = ilha.set_open(false);
        // Um aviso segura a bolinha (a música sozinha iria para a pílula).
        ilha.notice = Some(Notice::Timer("Fim"));
        let start = Instant::now();
        let mut xs = Vec::new();
        for frame in 0..90 {
            ilha.step(start + Duration::from_millis(frame * 16));
            assert_eq!(ilha.swell(), 0.0, "fechar não incha a pílula");
            // O centro: a borda esquerda recua enquanto a bolinha cresce.
            xs.extend(ilha.bubble_rect().map(|(x0, side)| x0 + side / 2.0));
        }
        // Sai da pílula para a direita e assenta com no máximo uma volta da
        // mola (antes ia e vinha, tremendo).
        let turns = xs
            .windows(3)
            .filter(|w| (w[1] - w[0]) * (w[2] - w[1]) < 0.0)
            .count();
        assert!(turns <= 1, "{xs:?}");
        assert!(xs.last() > xs.first(), "sai para a direita: {xs:?}");
    }

    #[test]
    fn opening_mid_swap_keeps_the_bubble_where_it_is() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        ilha.anim = crate::anim::IslandAnim::new(ilha.closed_size());
        ilha.bubble_kind = Some(Bubble::Media);
        ilha.bubble = crate::anim::Spring::new(BUBBLE_SPAN / 2.0);
        ilha.bubble_travel = true;
        ilha.travel_edge = false;
        let before = ilha.bubble_rect();
        ilha.set_open(true).unwrap();
        assert!(!ilha.travel_edge, "segue pelo canto");
        assert_eq!(ilha.bubble_rect(), before, "sem salto");
    }

    #[test]
    fn a_swap_never_replaces_a_travel_in_progress() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        ilha.anim = crate::anim::IslandAnim::new(ilha.closed_size());
        // A capa nascendo pela borda quando a pílula passa a mostrar a mídia.
        ilha.bubble_kind = Some(Bubble::Media);
        ilha.bubble = crate::anim::Spring::new(BUBBLE_SPAN * 0.4);
        ilha.bubble_travel = true;
        ilha.travel_edge = true;
        ilha.pill_shown = None;
        let before = ilha.bubble_rect().unwrap().0;
        ilha.step(Instant::now());
        assert!(ilha.travel_edge, "continua pela borda");
        let after = ilha.bubble_rect().map_or(before, |(x0, _)| x0);
        assert!((after - before).abs() <= 4.0, "{before} -> {after}");
    }

    #[test]
    fn the_tucked_line_shows_what_the_pill_would() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        assert_eq!(
            ilha.tucked_marks(),
            [None, None],
            "fora da linha, sem traço"
        );
        let _ = ilha.update(Message::Blocked(true));
        let [first, second] = ilha.tucked_marks();
        let (mark, alpha) = first.expect("música tocando");
        assert_eq!((mark.fraction, alpha, second), (None, 1.0, None));
        ilha.timer = Some(crate::timer::Timer::start(
            crate::timer::Kind::Plain,
            Duration::from_secs(60),
            SystemTime::now(),
        ));
        let [first, second] = ilha.tucked_marks();
        let (mark, _) = first.expect("timer na frente");
        assert!(mark.fraction.is_some_and(|f| f > 0.9 && f <= 1.0));
        let (mark, _) = second.expect("a música vai para o traço menor");
        assert_eq!(mark.fraction, None);
    }

    #[test]
    fn a_maximized_app_tucks_the_island_until_the_mouse_or_a_notice() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        let _ = ilha.update(Message::Blocked(true));
        assert_eq!(ilha.target_size(), TUCKED);
        assert_eq!(ilha.bubble_wanted(), None, "a bolinha entra junto");
        let _ = ilha.update(Message::Hover(true));
        assert_eq!(ilha.target_size(), ilha.closed_size(), "volta sem inchar");
        // Saindo, espera um instante: voltando logo (o vão até a bolinha),
        // nem começa a recolher.
        let _ = ilha.update(Message::Hover(false));
        assert_eq!(ilha.target_size(), ilha.closed_size(), "ainda não recolhe");
        let _ = ilha.update(Message::Hover(true));
        let _ = ilha.update(Message::Leave);
        assert_eq!(ilha.target_size(), ilha.closed_size(), "voltou a tempo");
        let _ = ilha.update(Message::Hover(false));
        let _ = ilha.update(Message::Leave);
        assert_eq!(ilha.target_size(), TUCKED);
        ilha.notice = Some(Notice::Timer("Fim"));
        assert_eq!(ilha.target_size(), ilha.closed_size(), "o aviso aparece");
        ilha.notice = None;
        let _ = ilha.update(Message::Blocked(false));
        assert_eq!(ilha.target_size(), ilha.closed_size());
    }

    #[test]
    fn tucking_merges_the_bubble_first_and_rising_waits_for_the_pill() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        ilha.anim = crate::anim::IslandAnim::new(ilha.closed_size());
        ilha.pill_shown = ilha.pill_slot();
        ilha.bubble_kind = Some(Bubble::Media);
        ilha.bubble = crate::anim::Spring::new(BUBBLE_SPAN);
        let _ = ilha.update(Message::Blocked(true));
        assert_eq!(ilha.target_size(), ilha.closed_size(), "a pílula espera");
        let start = Instant::now();
        let mut frame = 0;
        while ilha.bubble_kind.is_some() {
            frame += 1;
            assert!(frame < 120, "a bolinha se funde");
            assert!(ilha.anim.size().1 >= CLOSED.1, "sem subir antes");
            ilha.step(start + Duration::from_millis(frame * 16));
        }
        for frame in frame + 1..frame + 120 {
            ilha.step(start + Duration::from_millis(frame * 16));
        }
        assert_eq!(ilha.anim.size(), TUCKED, "depois sobe até a ponta");
        // Voltando, a bolinha só nasce com a pílula já embaixo.
        let _ = ilha.update(Message::Hover(true));
        assert!(ilha.rising());
        assert_eq!(ilha.bubble_wanted(), None);
        // Idem quando o app deixa de atrapalhar (Alt+Tab, desmaximizar).
        let _ = ilha.update(Message::Hover(false));
        let _ = ilha.update(Message::Blocked(false));
        assert!(ilha.rising());
        assert_eq!(ilha.bubble_wanted(), None);
    }

    #[test]
    fn leaving_a_trend_bar_late_keeps_the_next_one() {
        let (mut ilha, _) = Ilha::new();
        let (monday, tuesday) = (
            chrono::NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(),
            chrono::NaiveDate::from_ymd_opt(2026, 12, 8).unwrap(),
        );
        let _ = ilha.update(Message::TrendHover(monday, true));
        let _ = ilha.update(Message::TrendHover(tuesday, true));
        let _ = ilha.update(Message::TrendHover(monday, false));
        assert_eq!(ilha.agents.trend_hover, Some(tuesday));
        let _ = ilha.update(Message::TrendHover(tuesday, false));
        assert_eq!(ilha.agents.trend_hover, None);
    }

    #[test]
    fn the_bubble_does_not_open_the_island_while_hiding_for_fullscreen() {
        let (mut ilha, _) = Ilha::new();
        ilha.fullscreen = true;
        let _ = ilha.update(Message::OpenAt(Page::Media));
        assert!(!ilha.open);
    }

    #[test]
    fn a_notice_keeps_the_bubble_until_it_passes() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        ilha.bubble_kind = Some(Bubble::Media);
        ilha.bubble = crate::anim::Spring::new(BUBBLE_SPAN);
        ilha.notice = Some(Notice::Timer("Fim"));
        assert_eq!(ilha.bubble_wanted(), Some(Bubble::Media), "fica no aviso");
        ilha.bubble_kind = Some(Bubble::Agents);
        assert_eq!(ilha.bubble_wanted(), None, "sem agents, não volta");
        ilha.bubble_kind = Some(Bubble::Media);
        ilha.notice = None;
        assert_eq!(ilha.bubble_wanted(), None, "depois, vai para a pílula");
    }

    #[test]
    fn opening_with_media_in_the_pill_shows_the_music_page() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![player("a", true)])));
        ilha.set_open(true).unwrap();
        assert_eq!(ilha.page, Page::Media);
    }

    #[test]
    fn manual_player_choice_applies_only_while_open() {
        use crate::media::tests::{player, update};
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Media(update(vec![
            player("a", true),
            player("b", false),
        ])));
        ilha.set_open(true).unwrap();
        let _ = ilha.update(Message::NextPlayer);
        assert_eq!(ilha.player().unwrap().id, "b");
        ilha.set_open(false).unwrap();
        assert_eq!(ilha.player().unwrap().id, "a");
        assert!(
            ilha.compact_media()
                .is_some_and(|p| p.id == "a" && p.playing)
        );
        // Pausado, a escolha não volta ao reabrir.
        ilha.set_open(true).unwrap();
        assert_eq!(ilha.player().unwrap().id, "a");
    }

    #[test]
    fn released_seek_shows_the_new_position_until_the_player_confirms() {
        use crate::media::tests::{at, player, update};
        let (mut ilha, _) = Ilha::new();
        let paused = player("a", false);
        let _ = ilha.update(Message::Media(update(vec![paused.clone()])));
        ilha.set_open(true).unwrap();
        let _ = ilha.update(Message::Seek(0.5));
        let _ = ilha.update(Message::SeekReleased);
        let shown = |ilha: &Ilha| ilha.seek_position(ilha.player().unwrap());
        assert_eq!(shown(&ilha), Some(Duration::from_secs(60)));
        // Leitura antiga (20 s) não desfaz o seek.
        let _ = ilha.update(Message::Media(update(vec![paused.clone()])));
        assert_eq!(shown(&ilha), Some(Duration::from_secs(60)));
        let _ = ilha.update(Message::Media(update(vec![at(
            paused,
            Duration::from_secs(60),
        )])));
        assert_eq!(shown(&ilha), None);
        // Sem confirmação, o tique encerra a espera depois de SEEK_CONFIRM.
        let _ = ilha.update(Message::Seek(0.9));
        let _ = ilha.update(Message::SeekReleased);
        assert!(ilha.seek_sent.is_some());
        if let Some((.., at)) = &mut ilha.seek_sent {
            *at -= SEEK_CONFIRM;
        }
        let _ = ilha.update(Message::MediaTick);
        assert!(ilha.seek_sent.is_none());
    }

    #[test]
    fn opening_and_closing_settle_without_continuous_animation() {
        let (mut ilha, _) = Ilha::new();
        let start = Instant::now();
        for (open, size) in [(true, OPEN), (false, CLOSED)] {
            ilha.set_open(open).unwrap();
            for frame in 0..180 {
                ilha.step(start + Duration::from_millis(frame * 16));
            }
            assert_eq!(ilha.anim.size(), size);
            assert!(!ilha.running());
            ilha.set_open(open).unwrap();
            assert!(!ilha.running());
        }
    }

    #[test]
    fn fullscreen_closes_hides_and_restores() {
        let (mut ilha, _) = Ilha::new();
        let start = Instant::now();
        let settle = |ilha: &mut Ilha, from: u64| {
            for frame in from..from + 300 {
                ilha.step(start + Duration::from_millis(frame * 16));
            }
        };
        let _ = ilha.update(Message::Toggle);
        let _ = ilha.update(Message::Hover(true));
        let _ = ilha.update(Message::Fullscreen(true));
        assert!(!ilha.open);
        let _ = ilha.update(Message::Toggle);
        let _ = ilha.update(Message::Hover(true));
        assert!(!ilha.open);
        settle(&mut ilha, 0);
        assert_eq!(ilha.anim.size(), HIDDEN);
        let _ = ilha.update(Message::Fullscreen(false));
        assert!(ilha.fullscreen, "a volta espera o Restore");
        // Voltar à tela cheia antes do atraso cancela a volta.
        let _ = ilha.update(Message::Fullscreen(true));
        let _ = ilha.update(Message::Restore);
        assert!(ilha.fullscreen);
        let _ = ilha.update(Message::Fullscreen(false));
        let _ = ilha.update(Message::Restore);
        settle(&mut ilha, 300);
        assert_eq!(ilha.anim.size(), CLOSED);
    }

    #[test]
    fn tray_icon_opens_and_closes_the_island() {
        let (mut ilha, _) = Ilha::new();
        // Fechada com o foco (outro app fechou): o clique no ícone abre.
        let _ = ilha.update(Message::Unfocused);
        let _ = ilha.update(Message::TrayIcon);
        assert!(ilha.open);
        // Aberta: clicar na barra tira o foco e fecha; o clique não reabre.
        let _ = ilha.update(Message::Unfocused);
        let _ = ilha.update(Message::TrayIcon);
        assert!(!ilha.open);
        // Alt+F4 fecha o painel sem encerrar.
        let _ = ilha.update(Message::Toggle);
        let _ = ilha.update(Message::Quit);
        assert!(!ilha.open);
    }

    #[test]
    fn quick_toggles_never_jump_content_opacity() {
        let (mut ilha, _) = Ilha::new();
        let start = Instant::now();
        let mut frame = 0;
        let mut last = ilha.reveal_alpha();
        for toggles in 0..12 {
            ilha.set_open(toggles % 2 == 0).unwrap();
            for _ in 0..(3 + toggles * 2) {
                frame += 1;
                ilha.step(start + Duration::from_millis(frame * 16));
                let alpha = ilha.reveal_alpha();
                // Passo máximo de um quadro de 16 ms no fade de saída (+ folga do easing).
                assert!((alpha - last).abs() < 0.15, "{last} -> {alpha}");
                last = alpha;
                // A pílula e as abas nunca aparecem juntas.
                assert!(alpha < 0.36 || ilha.pill_reveal() == 0.0);
            }
        }
    }

    #[test]
    fn finished_timer_notifies_without_opening_and_pomodoro_chains_break() {
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Start(Kind::Plain, Duration::ZERO));
        let _ = ilha.update(Message::Tick);
        assert!(ilha.timer.is_none());
        assert_eq!(ilha.notice, Some(Notice::Timer("Tempo esgotado")));
        assert!(!ilha.open);
        assert_eq!(ilha.target_size().0, 320.0, "o aviso usa a ilha larga");
        let _ = ilha.update(Message::NoticeExpired);
        assert_eq!(ilha.notice, None);

        let _ = ilha.update(Message::Start(Kind::Focus, Duration::ZERO));
        let _ = ilha.update(Message::Tick);
        assert_eq!(ilha.timer.map(|timer| timer.kind), Some(Kind::Break));
        assert_eq!(ilha.notice, Some(Notice::Timer("Hora da pausa")));

        // Aberta, a página já mostra: sem aviso.
        ilha.set_open(true).unwrap();
        let _ = ilha.update(Message::Start(Kind::Plain, Duration::ZERO));
        let _ = ilha.update(Message::Tick);
        assert_eq!(ilha.notice, None);
    }

    #[test]
    fn calendar_resizes_and_navigation_preserves_the_agenda_and_draft() {
        let (mut ilha, _) = Ilha::new();
        ilha.set_open(true).unwrap();
        let start = Instant::now();
        for (index, page, size) in [
            (0, Page::Calendar, ilha.page_size(Page::Calendar)),
            (1, Page::Home, OPEN),
            (2, Page::Calendar, ilha.page_size(Page::Calendar)),
        ] {
            let _ = ilha.update(Message::Page(page));
            for frame in 0..180 {
                ilha.step(start + Duration::from_millis((index * 180 + frame) * 16));
            }
            assert_eq!(ilha.anim.size(), size);
            assert!(!ilha.running());
        }
        let day = Local::now().date_naive();
        ilha.calendar.agenda.add(crate::agenda::Entry {
            date: day,
            time: None,
            title: "Compromisso existente".into(),
            lead: None,
        });
        let _ = ilha.update(Message::CalendarTitle("Rascunho".into()));
        let _ = ilha.update(Message::CalendarMonth(1));
        let _ = ilha.update(Message::CalendarToday);
        assert_eq!(ilha.calendar.picked, day);
        assert_eq!(ilha.calendar.agenda.on(day).count(), 1);
        let _ = ilha.update(Message::Page(Page::Home));
        let _ = ilha.update(Message::Page(Page::Calendar));
        assert_eq!(ilha.calendar.draft_title, "Rascunho");
        assert_eq!(ilha.calendar.agenda.on(day).count(), 1);
    }

    #[test]
    fn echo_of_our_own_drag_out_neither_reopens_nor_readds() {
        let (mut ilha, _) = Ilha::new();
        ilha.drag_out_end = Some(Instant::now());
        let _ = ilha.update(Message::TrayEnter);
        let _ = ilha.update(Message::TrayDrop(vec![PathBuf::from(r"C:\x.txt")]));
        assert!(!ilha.open && !ilha.tray.hovered);
        assert!(ilha.tray.files.items.is_empty());
        ilha.drag_out_end = Some(Instant::now() - OWN_DRAG_ECHO);
        let _ = ilha.update(Message::TrayEnter);
        assert!(
            ilha.open,
            "depois do eco, arrastar para a ilha volta a abrir"
        );
    }

    #[test]
    fn file_hover_opens_the_tray_without_focus_and_cancelled_drag_closes_it() {
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::TrayEnter);
        assert!(ilha.open && ilha.tray.auto_opened && ilha.tray.hovered);
        assert_eq!(ilha.page, Page::Tray);
        let _ = ilha.update(Message::Close);
        assert!(ilha.open, "o arrasto ainda está sobre a ilha");
        let _ = ilha.update(Message::TrayLeave);
        let _ = ilha.update(Message::TrayEnter);
        let _ = ilha.update(Message::TrayLeaveExpired);
        assert!(ilha.open, "reentrar cancela o fechamento atrasado");
        let _ = ilha.update(Message::TrayLeave);
        let _ = ilha.update(Message::TrayLeaveExpired);
        assert!(!ilha.open);
        ilha.tray
            .files
            .add([PathBuf::from(r"C:\arquivo de teste.txt")]);
        assert_eq!(ilha.closed_size(), (320.0, 32.0));
        ilha.set_open(true).unwrap();
        assert_eq!(ilha.page, Page::Tray);
    }
}
