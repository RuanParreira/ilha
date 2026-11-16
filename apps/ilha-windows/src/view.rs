use std::rc::Rc;
use std::time::{Duration, SystemTime};

use chrono::{Datelike, Local, TimeDelta};
use cosmic::Element;
use cosmic::iced::core::text::{Ellipsize, EllipsizeHeightLimit};
use cosmic::iced::{Alignment, Border, Color, Length};
use cosmic::widget::{self, button, column, container, icon, row, text};

use crate::app::{Ilha, Message, Page};
use crate::{calendar, media, timer, wave};

const BLUE: Color = Color::from_rgb(0.25, 0.6, 1.0);
const ORANGE: Color = Color::from_rgb(1.0, 0.58, 0.0);
const GREEN: Color = Color::from_rgb(0.42, 0.85, 0.48);
const ONE_LINE: Ellipsize = Ellipsize::End(EllipsizeHeightLimit::Lines(1));

fn white(alpha: f32) -> Color {
    Color::from_rgba(1.0, 1.0, 1.0, alpha)
}

fn label(value: impl Into<String>, size: u16, color: Color) -> Element<'static, Message> {
    text::body(value.into())
        .size(size)
        .class(cosmic::theme::Text::Color(color))
        .into()
}

fn symbol(name: &'static str, size: u16, alpha: f32) -> Element<'static, Message> {
    let handle = match name {
        "accessories-clock-symbolic" => icon::from_svg_bytes(include_bytes!(
            "../../../data/icons/ilha-timer-symbolic.svg"
        )),
        "audio-x-generic-symbolic" => icon::from_svg_bytes(include_bytes!(
            "../../../data/icons/ilha-media-audio-symbolic.svg"
        )),
        _ => icon::from_name(name).size(size).handle(),
    };
    handle.icon().size(size).opacity(alpha).into()
}

fn control(
    title: &'static str,
    action: Message,
    active: bool,
    alpha: f32,
) -> Element<'static, Message> {
    let style = move |highlighted: bool| button::Style {
        background: (active || highlighted)
            .then(|| white(if active { 0.13 * alpha } else { 0.08 * alpha }).into()),
        border_radius: 15.0.into(),
        ..Default::default()
    };
    button::custom(label(
        title,
        13,
        white(if active { alpha } else { 0.55 * alpha }),
    ))
    .padding([6, 12])
    .on_press(action)
    .class(cosmic::theme::Button::Custom {
        active: Box::new(move |focused, _| style(focused)),
        disabled: Box::new(move |_| style(false)),
        hovered: Box::new(move |_, _| style(true)),
        pressed: Box::new(move |_, _| style(true)),
    })
    .into()
}

fn divider(alpha: f32) -> Element<'static, Message> {
    container(widget::Space::new())
        .width(1)
        .height(96)
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(white(0.1 * alpha).into()),
                ..Default::default()
            }
        }))
        .into()
}

pub fn panel(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let tabs = row::with_children(vec![
        control(
            "Início",
            Message::Page(Page::Home),
            ilha.page == Page::Home,
            alpha,
        ),
        control(
            "Timer",
            Message::Page(Page::Timer),
            ilha.page == Page::Timer,
            alpha,
        ),
        widget::Space::new().width(Length::Fill).into(),
        control("Fechar", Message::Close, false, alpha),
        control("Sair", Message::Quit, false, alpha),
    ])
    .spacing(4)
    .align_y(Alignment::Center);
    let body = match ilha.page {
        Page::Home => home(ilha, alpha),
        Page::Timer => timer_page(ilha, alpha),
    };
    column::with_children(vec![
        container(tabs).padding([8, 16, 0, 16]).height(40).into(),
        container(body)
            .padding([0, 16])
            .height(136)
            .align_y(Alignment::Center)
            .into(),
    ])
    .into()
}

