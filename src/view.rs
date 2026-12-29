use std::rc::Rc;
use std::time::{Duration, SystemTime};

use chrono::{Datelike, Local, TimeDelta};
use cosmic::Element;
use cosmic::iced::core::text::{Ellipsize, EllipsizeHeightLimit};
use cosmic::iced::{Alignment, Border, Color, Length};
use cosmic::widget::{self, button, column, container, icon, row, text};

use crate::app::{Ilha, Message, MixerTarget, Page};
use crate::{calendar, media, timer, wave};

use crate::ds::{self, GREEN, card, white};
const TRAY_GAP: f32 = 10.0;
const TRAY_TILE: f32 = 92.0;
/// Cartões à vista na bandeja; o resto da largura é a área de soltar.
const TRAY_SHOWN: usize = 4;

/// Largura de `count` cartões lado a lado.
fn tray_content(count: usize) -> f32 {
    count as f32 * TRAY_TILE + count.saturating_sub(1) as f32 * TRAY_GAP
}

/// Largura da fileira à vista: até `TRAY_SHOWN` cartões.
fn tray_view(count: usize) -> f32 {
    tray_content(count.min(TRAY_SHOWN))
}
/// Capa da música na pílula fechada.
pub(crate) fn pill_art() -> f32 {
    if thin_pill() { 16.0 } else { 20.0 }
}
/// Capa na bolinha: um pouco menor que a da pílula, que ali parecia cheia.
pub(crate) fn bubble_art() -> f32 {
    if thin_pill() { 16.0 } else { 18.0 }
}
/// Numa barra de tarefas fina, a capa normal encostava na curva da ponta.
fn thin_pill() -> bool {
    crate::native::pill_height() < 30.0
}
const ONE_LINE: Ellipsize = Ellipsize::End(EllipsizeHeightLimit::Lines(1));

fn label(value: impl Into<String>, size: u16, color: Color) -> Element<'static, Message> {
    text::body(value.into())
        .size(size)
        .class(cosmic::theme::Text::Color(color))
        .into()
}

