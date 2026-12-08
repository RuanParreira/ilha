//! Inicia o arrasto nativo apenas depois de mover o item com o botão pressionado.

use std::path::PathBuf;

use cosmic::iced::advanced::Renderer as _;
use cosmic::iced::advanced::{
    Clipboard, Layout, Shell, Widget, layout, mouse, renderer, widget::tree,
};
use cosmic::iced::{Border, Color, Event, Length, Point, Rectangle, Size, window};
use cosmic::{Element, Renderer, Theme};

use crate::app::Message;

const BLUE: Color = Color::from_rgb(0.25, 0.6, 1.0);

pub fn source<'a>(
    content: Element<'a, Message>,
    path: PathBuf,
    selected: bool,
    alpha: f32,
) -> Element<'a, Message> {
    Element::new(Source {
        content,
        path,
        selected,
        alpha,
    })
}

#[derive(Default)]
struct State {
    /// Onde o botão foi pressionado; o arrasto começa ao passar do limiar.
    pressed: Option<Point>,
    hovered: bool,
}

struct Source<'a> {
    content: Element<'a, Message>,
    path: PathBuf,
    /// Marcado na seleção da bandeja: borda e fundo azuis.
    selected: bool,
    alpha: f32,
}

impl Widget<Message, Theme, Renderer> for Source<'_> {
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
        let hovered = cursor.is_over(layout.bounds()) && cursor.is_over(*viewport);
        renderer.fill_quad(
            renderer::Quad {
                bounds: layout.bounds(),
                border: Border {
                    radius: 12.0.into(),
                    width: 1.0,
                    color: if self.selected {
                        // Azul translúcido: a borda cheia ficava dura no fundo preto.
                        Color {
                            a: if hovered { 0.75 } else { 0.5 } * self.alpha,
                            ..BLUE
                        }
                    } else {
                        Color::from_rgba(
                            1.0,
                            1.0,
                            1.0,
                            if hovered { 0.16 } else { 0.07 } * self.alpha,
                        )
                    },
                },
                ..Default::default()
            },
            if self.selected {
                Color {
                    a: if hovered { 0.16 } else { 0.1 } * self.alpha,
                    ..BLUE
                }
            } else {
                Color::from_rgba(
                    1.0,
                    1.0,
                    1.0,
                    if hovered { 0.075 } else { 0.035 } * self.alpha,
                )
            },
        );
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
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
        // Botões dentro do cartão (o ×) recebem o clique antes do arrasto.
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
        if shell.is_event_captured() {
            return;
        }
        let state = tree.state.downcast_mut::<State>();
        // Redesenha só quando o destaque muda, não a cada movimento do mouse.
        let hovered = cursor.is_over(layout.bounds()) && cursor.is_over(*viewport);
        if hovered != state.hovered {
            state.hovered = hovered;
            shell.request_redraw();
        }
        let pressed = &mut state.pressed;
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                *pressed = cursor
                    .position_over(layout.bounds())
                    .filter(|point| viewport.contains(*point));
                if pressed.is_some() {
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if pressed.is_some_and(|origin| crossed_threshold(origin, *position)) {
                    *pressed = None;
                    shell.publish(Message::TrayDrag(self.path.clone()));
                    shell.capture_event();
                }
            }
            // Clique sem arrastar marca ou desmarca o item.
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if pressed.take().is_some() && hovered {
                    shell.publish(Message::TraySelect(self.path.clone()));
                    shell.capture_event();
                }
            }
            Event::Window(window::Event::Unfocused) => *pressed = None,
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
        let inner = self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        );
        if inner != mouse::Interaction::None {
            inner
        } else if cursor.is_over(layout.bounds()) && cursor.is_over(*viewport) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::None
        }
    }
}

fn crossed_threshold(origin: Point, current: Point) -> bool {
    (current.x - origin.x).hypot(current.y - origin.y) >= 6.0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_pointer_jitter_is_not_a_drag() {
        assert!(!crossed_threshold(Point::ORIGIN, Point::new(2.0, 3.0)));
        assert!(crossed_threshold(Point::ORIGIN, Point::new(6.0, 0.0)));
        assert!(crossed_threshold(Point::ORIGIN, Point::new(-4.0, -5.0)));
    }
}
