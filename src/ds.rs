//! Design system da ilha: cores, medidas e as peças com que as páginas são
//! montadas. As páginas usam estes valores em vez de números soltos, para
//! que todas tenham o mesmo respiro, os mesmos cantos e os mesmos tons.
//! Referência visual em `docs/design-system.md`.

use std::sync::atomic::{AtomicUsize, Ordering};

use cosmic::Element;
use cosmic::iced::{Alignment, Border, Color, Length};
use cosmic::widget::{self, button, container};

use crate::app::Message;

/// Fonte da ilha (OFL, em `assets/fonts/poppins`).
pub const FONT_FAMILY: &str = "Poppins";
pub const FONTS: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/poppins/Poppins-Regular.ttf"),
    include_bytes!("../assets/fonts/poppins/Poppins-Medium.ttf"),
    include_bytes!("../assets/fonts/poppins/Poppins-SemiBold.ttf"),
    include_bytes!("../assets/fonts/poppins/Poppins-Bold.ttf"),
];

// Cores de destaque.
pub const GREEN: Color = Color::from_rgb(0.11, 0.62, 0.46);
pub const AMBER: Color = Color::from_rgb(1.0, 0.74, 0.22);

/// Destaque geral (aba ativa, dia de hoje, campo em foco, timer), à escolha
/// do usuário. Só tons em que o texto branco por cima se lê, e nenhum que se
/// confunda com `GREEN`, `AMBER` ou o vermelho de erro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Accent {
    #[default]
    Blue,
    Cyan,
    Purple,
    Pink,
    Orange,
    Graphite,
}

impl Accent {
    pub const ALL: [Self; 6] = [
        Self::Blue,
        Self::Cyan,
        Self::Purple,
        Self::Pink,
        Self::Orange,
        Self::Graphite,
    ];

    pub const fn color(self) -> Color {
        match self {
            Self::Blue => Color::from_rgb(0.25, 0.6, 1.0),
            Self::Cyan => Color::from_rgb(0.08, 0.66, 0.8),
            Self::Purple => Color::from_rgb(0.62, 0.45, 1.0),
            Self::Pink => Color::from_rgb(0.95, 0.36, 0.62),
            Self::Orange => Color::from_rgb(0.94, 0.45, 0.16),
            Self::Graphite => Color::from_rgb(0.52, 0.55, 0.6),
        }
    }
}

/// Posição em `Accent::ALL`. Global: a cor entra em dezenas de estilos que não
/// recebem o estado da ilha.
static ACCENT: AtomicUsize = AtomicUsize::new(0);

pub fn set_accent(accent: Accent) {
    let index = Accent::ALL.iter().position(|other| *other == accent);
    ACCENT.store(index.unwrap_or(0), Ordering::Relaxed);
}

pub fn accent() -> Color {
    Accent::ALL[ACCENT.load(Ordering::Relaxed)].color()
}

/// A cor 40% mais perto do branco.
pub fn lighten(color: Color) -> Color {
    toward_white(color, 0.4)
}

fn toward_white(color: Color, part: f32) -> Color {
    let up = |channel: f32| channel + (1.0 - channel) * part;
    Color {
        r: up(color.r),
        g: up(color.g),
        b: up(color.b),
        ..color
    }
}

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

// Tamanhos de texto, do maior ao menor.
/// Número grande do dia na agenda.
pub const TEXT_DISPLAY: u16 = 28;
/// Números dos atalhos de tempo.
pub const TEXT_NUMBER: u16 = 16;
pub const TEXT_TITLE: u16 = 15;
/// Números em destaque dentro de cartões (dias da semana, contagem).
pub const TEXT_EMPHASIS: u16 = 14;
pub const TEXT_BODY: u16 = 13;
/// Rótulos e linhas de apoio.
pub const TEXT_LABEL: u16 = 12;
pub const TEXT_SMALL: u16 = 11;
/// Unidades e notas mínimas ("min", inicial do app, erro da mídia).
pub const TEXT_TINY: u16 = 10;

/// Altura da pílula fechada (mais baixa numa barra de tarefas fina, ver
/// `native::pill_height`) e recuo do conteúdo à direita dela.
pub const PILL_HEIGHT: f32 = 32.0;
pub const PILL_RIGHT: f32 = 16.0;

/// Pílula mais baixa, numa barra de tarefas compacta.
pub fn thin_pill() -> bool {
    crate::native::pill_height() < 30.0
}

/// Largura da pílula com conteúdo. Na compacta encolhe menos que a altura: os
/// textos e os mascotes continuam do mesmo tamanho.
pub fn pill_width() -> f32 {
    if thin_pill() { 288.0 } else { 320.0 }
}

/// Recuo à esquerda de um ícone de `lead` px na pílula: o mesmo de cima e de
/// baixo, para a capa ou o aro ficarem concêntricos com a ponta da pílula. Na
/// ponta redonda da flutuante isso parecia colado: lá é o mesmo da direita.
pub fn pill_inset(lead: f32) -> f32 {
    if crate::native::floating() {
        PILL_RIGHT
    } else {
        (crate::native::pill_height() - lead) / 2.0
    }
}

/// Padding da faixa de conteúdo da pílula, com o ícone da esquerda em `lead`.
pub fn pill_padding(lead: f32) -> cosmic::iced::Padding {
    cosmic::iced::Padding {
        top: 0.0,
        right: PILL_RIGHT,
        bottom: 0.0,
        left: pill_inset(lead),
    }
}

pub fn white(alpha: f32) -> Color {
    tint(Color::WHITE, alpha)
}

/// Sobre o vidro, textos de apoio e cartões ficam mais fortes. A curva passa por
/// 0 e 1: esmaecendo, nada salta.
fn on_glass(alpha: f32) -> f32 {
    alpha + 0.5 * alpha * (1.0 - alpha)
}

pub fn tint(color: Color, alpha: f32) -> Color {
    let a = if crate::glass::active() {
        on_glass(alpha)
    } else {
        alpha
    };
    Color { a, ..color }
}

/// Texto colorido (destaque, agent, erro). Sobre o vidro com fundo claro atrás,
/// a cor pura quase some: lá ele fica 25% mais perto do branco.
pub fn colored_ink(color: Color, alpha: f32) -> Color {
    let color = if crate::glass::active() {
        toward_white(color, 0.25)
    } else {
        color
    };
    tint(color, alpha)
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

#[cfg(test)]
mod tests {
    use super::{Accent, CARD_BG, INK, INK_DIM, INK_FAINT, on_glass, toward_white};

    #[test]
    fn glass_strengthens_only_what_is_translucent() {
        assert_eq!((on_glass(0.0), on_glass(1.0)), (0.0, 1.0));
        for alpha in [CARD_BG, INK_FAINT, INK_DIM, INK] {
            assert!(on_glass(alpha) > alpha && on_glass(alpha) < 1.0);
        }
    }

    /// 78/255 é o cinza do cartão com branco puro atrás do vidro.
    #[test]
    fn colored_text_reads_over_the_brightest_glass() {
        let light = |c: super::Color| {
            let [r, g, b, _] = c.into_linear();
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let card = light(super::Color::from_rgb8(78, 78, 78));
        for accent in Accent::ALL {
            assert!(light(toward_white(accent.color(), 0.25)) / card >= 3.0);
        }
    }
}