/// Ícone próprio na cor do texto.
fn symbol(svg: &'static [u8], size: u16, alpha: f32) -> Element<'static, Message> {
    tinted_icon(svg, size, white(1.0), alpha)
}

/// Aba do painel: só o texto, com um tracinho no destaque embaixo da ativa.
fn control(
    title: &'static str,
    action: Message,
    active: bool,
    alpha: f32,
) -> Element<'static, Message> {
    let mark = container(widget::Space::new()).width(16).height(2).class(
        cosmic::theme::Container::custom(move |_| container::Style {
            background: active.then(|| {
                Color {
                    a: alpha,
                    ..ds::accent()
                }
                .into()
            }),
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
    // Com poucos arquivos, o × de cada um basta (mesma regra das tarefas).
    if ilha.page == Page::Tray && ilha.tray.files.items.len() >= CLEAR_ALL_FROM {
        tabs.push(chip_action("Limpar", Message::TrayClear, false, alpha));
    }
    tabs.push(
        button::custom(tinted_icon(
            include_bytes!("../assets/icons/ilha-settings-symbolic.svg"),
            16,
            white(1.0),
            0.55 * alpha,
        ))
        .padding(4)
        .on_press(Message::Settings(crate::settings::Action::Open))
        .class(cosmic::theme::Button::Transparent)
        .into(),
    );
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

/// Aba Tarefas: cartão do resumo (aro verde com feitas/total e a ação de
/// limpar) e cartão da lista, com o campo de adicionar em cima.
fn todo_page(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let todo = &ilha.todo;
    let total = todo.items.len();
    let pending = todo.pending();
    let done = total - pending;
    let progress = if total == 0 {
        0.0
    } else {
        done as f32 / total as f32
    };
    let ring = cosmic::iced::widget::stack(vec![
        cosmic::iced::widget::canvas(timer::Ring {
            fraction: progress,
            color: ds::tint(GREEN, alpha),
            track: white(0.12 * alpha),
            width: 5.0,
        })
        .width(TODO_RING)
        .height(TODO_RING)
        .into(),
        container(if total == 0 {
            tinted_icon(
                include_bytes!("../assets/icons/ilha-checkbox-symbolic.svg"),
                22,
                white(0.35),
                alpha,
            )
        } else {
            text::body(format!("{done}/{total}"))
                .size(crate::ds::TEXT_EMPHASIS)
                .font(cosmic::font::semibold())
                .class(cosmic::theme::Text::Color(white(ds::INK * alpha)))
                .into()
        })
        .center(TODO_RING)
        .into(),
    ]);
    let detail = match (total, pending) {
        (0, _) => "lista vazia".to_owned(),
        (_, 0) => "tudo feito".to_owned(),
        (_, 1) => "1 aberta".to_owned(),
        (_, n) => format!("{n} abertas"),
    };
    let mut summary = vec![
        ring.into(),
        column::with_children(vec![
            text::body("Tarefas")
                .size(ds::TEXT_BODY)
                .line_height(1.2)
                .font(cosmic::font::semibold())
                .class(cosmic::theme::Text::Color(white(ds::INK * alpha)))
                .into(),
            text::body(detail)
                .size(ds::TEXT_SMALL)
                .line_height(1.2)
                .class(cosmic::theme::Text::Color(white(ds::INK_DIM * alpha)))
                .into(),
        ])
        .align_x(Alignment::Center)
        .into(),
    ];
    // Uma ação por vez: limpar as feitas (2 ou mais; uma só sai pelo ×);
    // senão, com a lista grande, limpar tudo (confirma).
    if done >= 2 {
        summary.push(chip_action(
            "Limpar feitas",
            Message::TodoClearDone,
            false,
            alpha,
        ));
    } else if total >= CLEAR_ALL_FROM {
        summary.push(if todo.confirm_clear {
            chip_action("Confirmar?", Message::TodoClearAll, true, alpha)
        } else {
            chip_action("Limpar tudo", Message::TodoClearAll, false, alpha)
        });
    }
    let left = ds::card(
        column::with_children(summary)
            .spacing(8)
            .align_x(Alignment::Center),
        alpha,
    )
    .width(TODO_LEFT)
    .center_x(TODO_LEFT)
    .center_y(Length::Fill);
    let input = pill(
        row::with_children(vec![
            tinted_icon(
                include_bytes!("../assets/icons/ilha-plus-symbolic.svg"),
                14,
                white(0.5),
                alpha,
            ),
            field(
                "Adicionar tarefa",
                &todo.draft,
                Message::TodoDraft,
                false,
                alpha,
            )
            .on_submit(|_| Message::TodoAdd)
            .width(Length::Fill)
            .into(),
        ])
        .spacing(4)
        .align_y(Alignment::Center)
        .into(),
        alpha,
    );
    // Pendentes primeiro; o índice continua o da lista salva.
    let mut order: Vec<usize> = (0..total).collect();
    order.sort_by_key(|&index| todo.items[index].done);
    let list: Element<'_, Message> = if total == 0 {
        // Vazia: o convite no meio do cartão (sem outro painel dentro dele).
        container(label(
            "Escreva acima e aperte Enter",
            12,
            white(0.45 * alpha),
        ))
        .center_x(Length::Fill)
        .center_y(TODO_LIST_HEIGHT)
        .into()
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
                .size(crate::ds::TEXT_SMALL)
                .class(cosmic::theme::Text::Color(Color::from_rgba(
                    1.0, 0.4, 0.4, alpha,
                )))
                .ellipsize(ONE_LINE)
                .into(),
        );
    }
    row::with_children(vec![
        left.into(),
        ds::card(column::with_children(right).spacing(8), alpha)
            .width(Length::Fill)
            .into(),
    ])
    .spacing(ds::GAP)
    .height(Length::Fill)
    .into()
}

/// Conteúdo da aba Tarefas: campo (34) + 8 + lista, mais o PAD do cartão.
pub const TODO_HEIGHT: f32 = 34.0 + 8.0 + TODO_LIST_HEIGHT + 2.0 * ds::PAD as f32;
const TODO_RING: f32 = 64.0;
/// "Limpar tudo" só com a lista grande: com poucas, apagar uma a uma basta.
const CLEAR_ALL_FROM: usize = 5;
const TODO_LEFT: f32 = 170.0;

/// Altura do corpo do mixer: volume, saídas em até duas linhas de chips.
pub const MIXER_HEIGHT: f32 = 174.0;
const MIXER_ROW: f32 = 28.0;
const MIXER_VISIBLE: usize = 4;
/// Duas linhas de chips (22) com 6 de vão.
const OUTPUTS_HEIGHT: f32 = 50.0;

/// Mixer: à esquerda o volume geral e as saídas, à direita uma linha por app,
/// cada lado num cartão.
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
    // Uma linha por chip que não cabe: com três saídas, quebra em duas.
    let outputs = row::with_children(
        mixer
            .outputs
            .iter()
            .map(|output| output_chip(output, alpha))
            .collect::<Vec<_>>(),
    )
    .spacing(6)
    .wrap()
    .vertical_spacing(6);
    // Os chips quebram conforme o nome: só o layout sabe a altura de todos.
    let outputs = cosmic::iced::widget::sensor(outputs)
        .on_resize(|size| Message::OutputsResized(size.height));
    let mut outputs: Vec<Element<'_, Message>> = vec![
        widget::scrollable(outputs)
            .direction(hidden_scrollbar())
            .on_scroll(|viewport| {
                let y = viewport.relative_offset().y;
                Message::OutputsScrolled(if y.is_finite() { y } else { 0.0 })
            })
            .height(Length::Fixed(OUTPUTS_HEIGHT))
            .width(Length::Fill)
            .into(),
    ];
    if ilha.outputs_height > OUTPUTS_HEIGHT {
        outputs.push(scroll_bar(
            OUTPUTS_HEIGHT / ilha.outputs_height,
            ilha.outputs_scroll,
            true,
            Length::Fixed(OUTPUTS_HEIGHT),
            alpha,
        ));
    }
    let dim = white(0.45 * alpha);
    let general = card(
        column::with_children(vec![
            // Número e barra juntos: com a altura de linha padrão sobrava um vão.
            column::with_children(vec![
                row::with_children(vec![
                    text::title3(format!("{system}%"))
                        .line_height(1.1)
                        .class(cosmic::theme::Text::Color(white(alpha)))
                        .into(),
                    text::caption("Geral")
                        .size(crate::ds::TEXT_SMALL)
                        .class(cosmic::theme::Text::Color(dim))
                        .width(Length::Fill)
                        .into(),
                    mute_button(mixer.muted, MixerTarget::System, alpha),
                ])
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
                wide_slider(system, mixer.muted, alpha),
            ])
            .spacing(4)
            .into(),
            text::caption("Saída")
                .size(crate::ds::TEXT_SMALL)
                .class(cosmic::theme::Text::Color(dim))
                .into(),
            // Até duas linhas de chips; com mais saídas, o resto rola.
            row::with_children(outputs).spacing(6).into(),
        ])
        .spacing(8),
        alpha,
    )
    .width(Length::Fixed(220.0));
    let apps: Element<'_, Message> = if mixer.apps.is_empty() {
        empty_state(
            include_bytes!("../assets/icons/ilha-volume-symbolic.svg"),
            "Nenhum app tocando som",
            None,
            Length::Fill,
            alpha,
        )
    } else {
        let rows = mixer.apps.iter().map(|app| {
            let target = MixerTarget::App(app.name.clone());
            let percent = dragged(&target, app.percent);
            let icon = app
                .path
                .as_ref()
                .and_then(|path| ilha.mixer_icons.get(path).cloned().flatten());
            row::with_children(vec![
                app_icon(icon, &app.name, alpha),
                text::body(&app.name)
                    .size(crate::ds::TEXT_BODY)
                    .class(cosmic::theme::Text::Color(white(alpha)))
                    .ellipsize(ONE_LINE)
                    .width(104)
                    .into(),
                volume_slider(target.clone(), percent, 4.0, alpha),
                text::caption(format!("{percent}%"))
                    .size(crate::ds::TEXT_SMALL)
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
        card(row::with_children(parts).spacing(6), alpha)
            .center_y(Length::Fill)
            .width(Length::Fill)
            .into()
    };
    row::with_children(vec![general.into(), apps])
        .spacing(12)
        .height(Length::Fill)
        .into()
}

/// Uma saída de áudio, com ícone e nome; a atual em destaque.
fn output_chip(output: &crate::audio::Output, alpha: f32) -> Element<'_, Message> {
    let svg: &'static [u8] = match output.kind {
        crate::audio::OutputKind::Headphones => {
            include_bytes!("../assets/icons/ilha-headphones-symbolic.svg")
        }
        crate::audio::OutputKind::Display => {
            include_bytes!("../assets/icons/ilha-display-symbolic.svg")
        }
        crate::audio::OutputKind::Speakers => {
            include_bytes!("../assets/icons/ilha-volume-symbolic.svg")
        }
    };
    let current = output.current;
    let ink = if current { Color::BLACK } else { white(0.7) };
    let glyph = tinted_icon(svg, 12, ink, alpha);
    let name = text::caption(&output.short)
        .size(crate::ds::TEXT_SMALL)
        .class(cosmic::theme::Text::Color(Color {
            a: ink.a * alpha,
            ..ink
        }))
        .ellipsize(ONE_LINE);
    let style = move |highlighted: bool| button::Style {
        background: Some(if current {
            white(alpha).into()
        } else {
            white(if highlighted { 0.16 } else { 0.08 } * alpha).into()
        }),
        border_radius: 11.0.into(),
        ..Default::default()
    };
    // Centrado na altura, mais 1 px para baixo: a Poppins reserva espaço para
    // as pernas das letras e o conteúdo ficava 1 px acima do meio (medido).
    button::custom(
        container(
            row::with_children(vec![glyph, name.into()])
                .spacing(5)
                .align_y(Alignment::Center),
        )
        .padding(cosmic::iced::padding::top(2))
        .center_y(Length::Fill),
    )
    .height(22)
    .padding([0, 9])
    .on_press_maybe((!current).then(|| Message::MixerOutput(output.id.clone())))
    .class(cosmic::theme::Button::Custom {
        active: Box::new(move |_, _| style(false)),
        disabled: Box::new(move |_| style(false)),
        hovered: Box::new(move |_, _| style(true)),
        pressed: Box::new(move |_, _| style(true)),
    })
    .into()
}

/// Ícone simbólico pintado com `color` (o tiny-skia ignora o alpha da cor;
/// o fade vem da opacidade).
pub(crate) fn tinted_icon(
    svg: &'static [u8],
    size: u16,
    color: Color,
    alpha: f32,
) -> Element<'static, Message> {
    let mut handle = icon::from_svg_bytes(svg);
    handle.symbolic = true;
    handle
        .icon()
        .size(size)
        .class(cosmic::theme::Svg::Custom(Rc::new(move |_| {
            cosmic::iced::widget::svg::Style {
                color: Some(Color { a: 1.0, ..color }),
            }
        })))
        .opacity(color.a * alpha)
        .into()
}

