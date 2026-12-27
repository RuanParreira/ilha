//! Calendário mensal e agenda do dia.

use chrono::{Datelike, Local, Months, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use cosmic::Element;
use cosmic::iced::{Alignment, Border, Color, Length};
use cosmic::widget::{self, button, column, container, icon, row, text};

use crate::agenda::{self, Agenda};
use crate::app::{Ilha, Message};
use crate::ds::white;
use crate::view::{field, hidden_scrollbar, pill};
use crate::{calendar, ds};

/// Hora do aviso dos compromissos de dia todo.
const MORNING: NaiveTime = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
const DEFAULT_LEAD: u16 = 10;
const LEADS: [u16; 5] = [10, 15, 30, 5, 0];

/// Aviso de compromisso para a ilha fechada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Alert {
    Soon { title: String, minutes: i64 },
    Now(String),
    Today(String),
}

pub struct State {
    pub month: NaiveDate,
    pub picked: NaiveDate,
    pub agenda: Agenda,
    pub draft_title: String,
    pub draft_time: String,
    pub bad_time: bool,
    /// Formulário de novo compromisso aberto (fechado, só o convite "+").
    pub composing: bool,
    /// Rolagem da lista de compromissos do dia (0 = topo, 1 = fim).
    pub scroll: f32,
    pub storage_error: Option<String>,
    path: Option<std::path::PathBuf>,
    load_failed: bool,
    reminded_until: NaiveDateTime,
    /// Último dia cujos compromissos de dia todo já foram avisados.
    day_announced: NaiveDate,
    /// Antecedência (min) do próximo compromisso; 0 = sem aviso antes.
    pub lead: u16,
}

impl State {
    pub fn new(today: NaiveDate) -> Self {
        Self {
            month: calendar::month_start(today, 0),
            picked: today,
            agenda: Agenda::default(),
            draft_title: String::new(),
            draft_time: String::new(),
            bad_time: false,
            composing: false,
            scroll: 0.0,
            storage_error: None,
            path: None,
            load_failed: false,
            reminded_until: today.and_hms_opt(0, 0, 0).unwrap(),
            day_announced: today.pred_opt().unwrap_or(today),
            lead: DEFAULT_LEAD,
        }
    }

    pub fn load(&mut self) {
        self.reminded_until = Local::now().naive_local();
        let Some(path) = crate::store::data_path("agenda.json") else {
            self.load_failed = true;
            self.storage_error = Some("A pasta de dados do usuário está indisponível.".into());
            return;
        };
        self.open_path(path);
    }

    fn open_path(&mut self, path: std::path::PathBuf) {
        let result = Agenda::load_from(&path);
        self.path = Some(path);
        match result {
            Ok(agenda) => {
                self.agenda = agenda;
                self.load_failed = false;
                self.storage_error = None;
            }
            Err(_) => {
                self.load_failed = true;
                self.storage_error = Some(
                    "Não foi possível abrir a agenda. O arquivo existente foi preservado.".into(),
                );
            }
        }
    }

    pub fn today(&mut self, today: NaiveDate) {
        self.month = calendar::month_start(today, 0);
        self.picked = today;
        self.bad_time = false;
    }

    fn save(&mut self, agenda: Agenda) -> bool {
        if self.load_failed {
            return false;
        }
        let result = self
            .path
            .as_ref()
            .ok_or_else(|| std::io::Error::other("pasta de dados indisponível"))
            .and_then(|path| agenda.save_to(path));
        match result {
            Ok(()) => {
                self.agenda = agenda;
                self.storage_error = None;
                true
            }
            Err(_) => {
                self.storage_error = Some(
                    "Não foi possível salvar. Seus dados e o texto digitado foram preservados."
                        .into(),
                );
                false
            }
        }
    }

    pub fn add(&mut self) {
        let title = self.draft_title.trim();
        if title.is_empty() {
            return;
        }
        let Some(time) = self.time() else {
            self.bad_time = true;
            return;
        };
        let mut agenda = self.agenda.clone();
        agenda.add(agenda::Entry {
            date: self.picked,
            time,
            title: title.to_owned(),
            lead: self.draft_lead(),
        });
        if self.save(agenda) {
            self.draft_title.clear();
            self.draft_time.clear();
            self.bad_time = false;
            self.composing = false;
            self.lead = DEFAULT_LEAD;
        }
    }