fn home(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let player = home_player(ilha, alpha);
    let today = Local::now().date_naive();
    let days: Vec<Element<'static, Message>> = (-3i64..=3)
        .map(|offset| {
            let day = today + TimeDelta::days(offset);
            let fade = [1.0, 0.75, 0.5, 0.25][offset.unsigned_abs() as usize];
            let color = if offset == 0 {
                Color { a: alpha, ..BLUE }
            } else {
                white(fade * alpha)
            };
            let dot = container(widget::Space::new()).width(4).height(4).class(
                cosmic::theme::Container::custom(move |_| container::Style {
                    background: (offset == 0).then(|| color.into()),
                    border: Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            );
            column::with_children(vec![
                label(
                    calendar::WEEKDAYS[day.weekday().num_days_from_sunday() as usize],
                    10,
                    color,
                ),
                container(label(
                    day.day().to_string(),
                    if offset == 0 { 20 } else { 14 },
                    color,
                ))
                .height(26)
                .align_y(Alignment::Center)
                .into(),
                dot.into(),
            ])
            .spacing(2)
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .into()
        })
        .collect();
    let dates = column::with_children(vec![
        text::title3(format!("{}.", calendar::short_month(today)))
            .font(cosmic::font::bold())
            .class(cosmic::theme::Text::Color(white(alpha)))
            .into(),
        row::with_children(days).into(),
    ])
    .spacing(10)
    .width(Length::Fill);
    let corner = button::custom(
        container(timer_ring(ilha, 96.0, true, alpha))
            .width(96)
            .height(96),
    )
    .padding(0)
    .on_press(Message::Page(Page::Timer))
    .class(cosmic::theme::Button::Transparent);
    row::with_children(vec![
        player,
        divider(alpha),
        dates.into(),
        divider(alpha),
        corner.into(),
    ])
    .spacing(14)
    .align_y(Alignment::Center)
    .into()
}

fn art(player: Option<&media::Player>, size: f32, alpha: f32) -> Element<'static, Message> {
    let content = if let Some(art) = player.and_then(|player| player.art.as_ref()) {
        let framed_logo = art.is_app_icon && size >= 40.0;
        let image_size = if framed_logo { size * 0.46 } else { size };
        let image = cosmic::iced::widget::image(art.handle.clone())
            .width(image_size)
            .height(image_size)
            .border_radius(if framed_logo {
                0.0
            } else {
                size * 22.0 / 112.0
            })
            .opacity(alpha);
        image.into()
    } else {
        symbol(
            "audio-x-generic-symbolic",
            if size < 40.0 { 16 } else { 32 },
            0.55 * alpha,
        )
    };
    container(content)
        .width(size)
        .height(size)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(white(0.04 * alpha).into()),
                border: Border {
                    radius: (size * 22.0 / 112.0).into(),
                    width: if size >= 40.0 { 1.0 } else { 0.0 },
                    color: white(0.07 * alpha),
                },
                ..Default::default()
            }
        }))
        .into()
}

fn hint<'a>(
    content: impl Into<Element<'a, Message>>,
    title: impl Into<String>,
    alpha: f32,
) -> Element<'a, Message> {
    widget::tooltip(
        content,
        container(label(title, 11, white(0.9 * alpha)))
            .padding([4, 8])
            .max_width(320),
        widget::tooltip::Position::Top,
    )
    .padding(0)
    .gap(6)
    .delay(Duration::from_millis(450))
    .style(move |_| hint_style(alpha))
    .into()
}

fn hint_style(alpha: f32) -> cosmic::iced::widget::container::Style {
    cosmic::iced::widget::container::Style {
        background: Some(Color::from_rgba(0.10, 0.10, 0.10, alpha).into()),
        border: Border {
            radius: 5.0.into(),
            width: 1.0,
            color: white(0.10 * alpha),
        },
        ..Default::default()
    }
}

