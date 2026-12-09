use std::rc::Rc;
use std::time::{Duration, SystemTime};

use chrono::{Datelike, Local, TimeDelta};
use cosmic::Element;
use cosmic::iced::core::text::{Ellipsize, EllipsizeHeightLimit, Wrapping};
use cosmic::iced::{Alignment, Border, Color, Length};
use cosmic::widget::{self, button, column, container, icon, row, text};

use crate::app::{Ilha, Message, MixerTarget, Page};
use crate::{calendar, media, timer, wave};

const BLUE: Color = Color::from_rgb(0.25, 0.6, 1.0);
const ORANGE: Color = Color::from_rgb(1.0, 0.58, 0.0);
const GREEN: Color = Color::from_rgb(0.42, 0.85, 0.48);
const TRAY_GAP: f32 = 8.0;
/// Largura útil da fileira de cartões: painel menos os respiros laterais.
const TRAY_VIEW: f32 = 672.0 - 32.0 - 16.0;
const TRAY_TILE: f32 = 104.0;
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
        "x-office-calendar-symbolic" => icon::from_svg_bytes(include_bytes!(
            "../../../data/icons/ilha-calendar-symbolic.svg"
        )),
        "ilha-tray-symbolic" => {
            let mut handle = icon::from_svg_bytes(crate::tray_core::ICON_SVG);
            handle.symbolic = true;
            handle
        }
        _ => icon::from_name(name).size(size).handle(),
    };
    handle.icon().size(size).opacity(alpha).into()
}

/// Aba do painel: só o texto, com um tracinho azul embaixo da ativa.
fn control(
    title: &'static str,
    action: Message,
    active: bool,
    alpha: f32,
) -> Element<'static, Message> {
    let mark = container(widget::Space::new()).width(16).height(2).class(
        cosmic::theme::Container::custom(move |_| container::Style {
            background: active.then(|| Color { a: alpha, ..BLUE }.into()),
            border: Border {
                radius: 1.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }),
    );
    // Cabe nos 32 px da faixa das abas (40 menos o respiro de cima); com
    // mais altura o tracinho ficava fora e era cortado.
    column::with_children(vec![
        button::custom(label(
            title,
            13,
            white(if active { 0.95 } else { 0.45 } * alpha),
        ))
        .padding([4, 2, 1, 2])
        .on_press(action)
        .class(cosmic::theme::Button::Transparent)
        .into(),
        mark.into(),
    ])
    .spacing(0)
    .align_x(Alignment::Center)
    .into()
}

fn divider(alpha: f32) -> Element<'static, Message> {
    divider_h(96.0, alpha)
}

fn divider_h(height: f32, alpha: f32) -> Element<'static, Message> {
    container(widget::Space::new())
        .width(1)
        .height(height)
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(white(0.1 * alpha).into()),
                ..Default::default()
            }
        }))
        .into()
}

/// Abas do painel, numa camada própria: paradas e acesas durante a troca de página.
pub fn tabs(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let mut tabs = vec![
        control(
            "Início",
            Message::Page(Page::Home),
            matches!(ilha.page, Page::Home | Page::Calendar | Page::Media),
            alpha,
        ),
        control(
            "Timer",
            Message::Page(Page::Timer),
            ilha.page == Page::Timer,
            alpha,
        ),
        control(
            "Mixer",
            Message::Page(Page::Mixer),
            ilha.page == Page::Mixer,
            alpha,
        ),
        control(
            "Tarefas",
            Message::Page(Page::Todo),
            ilha.page == Page::Todo,
            alpha,
        ),
        control(
            "Bandeja",
            Message::Page(Page::Tray),
            ilha.page == Page::Tray,
            alpha,
        ),
        widget::Space::new().width(Length::Fill).into(),
    ];
    // Só com logs do Claude Code ou do Codex neste computador.
    if ilha.agents.available() {
        tabs.insert(
            1,
            control(
                "Agents",
                Message::Page(Page::Agents),
                ilha.page == Page::Agents,
                alpha,
            ),
        );
    }
    if ilha.page == Page::Tray && !ilha.tray.files.items.is_empty() {
        tabs.push(chip_action("Limpar", Message::TrayClear, false, alpha));
    }
    let tabs = row::with_children(tabs)
        .spacing(22)
        .align_y(Alignment::Center);
    container(tabs).padding([8, 16, 0, 16]).height(40).into()
}

/// Corpo de uma página, abaixo da faixa das abas. A página que sai na troca
/// também é desenhada aqui, esmaecendo.
pub fn page(ilha: &Ilha, page: Page, alpha: f32) -> Element<'_, Message> {
    let body = match page {
        Page::Home => home(ilha, alpha),
        Page::Media => media_page(ilha, alpha),
        Page::Calendar => crate::calendar_panel::view(ilha, alpha),
        Page::Timer => timer_page(ilha, alpha),
        Page::Todo => todo_page(ilha, alpha),
        Page::Agents => crate::agents_panel::view(&ilha.agents, alpha),
        Page::Tray => tray_page(ilha, alpha),
        Page::Mixer => mixer_page(ilha, alpha),
    };
    column::with_children(vec![
        widget::Space::new().height(crate::app::TABS).into(),
        container(body)
            .padding([crate::app::PAGE_TOP, 16.0, crate::app::PAGE_BOTTOM, 16.0])
            .height(ilha.page_size(page).1 - crate::app::TABS)
            .align_y(Alignment::Center)
            .into(),
    ])
    .into()
}

