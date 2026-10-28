//! Barra horizontal de uso: trilho, até dois segmentos (com um respiro entre
//! eles) e um tracinho opcional marcando o ritmo esperado.

use cosmic::iced::widget::canvas::{self, Frame, Geometry, Path};
use cosmic::iced::{Color, Point, Rectangle, Size, mouse};
use cosmic::{Renderer, Theme};

/// Espessura da barra; o tracinho ocupa a altura toda do canvas.
const GIRTH: f32 = 6.0;
const GAP: f32 = 3.0;
const MARKER_WIDTH: f32 = 2.0;
/// Altura do canvas (a barra fica centrada).
pub const HEIGHT: f32 = 12.0;

#[derive(Debug, Clone, Copy)]
pub struct Meter {
    /// Frações (0–1) e cores dos segmentos, da esquerda para a direita.
    pub parts: [(f32, Color); 2],
    pub track: Color,
    /// Posição (0–1) e cor do tracinho.
    pub marker: Option<(f32, Color)>,
}

impl Meter {
    pub fn single(fraction: f32, color: Color, track: Color) -> Self {
        Self {
            parts: [(fraction, color), (0.0, Color::TRANSPARENT)],
            track,
            marker: None,
        }
    }
}

impl<Message> canvas::Program<Message, Theme, Renderer> for Meter {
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
        let width = bounds.width;
        let top = ((bounds.height - GIRTH) / 2.0).round();
        let radius = (GIRTH / 2.0).into();
        frame.fill(
            &Path::rounded_rectangle(Point::new(0.0, top), Size::new(width, GIRTH), radius),
            self.track,
        );

        let mut x = 0.0;
        for (fraction, color) in self.parts {
            let w = (width * fraction.clamp(0.0, 1.0)).min(width - x);
            if w < 1.0 {
                continue;
            }
            // Segmento curtinho ainda aparece como uma bolinha.
            let w = w.max(GIRTH);
            frame.fill(
                &Path::rounded_rectangle(Point::new(x, top), Size::new(w, GIRTH), radius),
                color,
            );
            x += w + GAP;
        }

        if let Some((at, color)) = self.marker {
            let x = (width * at.clamp(0.0, 1.0) - MARKER_WIDTH / 2.0)
                .clamp(0.0, width - MARKER_WIDTH)
                .round();
            frame.fill(
                &Path::rounded_rectangle(
                    Point::new(x, 0.0),
                    Size::new(MARKER_WIDTH, bounds.height),
                    (MARKER_WIDTH / 2.0).into(),
                ),
                color,
            );
        }
        vec![frame.into_geometry()]
    }
}
