use std::time::{Duration, Instant, SystemTime};

use cosmic::iced::widget::stack;
use cosmic::iced::{self, Color, Event, Length, Size, Subscription, Task, keyboard, mouse, window};
use cosmic::widget::{container, mouse_area};

use crate::anim::{IslandAnim, Motion};
use crate::media::{self, Action, Player, Track};
use crate::native::NativeWindow;
use crate::shape::IslandShape;
use crate::timer::{Kind, Timer};

pub const SURFACE: Size = Size::new(720.0, 340.0);
const CLOSED: (f32, f32) = (160.0, 32.0);
/// Como no COSMIC: com o mouse em cima, a ilha fechada cresce este tanto.
const HOVER_GROW: (f32, f32) = (40.0, 6.0);
/// Escondida em tela cheia: encolhe para o centro do topo. (O COSMIC alarga
/// para 190; aqui a ilha passava os últimos quadros como uma faixa fina.)
const HIDDEN: (f32, f32) = (120.0, 0.0);
/// Abaixo desta altura a ilha esmaece junto com a altura; acima do balanço
/// da mola ao fechar (~29 px), então só a entrada/saída de tela cheia usa.
const FADE_HEIGHT: f32 = 24.0;
/// Espera ao sair da tela cheia antes de a ilha voltar.
const RESTORE_DELAY: Duration = Duration::from_millis(250);
/// Quanto o aviso de timer concluído fica na ilha fechada (como no COSMIC).
const NOTICE_DURATION: Duration = Duration::from_secs(3);
/// Depois de um seek, a barra mostra o ponto escolhido até o player confirmar
/// (posição a menos de `SEEK_MATCH` dele) ou passar este tempo.
const SEEK_CONFIRM: Duration = Duration::from_secs(2);
const SEEK_MATCH: Duration = Duration::from_millis(1500);

/// Silhueta com opacidade: some esmaecendo em vez de virar uma linha.
struct Island {
    shape: IslandShape,
    alpha: f32,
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
        frame.fill(
            &self.shape.path(bounds.width),
            Color::from_rgba(0.0, 0.0, 0.0, self.alpha),
        );
        vec![frame.into_geometry()]
    }
}
pub const OPEN: (f32, f32) = (672.0, 176.0);
/// Mesmos tempos do crossfade de `anim.rs`: entra devagar, sai rápido.
const REVEAL_IN_SECS: f32 = 0.42;
const REVEAL_OUT_SECS: f32 = 0.22;

pub fn run() -> iced::Result {
    iced::daemon(Ilha::new, Ilha::update, Ilha::view)
        .title("Ilha")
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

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
            }
        }
    }

    #[test]
    fn finished_timer_notifies_without_opening_and_pomodoro_chains_break() {
        let (mut ilha, _) = Ilha::new();
        let _ = ilha.update(Message::Start(Kind::Plain, Duration::ZERO));
        let _ = ilha.update(Message::Tick);
        assert!(ilha.timer.is_none());
        assert_eq!(ilha.notice, Some("Tempo esgotado"));
        assert!(!ilha.open);
        assert_eq!(ilha.target_size().0, 320.0, "o aviso usa a ilha larga");
        let _ = ilha.update(Message::NoticeExpired);
        assert_eq!(ilha.notice, None);

        let _ = ilha.update(Message::Start(Kind::Focus, Duration::ZERO));
        let _ = ilha.update(Message::Tick);
        assert_eq!(ilha.timer.map(|timer| timer.kind), Some(Kind::Break));
        assert_eq!(ilha.notice, Some("Hora da pausa"));

        // Aberta, a página já mostra: sem aviso.
        ilha.set_open(true).unwrap();
        let _ = ilha.update(Message::Start(Kind::Plain, Duration::ZERO));
        let _ = ilha.update(Message::Tick);
        assert_eq!(ilha.notice, None);
    }
}

