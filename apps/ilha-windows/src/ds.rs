//! Design system da ilha: cores, medidas e as peças com que as páginas são
//! montadas. As páginas usam estes valores em vez de números soltos, para
//! que todas tenham o mesmo respiro, os mesmos cantos e os mesmos tons.
//! Referência visual em `docs/design-system.md`.

use cosmic::Element;
use cosmic::iced::{Alignment, Border, Color, Length};
use cosmic::widget::{self, button, container};

use crate::app::Message;

/// Fonte da ilha (OFL, em `data/fonts/poppins`).
pub const FONT_FAMILY: &str = "Poppins";
pub const FONTS: [&[u8]; 4] = [
    include_bytes!("../../../data/fonts/poppins/Poppins-Regular.ttf"),
    include_bytes!("../../../data/fonts/poppins/Poppins-Medium.ttf"),
    include_bytes!("../../../data/fonts/poppins/Poppins-SemiBold.ttf"),
    include_bytes!("../../../data/fonts/poppins/Poppins-Bold.ttf"),
];

// Cores de destaque.
pub const BLUE: Color = Color::from_rgb(0.25, 0.6, 1.0);
pub const GREEN: Color = Color::from_rgb(0.11, 0.62, 0.46);
pub const AMBER: Color = Color::from_rgb(1.0, 0.74, 0.22);

// Tinta do texto (alpha sobre branco).
pub const INK: f32 = 0.95;
pub const INK_DIM: f32 = 0.55;
pub const INK_FAINT: f32 = 0.4;

// Superfícies (alpha sobre branco).
pub const CARD_BG: f32 = 0.035;
pub const CARD_HOVER: f32 = 0.06;
pub const CARD_LINE: f32 = 0.05;
pub const TILE_BG: f32 = 0.07;
pub const TILE_HOVER: f32 = 0.13;

// Medidas.
/// Respiro dentro do cartão.
pub const PAD: u16 = 14;
/// Respiro lateral dos atalhos baixos (`shortcut`).
pub const PAD_SHORT: u16 = 12;
/// Espaço entre cartões.
pub const GAP: f32 = 10.0;
pub const RADIUS_CARD: f32 = 14.0;
pub const RADIUS_TILE: f32 = 12.0;

// Tamanhos de texto.
pub const TEXT_TITLE: u16 = 15;
pub const TEXT_BODY: u16 = 13;
pub const TEXT_SMALL: u16 = 11;

pub fn white(alpha: f32) -> Color {
    Color::from_rgba(1.0, 1.0, 1.0, alpha)
}

pub fn tint(color: Color, alpha: f32) -> Color {
    Color { a: alpha, ..color }
}

fn card_style(bg: f32, alpha: f32) -> container::Style {
    container::Style {
        background: Some(white(bg * alpha).into()),
        border: Border {
            radius: RADIUS_CARD.into(),
            width: 1.0,
            // O contêiner não pinta o fundo sob a borda (o botão pinta): somado
            // aqui, a borda sai igual nos dois.
            color: white((CARD_LINE + bg) * alpha),
        },
        ..Default::default()
    }
}

/// Cartão das páginas: fundo translúcido, borda sutil e respiro `PAD`.
pub fn card<'a>(
    content: impl Into<Element<'a, Message>>,
    alpha: f32,
) -> widget::Container<'a, Message, cosmic::Theme> {
    container(content)
        .padding(PAD)
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(move |_| {
            card_style(CARD_BG, alpha)
        }))
}

/// Cartão com o fundo tingido por `color` (a cor da capa, na Música).
pub fn tinted_card<'a>(
    content: impl Into<Element<'a, Message>>,
    color: Color,
    alpha: f32,
) -> widget::Container<'a, Message, cosmic::Theme> {
    card(content, alpha).class(cosmic::theme::Container::custom(move |_| {
        container::Style {
            background: Some(tint(color, 0.14 * alpha).into()),
            ..card_style(CARD_BG, alpha)
        }
    }))
}

/// Cartão que é um atalho: clareia no hover e leva a `action`.
pub fn card_button<'a>(
    content: impl Into<Element<'a, Message>>,
    action: Message,
    alpha: f32,
) -> widget::Button<'a, Message> {
    pressable(container(content).padding(PAD), action, alpha)
}

/// Atalho baixo (uma ou duas linhas): conteúdo centrado na altura, para a
/// folga de cima e de baixo ser a mesma, e `PAD_SHORT` nas laterais.
pub fn shortcut<'a>(
    content: impl Into<Element<'a, Message>>,
    action: Message,
    alpha: f32,
) -> widget::Button<'a, Message> {
    pressable(
        container(content)
            .padding([0, PAD_SHORT])
            .align_y(Alignment::Center),
        action,
        alpha,
    )
}

fn pressable<'a>(
    content: widget::Container<'a, Message, cosmic::Theme>,
    action: Message,
    alpha: f32,
) -> widget::Button<'a, Message> {
    let style = move |hovered: bool| {
        let look = card_style(if hovered { CARD_HOVER } else { CARD_BG }, alpha);
        button::Style {
            background: look.background,
            border_radius: RADIUS_CARD.into(),
            border_width: 1.0,
            border_color: white(CARD_LINE * alpha),
            ..Default::default()
        }
    };
    button::custom(content.width(Length::Fill).height(Length::Fill))
        .padding(0)
        .width(Length::Fill)
        .height(Length::Fill)
        .on_press(action)
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |_, _| style(false)),
            disabled: Box::new(move |_| style(false)),
            hovered: Box::new(move |_, _| style(true)),
            pressed: Box::new(move |_, _| style(true)),
        })
}

/// Bloco clicável dentro de um cartão (tempos do timer, arquivos); `accent`
/// acende o bloco ativo.
pub fn tile<'a>(
    content: impl Into<Element<'a, Message>>,
    action: Message,
    accent: Option<Color>,
    alpha: f32,
) -> widget::Button<'a, Message> {
    let style = move |hovered: bool| button::Style {
        background: Some(
            match accent {
                Some(color) => tint(color, 0.16 * alpha),
                None => white(if hovered { TILE_HOVER } else { TILE_BG } * alpha),
            }
            .into(),
        ),
        border_radius: RADIUS_TILE.into(),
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
    .padding(0)
    .on_press(action)
    .class(cosmic::theme::Button::Custom {
        active: Box::new(move |_, _| style(false)),
        disabled: Box::new(move |_| style(false)),
        hovered: Box::new(move |_, _| style(true)),
        pressed: Box::new(move |_, _| style(true)),
    })
}