    /// Cancelar descarta o rascunho: reabrir o "+" começa limpo.
    pub fn cancel(&mut self) {
        self.composing = false;
        self.draft_title.clear();
        self.draft_time.clear();
        self.bad_time = false;
        self.lead = DEFAULT_LEAD;
    }

    pub fn toggle_time(&mut self, now: NaiveTime) {
        self.draft_time = if self.draft_time.is_empty() {
            format!("{:02}:{:02}", now.hour(), now.minute())
        } else {
            String::new()
        };
        self.bad_time = false;
    }

    fn time(&self) -> Option<Option<NaiveTime>> {
        if let Some((hour, minute)) = self.draft_time.split_once(':')
            && (hour.is_empty() || minute.is_empty())
        {
            return None;
        }
        agenda::parse_time(&self.draft_time)
    }

    pub fn edit_time(&mut self, hours: bool, value: String) {
        if self.draft_time.is_empty()
            || value.len() > 2
            || !value.bytes().all(|byte| byte.is_ascii_digit())
        {
            return;
        }
        if !value.is_empty()
            && !value
                .parse::<u32>()
                .is_ok_and(|number| number <= if hours { 23 } else { 59 })
        {
            return;
        }
        let (hour, minute) = self.draft_time.split_once(':').unwrap_or(("", ""));
        self.draft_time = if hours {
            format!("{value}:{minute}")
        } else {
            format!("{hour}:{value}")
        };
        self.bad_time = false;
    }

    pub fn remove(&mut self, entry: &agenda::Entry) {
        let mut agenda = self.agenda.clone();
        agenda.remove(entry);
        self.save(agenda);
    }

    pub fn reminders(&mut self, now: NaiveDateTime) -> Vec<Alert> {
        let since = self.reminded_until.max(now - chrono::TimeDelta::minutes(5));
        self.reminded_until = now;
        let mut alerts: Vec<Alert> = self
            .agenda
            .due_entries(since, now)
            .into_iter()
            .map(|(entry, starts)| {
                if starts {
                    Alert::Now(entry.title.clone())
                } else {
                    Alert::Soon {
                        title: entry.title.clone(),
                        minutes: entry.heads_up().num_minutes(),
                    }
                }
            })
            .collect();
        // Dia todo: um aviso de manhã (ou ao ligar o PC depois disso).
        let today = now.date();
        if now.time() >= MORNING && self.day_announced < today {
            self.day_announced = today;
            alerts.extend(
                self.agenda
                    .on(today)
                    .filter(|entry| entry.time.is_none())
                    .map(|entry| Alert::Today(entry.title.clone())),
            );
        }
        alerts
    }