pub(crate) struct Ilha {
    native: Option<NativeWindow>,
    anim: IslandAnim,
    open: bool,
    hovered: bool,
    fullscreen: bool,
    /// Saiu da tela cheia; a ilha volta no próximo `Restore`.
    restoring: bool,
    /// Progresso linear do conteúdo da ilha aberta (0 = sumiu, 1 = visível).
    /// Inverte a partir do valor atual: abrir/fechar rápido não pisca.
    reveal: f32,
    last_frame: Option<Instant>,
    pub page: Page,
    pub timer: Option<Timer>,
    /// Aviso de timer concluído na ilha fechada ("Tempo esgotado"...).
    notice: Option<&'static str>,
    pub media: Option<media::Update>,
    media_linger: media::Linger,
    media_selection: media::Selection,
    pinned: Option<String>,
    pub seek_drag: Option<(String, Track, f32)>,
    /// Seek enviado: sessão, faixa, posição pedida e quando.
    seek_sent: Option<(String, Track, Duration, Instant)>,
    pub wave_start: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Timer,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    Ready(Result<NativeWindow, String>),
    Toggle,
    Close,
    Quit,
    Frame,
    Layout,
    Hover(bool),
    Focus(bool),
    Page(Page),
    Start(Kind, Duration),
    Pause,
    Cancel,
    Tick,
    NoticeExpired,
    Fullscreen(bool),
    Restore,
    Media(media::Update),
    MediaCommand(Action),
    NextPlayer,
    Seek(f32),
    SeekReleased,
    MediaTick,
}

