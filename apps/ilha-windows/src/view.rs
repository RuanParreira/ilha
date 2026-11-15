use std::time::{Duration, SystemTime};

use chrono::{Datelike, Local, TimeDelta};
use cosmic::Element;
use cosmic::iced::{Alignment, Border, Color, Length, Padding};
use cosmic::widget::{self, button, column, container, icon, row, text};

use crate::app::{Ilha, Message, Page};
use crate::{calendar, timer};

const BLUE: Color = Color::from_rgb(0.25, 0.6, 1.0);
const ORANGE: Color = Color::from_rgb(1.0, 0.6, 0.25);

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
    if name == "accessories-clock-symbolic" {
        return icon::from_svg_bytes(include_bytes!(
            "../../../data/icons/ilha-timer-symbolic.svg"
        ))
        .icon()
        .size(size)
        .opacity(alpha)
        .into();
    }
    icon::from_name(name)
        .size(size)
        .icon()
        .opacity(alpha)
        .into()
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
    let art = container(symbol("audio-x-generic-symbolic", 36, 0.55 * alpha))
        .width(112)
        .height(112)
        .align_x(Alignment::Center)
        .align_y(Alignment::Center)
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(white(0.1 * alpha).into()),
                border: Border {
                    radius: 22.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }));
    let player = row::with_children(vec![
        art.into(),
        label("Mídia indisponível", 14, white(0.55 * alpha)),
    ])
    .spacing(14)
    .width(280)
    .align_y(Alignment::Center);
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
        container(timer_ring(ilha, 96.0, alpha))
            .width(96)
            .height(96),
    )
    .padding(0)
    .on_press(Message::Page(Page::Timer))
    .class(cosmic::theme::Button::Transparent);
    row::with_children(vec![
        player.into(),
        divider(alpha),
        dates.into(),
        divider(alpha),
        corner.into(),
    ])
    .spacing(14)
    .align_y(Alignment::Center)
    .into()
}

fn timer_ring(ilha: &Ilha, size: f32, alpha: f32) -> Element<'static, Message> {
    let now = SystemTime::now();
    let content = match ilha.timer {
        Some(timer) => label(timer::fmt(timer.left(now)), 20, white(alpha)),
        None => column::with_children(vec![
            symbol("accessories-clock-symbolic", 24, alpha),
            label("Timer", 12, white(0.55 * alpha)),
        ])
        .spacing(6)
        .align_x(Alignment::Center)
        .into(),
    };
    cosmic::iced::widget::stack(vec![
        cosmic::iced::widget::canvas(timer::Ring {
            fraction: ilha.timer.map_or(0.0, |timer| timer.fraction_left(now)),
            color: Color { a: alpha, ..ORANGE },
            track: white(0.1 * alpha),
            width: 4.0,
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

fn timer_page(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let now = SystemTime::now();
    let mut info = vec![label("Timer", 15, white(alpha))];
    if let Some(timer) = ilha.timer {
        info.push(label(
            if timer.done(now) {
                "Concluído"
            } else if timer.paused() {
                "Pausado"
            } else if timer.kind == timer::Kind::Break {
                "Pausa"
            } else {
                "Em andamento"
            },
            12,
            white(0.55 * alpha),
        ));
        let mut controls = Vec::new();
        if !timer.done(now) {
            controls.push(control(
                if timer.paused() { "Retomar" } else { "Pausar" },
                Message::Pause,
                false,
                alpha,
            ));
        }
        controls.push(control("Cancelar", Message::Cancel, false, alpha));
        info.push(row::with_children(controls).into());
    } else {
        info.push(label("Escolha um tempo", 12, white(0.55 * alpha)));
    }
    let left = row::with_children(vec![
        timer_ring(ilha, 112.0, alpha),
        column::with_children(info).spacing(4).into(),
    ])
    .spacing(14)
    .width(280)
    .align_y(Alignment::Center);
    let presets = row::with_children(
        [1u64, 5, 15, 25]
            .into_iter()
            .map(|minutes| {
                let duration = Duration::from_secs(minutes * 60);
                button::custom(
                    container(
                        column::with_children(vec![
                            label(minutes.to_string(), 20, white(alpha)),
                            label("min", 10, white(0.55 * alpha)),
                        ])
                        .align_x(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
                )
                .padding(Padding::from([8, 4]))
                .width(Length::Fill)
                .on_press(Message::Start(timer::Kind::Plain, duration))
                .class(cosmic::theme::Button::Transparent)
                .into()
            })
            .collect::<Vec<_>>(),
    )
    .spacing(8);
    let right = column::with_children(vec![
        presets.into(),
        control(
            "Pomodoro · 25 + 5 min",
            Message::Start(timer::Kind::Focus, timer::POMODORO_FOCUS),
            false,
            alpha,
        ),
    ])
    .spacing(8)
    .width(Length::Fill);
    row::with_children(vec![left.into(), divider(alpha), right.into()])
        .spacing(14)
        .align_y(Alignment::Center)
        .into()
}

pub fn countdown(ilha: &Ilha, alpha: f32) -> Element<'static, Message> {
    let Some(timer) = ilha.timer else {
        return widget::Space::new().into();
    };
    let now = SystemTime::now();
    let alpha = if timer.paused() { alpha * 0.5 } else { alpha };
    row::with_children(vec![
        cosmic::iced::widget::canvas(timer::Ring {
            fraction: timer.fraction_left(now),
            color: Color { a: alpha, ..ORANGE },
            track: white(0.2 * alpha),
            width: 2.5,
        })
        .width(16)
        .height(16)
        .into(),
        widget::Space::new().width(Length::Fill).into(),
        label(
            if timer.done(now) {
                "Concluído".into()
            } else {
                timer::fmt(timer.left(now))
            },
            14,
            white(alpha),
        ),
    ])
    .width(320)
    .padding([0, 16])
    .align_y(Alignment::Center)
    .into()
}