fn todo_page(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let todo = &ilha.todo;
    let total = todo.items.len();
    let pending = todo.pending();
    let done = total - pending;
    // Resumo à esquerda, como o player e o anel do timer nas outras páginas.
    let progress = if total == 0 {
        0.0
    } else {
        done as f32 / total as f32
    };
    // Anel do mesmo tamanho do Timer, com as pendentes no meio.
    let ring = cosmic::iced::widget::stack(vec![
        cosmic::iced::widget::canvas(timer::Ring {
            fraction: progress,
            color: Color { a: alpha, ..BLUE },
            track: white(0.1 * alpha),
            width: 5.0,
        })
        .width(112)
        .height(112)
        .into(),
        container(if pending == 0 {
            // Nada pendente: um ✓, apagado com a lista vazia.
            Element::from(
                icon::from_svg_bytes(include_bytes!(
                    "../../../data/icons/ilha-check-symbolic.svg"
                ))
                .icon()
                .size(32)
                .opacity(if total == 0 { 0.3 * alpha } else { alpha }),
            )
        } else {
            text::title1(pending.to_string())
                .size(34)
                .font(cosmic::font::bold())
                .class(cosmic::theme::Text::Color(white(alpha)))
                .into()
        })
        .center(112)
        .into(),
    ]);
    let mut info = vec![
        label(
            match pending {
                0 => "Tarefas",
                1 => "Pendente",
                _ => "Pendentes",
            },
            15,
            white(alpha),
        ),
        label(
            match (total, done) {
                (0, _) => "Lista vazia".to_owned(),
                (t, d) if d == t => "Tudo feito".to_owned(),
                (t, d) => format!("{d} de {t} feitas"),
            },
            12,
            white(0.55 * alpha),
        ),
    ];
    // Ações da lista ficam sob o contador, longe das abas.
    let actions: Vec<Element<'_, Message>> = [
        (done > 0).then(|| chip_action("Limpar feitas", Message::TodoClearDone, false, alpha)),
        (total > 0).then(|| {
            if todo.confirm_clear {
                chip_action("Confirmar?", Message::TodoClearAll, true, alpha)
            } else {
                chip_action("Limpar tudo", Message::TodoClearAll, false, alpha)
            }
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !actions.is_empty() {
        info.push(widget::Space::new().height(6).into());
        info.push(row::with_children(actions).spacing(6).into());
    }
    let summary = row::with_children(vec![
        ring.into(),
        column::with_children(info)
            .width(Length::Fill)
            .spacing(4)
            .into(),
    ])
    .spacing(14)
    // Largura para os dois botões de limpar caberem lado a lado.
    .width(320)
    .align_y(Alignment::Center);
    let input = pill(
        row::with_children(vec![
            field(
                "Adicionar tarefa…",
                &todo.draft,
                Message::TodoDraft,
                false,
                alpha,
            )
            .on_submit(|_| Message::TodoAdd)
            .width(Length::Fill)
            .into(),
        ])
        .align_y(Alignment::Center)
        .into(),
        alpha,
    );
    // Pendentes primeiro; o índice continua o da lista salva.
    let mut order: Vec<usize> = (0..total).collect();
    order.sort_by_key(|&index| todo.items[index].done);
    let list: Element<'_, Message> = if total == 0 {
        empty_state(
            include_bytes!("../../../data/icons/ilha-check-symbolic.svg"),
            "Escreva acima e aperte Enter",
            None,
            Length::Fixed(TODO_LIST_HEIGHT),
            alpha,
        )
    } else {
        let scroll = widget::scrollable(
            column::with_children(
                order
                    .into_iter()
                    .map(|index| todo_row(index, &todo.items[index], alpha))
                    .collect::<Vec<_>>(),
            )
            .spacing(TODO_ROW_GAP),
        )
        .direction(hidden_scrollbar())
        .on_scroll(|viewport| {
            let y = viewport.relative_offset().y;
            Message::TodoScrolled(if y.is_finite() { y } else { 0.0 })
        })
        .height(TODO_LIST_HEIGHT)
        .width(Length::Fill);
        let mut parts = vec![scroll.into()];
        if total > TODO_VISIBLE {
            parts.push(scroll_bar(
                TODO_VISIBLE as f32 / total as f32,
                todo.scroll,
                true,
                Length::Fixed(TODO_LIST_HEIGHT),
                alpha,
            ));
        }
        row::with_children(parts).spacing(6).into()
    };
    let mut right = vec![input, list];
    if let Some(error) = &todo.error {
        right.push(
            text::caption(error)
                .size(11)
                .class(cosmic::theme::Text::Color(Color::from_rgba(
                    1.0, 0.4, 0.4, alpha,
                )))
                .ellipsize(ONE_LINE)
                .into(),
        );
    }
    container(
        row::with_children(vec![
            summary.into(),
            divider_h(128.0, alpha),
            column::with_children(right)
                .spacing(10)
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
        ])
        .spacing(24)
        .align_y(Alignment::Center),
    )
    .height(Length::Fill)
    .into()
}

const MIXER_ROW: f32 = 28.0;
const MIXER_VISIBLE: usize = 4;

/// Mixer: à esquerda o volume geral e a saída, à direita uma linha por app.
fn mixer_page(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let mixer = match &ilha.mixer {
        Some(Ok(mixer)) => mixer,
        Some(Err(error)) => {
            return container(label(error.as_str(), 12, white(0.5 * alpha)))
                .center(Length::Fill)
                .into();
        }
        None => return widget::Space::new().into(),
    };
    let dragged = |target: &MixerTarget, percent: u8| match &ilha.mixer_drag {
        Some((dragging, value)) if dragging == target => *value,
        _ => percent,
    };
    let system = dragged(&MixerTarget::System, mixer.percent);
    let general = column::with_children(vec![
        row::with_children(vec![
            text::title3(format!("{system}%"))
                .class(cosmic::theme::Text::Color(white(alpha)))
                .width(Length::Fill)
                .into(),
            mute_button(mixer.muted, MixerTarget::System, alpha),
        ])
        .align_y(Alignment::Center)
        .into(),
        volume_slider(MixerTarget::System, system, 6.0, alpha),
        text::caption(&mixer.device)
            .size(11)
            .class(cosmic::theme::Text::Color(white(0.45 * alpha)))
            .ellipsize(ONE_LINE)
            .into(),
    ])
    .spacing(6)
    .width(190);
    let apps: Element<'_, Message> = if mixer.apps.is_empty() {
        empty_state(
            include_bytes!("../../../data/icons/ilha-volume-symbolic.svg"),
            "Nenhum app tocando som",
            None,
            Length::Fixed(MIXER_ROW * MIXER_VISIBLE as f32),
            alpha,
        )
    } else {
        let rows = mixer.apps.iter().map(|app| {
            let target = MixerTarget::App(app.name.clone());
            let percent = dragged(&target, app.percent);
            row::with_children(vec![
                text::body(&app.name)
                    .size(13)
                    .class(cosmic::theme::Text::Color(white(alpha)))
                    .ellipsize(ONE_LINE)
                    .width(110)
                    .into(),
                volume_slider(target.clone(), percent, 4.0, alpha),
                text::caption(format!("{percent}%"))
                    .size(11)
                    .class(cosmic::theme::Text::Color(white(0.5 * alpha)))
                    .width(32)
                    .align_x(Alignment::End)
                    .into(),
                mute_button(app.muted, target, alpha),
            ])
            .spacing(8)
            .height(MIXER_ROW)
            .align_y(Alignment::Center)
            .into()
        });
        let shown = mixer.apps.len().min(MIXER_VISIBLE);
        let height = MIXER_ROW * shown as f32;
        let list = widget::scrollable(column::with_children(rows.collect::<Vec<_>>()))
            .direction(hidden_scrollbar())
            .on_scroll(|viewport| {
                let y = viewport.relative_offset().y;
                Message::MixerScrolled(if y.is_finite() { y } else { 0.0 })
            })
            .height(height)
            .width(Length::Fill);
        let mut parts = vec![list.into()];
        if mixer.apps.len() > MIXER_VISIBLE {
            parts.push(scroll_bar(
                MIXER_VISIBLE as f32 / mixer.apps.len() as f32,
                ilha.mixer_scroll,
                true,
                Length::Fixed(height),
                alpha,
            ));
        }
        row::with_children(parts).spacing(6).into()
    };
    row::with_children(vec![general.into(), divider(alpha), apps])
        .spacing(24)
        .align_y(Alignment::Center)
        .into()
}

