//! Janela de configurações: uma janela comum, aberta pelo menu da bandeja ou
//! pela engrenagem da ilha. Cada escolha vale na hora e já fica gravada.

use std::path::PathBuf;

use cosmic::Element;
use cosmic::iced::{Alignment, Border, Color, Length, Size, window};
use cosmic::widget::{self, button, column, container, row, text};

use crate::app::Message;
use crate::config::{Config, Hide};
use crate::ds::{self, Accent, white};
use crate::native::Monitor;
use crate::startup::Startup;

const SIZE: Size = Size::new(460.0, 680.0);
/// Fundo da janela; a barra de título usa o mesmo (`native::dress_settings`).
pub const BACKGROUND: u8 = 0x12;

#[derive(Debug, Clone)]
pub enum Action {
    Open,
    Hide(Hide),
    /// `None`: o monitor principal.
    Monitor(Option<String>),
    Startup(bool),
    Agents(bool),
    Accent(Accent),
    Border(bool),
    Floating(bool),
    Glass(bool),
}

pub struct State {
    pub config: Config,
    pub window: Option<window::Id>,
    pub monitors: Vec<Monitor>,
    pub startup: Startup,
    /// Efeitos de transparência do Windows ligados.
    pub transparency: bool,
    pub error: Option<String>,
    /// `None` até `load`: nos testes nada é gravado.
    path: Option<PathBuf>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            config: Config::default(),
            window: None,
            monitors: Vec::new(),
            startup: Startup::Off,
            transparency: true,
            error: None,
            path: None,
        }
    }
}

impl State {
    pub fn load(&mut self) {
        self.path = crate::config::path();
        let Some(path) = &self.path else { return };
        match crate::store::load_json(path) {
            Ok(config) => self.config = config,
            Err(err) => {
                tracing::warn!(%err, "config.json ilegível");
                self.error = Some(
                    "Não foi possível ler as preferências; usando as padrão. \
                     Mudar uma opção grava um arquivo novo."
                        .into(),
                );
            }
        }
    }

    pub fn save(&mut self) {
        let Some(path) = &self.path else { return };
        self.error = crate::store::save_json(path, &self.config)
            .err()
            .map(|err| format!("Não foi possível gravar as preferências: {err}"));
    }

    /// O que muda por fora da ilha: monitores ligados, o atalho de início e os
    /// efeitos de transparência.
    pub fn refresh(&mut self) {
        self.monitors = crate::native::monitors();
        self.startup = crate::startup::read();
        self.transparency = crate::native::transparency();
    }
}

pub fn window_settings() -> window::Settings {
    window::Settings {
        size: SIZE,
        position: window::Position::Centered,
        resizable: false,
        exit_on_close_request: false,
        ..Default::default()
    }
}

