//! Aba Agents: consumo do Claude Code e do Codex, limites do plano e o
//! mascote.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Datelike, Local, NaiveDate};
use cosmic::Element;
use cosmic::iced::core::text::{Ellipsize, EllipsizeHeightLimit};
use cosmic::iced::widget::canvas;
use cosmic::iced::{Alignment, Border, Color, Length, Padding, mouse};
use cosmic::widget::{self, button, column, container, mouse_area, row, text};

use crate::agents::{AgentStats, Provider};
use crate::app::Message;
use crate::claude::{self, Limits};
use crate::ds::{card, white};
use crate::mascot::{self, Mascot, Pose};
use crate::meter::{self, Meter};
use crate::pets::{self, Pets};

/// Altura do corpo da aba: seletor (32) + cartões de 144 (116 de conteúdo,
/// que as duas barras do plano preenchem; menos que isso, estouram embaixo).
pub const HEIGHT: f32 = 176.0;
// Mascote em escala 5 (20×5) mais o recuo dos acessórios (7×5) e o padding
// do cartão; mais estreito, ele cai para a escala 4.
const NOW_W: f32 = 165.0;
const USAGE_W: f32 = 230.0;
// Altura das barras: o que sobra no cartão depois do total e das letras.
const TREND_HEIGHT: f32 = 54.0;
const MASCOT_BIG: f32 = 5.0;
const MASCOT_MULTI: f32 = 3.0;
const PETTED: Duration = Duration::from_millis(1500);
const RED: Color = Color::from_rgb(0.95, 0.38, 0.33);
/// Intervalos de consulta dos limites (ver `refresh_limits`).
const LIMITS_WORKING: Duration = Duration::from_secs(3 * 60);
const LIMITS_EXHAUSTED: Duration = Duration::from_secs(10 * 60);
pub const LIMITS_PAGE: Duration = Duration::from_secs(60);
const LIMITS_TAIL: chrono::TimeDelta = chrono::TimeDelta::minutes(15);
const ONE_LINE: Ellipsize = Ellipsize::End(EllipsizeHeightLimit::Lines(1));
/// Mascote da ilha fechada (40×26 px).
const MASCOT_SMALL: f32 = 2.0;
/// Recuo do mascote na pílula: o corpo começa uma coluna (2 px) depois, então
/// fica a 8 px da ponta, como o aro do timer.
pub(crate) fn pill_pet_inset() -> f32 {
    if crate::native::floating() {
        // O desenho do pet começa 2 px para dentro do espaço dele.
        crate::ds::PILL_RIGHT - 2.0
    } else {
        6.0
    }
}
/// Espaço entre as peças da pílula.
const PILL_SPACING: f32 = 4.0;
/// Largura máxima do nome do projeto na pílula e no aviso, onde ele não pode
/// cortar o que aconteceu ("Claude terminou").
const PROJECT_MAX: f32 = 120.0;
const NOTICE_PROJECT_MAX: f32 = 90.0;
/// O ponto e o tempo da sessão ("59m 59s") à direita do projeto, com os vãos.
const ELAPSED_ROOM: f32 = 82.0;
/// Pet da bolinha: só o corpo (colunas 0..12 do desenho; o balão de ação
/// fica de fora). Escala inteira: fracionária borra ou deforma o pixel art.
const BUBBLE_SCALE: f32 = MASCOT_SMALL;
/// Caixa centrada no corpo: ele ocupa as colunas 1..=11 e as linhas 2..=10,
/// então 13 células deixam uma de folga de cada lado (centro na 6,5).
const BUBBLE_BODY: f32 = (mascot::BODY_COLS + 1) as f32 * BUBBLE_SCALE;
/// Chaves do mascote único em `pose_changes` (as sessões usam `pets::key`).
const PAGE_KEY: &str = "";
const COMPACT_KEY: &str = "*";

pub struct State {
    claude: Option<AgentStats>,
    codex: Option<AgentStats>,
    /// Os dois juntos, para a ilha fechada (`agents::combine`).
    combined: Option<AgentStats>,
    limits: Option<Limits>,
    codex_limits: Option<Limits>,
    selected: Provider,
    /// O usuário escolheu um agente no seletor.
    chosen: bool,
    limits_fetching: bool,
    limits_at: Option<Instant>,
    /// Por que a última consulta não trouxe os limites.
    unavailable: Option<claude::Unavailable>,
    petted: Option<Instant>,
    /// Relógio das animações do mascote (dá a volta a cada hora).
    mascot_t: f32,
    start: Instant,
    /// Quando cada pet entrou na pose atual (o susto conta dali).
    pose_changes: HashMap<String, (Pose, Instant)>,
    pets: Pets,
    /// Dia da barra da tendência sob o cursor (o total dele vai para o título).
    pub trend_hover: Option<NaiveDate>,
}