/// Slider de volume do mixer, com o ponto branco para arrastar.
fn volume_slider(
    target: MixerTarget,
    percent: u8,
    rail: f32,
    alpha: f32,
) -> Element<'static, Message> {
    let style = move |_: &cosmic::Theme| cosmic::iced::widget::slider::Style {
        rail: cosmic::iced::widget::slider::Rail {
            backgrounds: (white(alpha).into(), white(0.2 * alpha).into()),
            width: rail,
            border: Border {
                radius: (rail / 2.0).into(),
                ..Default::default()
            },
        },
        handle: cosmic::iced::widget::slider::Handle {
            shape: cosmic::iced::widget::slider::HandleShape::Circle { radius: rail + 1.0 },
            background: white(alpha).into(),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
        breakpoint: cosmic::iced::widget::slider::Breakpoint {
            color: Color::TRANSPARENT,
        },
    };
    widget::slider(0..=100u8, percent, move |value| {
        Message::MixerVolume(target.clone(), value)
    })
    .on_release(Message::MixerReleased)
    .height(16.0)
    .width(Length::Fill)
    .class(cosmic::theme::iced::Slider::Custom {
        active: Rc::new(style),
        hovered: Rc::new(style),
        dragging: Rc::new(style),
    })
    .into()
}

/// Mudo do mixer; mudo, o ícone fica apagado.
fn mute_button(muted: bool, target: MixerTarget, alpha: f32) -> Element<'static, Message> {
    let handle = if muted {
        icon::from_svg_bytes(include_bytes!(
            "../../../data/icons/ilha-volume-muted-symbolic.svg"
        ))
    } else {
        icon::from_svg_bytes(include_bytes!(
            "../../../data/icons/ilha-volume-symbolic.svg"
        ))
    };
    button::custom(
        handle
            .icon()
            .size(14)
            .opacity(if muted { 0.45 } else { 0.9 } * alpha),
    )
    .padding(5)
    .on_press(Message::MixerMute(target))
    .class(cosmic::theme::Button::Transparent)
    .into()
}

const TODO_ROW_HEIGHT: f32 = 32.0;
const TODO_ROW_GAP: f32 = 3.0;
const TODO_VISIBLE: usize = 3;
/// Exatamente `TODO_VISIBLE` linhas: dá para saber quando há mais para rolar.
const TODO_LIST_HEIGHT: f32 =
    TODO_VISIBLE as f32 * TODO_ROW_HEIGHT + (TODO_VISIBLE - 1) as f32 * TODO_ROW_GAP;

/// Barra de rolagem fina desenhada à mão (a do iced é larga e não esmaece com
/// a ilha). `visible` é a fração do conteúdo que cabe; `scroll`, 0..1.
pub(crate) fn scroll_bar(
    visible: f32,
    scroll: f32,
    vertical: bool,
    length: Length,
    alpha: f32,
) -> Element<'static, Message> {
    let (before, thumb, after) = portions(visible, scroll);
    let part = |portion: u16, color: Option<Color>| -> Element<'static, Message> {
        let part = container(widget::Space::new());
        let part = if vertical {
            part.width(3).height(Length::FillPortion(portion))
        } else {
            part.height(3).width(Length::FillPortion(portion))
        };
        part.class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: color.map(Into::into),
                border: Border {
                    radius: 1.5.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }))
        .into()
    };
    let parts = vec![
        part(before, None),
        part(thumb, Some(white(0.4 * alpha))),
        part(after, None),
    ];
    let track: Element<'static, Message> = if vertical {
        column::with_children(parts).height(length).into()
    } else {
        row::with_children(parts).width(length).into()
    };
    container(track)
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(white(0.06 * alpha).into()),
                border: Border {
                    radius: 1.5.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }))
        .into()
}