fn transport(
    action: media::Action,
    enabled: bool,
    playing: bool,
    alpha: f32,
) -> Element<'static, Message> {
    let (svg, title): (&'static [u8], _) = match action {
        media::Action::Previous => (
            include_bytes!("../../../data/icons/ilha-media-previous-symbolic.svg"),
            "Anterior",
        ),
        media::Action::Next => (
            include_bytes!("../../../data/icons/ilha-media-next-symbolic.svg"),
            "Próxima",
        ),
        _ if playing => (
            include_bytes!("../../../data/icons/ilha-media-pause-symbolic.svg"),
            "Pausar",
        ),
        _ => (
            include_bytes!("../../../data/icons/ilha-media-play-symbolic.svg"),
            "Reproduzir",
        ),
    };
    let primary = matches!(action, media::Action::PlayPause);
    let primary_style = move |opacity: f32| button::Style {
        background: Some(white(opacity * alpha).into()),
        border_radius: 16.0.into(),
        ..Default::default()
    };
    let button = button::custom(
        icon::from_svg_bytes(svg)
            .icon()
            .size(if primary { 18 } else { 16 })
            .opacity(if enabled { alpha } else { 0.2 * alpha }),
    )
    .padding(if primary { 6 } else { 4 })
    .on_press_maybe(enabled.then_some(Message::MediaCommand(action)))
    .class(if primary && enabled {
        cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| primary_style(0.10)),
            disabled: Box::new(move |_| button::Style::default()),
            hovered: Box::new(move |_, _| primary_style(0.18)),
            pressed: Box::new(move |_, _| primary_style(0.24)),
        }
    } else {
        cosmic::theme::Button::Transparent
    });
    hint(button, title, alpha)
}

fn home_player(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let player = ilha.player();
    let mut details: Vec<Element<'_, Message>> = Vec::new();
    if let Some(player) = player {
        details.push(crate::marquee::title(player.display_title(), alpha));
        if let Some(value) = [&player.track.artist, &player.track.album]
            .into_iter()
            .find(|value| !value.is_empty())
        {
            details.push(
                text::caption(value)
                    .size(11)
                    .class(cosmic::theme::Text::Color(white(0.55 * alpha)))
                    .ellipsize(ONE_LINE)
                    .into(),
            );
        }
        let transport_controls = row::with_children(vec![
            transport(media::Action::Previous, player.previous, false, alpha),
            transport(
                media::Action::PlayPause,
                player.toggle,
                player.playing,
                alpha,
            ),
            transport(media::Action::Next, player.next, false, alpha),
        ])
        .spacing(3)
        .align_y(Alignment::Center)
        .width(Length::Shrink);
        let mut controls: Vec<Element<'_, Message>> = vec![transport_controls.into()];
        if ilha.media.as_ref().is_some_and(|update| {
            update
                .players
                .iter()
                .any(|other| other.id != player.id || other.track != player.track)
        }) {
            let selector = button::custom(
                row::with_children(vec![
                    icon::from_svg_bytes(include_bytes!(
                        "../../../data/icons/ilha-media-switch-symbolic.svg"
                    ))
                    .icon()
                    .size(10)
                    .opacity(0.6 * alpha)
                    .into(),
                    text::caption(&player.app_name)
                        .size(11)
                        .class(cosmic::theme::Text::Color(white(0.6 * alpha)))
                        .ellipsize(ONE_LINE)
                        .width(Length::Fill)
                        .into(),
                ])
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding([2, 0])
            .height(20)
            .width(Length::Fill)
            .on_press(Message::NextPlayer)
            .class(cosmic::theme::Button::Transparent);
            controls.push(hint(selector, "Trocar player", alpha));
        }
        details.push(
            row::with_children(controls)
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .into(),
        );
        if let Some(length) = player.length.filter(|length| !length.is_zero()) {
            let position = ilha
                .seek_position(player)
                .unwrap_or_else(|| player.position());
            let dragging = ilha
                .seek_drag
                .as_ref()
                .filter(|(id, track, _)| *id == player.id && *track == player.track);
            let fraction = dragging
                .map_or(
                    position.as_secs_f32() / length.as_secs_f32(),
                    |(_, _, value)| *value,
                )
                .clamp(0.0, 1.0);
            let progress: Element<'_, Message> = if player.seek {
                let style = move |_: &cosmic::Theme| cosmic::iced::widget::slider::Style {
                    rail: cosmic::iced::widget::slider::Rail {
                        backgrounds: (white(alpha).into(), white(0.2 * alpha).into()),
                        width: 3.0,
                        border: Border {
                            radius: 1.5.into(),
                            ..Default::default()
                        },
                    },
                    handle: cosmic::iced::widget::slider::Handle {
                        shape: cosmic::iced::widget::slider::HandleShape::Circle { radius: 0.0 },
                        background: white(alpha).into(),
                        border_width: 0.0,
                        border_color: Color::TRANSPARENT,
                    },
                    breakpoint: cosmic::iced::widget::slider::Breakpoint {
                        color: Color::TRANSPARENT,
                    },
                };
                widget::slider(0.0..=1.0f32, fraction, Message::Seek)
                    // Fino o bastante para o seek cair no segundo que a dica mostra.
                    .step(0.0001_f32)
                    .handle_width(0.0)
                    .height(12.0)
                    .on_release(Message::SeekReleased)
                    .width(Length::Fill)
                    .class(cosmic::theme::iced::Slider::Custom {
                        active: Rc::new(style),
                        hovered: Rc::new(style),
                        dragging: Rc::new(style),
                    })
                    .into()
            } else {
                media_progress(fraction, alpha)
            };
            // Arrastando: o ponto escolhido; com seek: o tempo sob o cursor; senão: o atual.
            let dragged = dragging.map(|_| fraction);
            let seek = player.seek;
            let tip = move |hover: f32| -> Element<'_, Message> {
                let shown = match dragged {
                    Some(fraction) => length.mul_f64(f64::from(fraction)),
                    None if seek => length.mul_f64(f64::from(hover)),
                    None => position,
                };
                container(label(media_time(shown, length), 11, white(0.9 * alpha)))
                    .padding([2, 6])
                    .class(cosmic::theme::Container::custom(move |_| hint_style(alpha)))
                    .into()
            };
            details.push(crate::time_hint::show(progress, tip));
        } else if player.playing {
            details.push(hint(
                media_progress(0.0, alpha),
                "Aguardando duração do áudio",
                alpha,
            ));
        }
    } else {
        details.push(label(
            if ilha.media.is_some() {
                "Nada tocando"
            } else {
                "Carregando mídia…"
            },
            14,
            white(0.55 * alpha),
        ));
    }
    if let Some(error) = ilha.media.as_ref().and_then(|update| update.error.as_ref()) {
        details.push(
            text::caption(error)
                .size(10)
                .class(cosmic::theme::Text::Color(white(0.6 * alpha)))
                .ellipsize(ONE_LINE)
                .into(),
        );
    }
    row::with_children(vec![
        art(player, 96.0, alpha),
        column::with_children(details)
            .spacing(3)
            .width(Length::Fill)
            .into(),
    ])
    .spacing(14)
    .width(280)
    .align_y(Alignment::Center)
    .into()
}