/// Um pet por sessão, quando há duas ou mais com algo acontecendo.
struct Slime {
    key: String,
    pose: Pose,
    provider: Provider,
    project: String,
    tint: Color,
    ended: Option<SystemTime>,
    since: Option<SystemTime>,
    output: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            claude: None,
            codex: None,
            combined: None,
            limits: None,
            codex_limits: None,
            selected: Provider::Claude,
            chosen: false,
            limits_fetching: false,
            limits_at: None,
            unavailable: None,
            petted: None,
            mascot_t: 0.0,
            start: Instant::now(),
            pose_changes: HashMap::new(),
            pets: Pets::default(),
            trend_hover: None,
        }
    }
}

impl State {
    /// Há logs de algum agente: a aba aparece.
    pub fn available(&self) -> bool {
        self.claude.is_some() || self.codex.is_some()
    }

    fn stats(&self, provider: Provider) -> Option<&AgentStats> {
        match provider {
            Provider::Claude => self.claude.as_ref(),
            Provider::Codex => self.codex.as_ref(),
        }
    }

    fn limits(&self, provider: Provider) -> Option<&Limits> {
        match provider {
            Provider::Claude => self.limits.as_ref(),
            Provider::Codex => self.codex_limits.as_ref(),
        }
    }

    /// Guarda os dados novos e devolve o aviso de "terminou" / "precisa de
    /// você", se uma sessão acabou de chegar a um desses estados.
    pub fn set_claude(&mut self, stats: AgentStats) -> Option<Notice> {
        let notice = notice(self.claude.as_ref(), &stats);
        self.claude = Some(stats);
        self.rebuild();
        notice.map(|n| self.tinted(n))
    }

    pub fn set_codex(&mut self, update: crate::codex::Update) -> Option<Notice> {
        let notice = notice(self.codex.as_ref(), &update.stats);
        self.codex = Some(update.stats);
        self.codex_limits = update.limits;
        self.rebuild();
        notice.map(|n| self.tinted(n))
    }

    /// O aviso na cor do pet da sessão.
    fn tinted(&self, mut notice: Notice) -> Notice {
        notice.tint = self
            .combined
            .as_ref()
            .map(|stats| self.slimes_of(stats))
            .and_then(|slimes| slimes.into_iter().find(|s| s.key == notice.key))
            .map_or_else(
                || pets::tint(notice.provider, self.pets.tint(&notice.key).unwrap_or(0)),
                |slime| slime.tint,
            );
        notice
    }

    pub fn select(&mut self, provider: Provider) {
        self.selected = provider;
        self.chosen = true;
    }

    pub fn pet(&mut self) {
        self.petted = Some(Instant::now());
    }

    pub fn limits_fetched(&mut self, limits: Result<Limits, claude::Unavailable>) {
        self.limits_fetching = false;
        self.unavailable = limits.as_ref().err().copied();
        match limits {
            Ok(limits) => self.limits = Some(limits),
            // Sem login, o último valor conhecido só esconderia o motivo.
            Err(claude::Unavailable::Login) => self.limits = None,
            // Outra falha: mantém o último valor conhecido.
            Err(_) => {}
        }
    }

    fn rebuild(&mut self) {
        // Sem escolha sua, o Claude volta a ser o padrão assim que os dados
        // dele chegam (o Codex pode chegar antes, na partida).
        if !self.chosen && self.claude.is_some() {
            self.selected = Provider::Claude;
        } else if self.stats(self.selected).is_none() {
            self.selected = if self.claude.is_some() {
                Provider::Claude
            } else {
                Provider::Codex
            };
        }
        let groups = [&self.claude, &self.codex].map(|stats| {
            stats
                .iter()
                .flat_map(|s| &s.sessions)
                .map(pets::key)
                .collect()
        });
        self.pets.update(groups, Instant::now());
        self.combined = crate::agents::combine(self.claude.as_ref(), self.codex.as_ref());
    }

    /// Avança a animação e registra o começo de cada pose (aba e ilha fechada).
    pub fn tick(&mut self) {
        self.mascot_t = (self.start.elapsed().as_secs_f64() % 3600.0) as f32;
        let mut poses: Vec<(String, Pose)> = Vec::new();
        for (single, stats) in [
            (PAGE_KEY, self.stats(self.selected)),
            (COMPACT_KEY, self.combined.as_ref()),
        ] {
            let Some(stats) = stats else { continue };
            let slimes = self.slimes_of(stats);
            if slimes.is_empty() {
                poses.extend(self.pose_of(stats).map(|p| (single.to_owned(), p)));
            } else {
                poses.extend(slimes.into_iter().map(|s| (s.key, s.pose)));
            }
        }
        let now = Instant::now();
        self.pose_changes
            .retain(|key, _| poses.iter().any(|(k, _)| k == key));
        for (key, pose) in poses {
            if self.pose_changes.get(&key).map(|(p, _)| *p) != Some(pose) {
                self.pose_changes.insert(key, (pose, now));
            }
        }
    }

    /// Consulta os limites se a última consulta for mais velha que `max_age`
    /// (ou, sem ela, que o intervalo da situação atual). Parado há muito
    /// tempo e com limite sobrando, não consulta.
    pub fn refresh_limits(&mut self, max_age: Option<Duration>) -> cosmic::Task<Message> {
        let Some(stats) = &self.claude else {
            return cosmic::Task::none();
        };
        if self.limits_fetching {
            return cosmic::Task::none();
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
            return cosmic::Task::none();
        }
        self.limits_fetching = true;
        self.limits_at = Some(Instant::now());
        let logged_out = self.unavailable == Some(claude::Unavailable::Login);
        cosmic::task::future(async move {
            Message::LimitsFetched(claude::fetch_limits(logged_out).await)
        })
    }