/// Ícone do app no mixer; sem ícone, a inicial num quadradinho.
fn app_icon(
    icon: Option<cosmic::iced::widget::image::Handle>,
    name: &str,
    alpha: f32,
) -> Element<'static, Message> {
    match icon {
        Some(handle) => widget::image(handle)
            .width(Length::Fixed(18.0))
            .height(Length::Fixed(18.0))
            .opacity(alpha)
            .into(),
        None => container(
            text::caption(
                name.chars()
                    .next()
                    .unwrap_or('?')
                    .to_uppercase()
                    .to_string(),
            )
            .size(crate::ds::TEXT_TINY)
            .class(cosmic::theme::Text::Color(white(0.8 * alpha))),
        )
        .center_x(Length::Fixed(18.0))
        .center_y(Length::Fixed(18.0))
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(white(0.12 * alpha).into()),
                border: Border {
                    radius: 5.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }))
        .into(),
    }
}

/// Volume geral: barra larga preenchida até o volume, sem ponto para arrastar
/// (arrasta-se em qualquer lugar da barra). Mudo, o preenchimento apaga.
/// Desenhada à parte, com um slider invisível por cima: o trilho do slider
/// sai em dois pedaços arredondados, com um vão no meio.
fn wide_slider(percent: u8, muted: bool, alpha: f32) -> Element<'static, Message> {
    let pill = move |color: Color| {
        move |_: &cosmic::Theme| container::Style {
            background: Some(color.into()),
            border: Border {
                radius: 13.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    };
    let fill = white(if muted { 0.35 } else { 1.0 } * alpha);
    let bar = container(
        row::with_children(vec![
            container(widget::Space::new())
                .width(Length::FillPortion(u16::from(percent)))
                .height(Length::Fill)
                .class(cosmic::theme::Container::custom(pill(fill)))
                .into(),
            widget::Space::new()
                .width(Length::FillPortion(u16::from(100 - percent.min(100))))
                .into(),
        ])
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(26.0)
    .class(cosmic::theme::Container::custom(pill(white(0.12 * alpha))));
    let style = move |_: &cosmic::Theme| cosmic::iced::widget::slider::Style {
        rail: cosmic::iced::widget::slider::Rail {
            backgrounds: (Color::TRANSPARENT.into(), Color::TRANSPARENT.into()),
            width: 26.0,
            border: Border::default(),
        },
        handle: cosmic::iced::widget::slider::Handle {
            shape: cosmic::iced::widget::slider::HandleShape::Rectangle {
                height: 0,
                width: 0,
                border_radius: 0.0.into(),
            },
            background: Color::TRANSPARENT.into(),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
        breakpoint: cosmic::iced::widget::slider::Breakpoint {
            color: Color::TRANSPARENT,
        },
    };
    let slider = widget::slider(0..=100u8, percent, |value| {
        Message::MixerVolume(MixerTarget::System, value)
    })
    .on_release(Message::MixerReleased)
    .height(26.0)
    .width(Length::Fill)
    .class(cosmic::theme::iced::Slider::Custom {
        active: Rc::new(style),
        hovered: Rc::new(style),
        dragging: Rc::new(style),
    });
    // Ícone de som dentro da barra: preto sobre o preenchimento, claro sobre
    // o fundo quando o volume é baixo demais para cobri-lo.
    let svg: &'static [u8] = if muted {
        include_bytes!("../assets/icons/ilha-volume-muted-symbolic.svg")
    } else {
        include_bytes!("../assets/icons/ilha-volume-symbolic.svg")
    };
    let ink = if percent >= 15 && !muted {
        Color::BLACK
    } else {
        white(0.7)
    };
    let glyph = container(tinted_icon(svg, 16, ink, alpha))
        .padding([0, 9])
        .center_y(Length::Fixed(26.0));
    cosmic::iced::widget::stack(vec![bar.into(), glyph.into(), slider.into()])
        .width(Length::Fill)
        .height(26.0)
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
            "../assets/icons/ilha-volume-muted-symbolic.svg"
        ))
    } else {
        icon::from_svg_bytes(include_bytes!("../assets/icons/ilha-volume-symbolic.svg"))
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

const TODO_ROW_HEIGHT: f32 = 30.0;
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
    button::custom(
        container(label(title, 11, text))
            .padding(cosmic::iced::padding::top(2))
            .center_y(Length::Fill),
    )
    .height(24)
    .padding([0, 12])
    .on_press(action)
    .class(cosmic::theme::Button::Custom {
        active: Box::new(move |_, _| look(0.07)),
        disabled: Box::new(move |_| look(0.07)),
        hovered: Box::new(move |_, _| look(0.13)),
        pressed: Box::new(move |_, _| look(0.18)),
    })
    .into()
}