/// Proporções (em milésimos) do vão antes, da alça e do vão depois, dada a
/// fração visível do conteúdo e a rolagem (0..1).
fn portions(visible: f32, scroll: f32) -> (u16, u16, u16) {
    let thumb = visible.clamp(0.1, 1.0);
    let top = scroll.clamp(0.0, 1.0) * (1.0 - thumb);
    let to = |value: f32| ((value * 1000.0).round() as u16).max(1);
    (to(top), to(thumb), to(1.0 - thumb - top))
}

/// Botão com fundo de pílula para ações soltas (Limpar da bandeja e das
/// tarefas); `danger` pinta de vermelho (confirmação).
fn chip_action(
    title: &'static str,
    action: Message,
    danger: bool,
    alpha: f32,
) -> Element<'static, Message> {
    let tint = if danger {
        Color::from_rgb(1.0, 0.45, 0.45)
    } else {
        Color::WHITE
    };
    let look = move |opacity: f32| button::Style {
        background: Some(
            Color {
                a: opacity * alpha,
                ..tint
            }
            .into(),
        ),
        border_radius: 11.0.into(),
        ..Default::default()
    };
    let text = if danger {
        Color { a: alpha, ..tint }
    } else {
        white(0.75 * alpha)
    };
    button::custom(label(title, 11, text))
        .padding([4, 12])
        .on_press(action)
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| look(0.07)),
            disabled: Box::new(move |_| look(0.07)),
            hovered: Box::new(move |_, _| look(0.13)),
            pressed: Box::new(move |_, _| look(0.18)),
        })
        .into()
}

fn todo_row(index: usize, task: &crate::todo::Task, alpha: f32) -> Element<'_, Message> {
    let done = task.done;
    // Marcador redondo: vazado pendente; azul com ✓ quando feita.
    let mark = container(if done {
        Element::from(
            icon::from_svg_bytes(include_bytes!(
                "../../../data/icons/ilha-check-symbolic.svg"
            ))
            .icon()
            .size(12)
            .opacity(alpha),
        )
    } else {
        widget::Space::new().into()
    })
    .width(18)
    .height(18)
    .align_x(Alignment::Center)
    .align_y(Alignment::Center)
    .class(cosmic::theme::Container::custom(move |_| {
        container::Style {
            background: done.then(|| Color { a: alpha, ..BLUE }.into()),
            border: Border {
                radius: 9.0.into(),
                width: if done { 0.0 } else { 1.5 },
                color: white(0.4 * alpha),
            },
            ..Default::default()
        }
    }));
    let row_look = move |opacity: f32| button::Style {
        background: (opacity > 0.0).then(|| white(opacity * alpha).into()),
        border_radius: 8.0.into(),
        ..Default::default()
    };
    let toggle = button::custom(
        row::with_children(vec![
            mark.into(),
            text::body(&task.title)
                .size(13)
                .class(cosmic::theme::Text::Color(white(
                    if done { 0.35 } else { 0.95 } * alpha,
                )))
                .ellipsize(ONE_LINE)
                .width(Length::Fill)
                .into(),
        ])
        .spacing(10)
        .align_y(Alignment::Center)
        .height(Length::Fill),
    )
    .padding([0, 10])
    .height(TODO_ROW_HEIGHT)
    .width(Length::Fill)
    .on_press(Message::TodoToggle(index))
    .class(cosmic::theme::Button::Custom {
        active: Box::new(move |_, _| row_look(0.0)),
        disabled: Box::new(move |_| row_look(0.0)),
        hovered: Box::new(move |_, _| row_look(0.05)),
        pressed: Box::new(move |_, _| row_look(0.08)),
    });
    let remove = button::custom(label("×", 14, white(0.35 * alpha)))
        .padding([2, 8])
        .on_press(Message::TodoRemove(index))
        .class(cosmic::theme::Button::Transparent);
    row::with_children(vec![toggle.into(), hint(remove, "Apagar", alpha)])
        .spacing(2)
        .align_y(Alignment::Center)
        .into()
}