    /// Pose do mascote do agente escolhido; `None` sem logs dele.
    pub fn pose(&self) -> Option<Pose> {
        self.pose_of(self.stats(self.selected)?)
    }

    /// Na ilha fechada o mascote só aparece quando não está parado.
    fn compact_pose(&self) -> Option<Pose> {
        self.pose_of(self.combined.as_ref()?)
            .filter(|p| !matches!(p, Pose::Idle | Pose::Bored | Pose::Napping | Pose::Petted))
    }

    /// Algum agente tem algo para mostrar na ilha fechada.
    pub fn compact_active(&self) -> bool {
        self.compact_pose().is_some() || self.has_slimes()
    }

    /// Traço da linha recolhida: âmbar pedindo aprovação, senão a cor do
    /// agente; pulsa enquanto o mascote anima.
    pub fn tucked_mark(&self) -> Option<(Color, bool, bool)> {
        let stats = self.combined.as_ref().filter(|_| self.compact_active())?;
        let color = if stats.waiting {
            crate::ds::AMBER
        } else {
            mascot::body_color(stats.provider)
        };
        Some((color, stats.waiting, self.compact_animating()))
    }

    /// Relógio do mascote (s, dá a volta a cada hora).
    pub fn clock(&self) -> f32 {
        self.mascot_t
    }

    /// A ilha fechada precisa animar: dormindo (limite esgotado, por horas)
    /// o mascote fica parado, para não gastar CPU em repouso.
    pub fn compact_animating(&self) -> bool {
        self.compact_pose().is_some_and(|p| p != Pose::Sleeping) || self.has_slimes()
    }

    /// Duas ou mais sessões: um pet para cada (o mesmo que `slimes_of` não
    /// vazio, sem montar a lista, que roda várias vezes por quadro).
    fn has_slimes(&self) -> bool {
        self.combined
            .as_ref()
            .is_some_and(|stats| stats.sessions.len() >= 2)
    }

    fn pose_of(&self, stats: &AgentStats) -> Option<Pose> {
        if self.petted.is_some_and(|at| at.elapsed() < PETTED) {
            return Some(Pose::Petted);
        }
        let exhausted = self.limits(stats.provider).is_some_and(Limits::exhausted);
        Some(pets::stats_pose(stats, exhausted, Local::now()))
    }

    /// Com duas ou mais sessões em andamento, um slime para cada; senão,
    /// vazio e vale o mascote único.
    fn slimes_of(&self, stats: &AgentStats) -> Vec<Slime> {
        let list: Vec<Slime> = stats
            .sessions
            .iter()
            .enumerate()
            .map(|(i, session)| Slime {
                key: pets::key(session).to_owned(),
                pose: pets::session_pose(session),
                provider: session.provider,
                project: session.project.clone(),
                tint: pets::tint(
                    session.provider,
                    self.pets.tint(pets::key(session)).unwrap_or(i),
                ),
                ended: session.ended,
                since: session.since,
                output: session.turn_output,
            })
            .collect();
        if list.len() < 2 {
            return Vec::new();
        }
        // Cada pet no lugar em que chegou; quem espera aprovação nunca fica de fora.
        let mut list = list;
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

    /// `ended`: quando a sessão encerrou, para a despedida contar dali.
    fn mascot(
        &self,
        pose: Pose,
        scale: f32,
        alpha: f32,
        body: (Provider, Color),
        ended: Option<SystemTime>,
        key: &str,
    ) -> Element<'static, Message> {
        let (w, h) = mascot::size(scale);
        canvas(self.mascot_program(pose, alpha, body, ended, key))
            .width(Length::Fixed(w))
            .height(Length::Fixed(h))
            .into()
    }

    fn mascot_program(
        &self,
        pose: Pose,
        alpha: f32,
        (provider, body): (Provider, Color),
        ended: Option<SystemTime>,
        key: &str,
    ) -> Mascot {
        let t = match (self.petted, ended) {
            // O carinho conta do clique: o coração sempre sobe do começo.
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
        };
        Mascot {
            provider,
            pose,
            t,
            body,
            alpha,
            tired: self.limits(provider).is_some_and(Limits::nearly_out),
            night: pets::is_night(Local::now()),
        }
    }
}

fn caption(value: String, color: Color) -> widget::Text<'static, cosmic::Theme> {
    text::caption(value)
        .class(cosmic::theme::Text::Color(color))
        .ellipsize(ONE_LINE)
}