fn media_time(position: Duration, length: Duration) -> String {
    // O timer arredonda para cima; a posição de mídia mostra segundos já decorridos.
    format!(
        "{} / {}",
        timer::fmt(Duration::from_secs(position.min(length).as_secs())),
        timer::fmt(Duration::from_secs(length.as_secs())),
    )
}

fn media_progress(fraction: f32, alpha: f32) -> Element<'static, Message> {
    container(
        cosmic::iced::widget::progress_bar(0.0..=1.0, fraction)
            .girth(3)
            .class(cosmic::theme::ProgressBar::custom(move |_| {
                cosmic::iced::widget::progress_bar::Style {
                    background: white(0.2 * alpha).into(),
                    bar: white(alpha).into(),
                    border: Border {
                        radius: 1.5.into(),
                        ..Default::default()
                    },
                }
            })),
    )
    .height(12)
    .align_y(Alignment::Center)
    .into()
}

pub fn compact_player(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let Some(player) = ilha.compact_media() else {
        return widget::Space::new().into();
    };
    let color = player
        .art
        .as_ref()
        .map_or(wave::DEFAULT_COLOR, |art| art.accent);
    // Conteúdo parado no hover: só a ilha cresce. Animar capa e onda junto com
    // a borda tremia em degraus de pixel ou deixava rebarba em frações.
    row::with_children(vec![
        art(Some(player), 20.0, alpha),
        widget::Space::new().width(Length::Fill).into(),
        cosmic::iced::widget::canvas(wave::Wave {
            t: (ilha.wave_start.elapsed().as_secs_f64() % 3600.0) as f32,
            playing: player.playing,
            color: Color { a: alpha, ..color },
        })
        .width(wave::WIDTH)
        .height(wave::HEIGHT)
        .into(),
    ])
    .width(320)
    .padding([0, 16])
    .align_y(Alignment::Center)
    .into()
}