fn tray_page(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let count = ilha.tray.files.items.len();
    let inside: Element<'_, Message> = if count == 0 {
        empty_state(
            include_bytes!("../../../data/icons/ilha-tray-symbolic.svg"),
            if ilha.tray.hovered {
                "Solte para guardar aqui"
            } else {
                "Arraste arquivos até a ilha"
            },
            None,
            Length::Fill,
            alpha,
        )
    } else {
        // Todos os cartões numa fileira que rola para o lado (a roda do mouse
        // também rola); antes os mais antigos viravam só um "+N" inacessível.
        let tiles: Vec<Element<'_, Message>> = ilha
            .tray
            .files
            .items
            .iter()
            .rev()
            .map(|path| tray_tile(path, ilha.tray.selected.contains(path), alpha))
            .collect();
        let strip = cosmic::iced::widget::scrollable(row::with_children(tiles).spacing(TRAY_GAP))
            .id(tray_scroll_id())
            .direction(cosmic::iced::widget::scrollable::Direction::Horizontal(
                cosmic::iced::widget::scrollable::Scrollbar::hidden(),
            ))
            .on_scroll(|viewport| {
                let x = viewport.relative_offset().x;
                Message::TrayScrolled(if x.is_finite() { x } else { 0.0 })
            })
            .width(Length::Fill);
        // Seleção por área por dentro da mouse_area: a do libcosmic captura todo
        // clique, e o vazio da fileira é onde o retângulo começa.
        let strip = crate::lasso::lasso(strip.into(), alpha);
        let strip = cosmic::iced::widget::mouse_area(strip).on_scroll(|delta| {
            Message::TrayWheel(match delta {
                cosmic::iced::mouse::ScrollDelta::Lines { x, y } => -(x + y) * 60.0,
                cosmic::iced::mouse::ScrollDelta::Pixels { x, y } => -(x + y),
            })
        });

        let content = count as f32 * TRAY_TILE + (count.saturating_sub(1)) as f32 * TRAY_GAP;
        let visible = TRAY_VIEW / content;
        let mut parts = vec![strip.into()];
        if visible < 1.0 {
            parts.push(scroll_bar(
                visible,
                ilha.tray.scroll,
                false,
                Length::Fill,
                alpha,
            ));
        }
        column::with_children(parts).spacing(6).into()
    };
    let zone = cosmic::iced::widget::stack(vec![
        cosmic::iced::widget::canvas(crate::tray_core::DropZone {
            color: if ilha.tray.hovered {
                Color { a: alpha, ..BLUE }
            } else {
                Color::TRANSPARENT
            },
            radius: 14.0,
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
        container(inside)
            .padding([0, if count == 0 { 0 } else { 8 }])
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(if count == 0 {
                Alignment::Center
            } else {
                Alignment::Start
            })
            .align_y(Alignment::Center)
            .into(),
    ])
    .width(Length::Fill)
    .height(Length::Fill);
    let mut content = vec![zone.into()];
    if let Some(error) = &ilha.tray.error {
        content.push(
            text::caption(error)
                .size(11)
                .class(cosmic::theme::Text::Color(white(0.65 * alpha)))
                .ellipsize(ONE_LINE)
                .into(),
        );
    }
    column::with_children(content)
        .spacing(4)
        .height(Length::Fill)
        .into()
}

/// Ícones próprios da bandeja: mesma folha cinza para todos, com o desenho
/// do tipo; os do tema vinham com cara de Linux e não combinavam entre si.
fn file_icon(name: &str, size: u16, alpha: f32) -> Element<'static, Message> {
    let svg: &'static [u8] = match name {
        "folder" => include_bytes!("../../../data/icons/tray/folder.svg"),
        "application-pdf" => include_bytes!("../../../data/icons/tray/pdf.svg"),
        "image-x-generic" => include_bytes!("../../../data/icons/tray/image.svg"),
        "audio-x-generic" => include_bytes!("../../../data/icons/tray/audio.svg"),
        "video-x-generic" => include_bytes!("../../../data/icons/tray/video.svg"),
        "package-x-generic" => include_bytes!("../../../data/icons/tray/archive.svg"),
        "text-x-script" => include_bytes!("../../../data/icons/tray/code.svg"),
        "x-office-document" => include_bytes!("../../../data/icons/tray/document.svg"),
        "x-office-spreadsheet" => include_bytes!("../../../data/icons/tray/sheet.svg"),
        "x-office-presentation" => include_bytes!("../../../data/icons/tray/slides.svg"),
        _ => include_bytes!("../../../data/icons/tray/text.svg"),
    };
    icon::from_svg_bytes(svg)
        .icon()
        .size(size)
        .opacity(alpha)
        .into()
}

fn tray_tile(path: &std::path::Path, selected: bool, alpha: f32) -> Element<'static, Message> {
    let name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned();
    let icon_name = crate::tray_core::icon_name(path);
    let kind = if icon_name == "folder" {
        "Pasta".into()
    } else {
        path.extension().map_or_else(
            || "Arquivo".into(),
            |ext| ext.to_string_lossy().to_uppercase(),
        )
    };
    // Etiqueta do tipo e × na mesma linha: alinhados por construção.
    let header = row::with_children(vec![
        container(label(kind, 9, white(0.55 * alpha)))
            .padding([0, 6])
            .height(18)
            .align_y(Alignment::Center)
            .class(cosmic::theme::Container::custom(move |_| {
                container::Style {
                    background: Some(white(0.07 * alpha).into()),
                    border: Border {
                        radius: 4.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            }))
            .into(),
        widget::Space::new().width(Length::Fill).into(),
        // × desenhado em SVG e sem fundo: o caractere "×" fica fora do centro da fonte.
        button::custom(
            icon::from_svg_bytes(include_bytes!(
                "../../../data/icons/ilha-close-symbolic.svg"
            ))
            .icon()
            .size(14)
            .opacity(0.6 * alpha),
        )
        .padding(2)
        .on_press(Message::TrayRemove(path.to_owned()))
        .class(cosmic::theme::Button::Transparent)
        .into(),
    ])
    .height(18)
    .align_y(Alignment::Center);
    let tile = column::with_children(vec![
        header.into(),
        file_icon(icon_name, 36, alpha),
        text::caption(name)
            .size(11)
            .class(cosmic::theme::Text::Color(white(alpha)))
            .ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(2)))
            // Nomes sem espaço (Foto_da_viagem_17.jpg) quebram por letra, não estouram.
            .wrapping(Wrapping::WordOrGlyph)
            .align_x(Alignment::Center)
            .width(Length::Fill)
            .height(30)
            .into(),
    ])
    .spacing(3)
    .width(Length::Fill)
    .align_x(Alignment::Center);
    // 102 + a barra de rolagem (6 + 3) cabem nos 112 do conteúdo da página.
    crate::file_drag::source(
        container(tile)
            .padding([6, 8])
            .width(TRAY_TILE)
            .height(102)
            .into(),
        path.to_owned(),
        selected,
        alpha,
    )
}

/// Cartões cobertos pelo trecho horizontal `from`..`to` da fileira (posições
/// na tela, da esquerda), com a rolagem `scroll` (0..1). Índices na ordem
/// exibida, a mais recente primeiro.
pub fn lasso_hits(count: usize, scroll: f32, from: f32, to: f32) -> Vec<usize> {
    let (low, high) = (from.min(to), from.max(to));
    if high - low < 1.0 {
        return Vec::new();
    }
    let content = count as f32 * TRAY_TILE + count.saturating_sub(1) as f32 * TRAY_GAP;
    let offset = scroll.clamp(0.0, 1.0) * (content - TRAY_VIEW).max(0.0);
    (0..count)
        .filter(|&index| {
            let left = index as f32 * (TRAY_TILE + TRAY_GAP) - offset;
            left < high && left + TRAY_TILE > low
        })
        .collect()
}

/// Fileira de cartões da bandeja, rolada pela roda do mouse.
pub fn tray_scroll_id() -> cosmic::iced::widget::Id {
    cosmic::iced::widget::Id::new("bandeja")
}

