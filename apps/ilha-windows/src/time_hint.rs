//! Dica de tempo acima da barra, seguindo o cursor sem interceptar o seek.

use std::time::{Duration, Instant};

use cosmic::iced::advanced::{
    Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
    widget::{Operation, tree},
};
use cosmic::iced::{Event, Length, Point, Rectangle, Size, Vector, keyboard, window};
use cosmic::{Element, Renderer, Theme};

use crate::app::{Message, OPEN, SURFACE};

const DELAY: Duration = Duration::from_millis(450);

/// `tip` recebe a fração da barra sob o cursor (0..=1), como a prévia do YouTube.
pub fn show<'a>(
    content: Element<'a, Message>,
    tip: impl Fn(f32) -> Element<'a, Message> + 'a,
) -> Element<'a, Message> {
    Element::new(TimeHint {
        content,
        tip: Box::new(tip),
    })
}

struct TimeHint<'a> {
    content: Element<'a, Message>,
    tip: Box<dyn Fn(f32) -> Element<'a, Message> + 'a>,
}

#[derive(Default, Clone, Copy, PartialEq)]
struct State {
    hover: Option<(Point, Instant)>,
    open: bool,
    /// Arrastando a barra: a dica fica mesmo com o cursor fora da faixa dela.
    pressed: bool,
}

impl State {
    fn move_to(&mut self, point: Option<Point>, now: Instant) {
        self.hover = point.map(|point| (point, self.hover.map_or(now, |(_, start)| start)));
        self.open = self.hover.is_some_and(|(_, start)| {
            self.pressed || now.saturating_duration_since(start) >= DELAY
        });
    }
}

impl Widget<Message, Theme, Renderer> for TimeHint<'_> {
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
        vec![
            tree::Tree::new(&self.content),
            tree::Tree::new((self.tip)(0.0)),
        ]
    }

    fn diff(&mut self, tree: &mut tree::Tree) {
        tree.diff_children(&mut [&mut self.content, &mut (self.tip)(0.0)]);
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
        let bar = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        let before = *state;
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.pressed = cursor.is_over(bar);
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Window(window::Event::Unfocused) => state.pressed = false,
            _ => {}
        }
        let point = if matches!(
            event,
            Event::Mouse(mouse::Event::CursorLeft) | Event::Window(window::Event::Unfocused)
        ) {
            None
        } else if state.pressed {
            cursor
                .position()
                .map(|point| Point::new(point.x.clamp(bar.x, bar.x + bar.width), point.y))
        } else {
            cursor
                .position_over(bar)
                .filter(|point| viewport.contains(*point))
        };
        state.move_to(point, Instant::now());
        if *state != before {
            shell.request_redraw();
            if state.open != before.open {
                shell.invalidate_layout();
            }
        }
        if !state.open
            && let Some((_, start)) = state.hover
        {
            shell.request_redraw_at(window::RedrawRequest::At(start + DELAY));
        }
        // ↑/↓ e Ctrl+roda mudam o slider sem soltar: o seek nunca sairia e a
        // barra ficaria parada no ponto. Só o arrasto do mouse faz seek.
        if matches!(
            event,
            Event::Mouse(mouse::Event::WheelScrolled { .. })
                | Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(
                        keyboard::key::Named::ArrowUp | keyboard::key::Named::ArrowDown
                    ),
                    ..
                })
        ) {
            return;
        }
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

    fn operate(
        &mut self,
        tree: &mut tree::Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut tree::Tree,
        layout: Layout<'a>,
        _renderer: &Renderer,
        _viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'a, Message, Theme, Renderer>> {
        let state = tree.state.downcast_ref::<State>();
        let (point, _) = state.hover.filter(|_| state.open)?;
        let bar = layout.bounds();
        let mut content = (self.tip)(fraction_at(point.x, bar));
        tree.children[1].diff(&mut content);
        Some(overlay::Element::new(Box::new(Tip {
            content,
            tree: &mut tree.children[1],
            point: point + translation,
            bar: bar + translation,
        })))
    }
}

fn fraction_at(x: f32, bar: Rectangle) -> f32 {
    if bar.width > 0.0 {
        ((x - bar.x) / bar.width).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

struct Tip<'a, 'b> {
    content: Element<'b, Message>,
    tree: &'a mut tree::Tree,
    point: Point,
    bar: Rectangle,
}

fn tip_position(cursor_x: f32, bar: Rectangle, size: Size, panel: Rectangle) -> Point {
    Point::new(
        (cursor_x - size.width / 2.0)
            .clamp(panel.x, (panel.x + panel.width - size.width).max(panel.x)),
        // Acima da barra, como no YouTube: abaixo dela o cursor cobre o texto.
        (bar.y - size.height - 4.0).max(panel.y),
    )
}

impl overlay::Overlay<Message, Theme, Renderer> for Tip<'_, '_> {
    fn layout(&mut self, renderer: &Renderer, _bounds: Size) -> layout::Node {
        let panel = Rectangle::new(
            Point::new((SURFACE.width - OPEN.0) / 2.0, 0.0),
            Size::new(OPEN.0, OPEN.1),
        )
        .shrink(4.0);
        let node = self.content.as_widget_mut().layout(
            self.tree,
            renderer,
            &layout::Limits::new(Size::ZERO, panel.size()),
        );
        let position = tip_position(self.point.x, self.bar, node.size(), panel);
        node.move_to(position)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.content.as_widget().draw(
            self.tree,
            renderer,
            theme,
            style,
            layout,
            cursor,
            &layout.bounds(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_cursor_without_restarting_the_delay_and_closes_on_exit() {
        let now = Instant::now();
        let mut state = State::default();
        state.move_to(Some(Point::new(160.0, 146.0)), now);
        assert!(!state.open);
        state.move_to(Some(Point::new(250.0, 146.0)), now + DELAY);
        assert!(state.open);
        assert_eq!(state.hover.unwrap().0.x, 250.0);
        state.move_to(None, now + DELAY);
        assert!(!state.open);
        state.move_to(Some(Point::new(180.0, 146.0)), now + DELAY);
        assert!(!state.open);
        // Arrastando, aparece na hora.
        state.pressed = true;
        state.move_to(Some(Point::new(190.0, 120.0)), now + DELAY);
        assert!(state.open);
    }

    #[test]
    fn maps_the_cursor_to_the_bar_fraction() {
        let bar = Rectangle {
            x: 100.0,
            y: 0.0,
            width: 200.0,
            height: 12.0,
        };
        assert_eq!(fraction_at(150.0, bar), 0.25);
        assert_eq!(fraction_at(50.0, bar), 0.0);
        assert_eq!(fraction_at(400.0, bar), 1.0);
    }

    #[test]
    fn stays_above_the_bar_and_inside_the_panel_at_both_edges() {
        let bar = Rectangle {
            x: 150.0,
            y: 140.0,
            width: 170.0,
            height: 12.0,
        };
        let panel = Rectangle {
            x: 28.0,
            y: 4.0,
            width: 664.0,
            height: 168.0,
        };
        let size = Size::new(90.0, 17.0);
        assert_eq!(
            tip_position(200.0, bar, size, panel),
            Point::new(155.0, 119.0)
        );
        assert_eq!(tip_position(28.0, bar, size, panel).x, 28.0);
        assert_eq!(tip_position(692.0, bar, size, panel).x, 602.0);
    }
}