impl Ilha {
    fn new() -> (Self, Task<Message>) {
        let (_, task) = window::open(window::Settings {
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
                drag_and_drop: false,
                corner_preference: window::settings::platform::CornerPreference::DoNotRound,
                ..Default::default()
            },
            ..Default::default()
        });
        (
            Self {
                native: None,
                anim: IslandAnim::new(CLOSED),
                open: false,
                hovered: false,
                fullscreen: false,
                restoring: false,
                reveal: 0.0,
                last_frame: None,
                page: Page::Home,
                timer: None,
                notice: None,
                media: None,
                media_linger: media::Linger::default(),
                media_selection: media::Selection::default(),
                pinned: None,
                seek_drag: None,
                seek_sent: None,
                wave_start: Instant::now(),
            },
            task.then(|id| window::run_with_handle(id, NativeWindow::new).map(Message::Ready)),
        )
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let result = match message {
            Message::Ready(Ok(native)) => {
                if let Err(err) = native.position() {
                    crate::native::show_error(&format!(
                        "Não foi possível posicionar a ilha: {err}"
                    ));
                    return iced::exit();
                }
                self.native = Some(native);
                // Tela cheia já avisada antes da janela existir: invisível ela
                // não tem quadros, então nasce escondida em vez de piscar.
                if self.fullscreen {
                    self.anim = IslandAnim::new(HIDDEN);
                }
                // Mostra a janela (criada invisível), salvo se escondida.
                self.layout()
            }
            Message::Ready(Err(err)) => Err(err),
            Message::Quit => return iced::exit(),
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
                    // Como no COSMIC: mostra já a nova posição, sem voltar à antiga.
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
            // Como no COSMIC: tela cheia recolhe e esconde a ilha.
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
            Message::Toggle if self.fullscreen => Ok(()),
            Message::Page(page) => {
                if self.page != page {
                    self.page = page;
                    self.anim.restart_fade();
                }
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
            // Como no COSMIC: ao acabar, som, aviso na ilha fechada e, no
            // pomodoro, a pausa emendada; o timer simples se encerra.
            Message::Tick => {
                let now = SystemTime::now();
                if let Some(timer) = self.timer.filter(|timer| timer.done(now)) {
                    self.timer = timer.next(now);
                    crate::native::alert();
                    // Aberta, a página já mostra; o aviso só fecharia ela.
                    if !self.open {
                        self.notice = Some(match timer.kind {
                            Kind::Plain => "Tempo esgotado",
                            Kind::Focus => "Hora da pausa",
                            Kind::Break => "Pausa acabou",
                        });
                        self.anim.set_target(self.target_size(), Motion::SOFT);
                    }
                }
                Ok(())
            }
            Message::NoticeExpired => {
                self.notice = None;
                if !self.open {
                    self.anim.set_target(self.target_size(), Motion::SOFT);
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
                if let Some(native) = &self.native
                    && let Err(err) = native.position()
                {
                    crate::native::show_error(&format!(
                        "Não foi possível posicionar a ilha: {err}"
                    ));
                    return iced::exit();
                }
                self.layout()
            }
            Message::Hover(on) => {
                // Encolhendo para esconder, o cursor pode cruzar a ilha.
                self.hovered = on && !self.fullscreen;
                if !self.open {
                    if on && let Some(native) = &mut self.native {
                        native.remember_focus();
                    }
                    self.anim.set_target(self.target_size(), Motion::HOVER);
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
        Task::none()
    }

    fn set_open(&mut self, open: bool) -> Result<(), String> {
        if self.open == open {
            return Ok(());
        }
        if let Some(native) = &mut self.native {
            native.set_open(open)?;
        }
        self.open = open;
        // Como no COSMIC: a escolha de um player pausado acaba ao fechar.
        if !open && !self.player().is_some_and(|player| player.playing) {
            self.pinned = None;
        }
        // A escolha manual só vale aberta: refaz já, sem esperar outro aviso do Windows.
        self.update_media_selection(Instant::now());
        if open {
            // Aberta, a página do timer mostra o estado; o aviso sai.
            self.notice = None;
        } else {
            self.seek_drag = None;
            let player = self.player().cloned();
            self.media_linger.update(player.as_ref(), Instant::now());
        }
        if open {
            self.page = Page::Home;
        }
        self.anim.set_target(self.target_size(), Motion::SNAPPY);
        Ok(())
    }

    /// Tamanho para onde a ilha anima; fechada, maior com o mouse em cima.
    fn target_size(&self) -> (f32, f32) {
        if self.fullscreen {
            return HIDDEN;
        }
        if self.open {
            return OPEN;
        }
        let (w, h) = self.closed_size();
        if self.hovered {
            (w + HOVER_GROW.0, h + HOVER_GROW.1)
        } else {
            (w, h)
        }
    }

    /// Fechada, sem o hover.
    fn closed_size(&self) -> (f32, f32) {
        if self.timer.is_some() || self.notice.is_some() || self.compact_media().is_some() {
            (320.0, 32.0)
        } else {
            CLOSED
        }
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
        self.anim.running() || self.reveal != if self.open { 1.0 } else { 0.0 }
    }

    fn step(&mut self, now: Instant) {
        let dt = self.last_frame.map_or(1.0 / 60.0, |t| {
            now.saturating_duration_since(t).as_secs_f32().min(0.05)
        });
        self.anim.step(now);
        self.reveal = if self.open {
            (self.reveal + dt / REVEAL_IN_SECS).min(1.0)
        } else {
            (self.reveal - dt / REVEAL_OUT_SECS).max(0.0)
        };
        self.last_frame = self.running().then_some(now);
    }

    fn reveal_alpha(&self) -> f32 {
        crate::anim::smoothstep(0.0, 1.0, self.reveal)
    }

    /// Pixels inteiros: com o contorno em frações de pixel, o renderer (que só
    /// repinta o que mudou, em retângulos inteiros) deixava a linha parcial da
    /// borda antiga sob a ilha depois de encolher.
    fn shape(&self) -> IslandShape {
        let (width, height) = self.anim.size();
        IslandShape { width, height }
    }

    fn layout(&mut self) -> Result<(), String> {
        let shape = self.shape();
        let hide = self.fullscreen && shape.height < 1.0;
        if let Some(native) = &mut self.native {
            native.layout(shape, hide)?;
        }
        Ok(())
    }

    fn subscription(&self) -> Subscription<Message> {
        let events = iced::event::listen_with(|event, _, _| match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) => Some(Message::Close),
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Tab),
                modifiers,
                ..
            }) => Some(Message::Focus(modifiers.shift())),
            Event::Window(window::Event::Unfocused) => Some(Message::Close),
            Event::Window(window::Event::CloseRequested) => Some(Message::Quit),
            Event::Window(
                window::Event::Rescaled(_) | window::Event::Resized(_) | window::Event::Moved(_),
            ) => Some(Message::Layout),
            Event::Mouse(mouse::Event::CursorEntered) => Some(Message::Hover(true)),
            Event::Mouse(mouse::Event::CursorLeft) => Some(Message::Hover(false)),
            _ => None,
        });
        let mut subscriptions = vec![
            events,
            Subscription::run(crate::native::fullscreen_events).map(Message::Fullscreen),
            Subscription::run(media::watch).map(Message::Media),
        ];
        if self.restoring {
            subscriptions.push(iced::time::every(RESTORE_DELAY).map(|_| Message::Restore));
        }
        if self.running() {
            subscriptions.push(window::frames().map(|_| Message::Frame));
        }
        if self.media_linger.pending() || self.media_selection.pending() || self.seek_sent.is_some()
        {
            subscriptions
                .push(iced::time::every(Duration::from_millis(100)).map(|_| Message::MediaTick));
        } else if !self.fullscreen && self.player().is_some_and(|player| player.playing) {
            let interval = if !self.open && self.timer.is_none() {
                Duration::from_millis(33)
            } else {
                Duration::from_secs(1)
            };
            subscriptions.push(iced::time::every(interval).map(|_| Message::MediaTick));
        }
        if self.notice.is_some() {
            subscriptions.push(iced::time::every(NOTICE_DURATION).map(|_| Message::NoticeExpired));
        }
        // Um tique por segundo, só enquanto corre (o fim se encerra no tique).
        if self.timer.is_some_and(|timer| !timer.paused()) {
            subscriptions.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick));
        } else if self.open {
            subscriptions.push(iced::time::every(Duration::from_secs(60)).map(|_| Message::Tick));
        }
        Subscription::batch(subscriptions)
    }

    fn view(&self, _window: window::Id) -> cosmic::Element<'_, Message> {
        let (width, height) = self.anim.size();
        let background = iced::widget::canvas(Island {
            shape: self.shape(),
            alpha: crate::anim::smoothstep(0.0, FADE_HEIGHT, height),
        })
        .width(Length::Fill)
        .height(Length::Fill);
        let mut layers: Vec<cosmic::Element<'_, Message>> = vec![background.into()];
        let coverage = crate::anim::smoothstep(
            0.85,
            1.0,
            ((width + 8.0) / OPEN.0).min((height + 8.0) / OPEN.1),
        );
        // fade_in só reinicia ao trocar de página com a ilha aberta.
        let reveal = self.reveal_alpha();
        let alpha = reveal * self.anim.fade_in() * coverage;
        if alpha > 0.0 {
            let content = crate::view::panel(self, alpha);
            layers.push(
                container(container(content).width(OPEN.0).height(OPEN.1))
                    .width(Length::Fill)
                    .align_x(iced::Alignment::Center)
                    .into(),
            );
        }
        // O aviso passa na frente do contador e do player, como no COSMIC.
        if let Some(notice) = self.notice.filter(|_| reveal < 1.0) {
            layers.push(
                container(crate::view::timer_notice(
                    notice,
                    (1.0 - reveal) * (height / CLOSED.1).min(1.0),
                ))
                .width(Length::Fill)
                .height(CLOSED.1)
                .align_x(iced::Alignment::Center)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        } else if reveal < 1.0 && self.timer.is_some() {
            layers.push(
                container(crate::view::countdown(
                    self,
                    (1.0 - reveal) * (height / CLOSED.1).min(1.0),
                ))
                .width(Length::Fill)
                // Altura atual: no hover (38 px) continua centrado.
                .height(height)
                .align_x(iced::Alignment::Center)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }
        if reveal < 1.0
            && self.timer.is_none()
            && self.notice.is_none()
            && self.compact_media().is_some()
        {
            layers.push(
                container(crate::view::compact_player(
                    self,
                    (1.0 - reveal) * (height / CLOSED.1).min(1.0),
                ))
                .width(Length::Fill)
                // Faixa fixa da ilha fechada: no hover ela cresce para baixo e
                // o conteúdo não se mexe.
                .height(CLOSED.1)
                .align_x(iced::Alignment::Center)
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }
        let surface = mouse_area(stack(layers));
        if self.open {
            surface.into()
        } else {
            surface
                .on_press(Message::Toggle)
                .interaction(mouse::Interaction::Pointer)
                .into()
        }
    }
}