/// Laranja no timer e no foco; verde na pausa do pomodoro (como no COSMIC).
fn timer_color(kind: timer::Kind) -> Color {
    if kind == timer::Kind::Break {
        GREEN
    } else {
        ORANGE
    }
}

/// Aro com o tempo. Parado: o ícone (e o nome, no canto da tela inicial).
fn timer_ring(ilha: &Ilha, size: f32, with_name: bool, alpha: f32) -> Element<'static, Message> {
    let now = SystemTime::now();
    let content = match ilha.timer {
        Some(timer) => text::title3(timer::fmt(timer.left(now)))
            .class(cosmic::theme::Text::Color(white(alpha)))
            .into(),
        None if with_name => column::with_children(vec![
            symbol("accessories-clock-symbolic", 24, alpha),
            label("Timer", 12, white(0.55 * alpha)),
        ])
        .spacing(6)
        .align_x(Alignment::Center)
        .into(),
        None => symbol("accessories-clock-symbolic", 32, 0.45 * alpha),
    };
    let color = ilha.timer.map_or(ORANGE, |timer| timer_color(timer.kind));
    cosmic::iced::widget::stack(vec![
        cosmic::iced::widget::canvas(timer::Ring {
            fraction: ilha.timer.map_or(0.0, |timer| timer.fraction_left(now)),
            color: Color { a: alpha, ..color },
            track: white(0.1 * alpha),
            width: if size > 100.0 { 5.0 } else { 4.0 },
        })
        .width(size)
        .height(size)
        .into(),
        container(content)
            .width(size)
            .height(size)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .into(),
    ])
    .into()
}

/// Botão de ícone embarcado (o tema de ícones do Windows não tem os do COSMIC).
fn icon_button(svg: &'static [u8], action: Message, alpha: f32) -> Element<'static, Message> {
    button::custom(icon::from_svg_bytes(svg).icon().size(20).opacity(alpha))
        .padding(8)
        .on_press(action)
        .class(cosmic::theme::Button::Transparent)
        .into()
}

/// Bloco de tempo pronto; o que está correndo fica aceso em laranja.
fn timer_tile(
    content: Element<'static, Message>,
    action: Message,
    active: bool,
    height: f32,
    alpha: f32,
) -> Element<'static, Message> {
    let style = move |hovered: bool| button::Style {
        background: Some(
            if active {
                Color {
                    a: 0.22 * alpha,
                    ..ORANGE
                }
            } else {
                white(if hovered { 0.13 } else { 0.07 } * alpha)
            }
            .into(),
        ),
        border_radius: 14.0.into(),
        ..Default::default()
    };
    button::custom(
        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(height)
    .padding(0)
    .on_press(action)
    .class(cosmic::theme::Button::Custom {
        active: Box::new(move |focused, _| style(focused)),
        disabled: Box::new(move |_| style(false)),
        hovered: Box::new(move |_, _| style(true)),
        pressed: Box::new(move |_, _| style(true)),
    })
    .into()
}

/// Mesmo desenho do COSMIC: à esquerda o aro e o estado, à direita os tempos
/// prontos, com o que está correndo aceso.
fn timer_page(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let dim = white(0.55 * alpha);
    let mut info = match ilha.timer {
        Some(timer) => {
            let (title, detail) = match timer.kind {
                timer::Kind::Plain => ("Timer", ""),
                timer::Kind::Focus => ("Foco", "Pomodoro"),
                timer::Kind::Break => ("Pausa", "Pomodoro"),
            };
            let color = timer_color(timer.kind);
            vec![
                label(title, 15, Color { a: alpha, ..color }),
                label(if timer.paused() { "Pausado" } else { detail }, 12, dim),
            ]
        }
        None => vec![
            label("Timer", 15, white(alpha)),
            label("Escolha um tempo", 12, dim),
        ],
    };
    if let Some(timer) = ilha.timer {
        let toggle: &'static [u8] = if timer.paused() {
            include_bytes!("../../../data/icons/ilha-media-play-symbolic.svg")
        } else {
            include_bytes!("../../../data/icons/ilha-media-pause-symbolic.svg")
        };
        info.push(
            row::with_children(vec![
                icon_button(toggle, Message::Pause, alpha),
                icon_button(
                    include_bytes!("../../../data/icons/ilha-media-stop-symbolic.svg"),
                    Message::Cancel,
                    alpha,
                ),
            ])
            .spacing(2)
            .into(),
        );
    }
    let left = row::with_children(vec![
        timer_ring(ilha, 112.0, false, alpha),
        column::with_children(info)
            .width(Length::Fill)
            .spacing(2)
            .into(),
    ])
    .spacing(14)
    .width(280)
    .align_y(Alignment::Center);
    let running = |kind: timer::Kind, total: Duration| {
        ilha.timer
            .is_some_and(|timer| timer.kind == kind && timer.total == total)
    };
    let presets = [1u64, 5, 15, 25]
        .into_iter()
        .map(|minutes| {
            let total = Duration::from_secs(minutes * 60);
            timer_tile(
                column::with_children(vec![
                    text::title4(minutes.to_string())
                        .class(cosmic::theme::Text::Color(white(alpha)))
                        .into(),
                    label("min", 10, dim),
                ])
                .align_x(Alignment::Center)
                .into(),
                Message::Start(timer::Kind::Plain, total),
                running(timer::Kind::Plain, total),
                64.0,
                alpha,
            )
        })
        .collect::<Vec<_>>();
    let pomodoro = timer_tile(
        row::with_children(vec![
            text::heading("Pomodoro")
                .class(cosmic::theme::Text::Color(white(alpha)))
                .width(Length::Fill)
                .into(),
            label("25 + 5 min", 12, dim),
        ])
        .padding([0, 12])
        .align_y(Alignment::Center)
        .into(),
        Message::Start(timer::Kind::Focus, timer::POMODORO_FOCUS),
        running(timer::Kind::Focus, timer::POMODORO_FOCUS)
            || running(timer::Kind::Break, timer::POMODORO_BREAK),
        40.0,
        alpha,
    );
    let right = column::with_children(vec![
        row::with_children(presets).spacing(8).into(),
        pomodoro,
    ])
    .spacing(8)
    .width(Length::Fill);
    row::with_children(vec![left.into(), divider(alpha), right.into()])
        .spacing(14)
        .align_y(Alignment::Center)
        .into()
}