pub fn compact_tray(ilha: &Ilha, alpha: f32) -> Element<'static, Message> {
    let count = ilha.tray.files.items.len();
    row::with_children(vec![
        symbol("ilha-tray-symbolic", 14, alpha),
        widget::Space::new().width(Length::Fill).into(),
        label(count.to_string(), 12, white(alpha)),
        symbol("text-x-generic-symbolic", 12, alpha),
    ])
    .spacing(4)
    .width(320)
    .padding([0, 16])
    .align_y(Alignment::Center)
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
            let marked = offset == 0 || ilha.calendar.agenda.has(day);
            let dot = container(widget::Space::new()).width(4).height(4).class(
                cosmic::theme::Container::custom(move |_| container::Style {
                    background: marked.then(|| color.into()),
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
        container(timer_ring(ilha, 112.0, true, alpha))
            .width(112)
            .height(112),
    )
    .padding(0)
    .on_press(Message::Page(Page::Timer))
    .class(cosmic::theme::Button::Transparent);
    row::with_children(vec![
        player,
        divider(alpha),
        button::custom(dates)
            .padding(0)
            .width(Length::Fill)
            .on_press(Message::Page(Page::Calendar))
            .class(cosmic::theme::Button::Transparent)
            .into(),
        divider(alpha),
        corner.into(),
    ])
    .spacing(14)
    .align_y(Alignment::Center)
    .into()
}

fn art(player: Option<&media::Player>, size: f32, alpha: f32) -> Element<'static, Message> {
    // Proporcional ao do player (22 em 112); nas capas pequenas da ilha fechada
    // esse raio quase some, então elas ficam mais redondas.
    let radius = if size < 40.0 {
        size * 0.3
    } else {
        size * 22.0 / 112.0
    };
    rounded_art(player, size, radius, alpha)
}

/// Capa voando da bolinha/pílula até a da Música: o raio passa aos poucos do
/// das capas pequenas para o da grande, sem o degrau de `art` nos 40 px.
pub fn morph_art(ilha: &Ilha, size: f32) -> Element<'static, Message> {
    let t = ((size - 16.0) / (112.0 - 16.0)).clamp(0.0, 1.0);
    let radius = size * (0.3 + (22.0 / 112.0 - 0.3) * t);
    rounded_art(ilha.player(), size, radius, 1.0)
}