    /// Próximo instante em que `reminders` terá algo: a ilha aperta o tique
    /// perto dele, para avisar no segundo certo sem conferir o tempo todo.
    pub fn next_alert(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        let today = now.date();
        let all_day = |day: NaiveDate| self.agenda.on(day).any(|entry| entry.time.is_none());
        let morning = (self.day_announced < today && all_day(today))
            .then(|| today.and_time(MORNING).max(now));
        let tomorrow = today
            .succ_opt()
            .filter(|day| all_day(*day))
            .map(|day| day.and_time(MORNING));
        [
            self.agenda.next_alert(self.reminded_until),
            morning,
            tomorrow,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Antecedência escolhida no formulário; a padrão não é gravada.
    fn draft_lead(&self) -> Option<u16> {
        (!self.draft_time.is_empty() && self.lead != DEFAULT_LEAD).then_some(self.lead)
    }

    /// Ciclo do chip de antecedência: 10 → 15 → 30 → 5 → sem aviso → 10.
    pub fn cycle_lead(&mut self) {
        let at = LEADS
            .iter()
            .position(|lead| *lead == self.lead)
            .unwrap_or(0);
        self.lead = LEADS[(at + 1) % LEADS.len()];
    }

    pub fn shift(&mut self, delta: i32) {
        let months = Months::new(delta.unsigned_abs());
        let next = if delta < 0 {
            self.month.checked_sub_months(months)
        } else {
            self.month.checked_add_months(months)
        };
        if let Some(next) = next {
            let first = next.checked_sub_days(chrono::Days::new(u64::from(
                next.weekday().num_days_from_sunday(),
            )));
            if first
                .and_then(|first| first.checked_add_days(chrono::Days::new(41)))
                .is_some()
            {
                self.month = next;
            }
        }
    }
}

fn navigation(title: &'static str, message: Message, alpha: f32) -> Element<'static, Message> {
    button::custom(
        text::body(title)
            .size(crate::ds::TEXT_BODY)
            .class(cosmic::theme::Text::Color(white(0.7 * alpha))),
    )
    .padding([4, 8])
    .on_press(message)
    .class(cosmic::theme::Button::Transparent)
    .into()
}

/// Seta de navegação do mês (ícone de traço, como no mockup).
fn chevron(svg: &'static [u8], message: Message, alpha: f32) -> Element<'static, Message> {
    button::custom(crate::view::tinted_icon(svg, 14, white(ds::INK_DIM), alpha))
        .padding(4)
        .on_press(message)
        .class(cosmic::theme::Button::Transparent)
        .into()
}

pub fn view(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let today = Local::now().date_naive();
    let state = &ilha.calendar;
    let month = calendar::MONTHS[state.month.month0() as usize];
    let nav = row::with_children(vec![
        text::body(month[..1].to_uppercase() + &month[1..])
            .size(ds::TEXT_TITLE)
            .font(cosmic::font::semibold())
            .class(cosmic::theme::Text::Color(white(ds::INK * alpha)))
            .into(),
        text::body(state.month.year().to_string())
            .size(ds::TEXT_BODY)
            .class(cosmic::theme::Text::Color(white(ds::INK_FAINT * alpha)))
            .width(Length::Fill)
            .into(),
        button::custom(
            text::body("Hoje")
                .size(ds::TEXT_SMALL)
                .class(cosmic::theme::Text::Color(white(ds::INK_DIM * alpha))),
        )
        .padding([4, 6])
        .on_press(Message::CalendarToday)
        .class(cosmic::theme::Button::Transparent)
        .into(),
        chevron(
            include_bytes!("../assets/icons/ilha-chevron-left-symbolic.svg"),
            Message::CalendarMonth(-1),
            alpha,
        ),
        chevron(
            include_bytes!("../assets/icons/ilha-chevron-right-symbolic.svg"),
            Message::CalendarMonth(1),
            alpha,
        ),
    ])
    .spacing(6)
    .align_y(Alignment::Center)
    .height(32);
    let weekdays = row::with_children(
        calendar::WEEKDAYS
            .iter()
            .map(|day| {
                container(
                    text::caption(*day)
                        .size(crate::ds::TEXT_SMALL)
                        .class(cosmic::theme::Text::Color(white(0.45 * alpha))),
                )
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .into()
            })
            .collect::<Vec<_>>(),
    )
    .height(20);
    let mut rows: Vec<Element<'_, Message>> = vec![nav.into(), weekdays.into()];
    for week in calendar::grid(state.month) {
        rows.push(
            row::with_children(
                week.into_iter()
                    .map(|day| day_cell(day, state, today, alpha))
                    .collect::<Vec<_>>(),
            )
            .into(),
        );
    }
    let grid = column::with_children(rows).spacing(3).width(GRID_W);
    let number = if state.picked == today {
        Color {
            a: alpha,
            ..crate::ds::accent()
        }
    } else {
        white(alpha)
    };
    let head = row::with_children(vec![
        text::title1(state.picked.day().to_string())
            .size(crate::ds::TEXT_DISPLAY)
            .font(cosmic::font::semibold())
            .class(cosmic::theme::Text::Color(number))
            .into(),
        column::with_children(vec![
            text::body({
                let name = calendar::weekday_name(state.picked);
                name[..1].to_uppercase() + &name[1..]
            })
            .size(ds::TEXT_BODY)
            .line_height(1.2)
            .font(cosmic::font::semibold())
            .class(cosmic::theme::Text::Color(white(ds::INK * alpha)))
            .into(),
            text::body(format!(
                "{} de {}",
                calendar::MONTHS[state.picked.month0() as usize],
                state.picked.year()
            ))
            .size(ds::TEXT_SMALL)
            .line_height(1.2)
            .class(cosmic::theme::Text::Color(white(ds::INK_DIM * alpha)))
            .into(),
        ])
        .into(),
    ])
    .spacing(10)
    .align_y(Alignment::Center);
    // "+ Novo" no canto do cabeçalho do dia; escrevendo, o campo fica embaixo.
    let new = {
        let look = move |opacity: f32| button::Style {
            background: Some(
                Color {
                    a: opacity * alpha,
                    ..crate::ds::accent()
                }
                .into(),
            ),
            border_radius: 13.0.into(),
            ..Default::default()
        };
        button::custom(
            container(text::body("+ Novo").size(crate::ds::TEXT_LABEL).class(
                cosmic::theme::Text::Color(Color {
                    a: alpha,
                    ..crate::ds::accent()
                }),
            ))
            .center_y(Length::Fill),
        )
        .height(26)
        .padding([0, 12])
        .on_press_maybe(
            (!state.load_failed && !state.composing).then_some(Message::CalendarCompose(true)),
        )
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| look(0.12)),
            disabled: Box::new(move |_| look(0.06)),
            hovered: Box::new(move |_, _| look(0.2)),
            pressed: Box::new(move |_, _| look(0.26)),
        })
    };
    let head = row::with_children(vec![head.width(Length::Fill).into(), new.into()])
        .align_y(Alignment::Center);
    let entries: Vec<Element<'_, Message>> = state
        .agenda
        .on(state.picked)
        .map(|entry| event_card(entry, alpha))
        .collect();
    let empty = entries.is_empty();
    let entries_len = entries.len();
    let mut items: Vec<Element<'_, Message>> = vec![head.into()];
    if !empty {
        let shown = if state.composing { 2 } else { 3 };
        let height = events_height(entries_len, shown);
        let list = widget::scrollable(column::with_children(entries).spacing(EVENT_GAP))
            .direction(hidden_scrollbar())
            .on_scroll(|viewport| {
                let y = viewport.relative_offset().y;
                Message::CalendarScrolled(if y.is_finite() { y } else { 0.0 })
            })
            // Altura pelos cartões, até o limite: com um só, não sobra vão.
            .height(height)
            .width(Length::Fill);
        let mut parts = vec![list.into()];
        // Mais compromissos do que cabem: a barra fina avisa que dá para rolar.
        if entries_len > shown {
            parts.push(crate::view::scroll_bar(
                shown as f32 / entries_len as f32,
                state.scroll,
                true,
                Length::Fixed(height),
                alpha,
            ));
        }
        items.push(row::with_children(parts).spacing(6).into());
    }
    if empty {
        // Dia vazio: o aviso no meio do cartão (sem outro painel dentro dele).
        items.push(
            container(
                column::with_children(vec![
                    {
                        let mut handle = icon::from_svg_bytes(include_bytes!(
                            "../assets/icons/ilha-calendar-symbolic.svg"
                        ));
                        handle.symbolic = true;
                        handle
                    }
                    .icon()
                    .size(18)
                    .opacity(0.35 * alpha)
                    .into(),
                    text::body("Nenhum compromisso")
                        .size(crate::ds::TEXT_LABEL)
                        .class(cosmic::theme::Text::Color(white(0.5 * alpha)))
                        .into(),
                ])
                .spacing(6)
                .align_x(Alignment::Center),
            )
            .center(Length::Fill)
            .into(),
        );
    }
    if state.composing {
        items.push(composer(state, alpha));
    }
    let mut side = column::with_children(items)
        .spacing(8)
        .width(Length::Fill)
        .height(Length::Fill);
    if state.bad_time {
        side = side.push(
            text::caption("Preencha a hora e os minutos para definir o horário.")
                .size(crate::ds::TEXT_SMALL)
                .class(cosmic::theme::Text::Color(Color::from_rgba(
                    1.0, 0.4, 0.4, alpha,
                ))),
        );
    }
    if let Some(error) = &state.storage_error {
        side = side.push(text::caption(error).size(crate::ds::TEXT_SMALL).class(
            cosmic::theme::Text::Color(Color::from_rgba(1.0, 0.4, 0.4, alpha)),
        ));
    }
    row::with_children(vec![
        ds::card(grid, alpha).into(),
        ds::card(side, alpha).width(Length::Fill).into(),
    ])
    .spacing(ds::GAP)
    .height(Length::Fill)
    .into()
}

/// Campo do título, focado ao abrir o formulário.
pub fn title_id() -> widget::Id {
    widget::Id::new("agenda-titulo")
}

/// Altura da grade até a última semana do mês (navegação, dias da semana e
/// `weeks` linhas): a coluna da direita acompanha, e o painel do dia vazio
/// termina na última linha de dias, não na 6ª semana vazia.
fn grid_height(weeks: usize) -> f32 {
    32.0 + 20.0 + weeks as f32 * 28.0 + (weeks + 1) as f32 * 3.0
}

/// Semanas da grade com dias do mês (4 a 6).
fn weeks(month: NaiveDate) -> usize {
    calendar::grid(month)
        .iter()
        .filter(|week| week.iter().any(|day| day.month() == month.month()))
        .count()
}

/// Altura do conteúdo da página: a grade, com pelo menos 5 semanas para a
/// coluna do dia caber três compromissos e o botão (fevereiro pode ter 4).
pub fn content_height(state: &State) -> f32 {
    grid_height(weeks(state.month).max(5)) + 2.0 * f32::from(ds::PAD)
}
/// Largura da grade dentro do cartão do mês.
const GRID_W: f32 = 290.0;
const EVENT_HEIGHT: f32 = 36.0;
const EVENT_GAP: f32 = 4.0;

/// Altura da lista para `count` compromissos, até `max` deles (o resto rola).
fn events_height(count: usize, max: usize) -> f32 {
    let shown = count.min(max) as f32;
    (shown * (EVENT_HEIGHT + EVENT_GAP) - EVENT_GAP).max(0.0)
}

/// Compromisso como cartão: faixa no destaque, título com o horário embaixo e ×.
fn event_card(entry: &agenda::Entry, alpha: f32) -> Element<'_, Message> {
    let accent = container(widget::Space::new()).width(3).height(24).class(
        cosmic::theme::Container::custom(move |_| container::Style {
            background: Some(
                Color {
                    a: alpha,
                    ..crate::ds::accent()
                }
                .into(),
            ),
            border: Border {
                radius: 1.5.into(),
                ..Default::default()
            },
            ..Default::default()
        }),
    );
    container(
        row::with_children(vec![
            accent.into(),
            column::with_children(vec![
                text::body(&entry.title)
                    .size(ds::TEXT_BODY)
                    .line_height(1.2)
                    .font(cosmic::font::semibold())
                    .ellipsize(cosmic::iced::core::text::Ellipsize::End(
                        cosmic::iced::core::text::EllipsizeHeightLimit::Lines(1),
                    ))
                    .class(cosmic::theme::Text::Color(white(ds::INK * alpha)))
                    .into(),
                text::body(
                    entry
                        .time
                        .map_or_else(|| "Dia todo".into(), agenda::fmt_time),
                )
                .size(ds::TEXT_SMALL)
                .line_height(1.2)
                .class(cosmic::theme::Text::Color(white(ds::INK_DIM * alpha)))
                .into(),
            ])
            .width(Length::Fill)
            .into(),
            navigation("×", Message::CalendarRemove(entry.clone()), alpha),
        ])
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([0, 0, 0, 10])
    .height(EVENT_HEIGHT)
    .width(Length::Fill)
    .align_y(Alignment::Center)
    .class(cosmic::theme::Container::custom(move |_| {
        container::Style {
            background: Some(white(0.05 * alpha).into()),
            border: Border {
                radius: 10.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }))
    .into()
}

/// Formulário em uma pílula: título, relógio (com o horário colado nele) e ×.
/// Enter salva; não há botão de enviar.
fn composer(state: &State, alpha: f32) -> Element<'_, Message> {
    let timed = !state.draft_time.is_empty();
    let clock = button::custom(
        icon::from_svg_bytes(include_bytes!("../assets/icons/ilha-timer-symbolic.svg"))
            .icon()
            .size(14)
            .opacity(if timed { 0.95 } else { 0.45 } * alpha),
    )
    .padding(5)
    .on_press(Message::CalendarTimeToggle)
    .class(cosmic::theme::Button::Transparent);
    let mut time: Vec<Element<'_, Message>> = vec![clock.into()];
    if timed {
        let (hour, minute) = state.draft_time.split_once(':').unwrap_or(("", ""));
        time.extend([
            field("HH", hour, Message::CalendarHour, state.bad_time, alpha)
                .on_submit(|_| Message::CalendarAdd)
                .width(24)
                .into(),
            text::body(":")
                .size(crate::ds::TEXT_BODY)
                .class(cosmic::theme::Text::Color(white(0.45 * alpha)))
                .into(),
            field("MM", minute, Message::CalendarMinute, state.bad_time, alpha)
                .on_submit(|_| Message::CalendarAdd)
                .width(24)
                .into(),
            lead_chip(state.lead, alpha),
        ]);
    }
    pill(
        row::with_children(vec![
            field(
                "Novo compromisso…",
                &state.draft_title,
                Message::CalendarTitle,
                false,
                alpha,
            )
            .on_submit(|_| Message::CalendarAdd)
            .id(title_id())
            .width(Length::Fill)
            .into(),
            row::with_children(time).align_y(Alignment::Center).into(),
            navigation("×", Message::CalendarCompose(false), alpha),
        ])
        .spacing(4)
        .align_y(Alignment::Center)
        .into(),
        alpha,
    )
}

/// Antecedência do lembrete; cada clique troca (10, 15, 30, 5 min, sem aviso).
fn lead_chip(lead: u16, alpha: f32) -> Element<'static, Message> {
    let label = if lead == 0 {
        "sem aviso".to_owned()
    } else {
        format!("{lead} min antes")
    };
    let look = move |opacity: f32| button::Style {
        background: Some(white(opacity * alpha).into()),
        border_radius: 8.0.into(),
        ..Default::default()
    };
    button::custom(
        text::caption(label)
            .size(crate::ds::TEXT_SMALL)
            .class(cosmic::theme::Text::Color(white(0.7 * alpha))),
    )
    .padding([3, 8])
    .on_press(Message::CalendarLead)
    .class(cosmic::theme::Button::Custom {
        active: Box::new(move |_, _| look(0.07)),
        disabled: Box::new(move |_| look(0.07)),
        hovered: Box::new(move |_, _| look(0.12)),
        pressed: Box::new(move |_, _| look(0.16)),
    })
    .into()
}

fn day_cell(
    day: NaiveDate,
    state: &State,
    today: NaiveDate,
    alpha: f32,
) -> Element<'static, Message> {
    if day.month() != state.month.month() {
        return widget::Space::new().width(Length::Fill).height(28).into();
    }
    let current = day == today;
    let picked = day == state.picked;
    let weekend = day.weekday().num_days_from_sunday().is_multiple_of(6);
    let foreground = white(if weekend && !current {
        0.5 * alpha
    } else {
        alpha
    });
    let look = move |hovered: bool| button::Style {
        background: if current {
            Some(
                Color {
                    a: alpha,
                    ..crate::ds::accent()
                }
                .into(),
            )
        } else {
            hovered.then(|| white(0.08 * alpha).into())
        },
        border_radius: 14.0.into(),
        border_width: if picked && !current { 1.0 } else { 0.0 },
        border_color: white(0.5 * alpha),
        ..Default::default()
    };
    let marked = state.agenda.has(day);
    let dot =
        container(widget::Space::new())
            .width(3)
            .height(3)
            .class(cosmic::theme::Container::custom(move |_| {
                container::Style {
                    background: marked.then(|| {
                        if current {
                            white(alpha)
                        } else {
                            Color {
                                a: alpha,
                                ..crate::ds::accent()
                            }
                        }
                        .into()
                    }),
                    border: Border {
                        radius: 1.5.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            }));
    let number = container(cosmic::iced::widget::stack(vec![
        container(
            text::caption(day.day().to_string())
                .size(crate::ds::TEXT_BODY)
                .class(cosmic::theme::Text::Color(foreground)),
        )
        .width(28)
        .height(28)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .into(),
        container(dot)
            .width(28)
            .height(28)
            .padding(cosmic::iced::padding::bottom(2))
            .align_x(Alignment::Center)
            .align_y(Alignment::End)
            .into(),
    ]));
    container(
        button::custom(number)
            .padding(0)
            .on_press(Message::CalendarPick(day))
            .class(cosmic::theme::Button::Custom {
                active: Box::new(move |focused, _| look(focused)),
                disabled: Box::new(move |_| look(false)),
                hovered: Box::new(move |_, _| look(true)),
                pressed: Box::new(move |_, _| look(true)),
            }),
    )
    .width(Length::Fill)
    .align_x(Alignment::Center)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_fields_prefill_allow_partial_edits_reject_invalid_values_and_clear() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        let mut state = State::new(day);
        state.toggle_time(NaiveTime::from_hms_opt(23, 59, 47).unwrap());
        assert_eq!(state.draft_time, "23:59");
        state.edit_time(true, String::new());
        assert_eq!(state.draft_time, ":59");
        assert_eq!(state.time(), None);
        state.edit_time(false, "07".into());
        state.edit_time(true, "08".into());
        assert_eq!(state.draft_time, "08:07");
        assert_eq!(
            state.time(),
            Some(Some(NaiveTime::from_hms_opt(8, 7, 0).unwrap()))
        );
        for (hours, invalid) in [(true, "24"), (false, "60"), (true, "abc"), (false, "007")] {
            state.edit_time(hours, invalid.into());
            assert_eq!(state.draft_time, "08:07");
        }
        state.edit_time(false, String::new());
        state.draft_title = "Rascunho".into();
        state.add();
        assert!(state.bad_time);
        assert_eq!(state.draft_title, "Rascunho");
        assert_eq!(state.picked, day);
        state.toggle_time(NaiveTime::MIN);
        assert_eq!(state.time(), Some(None));
        state.edit_time(true, "12".into());
        assert!(state.draft_time.is_empty());
    }

    #[test]
    fn navigation_crosses_years_without_losing_the_picked_day_and_today_resets() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let mut state = State::new(today);
        state.shift(1);
        assert_eq!(state.month, NaiveDate::from_ymd_opt(2027, 1, 1).unwrap());
        assert_eq!(state.picked, today);
        state.shift(-2);
        assert_eq!(state.month, NaiveDate::from_ymd_opt(2026, 11, 1).unwrap());
        state.today(today);
        assert_eq!(state.month, NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        state.shift(i32::MAX);
        assert_eq!(state.month, NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
    }

    fn test_path() -> std::path::PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("ilha-agenda-{}-{stamp}.json", std::process::id()))
    }

