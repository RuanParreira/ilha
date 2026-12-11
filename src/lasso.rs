//! Seleção por área na bandeja, como na área de trabalho: pressionar num
//! espaço vazio e arrastar desenha um retângulo e marca os cartões cobertos.
//! Os cartões capturam o clique sobre eles (para o arrasto do arquivo), então
//! o retângulo só começa fora deles.

use cosmic::iced::advanced::Renderer as _;
use cosmic::iced::advanced::{
    Clipboard, Layout, Shell, Widget, layout, mouse, renderer, widget::tree,
};
use cosmic::iced::{Border, Color, Event, Length, Point, Rectangle, Size, window};
use cosmic::{Element, Renderer, Theme};

use crate::app::Message;

const BLUE: Color = Color::from_rgb(0.25, 0.6, 1.0);

/// `content` com a seleção por área; publica `TrayLasso(de, até)` com o
/// trecho horizontal coberto, em coordenadas locais (0 = borda esquerda).
pub fn lasso<'a>(content: Element<'a, Message>, alpha: f32) -> Element<'a, Message> {
    Element::new(Lasso { content, alpha })
}

#[derive(Default)]
struct State {
    /// Onde o botão foi pressionado (num espaço vazio).
    origin: Option<Point>,
    current: Point,
    /// Passou do limiar: é uma seleção, não um clique.
    active: bool,
}

struct Lasso<'a> {
    content: Element<'a, Message>,
    alpha: f32,
}

impl Widget<Message, Theme, Renderer> for Lasso<'_> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<tree::Tree> {
        vec![tree::Tree::new(&self.content)]
    }
    fn diff(&mut self, tree: &mut tree::Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }
    fn layout(
        &mut self,
        tree: &mut tree::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn draw(
        &self,
        tree: &tree::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        let state = tree.state.downcast_ref::<State>();
        if let (Some(origin), true) = (state.origin, state.active) {
            let bounds = layout.bounds();
            let clamp = |point: Point| {
                Point::new(
                    point.x.clamp(bounds.x, bounds.x + bounds.width),
                    point.y.clamp(bounds.y, bounds.y + bounds.height),
                )
            };
            let (a, b) = (clamp(origin), clamp(state.current));
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: a.x.min(b.x),
                        y: a.y.min(b.y),
                        width: (a.x - b.x).abs(),
                        height: (a.y - b.y).abs(),
                    },
                    border: Border {
                        radius: 4.0.into(),
                        width: 1.0,
                        color: Color {
                            a: 0.7 * self.alpha,
                            ..BLUE
                        },
                    },
                    ..Default::default()
                },
                Color {
                    a: 0.15 * self.alpha,
                    ..BLUE
                },
            );
        }
    }
    fn update(
        &mut self,
        tree: &mut tree::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let range = |state: &State| {
            let origin = state.origin.unwrap_or(state.current);
            (origin.x - bounds.x, state.current.x - bounds.x)
        };
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if shell.is_event_captured() {
                    return;
                }
                if let Some(point) = cursor.position_over(bounds) {
                    *state = State {
                        origin: Some(point),
                        current: point,
                        active: false,
                    };
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if state.origin.is_some() => {
                state.current = *position;
                if !state.active
                    && state
                        .origin
                        .is_some_and(|origin| origin.distance(*position) >= 4.0)
                {
                    state.active = true;
                }
                if state.active {
                    let (from, to) = range(state);
                    shell.publish(Message::TrayLasso(from, to));
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.origin.is_some() =>
            {
                // Clique no vazio, sem arrastar: desmarca tudo, como na área de trabalho.
                if !state.active {
                    let (from, _) = range(state);
                    shell.publish(Message::TrayLasso(from, from));
                }
                *state = State::default();
                shell.request_redraw();
            }
            Event::Window(window::Event::Unfocused) => *state = State::default(),
            _ => {}
        }
    }
    fn mouse_interaction(
        &self,
        tree: &tree::Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
}