fn rounded_art(
    player: Option<&media::Player>,
    size: f32,
    radius: f32,
    alpha: f32,
) -> Element<'static, Message> {
    let content = if let Some(art) = player.and_then(|player| player.art.as_ref()) {
        let framed_logo = art.is_app_icon && size >= 40.0;
        let image_size = if framed_logo { size * 0.46 } else { size };
        let image = cosmic::iced::widget::image(art.handle.clone())
            .width(image_size)
            .height(image_size)
            .border_radius(if framed_logo { 0.0 } else { radius })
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
                    radius: radius.into(),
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
    big: bool,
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
    // Grande na aba Música; o círculo do play envolve o ícone e o padding.
    let (size, padding) = match (big, primary) {
        (false, true) => (18, 6),
        (false, false) => (16, 4),
        (true, true) => (24, 10),
        (true, false) => (20, 6),
    };
    let primary_style = move |opacity: f32| button::Style {
        background: Some(white(opacity * alpha).into()),
        border_radius: f32::from(size / 2 + padding).into(),
        ..Default::default()
    };
    let button = button::custom(
        icon::from_svg_bytes(svg)
            .icon()
            .size(size)
            .opacity(if enabled { alpha } else { 0.2 * alpha }),
    )
    .padding(padding)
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
        details.push(crate::marquee::title(player.display_title(), 14, alpha));
        // Artista na linha do título; a troca de player, só o ícone, ao lado.
        let mut subtitle: Vec<Element<'_, Message>> = vec![
            text::caption(
                [&player.track.artist, &player.track.album]
                    .into_iter()
                    .find(|value| !value.is_empty())
                    .cloned()
                    .unwrap_or_default(),
            )
            .size(11)
            .class(cosmic::theme::Text::Color(white(0.55 * alpha)))
            .ellipsize(ONE_LINE)
            .width(Length::Fill)
            .into(),
        ];
        subtitle.extend(player_selector(ilha, player, true, alpha));
        details.push(
            row::with_children(subtitle)
                .spacing(6)
                .align_y(Alignment::Center)
                .into(),
        );
        // Como na aba Música: controles no meio, tempos sob as pontas da barra.
        details.push(
            container(
                row::with_children(vec![
                    transport(
                        media::Action::Previous,
                        player.previous,
                        false,
                        false,
                        alpha,
                    ),
                    transport(
                        media::Action::PlayPause,
                        player.toggle,
                        player.playing,
                        false,
                        alpha,
                    ),
                    transport(media::Action::Next, player.next, false, false, alpha),
                ])
                .spacing(14)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .into(),
        );
        if let Some(length) = player.length.filter(|length| !length.is_zero()) {
            let position = shown_position(ilha, player, length);
            let time = |value: Duration| {
                label(
                    timer::fmt(Duration::from_secs(value.as_secs())),
                    10,
                    white(0.5 * alpha),
                )
            };
            details.push(seek_bar(ilha, player, length, alpha));
            details.push(
                row::with_children(vec![
                    time(position),
                    widget::Space::new().width(Length::Fill).into(),
                    time(length),
                ])
                .into(),
            );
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
    // A capa abre a aba Música.
    let cover = button::custom(art(player, 112.0, alpha))
        .padding(0)
        .on_press_maybe(player.is_some().then_some(Message::Page(Page::Media)))
        .class(cosmic::theme::Button::Transparent);
    row::with_children(vec![
        cover.into(),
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

/// Aba Música: o player completo. Capa grande à esquerda; à direita, no
/// desenho do widget do HyperOS, título, controles e tempos ao lado da barra.
fn media_page(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let Some(player) = ilha.player() else {
        return container(label("Nada tocando", 14, white(0.55 * alpha)))
            .center(Length::Fill)
            .into();
    };
    let subtitle = [&player.track.artist, &player.track.album]
        .into_iter()
        .filter(|value| !value.is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" · ");
    let mut top: Vec<Element<'_, Message>> = vec![
        column::with_children(vec![
            crate::marquee::title(player.display_title(), 18, alpha),
            text::body(subtitle)
                .size(13)
                .class(cosmic::theme::Text::Color(white(0.55 * alpha)))
                .ellipsize(ONE_LINE)
                .into(),
        ])
        .spacing(2)
        .width(Length::Fill)
        .into(),
    ];
    if let Some(selector) = player_selector(ilha, player, false, alpha) {
        top.push(container(selector).width(120).into());
    }
    // Volume do app que toca, quando o mixer o acha pelo nome; senão o geral
    // (apps de navegador, como o YouTube Music, tocam pelo processo do Chrome).
    if let Some(Ok(mixer)) = &ilha.mixer {
        let (target, percent, muted) = match mixer
            .apps
            .iter()
            .find(|app| app.name.eq_ignore_ascii_case(&player.app_name))
        {
            Some(app) => (MixerTarget::App(app.name.clone()), app.percent, app.muted),
            None => (MixerTarget::System, mixer.percent, mixer.muted),
        };
        let percent = match &ilha.mixer_drag {
            Some((dragging, value)) if *dragging == target => *value,
            _ => percent,
        };
        top.push(mute_button(muted, target.clone(), alpha));
        top.push(
            container(volume_slider(target, percent, 4.0, alpha))
                .width(100)
                .into(),
        );
    }
    let controls = row::with_children(vec![
        transport(media::Action::Previous, player.previous, false, true, alpha),
        transport(
            media::Action::PlayPause,
            player.toggle,
            player.playing,
            true,
            alpha,
        ),
        transport(media::Action::Next, player.next, false, true, alpha),
    ])
    .spacing(32)
    .align_y(Alignment::Center);
    let time = |value: Duration| {
        container(label(
            timer::fmt(Duration::from_secs(value.as_secs())),
            12,
            white(0.5 * alpha),
        ))
        .width(40)
        .align_x(Alignment::Center)
        .into()
    };
    let bar: Element<'_, Message> = match player.length.filter(|length| !length.is_zero()) {
        Some(length) => {
            let position = shown_position(ilha, player, length);
            row::with_children(vec![
                time(position),
                container(seek_bar(ilha, player, length, alpha))
                    .width(Length::Fill)
                    .into(),
                time(length),
            ])
            .spacing(10)
            .align_y(Alignment::Center)
            .into()
        }
        None => media_progress(0.0, alpha),
    };
    let right = column::with_children(vec![
        row::with_children(top)
            .spacing(12)
            .align_y(Alignment::Center)
            .into(),
        widget::Space::new().height(Length::Fill).into(),
        container(controls)
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .into(),
        widget::Space::new().height(Length::Fill).into(),
        bar,
    ])
    .height(112)
    .width(Length::Fill);
    // Abrindo, a capa voando ocupa este lugar até a ilha assentar.
    let art_alpha = if ilha.art_morphing() { 0.0 } else { alpha };
    row::with_children(vec![art(Some(player), 112.0, art_alpha), right.into()])
        .spacing(20)
        .align_y(Alignment::Center)
        .into()
}

/// Troca de player, quando há outro tocando algo diferente.
fn player_selector<'a>(
    ilha: &'a Ilha,
    player: &'a media::Player,
    icon_only: bool,
    alpha: f32,
) -> Option<Element<'a, Message>> {
    if !ilha.media.as_ref().is_some_and(|update| {
        update
            .players
            .iter()
            .any(|other| other.id != player.id || other.track != player.track)
    }) {
        return None;
    }
    let switch = icon::from_svg_bytes(include_bytes!(
        "../../../data/icons/ilha-media-switch-symbolic.svg"
    ))
    .icon()
    .size(10)
    .opacity(0.6 * alpha);
    if icon_only {
        let selector = button::custom(switch)
            .padding(4)
            .on_press(Message::NextPlayer)
            .class(cosmic::theme::Button::Transparent);
        return Some(hint(
            selector,
            format!("Trocar player ({})", player.app_name),
            alpha,
        ));
    }
    let selector = button::custom(
        row::with_children(vec![
            switch.into(),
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
    Some(hint(selector, "Trocar player", alpha))
}

/// Tempo sob a barra: o ponto sendo arrastado, senão a posição do player.
fn shown_position(ilha: &Ilha, player: &media::Player, length: Duration) -> Duration {
    match ilha
        .seek_drag
        .as_ref()
        .filter(|(id, track, _)| *id == player.id && *track == player.track)
    {
        Some((_, _, fraction)) => length.mul_f64(f64::from(*fraction)),
        None => ilha
            .seek_position(player)
            .unwrap_or_else(|| player.position())
            .min(length),
    }
}

/// Barra de progresso; com seek, arrastável. A dica mostra o tempo.
fn seek_bar<'a>(
    ilha: &'a Ilha,
    player: &'a media::Player,
    length: Duration,
    alpha: f32,
) -> Element<'a, Message> {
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
    crate::time_hint::show(progress, tip)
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

/// Capa na bolinha ao lado da ilha fechada (a pílula está com o timer).
/// Lado múltiplo de 4: o iced reduz a imagem para o múltiplo de 4 acima e
/// trunca a posição nessa escala; com 18 px a capa subia ~0,7 px.
pub fn bubble_media(ilha: &Ilha, alpha: f32) -> Element<'static, Message> {
    // Pausada, a mídia sai da bolinha; enquanto ela some, mostra a capa do
    // player pausado, não o ícone genérico.
    art(ilha.compact_media().or_else(|| ilha.player()), 16.0, alpha)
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
        // Voando para a capa grande da Música, a cópia que voa toma o lugar.
        art(
            Some(player),
            20.0,
            if ilha.art_morphing() { 0.0 } else { alpha },
        ),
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
pub fn timer_notice(text: &str, alpha: f32) -> Element<'static, Message> {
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

pub fn agenda_notice(
    alert: &crate::calendar_panel::Alert,
    alpha: f32,
) -> Element<'static, Message> {
    use crate::calendar_panel::Alert;
    let (title, when) = match alert {
        Alert::Soon { title, minutes } => (title, format!("em {minutes} min")),
        Alert::Now(title) => (title, "agora".to_owned()),
        Alert::Today(title) => (title, "hoje".to_owned()),
    };
    row::with_children(vec![
        symbol("x-office-calendar-symbolic", 16, alpha),
        text::body(title.to_owned())
            .size(13)
            .ellipsize(ONE_LINE)
            .class(cosmic::theme::Text::Color(white(alpha)))
            .width(Length::Fill)
            .into(),
        label(when, 11, Color { a: alpha, ..BLUE }),
    ])
    .spacing(10)
    .width(320)
    .padding([0, 16])
    .align_y(Alignment::Center)
    .into()
}

/// Estado vazio de uma lista (agenda, tarefas, mixer): painel arredondado com
/// a altura reservada à lista e ícone, texto e ação no centro, na mesma
/// linguagem dos blocos do timer. Sem ele a coluna virava um vão escuro.
pub(crate) fn empty_state<'a>(
    svg: &'static [u8],
    title: &'static str,
    action: Option<Element<'a, Message>>,
    height: Length,
    alpha: f32,
) -> Element<'a, Message> {
    let mut items = vec![
        {
            // Simbólico: ícones com `currentColor` saíam pretos sobre o painel.
            let mut handle = icon::from_svg_bytes(svg);
            handle.symbolic = true;
            handle
        }
        .icon()
        .size(18)
        .opacity(0.35 * alpha)
        .into(),
        label(title, 12, white(0.5 * alpha)),
    ];
    items.extend(action);
    container(
        column::with_children(items)
            .spacing(6)
            .align_x(Alignment::Center),
    )
    .center_x(Length::Fill)
    .center_y(height)
    .class(cosmic::theme::Container::custom(move |_| {
        container::Style {
            background: Some(white(0.035 * alpha).into()),
            border: Border {
                radius: 14.0.into(),
                width: 1.0,
                color: white(0.05 * alpha),
            },
            ..Default::default()
        }
    }))
    .into()
}

