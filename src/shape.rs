//! Silhueta da ilha: presa à borda de cima, com "orelhas" côncavas nos cantos
//! superiores para parecer que escorre da tela, e cantos de baixo arredondados.

use cosmic::iced::widget::canvas::{self, Frame, Geometry, Path};
use cosmic::iced::{Color, Point, Rectangle, mouse};
use cosmic::{Renderer, Theme};

/// Raio máximo das orelhas côncavas (pequenas, como no notch do MacBook).
const EAR: f32 = 6.0;
/// Raio dos cantos de baixo com a ilha fechada e aberta; entre as duas
/// alturas, acompanha a animação.
const CORNER_CLOSED: f32 = 10.0;
const CORNER_OPEN: f32 = 24.0;
const HEIGHT_CLOSED: f32 = 32.0;
const HEIGHT_OPEN: f32 = 170.0;
/// Alças da curva do canto, em frações do raio. Menor que a de um círculo
/// (0,45): canto mais quadrado, que entra na reta sem emenda.
const CORNER_HANDLE: f32 = 0.34;

/// Desenha a ilha centralizada no topo da área do canvas.
#[derive(Debug, Clone, Copy)]
pub struct IslandShape {
    pub width: f32,
    pub height: f32,
}

impl<Message> canvas::Program<Message, Theme, Renderer> for IslandShape {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry<Renderer>> {
        let (w, h) = (self.width, self.height);
        if h < 1.0 {
            return vec![];
        }
        let x0 = ((bounds.width - w) / 2.0).round();
        let x1 = x0 + w;
        let open = ((h - HEIGHT_CLOSED) / (HEIGHT_OPEN - HEIGHT_CLOSED)).clamp(0.0, 1.0);
        let r = (CORNER_CLOSED + (CORNER_OPEN - CORNER_CLOSED) * open).min(h / 2.0);
        let handle = r * CORNER_HANDLE;
        let e = EAR.min(h - r).max(0.0);

        let path = Path::new(|p| {
            p.move_to(Point::new(x0 - e, 0.0));
            p.line_to(Point::new(x1 + e, 0.0));
            // Orelha direita: curva para dentro, da borda até a lateral.
            p.arc_to(Point::new(x1, 0.0), Point::new(x1, e), e);
            p.line_to(Point::new(x1, h - r));
            p.bezier_curve_to(
                Point::new(x1, h - handle),
                Point::new(x1 - handle, h),
                Point::new(x1 - r, h),
            );
            p.line_to(Point::new(x0 + r, h));
            p.bezier_curve_to(
                Point::new(x0 + handle, h),
                Point::new(x0, h - handle),
                Point::new(x0, h - r),
            );
            p.line_to(Point::new(x0, e));
            // Orelha esquerda.
            p.arc_to(Point::new(x0, 0.0), Point::new(x0 - e, 0.0), e);
            p.close();
        });

        let mut frame = Frame::new(renderer, bounds.size());
        frame.fill(&path, Color::BLACK);
        vec![frame.into_geometry()]
    }
}