pub fn view(state: &State) -> Element<'_, Message> {
    let config = &state.config;
    let hide = |title, hide| choice(title, config.hide == hide, Action::Hide(hide));
    let hiding = section(
        "Ocultar a ilha",
        match config.hide {
            Hide::Never => "Sempre visível, mesmo sobre as abas de um app maximizado.",
            Hide::Covered => "Vira uma linha no topo só quando uma janela ocupa o lugar dela.",
            Hide::Always => "Fica como uma linha no topo; passe o mouse para ela descer.",
        },
        row::with_children(vec![
            hide("Nunca", Hide::Never),
            hide("Inteligente", Hide::Covered),
            hide("Sempre", Hide::Always),
        ])
        .spacing(6)
        .into(),
    );
    let missing = config
        .monitor
        .as_ref()
        .is_some_and(|id| !state.monitors.iter().any(|monitor| &monitor.id == id));
    let mut screens = vec![choice(
        "Principal",
        config.monitor.is_none(),
        Action::Monitor(None),
    )];
    if state.monitors.len() > 1 || config.monitor.is_some() {
        screens.extend(state.monitors.iter().map(|monitor| {
            choice(
                &monitor.name,
                config.monitor.as_ref() == Some(&monitor.id),
                Action::Monitor(Some(monitor.id.clone())),
            )
        }));
    }
    let monitor = section(
        "Monitor",
        if missing {
            "O monitor escolhido está desconectado; a ilha fica no principal até ele voltar."
        } else if state.monitors.len() > 1 {
            "Em qual tela a ilha aparece."
        } else {
            "Com outro monitor conectado, dá para escolher em qual a ilha aparece."
        },
        row::with_children(screens)
            .spacing(6)
            .wrap()
            .vertical_spacing(6)
            .into(),
    );
    let accent = section(
        "Cor de destaque",
        "Usada nas abas, no dia de hoje, nos campos e no timer.",
        row::with_children(
            Accent::ALL
                .map(|accent| swatch(accent, config.accent == accent))
                .into_iter()
                .collect::<Vec<_>>(),
        )
        .spacing(8)
        .into(),
    );
    let border = toggle(
        "Borda",
        false,
        "Um contorno fino, para a ilha não sumir sobre um fundo escuro.",
        config.border,
        Some(Action::Border(!config.border)),
    );
    let floating = toggle(
        "Ilha flutuante",
        false,
        "Solta do topo da tela, com os quatro cantos redondos.",
        config.floating,
        Some(Action::Floating(!config.floating)),
    );
    let glass = toggle(
        "Vidro",
        true,
        if !state.transparency {
            "Precisa dos efeitos de transparência, nas configurações de cores do Windows."
        } else if config.glass && crate::glass::failed() {
            "Não funcionou agora; a ilha segue preta. Desligue e ligue para tentar de novo."
        } else {
            "Mostra o que está atrás da ilha; usa a placa de vídeo."
        },
        config.glass && state.transparency,
        state.transparency.then_some(Action::Glass(!config.glass)),
    );
    let disabled = state.startup == Startup::Disabled;
    let startup = toggle(
        "Iniciar com o Windows",
        false,
        if disabled {
            "Desativado no Gerenciador de Tarefas: ative em Aplicativos de inicialização."
        } else {
            "Abre a ilha quando você entra no computador."
        },
        state.startup == Startup::On,
        (!disabled).then_some(Action::Startup(state.startup == Startup::Off)),
    );
    let agents = toggle(
        "Agents",
        false,
        "Mostra as sessões do Claude Code e do Codex. Desligado, a ilha não lê os logs deles.",
        config.agents,
        Some(Action::Agents(!config.agents)),
    );
    let mut look = vec![floating, accent, border];
    if config.floating {
        look.insert(1, glass);
    }
    let mut parts = vec![
        group(vec![hiding, monitor]),
        group(look),
        group(vec![startup, agents]),
        widget::Space::new().height(Length::Fill).into(),
    ];
    parts.push(match &state.error {
        Some(error) => line(error, ds::TEXT_SMALL, ds::AMBER),
        None => line(
            concat!("Ilha ", env!("CARGO_PKG_VERSION")),
            ds::TEXT_SMALL,
            white(ds::INK_FAINT),
        ),
    });
    container(column::with_children(parts).spacing(ds::GAP))
        .padding(16)
        .width(Length::Fill)
        .height(Length::Fill)
        .class(cosmic::theme::Container::custom(|_| container::Style {
            background: Some(Color::from_rgb8(BACKGROUND, BACKGROUND, BACKGROUND).into()),
            ..Default::default()
        }))
        .into()
}

fn line(value: &str, size: u16, color: Color) -> Element<'_, Message> {
    text::body(value)
        .size(size)
        .line_height(1.3)
        .class(cosmic::theme::Text::Color(color))
        .into()
}

fn group(parts: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    ds::card(column::with_children(parts).spacing(18), 1.0)
        .width(Length::Fill)
        .height(Length::Shrink)
        .into()
}

/// Título com a explicação embaixo; `beta` marca o que ainda está em teste.
fn heading<'a>(title: &'a str, beta: bool, detail: &'a str) -> Element<'a, Message> {
    let mut name = vec![
        text::body(title)
            .size(ds::TEXT_BODY)
            .line_height(1.3)
            .font(cosmic::font::semibold())
            .class(cosmic::theme::Text::Color(white(ds::INK)))
            .into(),
    ];
    if beta {
        name.push(badge("Beta"));
    }
    column::with_children(vec![
        row::with_children(name)
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        line(detail, ds::TEXT_SMALL, white(ds::INK_DIM)),
    ])
    .spacing(2)
    .width(Length::Fill)
    .into()
}

