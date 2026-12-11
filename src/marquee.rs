//! Título recortado à própria linha, com rolagem apenas durante o hover.

use std::time::{Duration, Instant};

use cosmic::iced::advanced::{
    Clipboard, Layout, Shell, Widget, layout, mouse, renderer, widget::tree,
};
use cosmic::iced::core::text::{Ellipsize, EllipsizeHeightLimit, Wrapping};
use cosmic::iced::{Color, Event, Length, Rectangle, Size, Vector, window};
use cosmic::{Element, Renderer, Theme, widget::text};

use crate::app::Message;

const DELAY: Duration = Duration::from_millis(700);
const SPEED: f32 = 28.0;

pub fn title(value: &str, size: u16, alpha: f32) -> Element<'_, Message> {
    let heading = || {
        text::heading(value)
            .size(size)
            .class(cosmic::theme::Text::Color(Color::from_rgba(
                1.0, 1.0, 1.0, alpha,
            )))
    };
    Element::new(Title {
        value,
        alpha,
        full: heading().wrapping(Wrapping::None).into(),
        compact: heading()
            .ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)))
            .width(Length::Fill)
            .into(),
    })
}

struct Title<'a> {
    value: &'a str,
    alpha: f32,
    full: Element<'a, Message>,
    compact: Element<'a, Message>,
}

struct State {
    value: String,
    width: f32,
    started: Option<Instant>,
    offset: f32,
    animate: bool,
}

impl State {
    fn reset(&mut self) {
        self.started = None;
        self.offset = 0.0;
    }
}

fn scroll_offset(elapsed: Duration, overflow: f32) -> f32 {
    (elapsed.saturating_sub(DELAY).as_secs_f32() * SPEED).min(overflow.max(0.0))
}

impl Widget<Message, Theme, Renderer> for Title<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            value: self.value.into(),
            width: 0.0,
            started: None,
            offset: 0.0,
            animate: crate::native::animations_enabled(),
        })
    }

    fn children(&self) -> Vec<tree::Tree> {
        vec![tree::Tree::new(&self.full), tree::Tree::new(&self.compact)]
    }

    fn diff(&mut self, tree: &mut tree::Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.value != self.value {
            self.value.clone_into(&mut state.value);
            state.reset();
        }
        tree.diff_children(&mut [&mut self.full, &mut self.compact]);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut tree::Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let full = self.full.as_widget_mut().layout(
            &mut tree.children[0],
            renderer,
            &layout::Limits::new(Size::ZERO, Size::new(f32::INFINITY, limits.max().height)),
        );
        let compact = self
            .compact
            .as_widget_mut()
            .layout(&mut tree.children[1], renderer, limits);
        let size = compact.size();
        let state = tree.state.downcast_mut::<State>();
        if state.width != size.width {
            state.width = size.width;
            state.reset();
        }
        layout::Node::with_children(size, vec![full, compact])
    }

    fn update(
        &mut self,
        tree: &mut tree::Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let overflow =
            (layout.children().next().unwrap().bounds().width - layout.bounds().width).max(0.0);
        let state = tree.state.downcast_mut::<State>();
        let redraw = matches!(event, Event::Window(window::Event::RedrawRequested(_)));
        let active = overflow > 0.5
            && self.alpha > 0.0
            && cursor.is_over(layout.bounds())
            && cursor.is_over(*viewport)
            && !matches!(
                event,
                Event::Mouse(mouse::Event::CursorLeft) | Event::Window(window::Event::Unfocused)
            );
        if !active {
            if state.started.is_some() {
                state.reset();
                shell.request_redraw();
            }
            return;
        }
        let now = match event {
            Event::Window(window::Event::RedrawRequested(now)) => *now,
            _ => Instant::now(),
        };
        let entered = state.started.is_none();
        let started = *state.started.get_or_insert(now);
        if entered {
            shell.request_redraw();
        }
        if !state.animate {
            // Com movimento reduzido, a roda permite ler o restante sem animação automática.
            if let Event::Mouse(mouse::Event::WheelScrolled { delta }) = event {
                let shift = match delta {
                    mouse::ScrollDelta::Lines { x, y } => (x + y) * -28.0,
                    mouse::ScrollDelta::Pixels { x, y } => -(x + y),
                };
                state.offset = (state.offset + shift).clamp(0.0, overflow);
                shell.capture_event();
                shell.request_redraw();
            }
            return;
        }
        let elapsed = now.saturating_duration_since(started);
        state.offset = scroll_offset(elapsed, overflow);
        if !redraw {
            shell.request_redraw();
        }
        if elapsed < DELAY {
            shell.request_redraw_at(window::RedrawRequest::At(started + DELAY));
        } else if state.offset < overflow {
            shell.request_redraw_at(window::RedrawRequest::At(now + Duration::from_millis(16)));
        }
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
        let Some(clip) = layout.bounds().intersection(viewport) else {
            return;
        };
        let state = tree.state.downcast_ref::<State>();
        if state.started.is_some() {
            let full = layout.children().next().unwrap();
            use cosmic::iced::advanced::Renderer as _;
            renderer.with_layer(clip, |renderer| {
                renderer.with_translation(Vector::new(-state.offset, 0.0), |renderer| {
                    self.full.as_widget().draw(
                        &tree.children[0],
                        renderer,
                        theme,
                        style,
                        full,
                        cursor,
                        &full.bounds(),
                    );
                });
            });
        } else {
            self.compact.as_widget().draw(
                &tree.children[1],
                renderer,
                theme,
                style,
                layout.children().nth(1).unwrap(),
                cursor,
                &clip,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_waits_moves_at_constant_speed_and_stops_at_the_end() {
        assert_eq!(scroll_offset(Duration::ZERO, 100.0), 0.0);
        assert_eq!(scroll_offset(DELAY, 100.0), 0.0);
        assert_eq!(scroll_offset(DELAY + Duration::from_secs(1), 100.0), 28.0);
        assert_eq!(scroll_offset(DELAY + Duration::from_secs(2), 100.0), 56.0);
        assert_eq!(scroll_offset(Duration::from_secs(60), 100.0), 100.0);
        assert_eq!(scroll_offset(Duration::from_secs(60), -5.0), 0.0);
    }
}