pub fn view(state: &State, alpha: f32) -> Element<'_, Message> {
    let Some(stats) = state.stats(state.selected) else {
        return widget::Space::new().into();
    };
    let now = Local::now();
    let today = now.date_naive();
    let dim = white(0.55 * alpha);
    let accent = Color {
        a: alpha,
        ..mascot::body_color(state.selected)
    };

    // Plano: sessão e semana, com o tracinho do ritmo.
    let limits = state.limits(state.selected);
    let exhausted = limits.filter(|l| l.exhausted());
    let mut plan: Vec<Element<'_, Message>> = exhausted
        .map(|_| badge("esgotado", RED, alpha))
        .into_iter()
        .collect();
    match limits {
        Some(limits) => {
            let codex = state.selected == Provider::Codex;
            plan.push(limit_meter(
                if codex { "Principal" } else { "Sessão" },
                limits.session.as_ref(),
                accent,
                now,
                alpha,
            ));
            plan.push(limit_meter(
                if codex { "Adicional" } else { "Semana" },
                limits.week.as_ref(),
                accent,
                now,
                alpha,
            ));
        }
        None => {
            // Sem limites: ícone, título e o motivo, no meio do cartão.
            let note = if state.selected == Provider::Claude
                && (state.limits_fetching || state.limits_at.is_none())
            {
                "consultando…"
            } else if state.selected == Provider::Claude
                && state.unavailable == Some(claude::Unavailable::NoCli)
            {
                "requer o Claude Code CLI"
            } else if state.selected == Provider::Claude
                && state.unavailable == Some(claude::Unavailable::Login)
            {
                "faça login: claude auth login"
            } else if state.selected == Provider::Codex {
                // Vêm dos logs do Codex; depois do reset, o último valor já não vale.
                "aparecem ao usar o Codex"
            } else {
                "indisponíveis no momento"
            };
            plan.push(
                column::with_children(vec![
                    crate::view::tinted_icon(
                        include_bytes!("../assets/icons/ilha-gauge-symbolic.svg"),
                        24,
                        white(crate::ds::INK_FAINT),
                        alpha,
                    ),
                    widget::Space::new().height(4).into(),
                    text::body("Limites")
                        .size(crate::ds::TEXT_BODY)
                        .line_height(1.2)
                        .font(cosmic::font::semibold())
                        .class(cosmic::theme::Text::Color(white(crate::ds::INK * alpha)))
                        .into(),
                    text::body(note)
                        .size(crate::ds::TEXT_SMALL)
                        .line_height(1.2)
                        .class(cosmic::theme::Text::Color(dim))
                        .into(),
                ])
                .align_x(Alignment::Center)
                .width(Length::Fill)
                .into(),
            );
        }
    }
    // 2 px em cima: a fonte reserva espaço embaixo da última linha, e o bloco
    // centrado parecia alto no cartão (16 em cima, 19 embaixo, medido).
    let plan = column::with_children(plan)
        .spacing(if exhausted.is_some() { 4 } else { 10 })
        .padding(cosmic::iced::padding::top(2))
        .width(Length::Fill);

    // Agora: o mascote e o que ele está fazendo.
    let ago = if stats.active || stats.waiting {
        "agora".to_owned()
    } else {
        stats
            .last_activity
            .map(|t| claude::fmt_ago(now - t))
            .unwrap_or_else(|| "sem atividade".to_owned())
    };
    let pose = state.pose().unwrap_or(Pose::Idle);
    let status = if let Some(label) = pets::pose_label(pose) {
        let color = if pose == Pose::Waiting {
            Color {
                a: alpha,
                ..crate::ds::AMBER
            }
        } else {
            crate::ds::colored_ink(accent, alpha)
        };
        text::heading(label)
            .size(crate::ds::TEXT_BODY)
            .class(cosmic::theme::Text::Color(color))
            .ellipsize(ONE_LINE)
    } else if let Some(limits) = exhausted {
        // Dormindo até a janela esgotada zerar.
        let until = [&limits.session, &limits.week]
            .into_iter()
            .flatten()
            .find(|w| w.percent >= 100)
            .and_then(|w| w.resets)
            .map_or_else(
                || "dormindo".to_owned(),
                |r| format!("dormindo até {}", claude::fmt_when(r, now)),
            );
        text::heading(until)
            .size(crate::ds::TEXT_BODY)
            .class(cosmic::theme::Text::Color(white(0.95 * alpha)))
            .ellipsize(ONE_LINE)
    } else {
        text::heading(match pose {
            Pose::Bored => "de bobeira",
            Pose::Napping => "cochilando",
            _ => "parado",
        })
        .size(crate::ds::TEXT_BODY)
        .class(cosmic::theme::Text::Color(white(0.95 * alpha)))
    };
    let project = stats.session.as_ref().map_or_else(
        || ago.clone(),
        |session| format!("{} · {ago}", session.project),
    );
    let slimes = state.slimes_of(stats);
    let agora: Element<'_, Message> = if slimes.is_empty() {
        let mut items = Vec::new();
        if let Some(pose) = state.pose() {
            let body = (state.selected, mascot::body_color(state.selected));
            // Clique: carinho (pulinho com coração).
            items.push(
                mouse_area(
                    container(state.mascot(pose, MASCOT_BIG, alpha, body, stats.leaving, PAGE_KEY))
                        .padding(Padding {
                            left: mascot::center_inset(MASCOT_BIG),
                            ..Padding::ZERO
                        }),
                )
                .on_press(Message::PetMascot)
                .interaction(mouse::Interaction::Pointer)
                .into(),
            );
        }
        // Estado em destaque e, colado nele, o projeto e o tempo.
        items.push(
            column::with_children(vec![status.into(), caption(project, dim).into()])
                .spacing(2)
                .align_x(Alignment::Center)
                .into(),
        );
        column::with_children(items)
            .spacing(6)
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .into()
    } else {
        // Várias sessões: um slime por sessão, com o projeto embaixo (âmbar
        // se ela espera você).
        row::with_children(
            slimes
                .into_iter()
                .map(|slime| {
                    let color = if slime.pose == Pose::Waiting {
                        Color {
                            a: alpha,
                            ..crate::ds::AMBER
                        }
                    } else {
                        dim
                    };
                    let mut items = vec![
                        state.mascot(
                            slime.pose,
                            MASCOT_MULTI,
                            alpha,
                            (slime.provider, slime.tint),
                            slime.ended,
                            &slime.key,
                        ),
                        caption(slime.project, color).into(),
                    ];
                    if let Some(since) = slime.since {
                        let elapsed = claude::fmt_elapsed(since.elapsed().unwrap_or_default());
                        let turn = match slime.output {
                            0 => elapsed,
                            output => format!("{elapsed} · ↓ {}", tokens(output)),
                        };
                        items.push(caption(turn, dim).font(cosmic::font::mono()).into());
                    }
                    column::with_children(items)
                        .spacing(4)
                        .width(Length::Fill)
                        .align_x(Alignment::Center)
                        .into()
                })
                .collect::<Vec<Element<'_, Message>>>(),
        )
        .spacing(4)
        .width(Length::Fill)
        .into()
    };

    // Tendência: barras dos últimos 7 dias, hoje na cor do agente.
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
    let bars = row::with_children(
        days.iter()
            .map(|d| {
                let fraction = stats.day(*d).total() as f32 / max as f32;
                let color = if *d == today {
                    accent
                } else {
                    white(
                        if state.trend_hover == Some(*d) {
                            0.45
                        } else {
                            0.22
                        } * alpha,
                    )
                };
                mouse_area(trend_bar(fraction, color, weekday_letter(*d), dim))
                    .on_enter(Message::TrendHover(*d, true))
                    .on_exit(Message::TrendHover(*d, false))
                    .interaction(mouse::Interaction::Pointer)
                    .into()
            })
            .collect::<Vec<Element<'_, Message>>>(),
    );
    // Com o cursor numa barra, o título mostra o total daquele dia.
    let shown = state
        .trend_hover
        .filter(|d| days.contains(d))
        .unwrap_or(today);
    let usage = column::with_children(vec![
        row::with_children(vec![
            text::title3(tokens(stats.day(shown).total()))
                .class(cosmic::theme::Text::Color(white(0.95 * alpha)))
                .into(),
            caption(day_label(shown, today), dim).into(),
        ])
        .spacing(6)
        .align_y(Alignment::Center)
        .into(),
        bars.into(),
    ])
    .spacing(8)
    .width(Length::Fill);

    // Três cartões: agora, plano e uso.
    let details = row::with_children(vec![
        card(agora, alpha)
            .center_y(Length::Fill)
            .width(Length::Fixed(NOW_W))
            .into(),
        card(plan, alpha)
            .center_y(Length::Fill)
            .width(Length::Fill)
            .into(),
        card(usage, alpha)
            .center_y(Length::Fill)
            .width(Length::Fixed(USAGE_W))
            .into(),
    ])
    .spacing(10)
    .height(Length::Fill);
    let selector = row::with_children(
        [Provider::Claude, Provider::Codex]
            .into_iter()
            .map(|provider| {
                let selected = provider == state.selected;
                let available = state.stats(provider).is_some();
                let ink = if !available {
                    0.3 * alpha
                } else if selected {
                    alpha
                } else {
                    0.55 * alpha
                };
                let color = crate::ds::colored_ink(mascot::body_color(provider), ink);
                let style = move |highlighted: bool| button::Style {
                    background: highlighted.then(|| white(0.12 * alpha).into()),
                    border_radius: 16.0.into(),
                    ..Default::default()
                };
                // Mesmo chip das saídas do Mixer: 22 de altura, texto no meio
                // (a Poppins sobe 1 px sem o respiro de cima).
                button::custom(
                    cosmic::widget::container(
                        text::caption(provider.label()).class(cosmic::theme::Text::Color(color)),
                    )
                    .padding(cosmic::iced::padding::top(2))
                    .center_y(cosmic::iced::Length::Fill),
                )
                .height(22)
                .padding([0, 10])
                .on_press_maybe(available.then_some(Message::SelectAgent(provider)))
                .class(cosmic::theme::Button::Custom {
                    active: Box::new(move |_, _| style(selected)),
                    disabled: Box::new(move |_| style(false)),
                    hovered: Box::new(move |_, _| style(true)),
                    pressed: Box::new(move |_, _| style(true)),
                })
                .into()
            })
            .collect::<Vec<Element<'_, Message>>>(),
    )
    .spacing(4);
    column::with_children(vec![selector.into(), details.into()])
        .spacing(8)
        .into()
}

