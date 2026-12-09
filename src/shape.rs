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
/// Canto contínuo (estilo squircle): a curva começa antes do que um arco
/// começaria (`CORNER_SPAN` × raio) e entra na reta com curvatura baixa, sem
/// a "quina" de emenda de um arco. `CORNER_HANDLE`: distância das alças até
/// a quina, em frações do trecho curvo.
const CORNER_SPAN: f32 = 1.3;
const CORNER_HANDLE: f32 = 0.4;
/// Mesma ideia nas orelhas: alças em fração do raio delas.
const EAR_HANDLE: f32 = 0.45;
/// Altura abaixo da qual não há orelhas (a linha fina da ilha recolhida).
const EAR_FROM: f32 = 10.0;

/// Desenha a ilha centralizada no topo da área do canvas.
#[derive(Debug, Clone, Copy)]
pub struct IslandShape {
    pub width: f32,
    pub height: f32,
}

impl IslandShape {
    /// Mesmo contorno usado no desenho e na região clicável do Windows.
    pub fn path(&self, surface_width: f32) -> Path {
        let (w, h) = (self.width, self.height);
        let x0 = ((surface_width - w) / 2.0).round();
        let x1 = x0 + w;
        let open = ((h - HEIGHT_CLOSED) / (HEIGHT_OPEN - HEIGHT_CLOSED)).clamp(0.0, 1.0);
        let r = (CORNER_CLOSED + (CORNER_OPEN - CORNER_CLOSED) * open) * CORNER_SPAN;
        let r = r.min(h / 2.0).min(w / 2.0);
        let handle = r * CORNER_HANDLE;
        // Mais baixa que a fechada, as orelhas diminuem junto e somem abaixo de
        // `EAR_FROM`: numa faixa fina elas abriam a ponta de cima num trapézio.
        let fit = ((h - EAR_FROM) / (HEIGHT_CLOSED - EAR_FROM)).clamp(0.0, 1.0);
        let e = (EAR * fit).min(h - r).max(0.0);
        let eh = e * EAR_HANDLE;

        Path::new(|p| {
            p.move_to(Point::new(x0 - e, 0.0));
            p.line_to(Point::new(x1 + e, 0.0));
            // Orelha direita: curva para dentro, da borda até a lateral.
            p.bezier_curve_to(
                Point::new(x1 + eh, 0.0),
                Point::new(x1, e - eh),
                Point::new(x1, e),
            );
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
            p.bezier_curve_to(
                Point::new(x0, e - eh),
                Point::new(x0 - eh, 0.0),
                Point::new(x0 - e, 0.0),
            );
            p.close();
        })
    }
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
        if self.height < 1.0 {
            return vec![];
        }
        let path = self.path(bounds.width);

        let mut frame = Frame::new(renderer, bounds.size());
        frame.fill(&path, Color::BLACK);
        vec![frame.into_geometry()]
    }
}