/// Título da tarefa; feita, sai apagado e riscado. O renderer não risca
/// texto, então o risco é uma linha de 1 px por cima, da largura do texto.
fn task_title(title: &str, done: bool, alpha: f32) -> Element<'_, Message> {
    let ink = white(if done { 0.35 } else { 0.95 } * alpha);
    if !done {
        return text::body(title)
            .size(crate::ds::TEXT_BODY)
            .class(cosmic::theme::Text::Color(ink))
            .ellipsize(ONE_LINE)
            .width(Length::Fill)
            .into();
    }
    // O texto dita o tamanho da pilha; a linha fica no meio da altura.
    let strike = container(
        container(widget::Space::new())
            .width(Length::Fill)
            .height(1)
            .class(cosmic::theme::Container::custom(move |_| {
                container::Style {
                    background: Some(ink.into()),
                    ..Default::default()
                }
            })),
    )
    .padding(cosmic::iced::padding::top(1))
    .center_y(Length::Fill);
    container(cosmic::iced::widget::stack(vec![
        // Uma linha só, como a pendente: quebrando, o risco ficava embaixo da primeira.
        text::body(title)
            .size(crate::ds::TEXT_BODY)
            .class(cosmic::theme::Text::Color(ink))
            .ellipsize(ONE_LINE)
            .into(),
        strike.into(),
    ]))
    .width(Length::Fill)
    .clip(true)
    .into()
}