fn badge(label: &'static str) -> Element<'static, Message> {
    let color = ds::accent();
    container(line(label, ds::TEXT_TINY, ds::lighten(color)))
        .padding([1, 7])
        .class(cosmic::theme::Container::custom(move |_| {
            container::Style {
                background: Some(Color { a: 0.2, ..color }.into()),
                border: Border {
                    radius: 7.5.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }))
        .into()
}

fn section<'a>(
    title: &'a str,
    detail: &'a str,
    choices: Element<'a, Message>,
) -> Element<'a, Message> {
    column::with_children(vec![heading(title, false, detail), choices])
        .spacing(8)
        .into()
}

fn toggle<'a>(
    title: &'a str,
    beta: bool,
    detail: &'a str,
    on: bool,
    action: Option<Action>,
) -> Element<'a, Message> {
    row::with_children(vec![heading(title, beta, detail), switch(on, action)])
        .spacing(16)
        .align_y(Alignment::Center)
        .into()
}

/// Opção de um grupo; a escolhida em branco, como as saídas do Mixer.
fn choice(title: &str, chosen: bool, action: Action) -> Element<'_, Message> {
    let style = move |highlighted: bool| button::Style {
        background: Some(
            white(match (chosen, highlighted) {
                (true, _) => 1.0,
                (false, true) => 0.16,
                (false, false) => 0.08,
            })
            .into(),
        ),
        border_radius: 14.0.into(),
        ..Default::default()
    };
    let ink = if chosen { Color::BLACK } else { white(0.75) };
    pressable(
        container(line(title, ds::TEXT_LABEL, ink))
            // A Poppins senta 1 px acima do meio em altura fixa.
            .padding(cosmic::iced::padding::top(2))
            .center_y(Length::Fill)
            .into(),
        Some(action),
        style,
    )
    .height(28)
    .padding([0, 12])
    .into()
}

/// Bolinha de cor; a escolhida ganha um aro branco.
fn swatch(accent: Accent, chosen: bool) -> Element<'static, Message> {
    let dot = container(widget::Space::new()).width(18).height(18).class(
        cosmic::theme::Container::custom(move |_| container::Style {
            background: Some(accent.color().into()),
            border: Border {
                radius: 9.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }),
    );
    pressable(
        dot.into(),
        Some(Action::Accent(accent)),
        move |highlighted| button::Style {
            border_radius: 13.0.into(),
            border_width: 2.0,
            border_color: white(match (chosen, highlighted) {
                (true, _) => ds::INK,
                (false, true) => 0.3,
                (false, false) => 0.0,
            }),
            ..Default::default()
        },
    )
    .width(26)
    .height(26)
    .padding(4)
    .into()
}

fn switch(on: bool, action: Option<Action>) -> Element<'static, Message> {
    let enabled = action.is_some();
    let knob = container(widget::Space::new()).width(16).height(16).class(
        cosmic::theme::Container::custom(move |_| container::Style {
            background: Some(white(if enabled { 1.0 } else { 0.4 }).into()),
            border: Border {
                radius: 8.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }),
    );
    let style = move |highlighted: bool| button::Style {
        background: Some(
            if on {
                ds::accent()
            } else {
                white(if highlighted { 0.22 } else { 0.14 })
            }
            .into(),
        ),
        border_radius: 11.0.into(),
        ..Default::default()
    };
    pressable(
        container(knob)
            .width(Length::Fill)
            .align_x(if on { Alignment::End } else { Alignment::Start })
            .into(),
        action,
        style,
    )
    .width(40)
    .height(22)
    .padding(3)
    .into()
}

/// Botão com um só visual por estado; focado pelo teclado, ganha o contorno.
fn pressable<'a>(
    content: Element<'a, Message>,
    action: Option<Action>,
    style: impl Fn(bool) -> button::Style + Copy + 'static,
) -> widget::Button<'a, Message> {
    let look = move |focused: bool, highlighted: bool| button::Style {
        outline_width: if focused { 2.0 } else { 0.0 },
        outline_color: ds::accent(),
        ..style(highlighted)
    };
    button::custom(content)
        .on_press_maybe(action.map(Message::Settings))
        .class(cosmic::theme::Button::Custom {
            active: Box::new(move |focused, _| look(focused, false)),
            disabled: Box::new(move |_| look(false, false)),
            hovered: Box::new(move |focused, _| look(focused, true)),
            pressed: Box::new(move |focused, _| look(focused, true)),
        })
}