// Campos e rolagem compartilhados pelas páginas (calendário e tarefas).

/// Caixa arredondada que contém o campo e seus botões, como um só controle.
pub(crate) fn pill(content: Element<'_, Message>, alpha: f32) -> Element<'_, Message> {
    container(content)
        .padding([0, 4, 0, 8])
        .height(34)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(white(0.06 * alpha).into()),
                border: Border {
                    radius: 10.0.into(),
                    width: 1.0,
                    color: white(0.08 * alpha),
                },
                ..Default::default()
            }
        }))
        .into()
}

/// Rolagem sem barra: a barra padrão é larga e não esmaece com a ilha.
pub(crate) fn hidden_scrollbar() -> cosmic::iced::widget::scrollable::Direction {
    cosmic::iced::widget::scrollable::Direction::Vertical(
        cosmic::iced::widget::scrollable::Scrollbar::hidden(),
    )
}

pub(crate) fn field<'a>(
    placeholder: &'a str,
    value: &'a str,
    on_input: fn(String) -> Message,
    bad: bool,
    alpha: f32,
) -> widget::TextInput<'a, Message> {
    let look = move |focused: bool| widget::text_input::Appearance {
        // Sem fundo nem borda: a pílula em volta (`pill`) é o campo.
        background: Color::TRANSPARENT.into(),
        border_radius: 6.0.into(),
        border_offset: None,
        border_width: if bad { 1.0 } else { 0.0 },
        border_color: if bad {
            Color::from_rgba(1.0, 0.4, 0.4, alpha)
        } else if focused {
            Color {
                a: 0.55 * alpha,
                ..BLUE
            }
        } else {
            white(0.09 * alpha)
        },
        label_color: white(alpha),
        placeholder_color: white(0.4 * alpha),
        selected_text_color: white(alpha),
        icon_color: None,
        text_color: Some(white(alpha)),
        selected_fill: Color {
            a: 0.5 * alpha,
            ..BLUE
        },
    };
    widget::text_input(placeholder, value)
        .on_input(on_input)
        .size(13)
        .padding([7, 4])
        .style(cosmic::theme::TextInput::Custom {
            active: Box::new(move |_| look(false)),
            error: Box::new(move |_| look(false)),
            hovered: Box::new(move |_| look(false)),
            focused: Box::new(move |_| look(true)),
            disabled: Box::new(move |_| look(false)),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lasso_marks_the_tiles_it_covers() {
        // Cartões de 104 com 8 entre eles: 0..104, 112..216, 224..328.
        assert_eq!(lasso_hits(3, 0.0, 400.0, 150.0), vec![1, 2]);
        assert_eq!(lasso_hits(3, 0.0, 105.0, 111.0), Vec::<usize>::new());
        assert_eq!(lasso_hits(3, 0.0, 50.0, 50.0), Vec::<usize>::new());
        // Dez cartões (1112) numa fileira de 624: no fim, a rolagem desloca 488.
        assert_eq!(lasso_hits(10, 1.0, 0.0, 10.0), vec![4]);
    }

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

    #[test]
    fn scroll_indicator_shrinks_with_the_list_and_follows_the_offset() {
        // 6 tarefas, 3 visíveis: alça de metade da trilha.
        assert_eq!(portions(0.5, 0.0), (1, 500, 500));
        assert_eq!(portions(0.5, 1.0), (500, 500, 1));
        let (top, thumb, bottom) = portions(3.0 / 300.0, 0.5);
        assert_eq!(thumb, 100, "alça nunca some numa lista longa");
        assert_eq!(top, 450);
        assert_eq!(bottom, 450);
    }
}
