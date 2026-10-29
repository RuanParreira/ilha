//! Três pontinhos à direita da ilha fechada enquanto o mascote aparece (no
//! lugar do relógio), como o indicador de uma atividade ao vivo. Trabalhando,
//! acendem um por vez; nas outras poses ficam parados.

use cosmic::iced::widget::canvas::{self, Frame, Geometry, Path};
use cosmic::iced::{Color, Point, Rectangle, mouse};
use cosmic::{Renderer, Theme};

const DOTS: usize = 3;
const RADIUS: f32 = 1.75;
const GAP: f32 = 3.0;
/// Quanto tempo cada ponto fica aceso (s).
const STEP: f32 = 0.3;
/// Brilho de um ponto apagado.
const DIM: f32 = 0.35;

pub const WIDTH: f32 = DOTS as f32 * RADIUS * 2.0 + (DOTS - 1) as f32 * GAP;
pub const HEIGHT: f32 = RADIUS * 2.0;

#[derive(Debug, Clone, Copy)]
pub struct Dots {
    /// Tempo da animação, em segundos.
    pub t: f32,
    /// Acendem em sequência; senão, todos acesos e parados.
    pub busy: bool,
    pub color: Color,
}

impl Dots {
    /// Brilho (0–1) do ponto `i`.
    fn level(&self, i: usize) -> f32 {
        if !self.busy {
            return 1.0;
        }
        let lit = (self.t / STEP) as usize % DOTS;
        if i == lit { 1.0 } else { DIM }
    }
}

impl<Message> canvas::Program<Message, Theme, Renderer> for Dots {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry<Renderer>> {
        let mut frame = Frame::new(renderer, bounds.size());
        let y = bounds.height / 2.0;
        for i in 0..DOTS {
            let x = RADIUS + i as f32 * (RADIUS * 2.0 + GAP);
            let color = Color {
                a: self.color.a * self.level(i),
                ..self.color
            };
            frame.fill(&Path::circle(Point::new(x, y), RADIUS), color);
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_dots_light_one_at_a_time() {
        let dots = |t| Dots {
            t,
            busy: true,
            color: Color::WHITE,
        };
        let lit = |t| {
            (0..DOTS)
                .filter(|&i| dots(t).level(i) == 1.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            [lit(0.0), lit(0.35), lit(0.65)],
            [vec![0], vec![1], vec![2]]
        );
        assert_eq!(lit(0.95), vec![0]);
    }
}