/// Fechada: aro à esquerda, tempo à direita, na cor do tipo (apagado se
/// pausado).
pub fn countdown(ilha: &Ilha, alpha: f32) -> Element<'static, Message> {
    let Some(timer) = ilha.timer else {
        return widget::Space::new().into();
    };
    let now = SystemTime::now();
    let alpha = if timer.paused() { alpha * 0.5 } else { alpha };
    let color = timer_color(timer.kind);
    row::with_children(vec![
        cosmic::iced::widget::canvas(timer::Ring {
            fraction: timer.fraction_left(now),
            color: Color { a: alpha, ..color },
            track: Color {
                a: 0.25 * alpha,
                ..color
            },
            width: 2.5,
        })
        .width(16)
        .height(16)
        .into(),
        widget::Space::new().width(Length::Fill).into(),
        label(timer::fmt(timer.left(now)), 14, Color { a: alpha, ..color }),
    ])
    .width(320)
    .padding([0, 16])
    .align_y(Alignment::Center)
    .into()
}

/// Aviso de timer concluído na ilha fechada, como no COSMIC: o que é à
/// esquerda, o texto à direita.
pub fn timer_notice(text: &'static str, alpha: f32) -> Element<'static, Message> {
    row::with_children(vec![
        symbol("accessories-clock-symbolic", 16, alpha),
        widget::Space::new().width(Length::Fill).into(),
        label(text, 14, white(alpha)),
    ])
    .width(320)
    .padding([0, 16])
    .align_y(Alignment::Center)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_time_shows_elapsed_seconds_hours_and_clamps_at_the_end() {
        assert_eq!(
            media_time(Duration::ZERO, Duration::from_secs(245)),
            "0:00 / 4:05"
        );
        assert_eq!(
            media_time(
                Duration::from_millis(65_999),
                Duration::from_millis(245_999)
            ),
            "1:05 / 4:05"
        );
        assert_eq!(
            media_time(Duration::from_secs(3723), Duration::from_secs(7200)),
            "1:02:03 / 2:00:00"
        );
        assert_eq!(
            media_time(Duration::from_secs(300), Duration::from_secs(245)),
            "4:05 / 4:05"
        );
    }
}
