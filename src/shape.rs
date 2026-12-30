//! Silhueta da ilha: presa à borda de cima, com "orelhas" côncavas nos cantos
//! superiores para parecer que escorre da tela, e cantos de baixo arredondados.
//! Flutuante, é uma pílula solta, com os quatro cantos redondos.

use cosmic::iced::Point;
use cosmic::iced::widget::canvas::Path;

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
/// Distância da ilha flutuante até o topo da tela.
pub const FLOAT_TOP: f32 = 6.0;
/// O máximo dela, centrada numa barra de tarefas alta: mais abaixo, a página
/// mais alta não caberia na janela.
pub const FLOAT_TOP_MAX: f32 = 32.0;
/// Alça que faz de um canto um quarto de círculo.
const ROUND_HANDLE: f32 = 0.4477;

/// Contorno da ilha, centralizado no topo da janela.
#[derive(Debug, Clone, Copy)]
pub struct IslandShape {
    pub width: f32,
    pub height: f32,
    /// Solta do topo, em vez de presa a ele pelas orelhas.
    pub floating: bool,
    /// Quanto a flutuante sobe (ou, negativo, desce) da posição dela (ver
    /// `Ilha::lift`).
    pub lift: f32,
}

impl IslandShape {
    /// De 0, com a altura da ilha fechada, a 1, com a da aberta.
    pub fn openness(&self) -> f32 {
        ((self.height - HEIGHT_CLOSED) / (HEIGHT_OPEN - HEIGHT_CLOSED)).clamp(0.0, 1.0)
    }

    /// Raio dos cantos da flutuante: pontas redondas até o canto chegar ao do
    /// painel aberto.
    pub fn corner(&self) -> f32 {
        (CORNER_OPEN * CORNER_SPAN)
            .min(self.height / 2.0)
            .min(self.width / 2.0)
    }

    /// Mesmo contorno usado no desenho e na região clicável do Windows.
    pub fn path(&self, surface_width: f32) -> Path {
        self.inset_path(surface_width, 0.0)
    }

    /// Contorno `inset` para dentro, paralelo ao de fora: o preto que deixa a
    /// borda à mostra. No alto as duas orelhas se encontram, e a borda afina
    /// até sumir na beira da tela.
    pub fn inset_path(&self, surface_width: f32, inset: f32) -> Path {
        let (w, h) = (self.width, self.height);
        let x0 = (surface_width - w) / 2.0;
        let x1 = x0 + w;
        let open = self.openness();
        if self.floating {
            let r = self.corner();
            let handle = ROUND_HANDLE + (CORNER_HANDLE - ROUND_HANDLE) * open;
            return rounded((x0, x1), (-self.lift, h - self.lift), r, handle, inset);
        }
        let r = (CORNER_CLOSED + (CORNER_OPEN - CORNER_CLOSED) * open) * CORNER_SPAN;
        let r = r.min(h / 2.0).min(w / 2.0);
        // Mais baixa que a fechada, as orelhas diminuem junto e somem abaixo de
        // `EAR_FROM`: numa faixa fina elas abriam a ponta de cima num trapézio.
        let fit = ((h - EAR_FROM) / (HEIGHT_CLOSED - EAR_FROM)).clamp(0.0, 1.0);
        let e = (EAR * fit).min(h - r).max(0.0);
        // Paralelas: o canto de fora perde raio para dentro; a orelha, ganha.
        let r = (r - inset).max(0.0);
        let handle = r * CORNER_HANDLE;
        let e = e + e.min(inset);
        let (x0, x1, h) = (x0 + inset, x1 - inset, h - inset);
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

/// Retângulo com os quatro cantos de raio `r`, recuado `inset` por igual.
fn rounded((x0, x1): (f32, f32), (y0, y1): (f32, f32), r: f32, handle: f32, inset: f32) -> Path {
    let r = (r - inset).max(0.0);
    let k = r * handle;
    let (x0, x1, y0, y1) = (x0 + inset, x1 - inset, y0 + inset, y1 - inset);
    let at = Point::new;
    Path::new(|p| {
        p.move_to(at(x0 + r, y0));
        p.line_to(at(x1 - r, y0));
        p.bezier_curve_to(at(x1 - k, y0), at(x1, y0 + k), at(x1, y0 + r));
        p.line_to(at(x1, y1 - r));
        p.bezier_curve_to(at(x1, y1 - k), at(x1 - k, y1), at(x1 - r, y1));
        p.line_to(at(x0 + r, y1));
        p.bezier_curve_to(at(x0 + k, y1), at(x0, y1 - k), at(x0, y1 - r));
        p.line_to(at(x0, y0 + r));
        p.bezier_curve_to(at(x0, y0 + k), at(x0 + k, y0), at(x0 + r, y0));
        p.close();
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O renderer só repinta os limites do contorno de fora: a borda que
    /// passasse deles aparecia cortada ao ligar e deixava restos ao desligar.
    #[test]
    fn border_stays_inside_the_silhouette() {
        let sizes = [(140.0, 10.0), (160.0, 32.0), (672.0, 188.0)];
        for (floating, (width, height)) in [false, true]
            .into_iter()
            .flat_map(|floating| sizes.map(|size| (floating, size)))
        {
            let shape = IslandShape {
                width,
                height,
                floating,
                lift: 0.0,
            };
            let limits = |inset| {
                let path = shape.inset_path(800.0, inset);
                let mut limits = [f32::MAX, f32::MIN, f32::MIN, f32::MAX];
                for event in path.raw().iter() {
                    let (from, to) = (event.from(), event.to());
                    for x in [from.x, to.x] {
                        limits[0] = limits[0].min(x);
                        limits[1] = limits[1].max(x);
                    }
                    limits[2] = limits[2].max(from.y).max(to.y);
                    limits[3] = limits[3].min(from.y).min(to.y);
                }
                limits
            };
            let ([left, right, bottom, top], [l, r, b, t]) = (limits(0.0), limits(1.0));
            assert!(l >= left && r <= right, "{width}x{height}");
            assert_eq!(b, bottom - 1.0);
            // Solta, a borda fecha também em cima.
            assert_eq!((top, t), (0.0, if floating { 1.0 } else { 0.0 }));
        }
    }
}