/// Uma janela do plano: nome, tempo até zerar, % e a barra com o ritmo.
fn limit_meter(
    label: &'static str,
    window: Option<&claude::Window>,
    accent: Color,
    now: DateTime<Local>,
    alpha: f32,
) -> Element<'static, Message> {
    let dim = white(0.55 * alpha);
    let track = white(0.12 * alpha);
    // Linhas a 1.2: com a altura padrão os dois medidores não cabiam no
    // cartão e estouravam embaixo (margem de 18 em cima e 8 embaixo).
    let name = text::body(label)
        .line_height(1.2)
        .class(cosmic::theme::Text::Color(white(0.95 * alpha)));
    let Some(window) = window.filter(|window| window.is_current(now)) else {
        let head = row::with_children(vec![
            name.into(),
            widget::Space::new().width(Length::Fill).into(),
            caption("aguardando dados".to_owned(), dim).into(),
        ])
        .spacing(4)
        .align_y(Alignment::Center);
        return column::with_children(vec![
            head.into(),
            meter_bar(Meter::single(0.0, Color::TRANSPARENT, track)),
        ])
        .into();
    };
    let mut head = vec![name.into()];
    head.push(widget::Space::new().width(Length::Fill).into());
    head.push(
        text::heading(format!("{}%", window.percent))
            .line_height(1.2)
            .class(cosmic::theme::Text::Color(white(0.95 * alpha)))
            .into(),
    );
    let color = if window.percent >= 90 {
        Color { a: alpha, ..RED }
    } else {
        accent
    };
    let bar = Meter::single(f32::from(window.percent.min(100)) / 100.0, color, track);
    let mut lines = vec![
        row::with_children(head)
            .spacing(4)
            .align_y(Alignment::Center)
            .into(),
        meter_bar(bar),
    ];
    if let Some(left) = window.left(now) {
        lines.push(
            caption(format!("renova em {}", claude::fmt_left(left)), dim)
                .line_height(1.2)
                .into(),
        );
    }
    column::with_children(lines).spacing(5).into()
}