    #[test]
    fn edits_persist_and_save_failure_keeps_the_file_memory_and_draft() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        let path = test_path();
        let mut state = State::new(day);
        state.open_path(path.clone());
        state.draft_title = " Reunião ".into();
        state.draft_time = "15h30".into();
        state.add();
        let saved = state.agenda.clone();
        assert_eq!(Agenda::load_from(&path).unwrap(), saved);
        assert_eq!(saved.on(day).next().unwrap().title, "Reunião");
        assert!(state.draft_title.is_empty());
        state.draft_title = "Outro compromisso".into();
        state.draft_time = "25h".into();
        state.add();
        assert!(state.bad_time);
        assert_eq!(state.agenda, saved);
        state.draft_time.clear();
        let tmp = path.with_extension("json.tmp");
        std::fs::create_dir(&tmp).unwrap();
        state.add();
        assert!(state.storage_error.is_some());
        assert_eq!(state.draft_title, "Outro compromisso");
        assert_eq!(state.agenda, saved);
        assert_eq!(Agenda::load_from(&path).unwrap(), saved);
        std::fs::remove_dir(tmp).unwrap();
        state.add();
        assert_eq!(Agenda::load_from(&path).unwrap().on(day).count(), 2);
        let entry = state.agenda.on(day).next().unwrap().clone();
        state.remove(&entry);
        assert_eq!(Agenda::load_from(&path).unwrap().on(day).count(), 1);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn malformed_store_is_not_overwritten_by_a_new_entry() {
        let path = test_path();
        std::fs::write(&path, "agenda danificada").unwrap();
        let mut state = State::new(NaiveDate::from_ymd_opt(2026, 11, 17).unwrap());
        state.open_path(path.clone());
        assert!(state.storage_error.is_some());
        state.draft_title = "Não deve apagar o arquivo".into();
        state.add();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "agenda danificada");
        assert!(!state.draft_title.is_empty());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn reminders_respect_lead_do_not_repeat_skip_old_sleep_and_schedule_next() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        let at = |h, m| day.and_hms_opt(h, m, 0).unwrap();
        let time = |h, m| Some(chrono::NaiveTime::from_hms_opt(h, m, 0).unwrap());
        let mut state = State::new(day);
        state.day_announced = day;
        state.agenda.add(agenda::Entry {
            date: day,
            time: time(15, 0),
            title: "Reunião".into(),
            lead: None,
        });
        state.agenda.add(agenda::Entry {
            date: day,
            time: time(16, 0),
            title: "Dentista".into(),
            lead: Some(30),
        });
        state.agenda.add(agenda::Entry {
            date: day,
            time: time(17, 0),
            title: "Sem aviso antes".into(),
            lead: Some(0),
        });
        state.reminded_until = at(14, 49);
        assert_eq!(state.next_alert(at(14, 49)), Some(at(14, 50)));
        assert_eq!(
            state.reminders(at(14, 50)),
            vec![Alert::Soon {
                title: "Reunião".into(),
                minutes: 10
            }]
        );
        assert!(state.reminders(at(14, 51)).is_empty(), "não repete");
        assert_eq!(state.next_alert(at(14, 51)), Some(at(15, 0)));
        assert_eq!(
            state.reminders(at(15, 0)),
            vec![Alert::Now("Reunião".into())]
        );
        assert_eq!(state.next_alert(at(15, 0)), Some(at(15, 30)));
        assert_eq!(
            state.reminders(at(15, 30)),
            vec![Alert::Soon {
                title: "Dentista".into(),
                minutes: 30
            }]
        );
        state.reminded_until = at(16, 1);
        assert_eq!(
            state.next_alert(at(16, 1)),
            Some(at(17, 0)),
            "lead 0: só na hora"
        );
        state.reminded_until = at(16, 40);
        assert!(
            state.reminders(at(18, 0)).is_empty(),
            "dormiu além de 5 min"
        );
    }

    #[test]
    fn all_day_entries_are_announced_once_in_the_morning() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 17).unwrap();
        let at = |h, m| day.and_hms_opt(h, m, 0).unwrap();
        let mut state = State::new(day);
        state.agenda.add(agenda::Entry {
            date: day,
            time: None,
            title: "Aniversário da Ana".into(),
            lead: None,
        });
        state.reminded_until = at(7, 0);
        assert!(state.reminders(at(8, 0)).is_empty(), "antes das 9h, nada");
        assert_eq!(state.next_alert(at(8, 0)), Some(at(9, 0)));
        assert_eq!(
            state.reminders(at(9, 0)),
            vec![Alert::Today("Aniversário da Ana".into())]
        );
        assert!(state.reminders(at(12, 0)).is_empty(), "uma vez por dia");
        assert_eq!(state.next_alert(at(12, 0)), None);
    }

    #[test]
    fn lead_chip_cycles_and_is_saved_only_when_not_default() {
        let mut state = State::new(NaiveDate::from_ymd_opt(2026, 11, 17).unwrap());
        assert_eq!(state.draft_lead(), None, "dia todo não tem antecedência");
        state.toggle_time(chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap());
        assert_eq!(state.draft_lead(), None, "10 min é o padrão");
        state.cycle_lead();
        assert_eq!(state.draft_lead(), Some(15));
        for _ in 0..3 {
            state.cycle_lead();
        }
        assert_eq!(state.draft_lead(), Some(0));
        state.cycle_lead();
        assert_eq!(state.lead, DEFAULT_LEAD);
    }
}
