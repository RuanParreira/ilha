//! Barrinhas de "equalizador" que dançam enquanto algo toca (no lugar do
//! relógio na ilha fechada). São animadas, não seguem o som de verdade: isso
//! exigiria capturar o áudio.

use cosmic::iced::widget::canvas::{self, Frame, Geometry, Path};
use cosmic::iced::{Color, Point, Rectangle, Size, mouse};
use cosmic::{Renderer, Theme};

const BARS: usize = 6;
const BAR_WIDTH: f32 = 2.0;
const GAP: f32 = 2.0;
/// Velocidade e fase de cada barra: ritmos diferentes parecem música.
const SPEEDS: [f32; BARS] = [7.3, 9.1, 6.2, 8.4, 10.2, 6.9];
const PHASES: [f32; BARS] = [0.0, 1.7, 3.1, 4.4, 2.3, 5.2];
/// Multiplica todas as velocidades (1 = original; menor = mais calmo).
const TEMPO: f32 = 0.75;

pub const WIDTH: f32 = BARS as f32 * BAR_WIDTH + (BARS - 1) as f32 * GAP;
pub const HEIGHT: f32 = 14.0;
pub const DEFAULT_COLOR: Color = Color::from_rgb(0.35, 0.7, 1.0);

/// Cor da capa ponderada pela saturação, clareada para o fundo preto.
pub fn accent_color(img: &image::RgbaImage) -> Color {
    let (mut sum, mut weight) = ([0.0f32; 3], 0.0f32);
    for px in img.pixels().step_by(5) {
        let [r, g, b, _] = px.0.map(|c| f32::from(c) / 255.0);
        let chroma = r.max(g).max(b) - r.min(g).min(b);
        let w = chroma * chroma;
        sum[0] += r * w;
        sum[1] += g * w;
        sum[2] += b * w;
        weight += w;
    }
    if weight < 1.0 {
        return DEFAULT_COLOR;
    }
    let [r, g, b] = sum.map(|c| c / weight);
    let scale = 0.95 / r.max(g).max(b).max(0.01);
    Color::from_rgb(r * scale, g * scale, b * scale)
}

#[derive(Debug, Clone, Copy)]
pub struct Wave {
    /// Tempo da animação, em segundos.
    pub t: f32,
    /// Tocando: barras dançam; pausado: ficam baixinhas e paradas.
    pub playing: bool,
    pub color: Color,
}

impl Wave {
    /// Altura relativa (0–1) da barra `i`.
    fn level(&self, i: usize) -> f32 {
        if !self.playing {
            return 0.2;
        }
        // Duas senoides somadas: movimento menos mecânico que uma só.
        let speed = SPEEDS[i] * TEMPO;
        let a = (self.t * speed + PHASES[i]).sin();
        let b = (self.t * speed * 0.53 + PHASES[i] * 2.0).sin();
        (0.55 + 0.3 * a + 0.15 * b).clamp(0.15, 1.0)
    }
}

impl<Message> canvas::Program<Message, Theme, Renderer> for Wave {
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
        let mid = bounds.height / 2.0;
        for i in 0..BARS {
            let h = (HEIGHT * self.level(i)).max(BAR_WIDTH);
            let x = i as f32 * (BAR_WIDTH + GAP);
            // Barras centradas na vertical, crescendo para cima e para baixo.
            let bar = Path::rounded_rectangle(
                Point::new(x, mid - h / 2.0),
                Size::new(BAR_WIDTH, h),
                (BAR_WIDTH / 2.0).into(),
            );
            frame.fill(&bar, self.color);
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_stay_in_range_and_rest_when_paused() {
        let color = Color::WHITE;
        for step in 0..200 {
            let wave = Wave {
                t: step as f32 * 0.05,
                playing: true,
                color,
            };
            for i in 0..BARS {
                assert!((0.15..=1.0).contains(&wave.level(i)));
            }
        }
        let paused = Wave {
            t: 3.0,
            playing: false,
            color,
        };
        assert!((0..BARS).all(|i| paused.level(i) == 0.2));
    }

    #[test]
    fn album_accent_keeps_saturated_color_visible_and_gray_uses_default() {
        let gray = image::RgbaImage::from_pixel(20, 20, image::Rgba([80, 80, 80, 255]));
        assert_eq!(accent_color(&gray), DEFAULT_COLOR);
        let red = image::RgbaImage::from_pixel(20, 20, image::Rgba([128, 32, 16, 255]));
        let accent = accent_color(&red);
        assert!((accent.r - 0.95).abs() < 0.001);
        assert!(accent.r > accent.g && accent.g > accent.b);
    }
}
