//! Capa voando em frações de pixel. O renderer põe imagens em pixels inteiros e
//! arredonda o tamanho delas de 4 em 4: crescendo e andando, a capa oscilava
//! 1 px a cada quadro. Aqui ela já sai redonda e na fração certa, num bitmap
//! desenhado sem escala.

/// Bitmap RGBA e o canto dele, em pixels inteiros da tela.
pub struct Placed {
    pub x: f32,
    pub y: f32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Desenha `source` (RGBA) no quadrado de canto (`x`, `y`), lado `side` e
/// cantos de raio `radius`, em pixels da tela.
pub fn place(
    source: &[u8],
    size: (u32, u32),
    (x, y): (f32, f32),
    side: f32,
    radius: f32,
) -> Placed {
    let (x0, y0) = (x.floor(), y.floor());
    let columns = weights(size.0, x - x0, side);
    let rows = weights(size.1, y - y0, side);
    let (width, stride) = (columns.len(), size.0 as usize * 4);
    // Separável: primeiro as colunas de cada linha da capa, depois as linhas.
    let mut across = vec![[0.0f32; 4]; width * size.1 as usize];
    for (line, out) in source
        .chunks_exact(stride)
        .zip(across.chunks_exact_mut(width))
    {
        for ((start, weights), out) in columns.iter().zip(out) {
            for (texel, weight) in line[start * 4..].as_chunks::<4>().0.iter().zip(weights) {
                for (out, channel) in out.iter_mut().zip(texel) {
                    *out += f32::from(*channel) * weight;
                }
            }
        }
    }
    let mut pixels = Vec::with_capacity(width * rows.len() * 4);
    for (j, (start, weights)) in rows.iter().enumerate() {
        for i in 0..width {
            let mut color = [0.0f32; 4];
            for (k, weight) in weights.iter().enumerate() {
                let texel = across[(start + k) * width + i];
                for (out, channel) in color.iter_mut().zip(texel) {
                    *out += channel * weight;
                }
            }
            let at = (x0 + i as f32 + 0.5 - x, y0 + j as f32 + 0.5 - y);
            color[3] *= coverage(at, side, radius);
            pixels.extend(color.map(|channel| channel.round().clamp(0.0, 255.0) as u8));
        }
    }
    Placed {
        x: x0,
        y: y0,
        width: width as u32,
        height: rows.len() as u32,
        pixels,
    }
}

/// Pesos de cada pixel da tela sobre os da capa: o primeiro deles e os pesos em
/// sequência. Lanczos, o filtro do renderer: ao pousar, a nitidez não muda.
fn weights(source: u32, offset: f32, side: f32) -> Vec<(usize, Vec<f32>)> {
    let ratio = source as f32 / side;
    let scale = ratio.max(1.0);
    let last = source as usize;
    (0..(offset + side).ceil() as usize)
        .map(|i| {
            let center = ((i as f32 + 0.5 - offset) * ratio).clamp(0.0, source as f32);
            let start = (center - 3.0 * scale).floor().max(0.0) as usize;
            let end = ((center + 3.0 * scale).ceil() as usize).min(last);
            let mut weights: Vec<f32> = (start..end)
                .map(|texel| lanczos((texel as f32 + 0.5 - center) / scale))
                .collect();
            let sum: f32 = weights.iter().sum();
            weights.iter_mut().for_each(|weight| *weight /= sum);
            (start, weights)
        })
        .collect()
}

fn lanczos(x: f32) -> f32 {
    let sinc = |x: f32| {
        let a = x * std::f32::consts::PI;
        if a == 0.0 { 1.0 } else { a.sin() / a }
    };
    if x.abs() < 3.0 {
        sinc(x) * sinc(x / 3.0)
    } else {
        0.0
    }
}

/// Quanto do pixel fica dentro do quadrado de cantos redondos.
fn coverage((x, y): (f32, f32), side: f32, radius: f32) -> f32 {
    let half = side / 2.0;
    let (dx, dy) = (
        (x - half).abs() - (half - radius),
        (y - half).abs() - (half - radius),
    );
    let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
    (0.5 - distance).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Voando, o centro do que aparece na tela segue o lugar pedido, sem os
    /// saltos de quase 1 px de antes, e a cor não muda.
    #[test]
    fn the_flying_cover_follows_fractions_of_a_pixel() {
        let source = [200u8, 100, 50, 255].repeat(224 * 224);
        for step in 0..=60 {
            let t = step as f32 / 60.0;
            let (x, y, side) = (206.0 - 152.0 * t, 6.0 + 56.0 * t, 20.0 + 76.0 * t);
            let art = place(&source, (224, 224), (x, y), side, side * 0.2);
            let (mut sum, mut cx, mut cy) = (0.0f32, 0.0f32, 0.0f32);
            for (i, pixel) in art.pixels.as_chunks::<4>().0.iter().enumerate() {
                let alpha = f32::from(pixel[3]);
                let (px, py) = (i as u32 % art.width, i as u32 / art.width);
                sum += alpha;
                cx += alpha * (art.x + px as f32 + 0.5);
                cy += alpha * (art.y + py as f32 + 0.5);
                if pixel[3] > 0 {
                    assert_eq!(pixel[..3], [200, 100, 50]);
                }
            }
            assert!((cx / sum - (x + side / 2.0)).abs() < 0.05, "x em {t}");
            assert!((cy / sum - (y + side / 2.0)).abs() < 0.05, "y em {t}");
        }
        // Pousada, em pixels inteiros: ocupa exatamente o lugar da capa.
        let art = place(&source, (224, 224), (54.0, 62.0), 96.0, 18.0);
        assert_eq!((art.x, art.y, art.width, art.height), (54.0, 62.0, 96, 96));
    }
}