fn meter_bar(bar: Meter) -> Element<'static, Message> {
    canvas(bar)
        .width(Length::Fill)
        .height(Length::Fixed(meter::HEIGHT))
        .into()
}

/// Etiqueta arredondada (ex.: "esgotado") na cor `color`.
fn badge(label: &'static str, color: Color, alpha: f32) -> Element<'static, Message> {
    container(
        text::caption(label).class(cosmic::theme::Text::Color(crate::ds::colored_ink(
            color, alpha,
        ))),
    )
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
    // Dia sem uso: traço fino e apagado. Com uso, ao menos 6 px: perto de um
    // dia muito maior, ficava no mínimo e igual aos dias vazios.
    let (height, color) = if fraction > 0.0 {
        ((TREND_HEIGHT * fraction).max(6.0).round(), color)
    } else {
        (
            2.0,
            Color {
                a: color.a * 0.5,
                ..color
            },
        )
    };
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
    column::with_children(vec![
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

/// "hoje", "ontem" ou o dia da semana ("terça-feira").
fn day_label(day: NaiveDate, today: NaiveDate) -> String {
    match (today - day).num_days() {
        0 => "hoje".to_owned(),
        1 => "ontem".to_owned(),
        _ => crate::calendar::weekday_name(day).to_owned(),
    }
}

/// Tokens em pt-BR: "12,8M".
fn tokens(n: u64) -> String {
    claude::fmt_tokens(n).replace('.', ",")
}

fn weekday_letter(day: NaiveDate) -> &'static str {
    crate::calendar::WEEKDAYS[day.weekday().num_days_from_sunday() as usize]
}

/// Ilha fechada: o mascote (ou um pet por sessão) à esquerda e, à direita,
/// há quanto tempo trabalha ou bolinhas com várias sessões trabalhando.
pub fn compact(state: &State, alpha: f32) -> Element<'_, Message> {
    let Some(stats) = state.combined.as_ref() else {
        return widget::Space::new().into();
    };
    let slimes = state.slimes_of(stats);
    let mut items: Vec<Element<'_, Message>> = if slimes.is_empty() {
        let Some(pose) = state.compact_pose() else {
            return widget::Space::new().into();
        };
        vec![state.mascot(
            pose,
            MASCOT_SMALL,
            alpha,
            (stats.provider, mascot::body_color(stats.provider)),
            stats.leaving,
            COMPACT_KEY,
        )]
    } else {
        slimes
            .iter()
            .map(|s| {
                state.mascot(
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
    let pets = items.len() as f32 * (mascot::size(MASCOT_SMALL).0 + PILL_SPACING);
    items.push(widget::Space::new().width(Length::Fill).into());
    let turns: Vec<_> = stats
        .sessions
        .iter()
        .filter(|s| pets::is_working(pets::session_pose(s)))
        .collect();
    let working: Vec<(Provider, bool)> = turns.iter().map(|s| (s.provider, s.waiting)).collect();
    if let Some(colors) = pets::dot_colors(&working, crate::ds::AMBER) {
        // Duas ou mais trabalhando: tempo e tokens não diriam de quem são.
        let (w, h) = mascot::dots_size();
        items.push(
            canvas(mascot::Dots {
                colors,
                t: state.mascot_t,
                alpha,
            })
            .width(Length::Fixed(w))
            .height(Length::Fixed(h))
            .into(),
        );
    } else if let Some(turn) = turns
        .iter()
        .filter(|s| s.since.is_some())
        .min_by_key(|s| s.since)
    {
        // Uma só trabalhando: de qual projeto e há quanto tempo (os tokens
        // ficam na aba Agents).
        let elapsed = claude::fmt_elapsed(
            turn.since
                .and_then(|since| since.elapsed().ok())
                .unwrap_or_default(),
        );
        let color = if stats.waiting {
            crate::ds::AMBER
        } else {
            mascot::body_color(stats.provider)
        };
        items.push(
            container(
                text::caption(turn.project.clone())
                    .size(crate::ds::TEXT_LABEL)
                    .ellipsize(ONE_LINE)
                    .class(cosmic::theme::Text::Color(Color {
                        a: 0.55 * alpha,
                        ..Color::WHITE
                    })),
            )
            // O tempo nunca perde o lugar dele para um nome comprido.
            .max_width(
                (crate::ds::pill_width()
                    - pill_pet_inset()
                    - crate::ds::PILL_RIGHT
                    - pets
                    - ELAPSED_ROOM)
                    .min(PROJECT_MAX),
            )
            .into(),
        );
        items.push(
            container(text::caption("·").size(crate::ds::TEXT_LABEL).class(
                cosmic::theme::Text::Color(Color {
                    a: 0.3 * alpha,
                    ..Color::WHITE
                }),
            ))
            .padding([0, 4])
            .into(),
        );
        items.push(
            text::caption(elapsed)
                .size(crate::ds::TEXT_LABEL)
                .font(cosmic::font::mono())
                .class(cosmic::theme::Text::Color(crate::ds::colored_ink(
                    color, alpha,
                )))
                .into(),
        );
    }
    row::with_children(items)
        .spacing(PILL_SPACING)
        .width(crate::ds::pill_width())
        .padding(cosmic::iced::Padding {
            left: pill_pet_inset(),
            ..crate::ds::pill_padding(0.0)
        })
        .align_y(Alignment::Center)
        .into()
}

/// Mascote da bolinha ao lado da ilha fechada (a pílula está com o timer ou a
/// mídia). Uma pose só: o detalhe de cada sessão fica na aba.
pub fn bubble(state: &State, alpha: f32) -> Element<'_, Message> {
    let Some(stats) = state.combined.as_ref() else {
        return widget::Space::new().into();
    };
    let pose = state
        .compact_pose()
        .or_else(|| state.slimes_of(stats).first().map(|s| s.pose));
    let Some(pose) = pose else {
        return widget::Space::new().into();
    };
    let program = state.mascot_program(
        pose,
        alpha,
        (stats.provider, mascot::body_color(stats.provider)),
        stats.leaving,
        COMPACT_KEY,
    );
    container(
        canvas(BodyOnly(program))
            .width(BUBBLE_BODY)
            .height(BUBBLE_BODY),
    )
    .clip(true)
    .into()
}

/// Pet na escala do compacto num espaço do tamanho do corpo: desenha só o
/// corpo, sem o balão de ação.
struct BodyOnly(Mascot);

impl canvas::Program<Message, cosmic::Theme, cosmic::Renderer> for BodyOnly {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &cosmic::Renderer,
        _theme: &cosmic::Theme,
        bounds: cosmic::iced::Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry<cosmic::Renderer>> {
        self.0.body(renderer, bounds, BUBBLE_SCALE)
    }
}

/// Aviso na ilha fechada quando uma sessão termina ou pede aprovação.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub summary: String,
    pub project: String,
    pub pose: Pose,
    pub provider: Provider,
    /// Sessão do Claude Desktop/Codex app (e não de um terminal).
    pub desktop: bool,
    key: String,
    tint: Color,
}

/// Compara com os dados anteriores, sessão por sessão: uma terminar
/// enquanto outra trabalha também avisa.
fn notice(before: Option<&AgentStats>, stats: &AgentStats) -> Option<Notice> {
    // Sem dados anteriores (partida da ilha), nada é novidade.
    let before = before?;
    let was = |id: &str| before.sessions.iter().find(|s| s.id == id);
    stats.sessions.iter().find_map(|s| {
        let prev = was(&s.id);
        let (summary, pose) = if s.waiting && !prev.is_some_and(|p| p.waiting) {
            (
                format!("{} precisa de você", s.provider.label()),
                Pose::Waiting,
            )
        } else if s.celebrating && !s.waiting && !prev.is_some_and(|p| p.celebrating) {
            (
                format!("{} terminou", s.provider.label()),
                Pose::Celebrating,
            )
        } else {
            return None;
        };
        Some(Notice {
            summary,
            project: s.project.clone(),
            pose,
            provider: s.provider,
            desktop: s.desktop,
            key: pets::key(s).to_owned(),
            tint: mascot::body_color(s.provider),
        })
    })
}

/// Você já está olhando a sessão: o terminal/editor (sessão de terminal) ou
/// o app do agente (sessão do app). `exe`: executável em primeiro plano,
/// minúsculo e sem `.exe`.
pub fn watching(notice: &Notice, exe: &str) -> bool {
    let desktop_app = match notice.provider {
        Provider::Claude => exe == "claude",
        Provider::Codex => exe.contains("codex") || exe.contains("chatgpt"),
    };
    if notice.desktop {
        return desktop_app;
    }
    !desktop_app
        && [
            "windowsterminal",
            "openconsole",
            "conhost",
            "cmd",
            "powershell",
            "pwsh",
            "wezterm",
            "alacritty",
            "mintty",
            "code",
            "cursor",
            "windsurf",
            "idea",
            "pycharm",
            "rustrover",
        ]
        .iter()
        .any(|t| exe == *t || exe.starts_with(&format!("{t}64")))
}

pub fn notice_view<'a>(state: &State, notice: &'a Notice, alpha: f32) -> Element<'a, Message> {
    let color = if notice.pose == Pose::Waiting {
        crate::ds::AMBER
    } else {
        mascot::body_color(notice.provider)
    };
    row::with_children(vec![
        state.mascot(
            notice.pose,
            MASCOT_SMALL,
            alpha,
            (notice.provider, notice.tint),
            None,
            &notice.key,
        ),
        text::body(notice.summary.as_str())
            .size(crate::ds::TEXT_BODY)
            .ellipsize(ONE_LINE)
            .class(cosmic::theme::Text::Color(white(alpha)))
            .width(Length::Fill)
            .into(),
        container(
            text::caption(notice.project.as_str())
                .size(crate::ds::TEXT_SMALL)
                .ellipsize(ONE_LINE)
                .class(cosmic::theme::Text::Color(crate::ds::colored_ink(
                    color, alpha,
                ))),
        )
        .max_width(NOTICE_PROJECT_MAX)
        .into(),
    ])
    .spacing(8)
    .width(crate::ds::pill_width())
    .padding(cosmic::iced::Padding {
        left: pill_pet_inset().max(12.0),
        ..crate::ds::pill_padding(0.0)
    })
    .align_y(Alignment::Center)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::LiveSession;

    fn stats(sessions: Vec<LiveSession>) -> AgentStats {
        AgentStats {
            sessions,
            ..Default::default()
        }
    }

    fn session(id: &str, celebrating: bool, waiting: bool) -> LiveSession {
        LiveSession {
            id: id.into(),
            project: "ilha".into(),
            celebrating,
            waiting,
            ..Default::default()
        }
    }

    #[test]
    fn avisa_so_na_mudanca_de_estado() {
        let working = stats(vec![session("a", false, false)]);
        let done = stats(vec![session("a", true, false)]);
        // Na partida não há "antes": nada é novidade.
        assert_eq!(notice(None, &done), None);
        let n = notice(Some(&working), &done).unwrap();
        assert_eq!(n.summary, "Claude terminou");
        assert_eq!(n.pose, Pose::Celebrating);
        // Continuar comemorando não avisa de novo.
        assert_eq!(notice(Some(&done), &done), None);
        let waiting = stats(vec![session("a", false, true)]);
        assert_eq!(
            notice(Some(&working), &waiting).unwrap().pose,
            Pose::Waiting
        );
    }

    #[test]
    fn outra_sessao_terminando_avisa() {
        let before = stats(vec![session("a", false, false), session("b", false, false)]);
        let after = stats(vec![session("a", false, false), session("b", true, false)]);
        assert_eq!(notice(Some(&before), &after).unwrap().key, "b");
    }

    #[test]
    fn trend_title_names_the_hovered_day() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        assert_eq!(day_label(today, today), "hoje");
        assert_eq!(day_label(today - chrono::Days::new(1), today), "ontem");
        assert_eq!(
            day_label(today - chrono::Days::new(2), today),
            "terça-feira"
        );
    }

    #[test]
    fn has_slimes_matches_the_slime_list() {
        for n in 0..5 {
            let ids = ["a", "b", "c", "d", "e"];
            let state = State {
                combined: Some(stats(
                    ids[..n]
                        .iter()
                        .map(|id| session(id, false, false))
                        .collect(),
                )),
                ..State::default()
            };
            let combined = state.combined.as_ref().unwrap();
            assert_eq!(
                state.has_slimes(),
                !state.slimes_of(combined).is_empty(),
                "{n}"
            );
        }
    }

    #[test]
    fn olhando_a_sessao() {
        let mut n = notice(
            Some(&stats(vec![session("a", false, false)])),
            &stats(vec![session("a", true, false)]),
        )
        .unwrap();
        assert!(watching(&n, "windowsterminal"));
        assert!(watching(&n, "code"));
        assert!(!watching(&n, "chrome"));
        // O app do Claude não é o terminal da sessão de CLI.
        assert!(!watching(&n, "claude"));
        n.desktop = true;
        assert!(watching(&n, "claude"));
        assert!(!watching(&n, "windowsterminal"));
    }
}