fn todo_row(index: usize, task: &crate::todo::Task, alpha: f32) -> Element<'_, Message> {
    let done = task.done;
    // Marcador redondo: vazado pendente; no destaque com ✓ quando feita.
    let mark = container(if done {
        tinted_icon(
            include_bytes!("../assets/icons/ilha-check-symbolic.svg"),
            11,
            GREEN,
            alpha,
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
            background: done.then(|| ds::tint(GREEN, 0.35 * alpha).into()),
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
        row::with_children(vec![mark.into(), task_title(&task.title, done, alpha)])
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
    // Área de soltar tracejada: o cartão inteiro vazio, ao lado dos arquivos
    // quando há algum. No destaque enquanto um arquivo passa por cima.
    let drop = cosmic::iced::widget::stack(vec![
        cosmic::iced::widget::canvas(crate::tray_core::DropZone {
            color: if ilha.tray.hovered {
                Color {
                    a: alpha,
                    ..ds::accent()
                }
            } else {
                white(0.15 * alpha)
            },
            radius: if count == 0 {
                ds::RADIUS_CARD
            } else {
                ds::RADIUS_TILE
            },
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
        container(
            row::with_children(vec![
                tinted_icon(
                    include_bytes!("../assets/icons/ilha-download-symbolic.svg"),
                    16,
                    white(ds::INK_DIM),
                    alpha,
                ),
                label(
                    if ilha.tray.hovered {
                        "Solte para guardar"
                    } else if count == 0 {
                        "Arraste arquivos até a ilha"
                    } else {
                        "Solte aqui para guardar"
                    },
                    12,
                    white(ds::INK_DIM * alpha),
                ),
            ])
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .center(Length::Fill)
        .into(),
    ])
    .width(Length::Fill)
    .height(Length::Fill);
    let mut row_parts: Vec<Element<'_, Message>> = Vec::new();
    if count > 0 {
        // Fileira de até TRAY_SHOWN cartões; com mais, rola para o lado (a roda
        // do mouse também rola).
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
            .width(Length::Fill)
            .height(Length::Fill);
        // Seleção por área por dentro da mouse_area: a do libcosmic captura todo
        // clique, e o vazio da fileira é onde o retângulo começa.
        let strip = crate::lasso::lasso(strip.into(), alpha);
        let strip = cosmic::iced::widget::mouse_area(strip).on_scroll(|delta| {
            Message::TrayWheel(match delta {
                cosmic::iced::mouse::ScrollDelta::Lines { x, y } => -(x + y) * 60.0,
                cosmic::iced::mouse::ScrollDelta::Pixels { x, y } => -(x + y),
            })
        });
        let view = tray_view(count);
        let visible = view / tray_content(count);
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
        row_parts.push(
            column::with_children(parts)
                .spacing(6)
                .width(view)
                .height(Length::Fill)
                .into(),
        );
    }
    row_parts.push(drop.into());
    let mut content = vec![
        row::with_children(row_parts)
            .spacing(ds::GAP)
            .height(Length::Fill)
            .into(),
    ];
    if let Some(error) = &ilha.tray.error {
        content.push(
            text::caption(error)
                .size(crate::ds::TEXT_SMALL)
                .class(cosmic::theme::Text::Color(white(0.65 * alpha)))
                .ellipsize(ONE_LINE)
                .into(),
        );
    }
    let content = column::with_children(content).spacing(4);
    // Vazia, o próprio tracejado é a borda: sem cartão em volta.
    if count == 0 {
        content.height(Length::Fill).into()
    } else {
        card(content, alpha).into()
    }
}

/// Ícones próprios da bandeja: traço fino com a cor do tipo (vermelho PDF,
/// azul imagem, âmbar compactado...), no lugar dos ícones do tema.
fn file_icon(name: &str, size: u16, alpha: f32) -> Element<'static, Message> {
    let rgb = |hex: u32| {
        Color::from_rgb8(
            (hex >> 16) as u8,
            (hex >> 8 & 0xff) as u8,
            (hex & 0xff) as u8,
        )
    };
    let (svg, color): (&'static [u8], Color) = match name {
        "folder" => (
            include_bytes!("../assets/icons/tray/folder.svg"),
            rgb(0xfac775),
        ),
        "pdf" => (
            include_bytes!("../assets/icons/tray/pdf.svg"),
            rgb(0xf09595),
        ),
        "image" => (
            include_bytes!("../assets/icons/tray/image.svg"),
            rgb(0x85b7eb),
        ),
        "audio" => (
            include_bytes!("../assets/icons/tray/audio.svg"),
            rgb(0xed93b1),
        ),
        "video" => (
            include_bytes!("../assets/icons/tray/video.svg"),
            rgb(0xafa9ec),
        ),
        "archive" => (
            include_bytes!("../assets/icons/tray/archive.svg"),
            rgb(0xfac775),
        ),
        "code" => (
            include_bytes!("../assets/icons/tray/code.svg"),
            rgb(0x5dcaa5),
        ),
        "document" => (
            include_bytes!("../assets/icons/tray/document.svg"),
            rgb(0x85b7eb),
        ),
        "sheet" => (
            include_bytes!("../assets/icons/tray/sheet.svg"),
            rgb(0x97c459),
        ),
        "slides" => (
            include_bytes!("../assets/icons/tray/slides.svg"),
            rgb(0xf0997b),
        ),
        _ => (include_bytes!("../assets/icons/tray/text.svg"), white(0.7)),
    };
    tinted_icon(svg, size, color, alpha)
}

fn tray_tile(path: &std::path::Path, selected: bool, alpha: f32) -> Element<'static, Message> {
    let name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned();
    let body = column::with_children(vec![
        file_icon(crate::tray_core::file_kind(path), 24, alpha),
        text::caption(name)
            .size(ds::TEXT_SMALL)
            .line_height(1.2)
            .class(cosmic::theme::Text::Color(white(ds::INK_DIM * alpha)))
            .ellipsize(ONE_LINE)
            .align_x(Alignment::Center)
            .width(Length::Fill)
            .into(),
    ])
    .spacing(6)
    .width(Length::Fill)
    .align_x(Alignment::Center);
    // × no canto, por cima: o conteúdo fica centrado no cartão inteiro.
    let remove = container(
        button::custom(
            icon::from_svg_bytes(include_bytes!("../assets/icons/ilha-close-symbolic.svg"))
                .icon()
                .size(9)
                .opacity(0.45 * alpha),
        )
        .padding(6)
        .on_press(Message::TrayRemove(path.to_owned()))
        .class(cosmic::theme::Button::Transparent),
    )
    .align_right(Length::Fill)
    .align_top(Length::Fill);
    let tile = cosmic::iced::widget::stack(vec![
        container(body).padding([0, 8]).center(Length::Fill).into(),
        remove.into(),
    ]);
    crate::file_drag::source(
        container(tile).width(TRAY_TILE).height(Length::Fill).into(),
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
    let offset = scroll.clamp(0.0, 1.0) * (tray_content(count) - tray_view(count)).max(0.0);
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
        symbol(crate::tray_core::ICON_SVG, 14, alpha),
        widget::Space::new().width(Length::Fill).into(),
        label(count.to_string(), 12, white(alpha)),
        symbol(include_bytes!("../assets/icons/tray/text.svg"), 12, alpha),
    ])
    .spacing(4)
    .width(320)
    .padding(ds::pill_padding(16.0))
    .align_y(Alignment::Center)
    .into()
}

/// Início: player, semana e atalhos, cada um num cartão do design system.
// Capa do tamanho do conteúdo do cartão (124 da página menos o PAD).
const HOME_ART: f32 = 96.0;
const HOME_WEEK: f32 = 216.0;
const HOME_SHORTCUTS: f32 = 124.0;
// Ícone dos atalhos: da altura do título com o detalhe.
const HOME_GLYPH: f32 = 24.0;

fn home(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let today = Local::now().date_naive();
    let days: Vec<Element<'static, Message>> = (-3i64..=3)
        .map(|offset| {
            let day = today + TimeDelta::days(offset);
            let is_today = offset == 0;
            let weekend = matches!(day.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun);
            let ink = if is_today {
                white(alpha)
            } else {
                white(if weekend { ds::INK_FAINT } else { 0.9 } * alpha)
            };
            let number = container(
                text::body(day.day().to_string())
                    .size(crate::ds::TEXT_EMPHASIS)
                    .font(if is_today {
                        cosmic::font::semibold()
                    } else {
                        cosmic::font::default()
                    })
                    .class(cosmic::theme::Text::Color(ink)),
            )
            .center_x(28)
            .center_y(28)
            .class(cosmic::theme::Container::custom(move |_| {
                container::Style {
                    background: is_today.then(|| ds::tint(ds::accent(), alpha).into()),
                    border: Border {
                        radius: 14.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            }));
            // Pontinho nos dias com compromisso.
            let marked = !is_today && ilha.calendar.agenda.has(day);
            let dot = container(widget::Space::new()).width(4).height(4).class(
                cosmic::theme::Container::custom(move |_| container::Style {
                    background: marked.then(|| ds::tint(ds::accent(), alpha).into()),
                    border: Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            );
            // Ponto dentro da célula, embaixo do número: numa linha própria
            // ele empurrava os dias para cima.
            let cell = cosmic::iced::widget::stack(vec![
                number.into(),
                container(dot)
                    .width(28)
                    .height(28)
                    .padding(cosmic::iced::padding::bottom(2))
                    .align_x(Alignment::Center)
                    .align_y(Alignment::End)
                    .into(),
            ]);
            column::with_children(vec![
                label(
                    calendar::WEEKDAYS[day.weekday().num_days_from_sunday() as usize],
                    ds::TEXT_SMALL,
                    if is_today {
                        ds::tint(ds::accent(), alpha)
                    } else {
                        white(ds::INK_FAINT * alpha)
                    },
                ),
                cell.into(),
            ])
            .spacing(4)
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .into()
        })
        .collect();
    let month = calendar::MONTHS[today.month0() as usize];
    let month = month[..1].to_uppercase() + &month[1..];
    let summary = match ilha.calendar.agenda.on(today).count() {
        0 => "sem compromissos".to_owned(),
        1 => "1 hoje".to_owned(),
        n => format!("{n} hoje"),
    };
    let week = column::with_children(vec![
        // Mês com o resumo do dia embaixo: lado a lado não cabem na Poppins.
        column::with_children(vec![
            text::body(month)
                .size(ds::TEXT_TITLE)
                .line_height(1.2)
                .font(cosmic::font::semibold())
                .class(cosmic::theme::Text::Color(white(ds::INK * alpha)))
                .into(),
            text::body(summary)
                .size(ds::TEXT_SMALL)
                .line_height(1.2)
                .class(cosmic::theme::Text::Color(white(ds::INK_DIM * alpha)))
                .into(),
        ])
        .into(),
        widget::Space::new().height(Length::Fill).into(),
        row::with_children(days).into(),
    ]);

    // Atalhos: timer (com o tempo que falta) e tarefas (quantas abertas).
    let (timer_title, timer_detail) = match ilha.timer {
        Some(timer) => (
            match timer.kind {
                timer::Kind::Plain => "Timer",
                timer::Kind::Focus => "Foco",
                timer::Kind::Break => "Pausa",
            },
            timer::fmt(timer.left(SystemTime::now())),
        ),
        None => ("Timer", "iniciar".to_owned()),
    };
    let pending = ilha.todo.pending();
    let shortcut =
        |glyph: Element<'static, Message>, title: &'static str, detail: String, page: Page| {
            ds::shortcut(
                row::with_children(vec![
                    glyph,
                    // Linhas coladas, como no mockup: a altura de linha
                    // padrão deixava um vão entre título e detalhe.
                    column::with_children(vec![
                        text::body(title)
                            .size(ds::TEXT_BODY)
                            .line_height(1.2)
                            .font(cosmic::font::semibold())
                            .class(cosmic::theme::Text::Color(white(ds::INK * alpha)))
                            .into(),
                        text::body(detail)
                            .size(ds::TEXT_SMALL)
                            .line_height(1.2)
                            .class(cosmic::theme::Text::Color(white(ds::INK_DIM * alpha)))
                            .ellipsize(ONE_LINE)
                            .into(),
                    ])
                    .into(),
                ])
                .spacing(10)
                .height(Length::Fill)
                .align_y(Alignment::Center),
                Message::Page(page),
                alpha,
            )
            .into()
        };
    let timer_glyph = match ilha.timer {
        Some(timer) => cosmic::iced::widget::canvas(timer::Ring {
            fraction: timer.fraction_left(SystemTime::now()),
            color: ds::tint(timer_color(timer.kind), alpha),
            track: white(0.12 * alpha),
            width: 2.5,
        })
        .width(HOME_GLYPH)
        .height(HOME_GLYPH)
        .into(),
        None => tinted_icon(
            include_bytes!("../assets/icons/ilha-alarm-symbolic.svg"),
            HOME_GLYPH as u16,
            white(ds::INK),
            alpha,
        ),
    };
    let shortcuts = column::with_children(vec![
        shortcut(timer_glyph, timer_title, timer_detail, Page::Timer),
        shortcut(
            tinted_icon(
                include_bytes!("../assets/icons/ilha-checkbox-symbolic.svg"),
                HOME_GLYPH as u16,
                white(ds::INK),
                alpha,
            ),
            "Tarefas",
            match pending {
                // Curto: "nada aberto" quebrava em duas linhas no atalho.
                0 => "em dia".to_owned(),
                1 => "1 aberta".to_owned(),
                n => format!("{n} abertas"),
            },
            Page::Todo,
        ),
    ])
    .spacing(ds::GAP)
    .width(HOME_SHORTCUTS);

    row::with_children(vec![
        container(home_player(ilha, alpha))
            .width(Length::Fill)
            .into(),
        ds::card_button(week, Message::Page(Page::Calendar), alpha)
            .width(HOME_WEEK)
            .into(),
        shortcuts.into(),
    ])
    .spacing(ds::GAP)
    .height(Length::Fill)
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

/// Capa voando da bolinha/pílula até a da Música, no canto (`x`, `y`) da camada:
/// o raio passa aos poucos do das capas pequenas para o da grande, sem o degrau
/// de `art` nos 40 px.
pub fn morph_art(ilha: &Ilha, (x, y): (f32, f32), size: f32) -> Element<'static, Message> {
    use cosmic::iced::widget::image::Handle;
    let from = bubble_art();
    let t = ((size - from) / (MEDIA_ART - from)).clamp(0.0, 1.0);
    // O renderer corta o raio da capa parada em pixels inteiros.
    let end = (MEDIA_ART * 22.0 / 112.0).floor() / MEDIA_ART;
    let radius = size * (0.3 + (end - 0.3) * t);
    let at = |x: f32, y: f32| cosmic::iced::Padding::ZERO.left(x).top(y);
    let player = ilha.player();
    let Some(Handle::Rgba {
        width,
        height,
        pixels,
        ..
    }) = player
        .and_then(|player| player.art.as_ref())
        .map(|art| &art.handle)
    else {
        return container(rounded_art(player, size, radius, 1.0))
            .padding(at(x, y))
            .into();
    };
    let scale = crate::native::scale();
    let art = crate::flying_art::place(
        pixels,
        (*width, *height),
        (x * scale, y * scale),
        size * scale,
        radius * scale,
    );
    // O renderer trunca a posição: a folga impede um 141,9999 de virar 141.
    const SLACK: f32 = 0.01;
    container(
        cosmic::iced::widget::image(Handle::from_rgba(art.width, art.height, art.pixels))
            .width(art.width as f32 / scale)
            .height(art.height as f32 / scale),
    )
    .padding(at((art.x + SLACK) / scale, (art.y + SLACK) / scale))
    .into()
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
            include_bytes!("../assets/icons/ilha-media-audio-symbolic.svg"),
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
            include_bytes!("../assets/icons/ilha-media-previous-symbolic.svg"),
            "Anterior",
        ),
        media::Action::Next => (
            include_bytes!("../assets/icons/ilha-media-next-symbolic.svg"),
            "Próxima",
        ),
        _ if playing => (
            include_bytes!("../assets/icons/ilha-media-pause-symbolic.svg"),
            "Pausar",
        ),
        _ => (
            include_bytes!("../assets/icons/ilha-media-play-symbolic.svg"),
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
    let glyph = if primary && enabled {
        tinted_icon(svg, size, Color::BLACK, alpha)
    } else {
        icon::from_svg_bytes(svg)
            .icon()
            .size(size)
            .opacity(if enabled { alpha } else { 0.2 * alpha })
            .into()
    };
    let button = button::custom(glyph)
        .padding(padding)
        .on_press_maybe(enabled.then_some(Message::MediaCommand(action)))
        .class(if primary && enabled {
            cosmic::theme::Button::Custom {
                active: Box::new(move |_, _| primary_style(1.0)),
                disabled: Box::new(move |_| button::Style::default()),
                hovered: Box::new(move |_, _| primary_style(0.85)),
                pressed: Box::new(move |_, _| primary_style(0.7)),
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
            .size(crate::ds::TEXT_SMALL)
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
        // Barra em cima; embaixo, os controles entre os dois tempos.
        let controls = row::with_children(vec![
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
        .spacing(6)
        .align_y(Alignment::Center);
        let time = |value: Duration| {
            label(
                timer::fmt(Duration::from_secs(value.as_secs())),
                10,
                white(0.5 * alpha),
            )
        };
        if let Some(length) = player.length.filter(|length| !length.is_zero()) {
            let position = shown_position(ilha, player, length);
            details.push(seek_bar(ilha, player, length, alpha));
            details.push(
                row::with_children(vec![
                    container(time(position)).width(Length::Fill).into(),
                    controls.into(),
                    container(time(length))
                        .width(Length::Fill)
                        .align_x(Alignment::End)
                        .into(),
                ])
                .align_y(Alignment::Center)
                .into(),
            );
        } else {
            if player.playing {
                details.push(hint(
                    media_progress(0.0, alpha),
                    "Aguardando duração do áudio",
                    alpha,
                ));
            }
            details.push(
                container(controls)
                    .width(Length::Fill)
                    .align_x(Alignment::Center)
                    .into(),
            );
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
                .size(crate::ds::TEXT_TINY)
                .class(cosmic::theme::Text::Color(white(0.6 * alpha)))
                .ellipsize(ONE_LINE)
                .into(),
        );
    }
    // A capa abre a aba Música.
    let cover = button::custom(art(player, HOME_ART, alpha))
        .padding(0)
        .on_press_maybe(player.is_some().then_some(Message::Page(Page::Media)))
        .class(cosmic::theme::Button::Transparent);
    card(
        row::with_children(vec![
            cover.into(),
            column::with_children(details)
                .spacing(3)
                .width(Length::Fill)
                .into(),
        ])
        .spacing(12)
        .height(Length::Fill)
        .align_y(Alignment::Center),
        alpha,
    )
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
            crate::marquee::title(player.display_title(), 17, alpha),
            text::body(subtitle)
                .size(crate::ds::TEXT_LABEL)
                .line_height(1.2)
                .class(cosmic::theme::Text::Color(white(ds::INK_DIM * alpha)))
                .ellipsize(ONE_LINE)
                .into(),
        ])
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
    .spacing(20)
    .align_y(Alignment::Center);
    let time = |value: Duration| {
        container(label(
            timer::fmt(Duration::from_secs(value.as_secs())),
            ds::TEXT_SMALL,
            white(ds::INK_DIM * alpha),
        ))
        .width(34)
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
            .spacing(8)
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
    .height(Length::Fill)
    .width(Length::Fill);
    // Abrindo, a capa voando ocupa este lugar até a ilha assentar.
    let art_alpha = if ilha.art_morphing() { 0.0 } else { alpha };
    let color = player
        .art
        .as_ref()
        .map_or(wave::DEFAULT_COLOR, |art| art.accent);
    ds::tinted_card(
        row::with_children(vec![art(Some(player), MEDIA_ART, art_alpha), right.into()])
            .spacing(16)
            .height(Length::Fill)
            .align_y(Alignment::Center),
        color,
        alpha,
    )
    .into()
}

/// Capa da Música: a altura do conteúdo do cartão (página de 124 menos o PAD).
pub const MEDIA_ART: f32 = 96.0;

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
        "../assets/icons/ilha-media-switch-symbolic.svg"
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
        container(
            row::with_children(vec![
                switch.into(),
                text::caption(&player.app_name)
                    .size(crate::ds::TEXT_SMALL)
                    .class(cosmic::theme::Text::Color(white(0.6 * alpha)))
                    .ellipsize(ONE_LINE)
                    .width(Length::Fill)
                    .into(),
            ])
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .center_y(Length::Fill),
    )
    .padding(0)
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
/// Com lado fora do múltiplo de 4, o iced reduz a imagem para o múltiplo de 4
/// acima e trunca a posição nessa escala: a capa de 18 subia 1 px. Numa caixa
/// 2 px mais alta, encostada embaixo, ela desce esse 1 px e fica centrada.
pub fn bubble_media(ilha: &Ilha, alpha: f32) -> Element<'static, Message> {
    let side = bubble_art();
    let nudge = if side % 4.0 == 0.0 { 0.0 } else { 2.0 };
    // Pausada, a mídia sai da bolinha; enquanto ela some, mostra a capa do
    // player pausado, não o ícone genérico.
    container(art(
        ilha.compact_media().or_else(|| ilha.player()),
        side,
        alpha,
    ))
    .height(side + nudge)
    .align_y(Alignment::End)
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
        // Voando para a capa grande da Música, a cópia que voa toma o lugar.
        art(
            Some(player),
            pill_art(),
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
    .padding(ds::pill_padding(pill_art()))
    .align_y(Alignment::Center)
    .into()
}

/// Destaque no timer e no foco; verde na pausa do pomodoro.
pub(crate) fn timer_color(kind: timer::Kind) -> Color {
    if kind == timer::Kind::Break {
        GREEN
    } else {
        ds::accent()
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
            symbol(
                include_bytes!("../assets/icons/ilha-timer-symbolic.svg"),
                24,
                alpha,
            ),
            label("Timer", 12, white(0.55 * alpha)),
        ])
        .spacing(6)
        .align_x(Alignment::Center)
        .into(),
        None => tinted_icon(
            include_bytes!("../assets/icons/ilha-alarm-symbolic.svg"),
            30,
            white(0.45),
            alpha,
        ),
    };
    let color = ilha
        .timer
        .map_or(ds::accent(), |timer| timer_color(timer.kind));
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

/// Aba Timer: cartão do aro (com o tempo dentro, o estado e os botões) e
/// cartão dos tempos prontos, com o Pomodoro numa faixa embaixo.
fn timer_page(ilha: &Ilha, alpha: f32) -> Element<'_, Message> {
    let dim = white(ds::INK_DIM * alpha);
    let stacked = |title: &'static str, color: Color, detail: &'static str| {
        column::with_children(vec![
            text::body(title)
                .size(ds::TEXT_TITLE)
                .line_height(1.2)
                .font(cosmic::font::semibold())
                .class(cosmic::theme::Text::Color(color))
                .into(),
            text::body(detail)
                .size(ds::TEXT_SMALL)
                .line_height(1.2)
                .class(cosmic::theme::Text::Color(dim))
                .into(),
        ])
    };
    let mut info: Vec<Element<'_, Message>> = vec![match ilha.timer {
        Some(timer) => {
            let (title, detail) = match timer.kind {
                timer::Kind::Plain => ("Timer", "correndo"),
                timer::Kind::Focus => ("Foco", "pomodoro"),
                timer::Kind::Break => ("Pausa", "pomodoro"),
            };
            stacked(
                title,
                ds::tint(timer_color(timer.kind), alpha),
                if timer.paused() { "pausado" } else { detail },
            )
            .into()
        }
        None => stacked("Timer", white(ds::INK * alpha), "escolha um tempo").into(),
    }];
    if let Some(timer) = ilha.timer {
        let toggle: &'static [u8] = if timer.paused() {
            include_bytes!("../assets/icons/ilha-media-play-symbolic.svg")
        } else {
            include_bytes!("../assets/icons/ilha-media-pause-symbolic.svg")
        };
        info.push(
            row::with_children(vec![
                round_button(toggle, Message::Pause, alpha),
                round_button(
                    include_bytes!("../assets/icons/ilha-media-stop-symbolic.svg"),
                    Message::Cancel,
                    alpha,
                ),
            ])
            .spacing(6)
            .into(),
        );
    }
    let left = ds::card(
        row::with_children(vec![
            timer_ring(ilha, TIMER_RING, false, alpha),
            column::with_children(info)
                .spacing(10)
                .width(Length::Fill)
                .into(),
        ])
        .spacing(14)
        .height(Length::Fill)
        .align_y(Alignment::Center),
        alpha,
    )
    .width(TIMER_LEFT);
    let running = |kind: timer::Kind, total: Duration| {
        ilha.timer
            .is_some_and(|timer| timer.kind == kind && timer.total == total)
    };
    let presets = [1u64, 5, 15, 25]
        .into_iter()
        .map(|minutes| {
            let total = Duration::from_secs(minutes * 60);
            ds::tile(
                column::with_children(vec![
                    text::body(minutes.to_string())
                        .size(crate::ds::TEXT_NUMBER)
                        .line_height(1.2)
                        .font(cosmic::font::semibold())
                        .class(cosmic::theme::Text::Color(white(ds::INK * alpha)))
                        .into(),
                    text::body("min")
                        .size(crate::ds::TEXT_TINY)
                        .line_height(1.2)
                        .class(cosmic::theme::Text::Color(dim))
                        .into(),
                ])
                .align_x(Alignment::Center),
                Message::Start(timer::Kind::Plain, total),
                running(timer::Kind::Plain, total).then_some(ds::accent()),
                alpha,
            )
            .height(Length::Fill)
            .into()
        })
        .collect::<Vec<_>>();
    // Faixa do Pomodoro, da altura dos tempos: cérebro e nome no destaque
    // clareado, para se lerem sobre o fundo da mesma cor.
    let light = ds::lighten(ds::accent());
    let pomodoro = ds::tile(
        row::with_children(vec![
            tinted_icon(
                include_bytes!("../assets/icons/ilha-brain-symbolic.svg"),
                16,
                light,
                alpha,
            ),
            text::body("Pomodoro")
                .size(ds::TEXT_BODY)
                .class(cosmic::theme::Text::Color(Color { a: alpha, ..light }))
                .width(Length::Fill)
                .into(),
            label("25 + 5 min", ds::TEXT_SMALL, dim),
        ])
        .spacing(8)
        .padding([0, 14])
        .align_y(Alignment::Center),
        Message::Start(timer::Kind::Focus, timer::POMODORO_FOCUS),
        Some(ds::accent()),
        alpha,
    )
    .height(Length::Fill)
    .into();
    let right = ds::card(
        column::with_children(vec![
            row::with_children(presets)
                .spacing(8)
                .height(Length::Fill)
                .into(),
            pomodoro,
        ])
        .spacing(8),
        alpha,
    )
    .width(Length::Fill);
    row::with_children(vec![left.into(), right.into()])
        .spacing(ds::GAP)
        .height(Length::Fill)
        .into()
}

const TIMER_RING: f32 = 96.0;
const TIMER_LEFT: f32 = 250.0;

/// Botão redondo de ícone (pausar, cancelar), no tom dos blocos.
fn round_button(svg: &'static [u8], action: Message, alpha: f32) -> Element<'static, Message> {
    let look = move |hovered: bool| button::Style {
        background: Some(white(if hovered { ds::TILE_HOVER } else { ds::TILE_BG } * alpha).into()),
        border_radius: 15.0.into(),
        ..Default::default()
    };
    button::custom(
        container(tinted_icon(svg, 14, white(ds::INK), alpha))
            .center_x(30)
            .center_y(30),
    )
    .padding(0)
    .on_press(action)
    .class(cosmic::theme::Button::Custom {
        active: Box::new(move |_, _| look(false)),
        disabled: Box::new(move |_| look(false)),
        hovered: Box::new(move |_, _| look(true)),
        pressed: Box::new(move |_, _| look(true)),
    })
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
        label(
            timer::fmt(timer.left(now)),
            ds::TEXT_EMPHASIS,
            Color { a: alpha, ..color },
        ),
    ])
    .width(320)
    .padding(ds::pill_padding(16.0))
    .align_y(Alignment::Center)
    .into()
}

/// Aviso de timer concluído na ilha fechada: o ícone à esquerda, o texto à
/// direita.
pub fn timer_notice(text: &str, alpha: f32) -> Element<'static, Message> {
    row::with_children(vec![
        symbol(
            include_bytes!("../assets/icons/ilha-timer-symbolic.svg"),
            16,
            alpha,
        ),
        widget::Space::new().width(Length::Fill).into(),
        label(text, ds::TEXT_EMPHASIS, white(alpha)),
    ])
    .width(320)
    .padding(ds::pill_padding(16.0))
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
        symbol(
            include_bytes!("../assets/icons/ilha-calendar-symbolic.svg"),
            16,
            alpha,
        ),
        text::body(title.to_owned())
            .size(crate::ds::TEXT_BODY)
            .ellipsize(ONE_LINE)
            .class(cosmic::theme::Text::Color(white(alpha)))
            .width(Length::Fill)
            .into(),
        label(
            when,
            ds::TEXT_SMALL,
            Color {
                a: alpha,
                ..ds::accent()
            },
        ),
    ])
    .spacing(10)
    .width(320)
    .padding(ds::pill_padding(16.0))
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
                ..ds::accent()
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
            ..ds::accent()
        },
    };
    widget::text_input(placeholder, value)
        .on_input(on_input)
        .size(crate::ds::TEXT_BODY)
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
        // Cartões de 92 com 10 entre eles: 0..92, 102..194, 204..296.
        assert_eq!(lasso_hits(3, 0.0, 400.0, 150.0), vec![1, 2]);
        assert_eq!(lasso_hits(3, 0.0, 93.0, 101.0), Vec::<usize>::new());
        assert_eq!(lasso_hits(3, 0.0, 50.0, 50.0), Vec::<usize>::new());
        // Dez cartões (1010) numa fileira de quatro (398): no fim, desloca 612.
        assert_eq!(lasso_hits(10, 1.0, 0.0, 10.0), vec![6]);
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
