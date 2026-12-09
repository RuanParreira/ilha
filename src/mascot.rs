//! Pets em pixel art aprovados na prévia: Claude com broto e Codex com visor.
//! Cada atividade anima seu adereço; apenas comemoração e carinho fazem pular.
//! A grade inclui margens para a touca, os saltos e os acessórios separados.

use crate::agents::{Provider, Tool};
use cosmic::iced::widget::canvas::{self, Frame, Geometry, Path};
use cosmic::iced::{Color, Point, Rectangle, Size, Vector, mouse};
use cosmic::{Renderer, Theme};
use std::collections::HashMap;
use std::time::Duration;

pub const FRAME: Duration = Duration::from_millis(150);
pub const COLS: i32 = 20;
pub const ROWS: i32 = 13;
const BODY: u32 = 0x1000000;
/// Olheiras do Claude cansado (escurecem junto com o tom da sessão).
const TIRED_BAGS: u32 = 0x975f51;

/// Cor principal do corpo de cada agente (o pet sem tom de sessão).
pub const fn body_color(provider: Provider) -> Color {
    match provider {
        Provider::Claude => Color::from_rgb8(0xd6, 0x85, 0x65),
        Provider::Codex => Color::from_rgb8(0x76, 0x8d, 0xf6),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    Thinking,
    Working(Tool),
    Waiting,
    Sweeping,
    Celebrating,
    Oops,
    Startled,
    Petted,
    Leaving,
    Cleared,
    Idle,
    Bored,
    Napping,
    Sleeping,
}

struct Palette {
    body: u32,
    shade: u32,
    shine: u32,
    leaf: u32,
    eye: u32,
    pink: u32,
    white: u32,
    mark: u32,
}
impl Palette {
    fn new(provider: Provider) -> Self {
        match provider {
            Provider::Claude => Self {
                body: BODY,
                shade: 0xb6624c,
                shine: 0xf2b495,
                leaf: 0x99b77d,
                eye: 0x352725,
                pink: 0xce6c60,
                white: 0xefe8db,
                mark: 0xffd47d,
            },
            Provider::Codex => Self {
                body: BODY,
                shade: 0x4d60bd,
                shine: 0xadbdff,
                leaf: 0xc6e8fa,
                eye: 0x14274c,
                pink: 0xe7a1c7,
                white: 0xc7d7ff,
                mark: 0xffd47d,
            },
        }
    }
}

struct Pixels {
    cells: Vec<(i32, i32, u32)>,
    startled: bool,
}
impl Pixels {
    fn p(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let y = if self.startled && y < 8 { y + 1 } else { y };
        for py in y + 2..y + 2 + h {
            for px in x + 1..x + 1 + w {
                debug_assert!(
                    (0..COLS).contains(&px) && (0..ROWS).contains(&py),
                    "pixel fora da grade: {px}, {py}"
                );
                self.cells.push((px, py, color));
            }
        }
    }
    fn stamp(&mut self, rows: &[&str], x: i32, y: i32, color: u32) {
        for (j, row) in rows.iter().enumerate() {
            for (i, ch) in row.chars().enumerate() {
                if ch != '.' {
                    self.p(x + i as i32, y + j as i32, 1, 1, color);
                }
            }
        }
    }
}

fn pixels(
    provider: Provider,
    pose: Pose,
    frame: u32,
    tired: bool,
    night: bool,
) -> Vec<(i32, i32, u32)> {
    if pose == Pose::Leaving && frame >= 14 {
        return Vec::new();
    }
    let mut out = Pixels {
        cells: Vec::with_capacity(240),
        startled: pose == Pose::Startled,
    };
    let f = if tired
        && !matches!(
            pose,
            Pose::Startled | Pose::Leaving | Pose::Cleared | Pose::Petted
        ) {
        frame / 2
    } else {
        frame
    } as i32;
    let c = Palette::new(provider);
    let claude = provider == Provider::Claude;
    let inset = i32::from(!claude);
    let (paper, edge, ink, glint) = if claude {
        (c.white, c.shade, c.eye, c.shine)
    } else {
        (0xe2e2d9, 0x87989d, 0x31434b, 0xf2eee2)
    };
    let alternate = (f / 3) % 2;
    let jump = match pose {
        Pose::Celebrating => [0, -1, -1, -1, 0, 0][(f % 6) as usize],
        Pose::Petted => -alternate,
        _ => 0,
    };
    let error = if pose == Pose::Oops {
        [0, 1, 0, 0][(f % 4) as usize]
    } else {
        0
    };
    let asleep = matches!(pose, Pose::Sleeping | Pose::Napping);
    let waiting = pose == Pose::Waiting;
    let yawn = pose == Pose::Bored && (25..35).contains(&(f % 40));
    let cozy = (pose == Pose::Idle && f % 28 >= 26) || yawn || (pose == Pose::Startled && f >= 4);
    if claude {
        let (x, y) = (error, jump);
        if !night {
            out.stamp(&["..oo.oo..", "....o...."], x + 1, y, c.leaf);
        }
        out.stamp(
            &[
                "..ooooooo..",
                ".ooooooooo.",
                "ooooooooooo",
                "ooooooooooo",
                "ooooooooooo",
                "ooooooooooo",
                ".ooooooooo.",
            ],
            x,
            2 + y,
            c.body,
        );
        out.stamp(
            &[
                ".........s.",
                "..........s",
                "..........s",
                "..........s",
                "..........s",
                ".sssssssss.",
            ],
            x,
            3 + y,
            c.shade,
        );
        out.p(x + 3, 2 + y, 4, 1, c.shine);
        out.p(x + 2, 3 + y, 1, 1, c.shine);
        if night {
            out.stamp(
                &["..cccc.....", ".ccccccc...", "cc.cccccc..", "c..ccccccc."],
                x - 1,
                -1 + y,
                0x536b99,
            );
            out.p(x + 2, -1 + y, 2, 1, 0x7891b9);
            out.p(x + 4, y, 2, 1, 0x7891b9);
            out.p(x - 1, 2 + y, 1, 1, c.white);
            out.p(x + 1, 3 + y, 9, 1, c.white);
        }
        if asleep || cozy {
            out.p(x + 3, 5 + y, 2, 1, c.eye);
            out.p(x + 7, 5 + y, 2, 1, c.eye);
        } else if matches!(pose, Pose::Celebrating | Pose::Petted)
            || (pose == Pose::Cleared && f >= 10)
        {
            out.stamp(&[".e...e.", "e.e.e.e"], x + 2, 4 + y, c.eye);
        } else if matches!(pose, Pose::Oops | Pose::Startled) {
            out.p(x + 3, 4 + y, 2, 2, c.eye);
            out.p(x + 7, 4 + y, 2, 2, c.eye);
        } else {
            let look = match pose {
                Pose::Thinking => (f / 4) % 2,
                Pose::Working(_) => 1,
                _ => 0,
            };
            out.p(x + 3 + look, 4 + y, 1, 2, c.eye);
            out.p(x + 7 + look, 4 + y, 1, 2, c.eye);
        }
        out.p(x + 2, 6 + y, 1, 1, c.pink);
        out.p(x + 8, 6 + y, 1, 1, c.pink);
        if waiting || (pose == Pose::Leaving && f < 6) {
            out.p(10, 3 - alternate, 1, 3, c.body);
            out.p(11, 2 - alternate, 1, 2, c.shine);
        }
        if pose == Pose::Sweeping {
            out.p(12 + alternate, 4, 1, 4, c.white);
            out.p(11 + alternate, 8, 3, 1, c.mark);
            out.p(10, 9, 1, 1, c.shade);
        }
    } else {
        let (x, y) = (error - 1, jump);
        out.stamp(
            &[
                "..bbbbbbb..",
                ".bbbbbbbbb.",
                "bbbbbbbbbbb",
                "bbbbbbbbbbb",
                "bbbbbbbbbbb",
                "bbbbbbbbbbb",
                ".bbbbbbbbb.",
            ],
            x + 1,
            1 + y,
            c.shade,
        );
        out.stamp(
            &[
                "..bbbbbbb..",
                ".bbbbbbbbb.",
                "bbbbbbbbbb.",
                "bbbbbbbbbb.",
                "bbbbbbbbbb.",
                "bbbbbbbbbb.",
                ".bbbbbbbb..",
            ],
            x + 1,
            1 + y,
            c.body,
        );
        out.p(x + 3, 1 + y, 4, 1, c.shine);
        out.p(x + 2, 2 + y, 1, 1, c.shine);
        out.p(x + 3, 2 + y, 7, 5, c.shade);
        out.p(x + 3, 2 + y, 7, 1, c.shine);
        out.p(x + 2, 3 + y, 1, 3, c.shine);
        out.p(x + 3, 3 + y, 7, 3, c.eye);
        out.p(x + 4, 6 + y, 5, 1, c.eye);
        if yawn {
            out.p(x + 4, 3 + y, 2, 1, c.leaf);
            out.p(x + 7, 3 + y, 2, 1, c.leaf);
            out.p(x + 5, 5 + y, 2, 2, c.leaf);
        } else if asleep || cozy {
            out.p(x + 4, 5 + y, 2, 1, c.leaf);
            out.p(x + 7, 5 + y, 2, 1, c.leaf);
        } else if pose == Pose::Oops {
            out.stamp(&["e.e.e.e", ".e...e.", "e.e.e.e"], x + 3, 3 + y, c.mark);
        } else if pose == Pose::Petted {
            if alternate == 1 {
                out.stamp(&["ee.ee", "eeeee", ".eee."], x + 4, 3 + y, c.pink);
                out.p(x + 6, 6 + y, 1, 1, c.pink);
            } else {
                out.stamp(&["e.e", "eee", ".e."], x + 5, 3 + y, c.pink);
            }
        } else if pose == Pose::Celebrating || (pose == Pose::Cleared && f >= 10) {
            out.stamp(&[".e.", "e.e"], x + 3, 4 + y, c.leaf);
            out.stamp(&[".e.", "e.e"], x + 7, 4 + y, c.leaf);
        } else if pose == Pose::Thinking {
            let glance = [0, 0, 1, 1, 0, 0][((f / 3) % 6) as usize];
            out.stamp(&["e.e.e.e", ".e...e."], x + 3 + glance, 4 + y, c.leaf);
        } else if waiting && alternate == 1 {
            out.p(x + 4, 5 + y, 1, 1, c.leaf);
            out.p(x + 8, 4 + y, 1, 2, c.leaf);
        } else {
            out.p(x + 4, 4 + y, 1, 2, c.leaf);
            out.p(x + 8, 4 + y, 1, 2, c.leaf);
        }
        out.p(x + 4, 8 + y, 5, 1, c.body);
        out.p(x + 3, 8 + y, 1, 1, c.body);
        out.p(x + 9, 8 + y, 1, 1, c.body);
        out.p(x + 4, 9 + y, 2, 1, c.shade);
        out.p(x + 7, 9 + y, 2, 1, c.shade);
        out.p(x + 5, 8 + y, 1, 1, c.white);
        out.p(x + 7, 8 + y, 1, 1, c.white);
        if night {
            // A máscara desce sobre os olhos somente ao dormir.
            let mask_y = if asleep { 3 } else { 0 } + y;
            out.p(x + 1, mask_y + 1, 10, 1, 0x615b91);
            out.stamp(&[".mm.mm.", "mmmmmmm", ".mm.mm."], x + 3, mask_y, 0xb8afe4);
            out.p(x + 4, mask_y + 1, 2, 1, 0x615b91);
            out.p(x + 7, mask_y + 1, 2, 1, 0x615b91);
        }
        if waiting {
            out.p(10, 7 - alternate, 1, 2, c.body);
            out.p(9, 8 - alternate, 1, 1, c.body);
        }
        if pose == Pose::Leaving && f < 6 {
            out.p(10, 8, 2, 1, c.body);
            out.p(11, 6 - alternate, 1, 2, c.body);
        }
        if pose == Pose::Sweeping {
            out.p(x + 3, 3 + y, 7, 3, c.eye);
            out.p(x + 4 + f % 4, 4 + y, 2, 1, c.leaf);
            out.p(x + 4, 5 + y, 5, 1, c.shade);
        }
    }
    match pose {
        Pose::Working(Tool::Build) => {
            out.p(12 + inset, 5, 5, 3, paper);
            out.p(13 + inset, 6, 3, 1, ink);
            out.p(
                13 + inset,
                6,
                1 + alternate,
                1,
                if claude { 0x99b77d } else { 0x9cbdad },
            );
            out.p(11 + inset, 8, 6, 1, if claude { 0xa5aba9 } else { edge });
            out.p(10, 7, 1, 1, c.body);
            out.p(11 + alternate, 7 - alternate, 1, 1, c.body);
        }
        Pose::Working(Tool::Write) => {
            let stroke = (f / 2) % 3;
            out.p(11 + inset, 6, 5, 4, paper);
            out.p(12 + inset, 7, 1 + stroke, 1, edge);
            out.p(12 + inset, 8, 2, 1, edge);
            out.p(12 + inset + stroke, 4 + alternate, 1, 2, c.mark);
            out.p(11 + inset + stroke, 6 + alternate, 1, 1, ink);
            out.p(10, 6 + alternate, 1, 1, c.body);
        }
        Pose::Working(Tool::Search) => {
            let top = 1 - (f / 3) % 2;
            out.p(
                12 + inset,
                top + 1,
                3,
                3,
                if claude { 0x354a45 } else { ink },
            );
            out.stamp(
                &[".www.", "w...w", "w...w", "w...w", ".www."],
                11 + inset,
                top,
                paper,
            );
            out.p(12 + inset, top + 1, 1, 1, glint);
            out.p(15 + inset, top + 5, 1, 1, paper);
            out.p(16 + inset, top + 6, 1, 1, edge);
            out.p(10, 6, 1, 1, c.body);
        }
        Pose::Thinking if claude => {
            // Balão de pensamento: rastro de bolinhas e reticências que
            // aparecem uma a uma.
            out.stamp(&[".wwwww.", "wwwwwww", ".wwwww."], 12, 0, c.white);
            out.p(11, 3, 1, 1, c.white);
            for dot in 0..(f / 3) % 4 {
                out.p(13 + dot * 2, 1, 1, 1, c.eye);
            }
        }
        Pose::Working(Tool::Web) => {
            out.stamp(
                &[".www.", "w.w.w", "wwwww", "w.w.w", ".www."],
                12,
                0,
                c.white,
            );
            let ping = [(13, 1), (15, 2), (14, 3), (12, 2)][((f / 2) % 4) as usize];
            out.p(
                ping.0,
                ping.1,
                1,
                1,
                if claude { 0x99b77d } else { 0x8ba8ef },
            );
            out.p(14, 2, 1, 1, if alternate == 1 { c.shade } else { c.white });
        }
        Pose::Working(Tool::Team) => {
            if claude {
                out.p(13, 4, 2, 1, c.leaf);
                out.stamp(&[".bbb.", "bbbbb", ".bbb."], 12, 5, c.body);
                out.p(13, 8, 1, 1, c.shade);
                out.p(15, 8, 1, 1, c.shade);
                out.p(13, 6, 1, 1, c.eye);
                out.p(15, 6, 1, 1, c.eye);
            } else {
                out.stamp(&[".bbb.", "bbbbb", ".bbb."], 13, 5, c.shine);
                out.p(14, 6, 3, 1, c.eye);
                out.p(14, 8, 3, 1, c.shine);
                out.p(14, 9, 1, 1, c.shade);
                out.p(16, 9, 1, 1, c.shade);
                out.p(14, 6, 1, 1, c.leaf);
                out.p(16, 6, 1, 1, c.leaf);
            }
            out.p(
                11 + inset,
                7,
                1,
                1,
                if alternate == 1 { c.mark } else { edge },
            );
            out.p(14, 3, 1, 1, if alternate == 1 { c.white } else { c.shade });
        }
        Pose::Celebrating => out.stamp(&[".m.", "mmm", ".m."], 13, 1, c.mark),
        Pose::Oops if claude => out.stamp(&["d.", "dd", ".d"], 10, 2 + alternate, 0x8ac1cf),
        Pose::Petted if claude => {
            out.stamp(&["m.m", "mmm", ".m."], 13, 0.max(3 - (f / 3) % 3), c.pink)
        }
        Pose::Sleeping => {
            let drift = (f / 4) % 3;
            out.stamp(
                &["mmm", "..m", ".m.", "mmm"],
                13,
                2 - drift,
                if drift == 2 { c.shade } else { c.white },
            );
        }
        Pose::Napping => {
            if (f / 5) % 2 == 1 {
                out.stamp(&[".bb.", "b..b", ".bb."], 12, 3, paper);
            } else {
                out.p(14, 4, 1, 1, paper);
            }
        }
        Pose::Startled => {
            out.p(13, 3, 1, 3, c.mark);
            out.p(15, 3, 1, 3, c.mark);
        }
        Pose::Cleared => {
            let progress = f.min(10);
            if progress < 10 {
                let sweep = progress + 1;
                out.p(sweep, 6, 1, 3, paper);
                out.p(sweep - 1, 9, 3, 1, c.mark);
            } else {
                out.stamp(&[".s.", "sss", ".s."], 13, 2, c.white);
            }
        }
        _ => {}
    }
    if waiting {
        out.p(14, 1 + alternate, 1, 3, c.mark);
        out.p(14, 5 + alternate, 1, 1, c.mark);
    }
    if yawn && claude {
        out.p(5, 7, 2, 2, c.eye);
    }
    if tired {
        if claude {
            out.p(3, 6, 2, 1, TIRED_BAGS);
            out.p(7, 6, 2, 1, TIRED_BAGS);
        } else {
            out.p(2, 4, 7, 1, c.eye);
            out.p(4, 8, 1, 1, c.mark);
            out.p(6, 8, 1, 1, c.mark);
        }
    }
    out.cells
}

/// Recuo que centraliza o corpo, reservando espaço à direita aos acessórios.
pub fn center_inset(scale: f32) -> f32 {
    7.0 * scale
}
pub fn size(scale: f32) -> (f32, f32) {
    (COLS as f32 * scale, ROWS as f32 * scale)
}

#[derive(Debug, Clone, Copy)]
pub struct Mascot {
    pub provider: Provider,
    pub pose: Pose,
    pub t: f32,
    pub body: Color,
    pub alpha: f32,
    pub tired: bool,
    pub night: bool,
}

fn unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}
impl Mascot {
    fn color(&self, rgb: u32, index: u32) -> Color {
        let rgb8 = |c: u32| Color::from_rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8);
        let palette = Palette::new(self.provider);
        // Com o tom de outra sessão, sombra e brilho acompanham o corpo
        // (senão um pet verde ficaria com a sombra laranja).
        let tinted = self.body != body_color(self.provider);
        let mix = |k: f32, to: f32| Color {
            r: self.body.r + (to - self.body.r) * k,
            g: self.body.g + (to - self.body.g) * k,
            b: self.body.b + (to - self.body.b) * k,
            a: 1.0,
        };
        let mut color = if rgb == BODY {
            self.body
        } else if tinted && rgb == palette.shade {
            mix(0.22, 0.0)
        } else if tinted && rgb == palette.shine {
            mix(0.45, 1.0)
        } else if tinted && rgb == TIRED_BAGS {
            mix(0.3, 0.0)
        } else {
            rgb8(rgb)
        };
        if self.pose == Pose::Leaving {
            let depart = ((index as f32 - 5.0) / 9.0).clamp(0.0, 1.0);
            // Mesmo desaparecimento sobre o fundo usado na prévia aprovada.
            color.r = ((unit(color.r) * 255.0 * (1.0 - depart) + 9.0 * depart).round()) / 255.0;
            color.g = ((unit(color.g) * 255.0 * (1.0 - depart) + 11.0 * depart).round()) / 255.0;
            color.b = ((unit(color.b) * 255.0 * (1.0 - depart) + 13.0 * depart).round()) / 255.0;
        }
        Color {
            r: unit(color.r),
            g: unit(color.g),
            b: unit(color.b),
            a: unit(self.alpha),
        }
    }
}
impl<Message> canvas::Program<Message, Theme, Renderer> for Mascot {
    type State = ();
    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry<Renderer>> {
        let scale = (bounds.width / COLS as f32).floor().max(1.0);
        self.geometry(renderer, bounds, scale, COLS)
    }
}

/// Colunas do corpo: à direita delas ficam o balão e os acessórios.
#[allow(dead_code)] // só a ilha Windows usa
pub const BODY_COLS: i32 = 12;

impl Mascot {
    /// Só o corpo, sem o balão de ação, na escala dada (inteira: fracionária
    /// borra o pixel art), num espaço menor que o desenho inteiro.
    #[allow(dead_code)] // só a ilha Windows usa
    pub fn body(
        &self,
        renderer: &Renderer,
        bounds: Rectangle,
        scale: f32,
    ) -> Vec<Geometry<Renderer>> {
        self.geometry(renderer, bounds, scale, BODY_COLS)
    }

    fn geometry(
        &self,
        renderer: &Renderer,
        bounds: Rectangle,
        scale: f32,
        max_cols: i32,
    ) -> Vec<Geometry<Renderer>> {
        let mut frame = Frame::new(renderer, bounds.size());
        // Centralizado, o pet pode cair em meio pixel: cada borda entre duas
        // cores vira duas meias coberturas sobre o fundo e escurece (uma
        // grade). Encaixa no pixel inteiro mais próximo.
        frame.translate(Vector::new(
            bounds.x.round() - bounds.x,
            bounds.y.round() - bounds.y,
        ));
        let index = (self.t / FRAME.as_secs_f32()) as u32;
        // Um caminho por cor: com o pet numa posição de meio pixel, um
        // retângulo por pixel deixava frestas (listras) entre as linhas.
        // Detalhes (bolinhas do balão, teclas) vêm depois e cobrem o fundo:
        // vale só o último pixel de cada célula, senão a ordem das cores
        // apagaria o detalhe.
        let mut last: HashMap<(i32, i32), u32> = HashMap::new();
        let mut order: Vec<(i32, i32)> = Vec::new();
        for (x, y, rgb) in pixels(self.provider, self.pose, index, self.tired, self.night) {
            if x >= max_cols {
                continue;
            }
            if last.insert((x, y), rgb).is_none() {
                order.push((x, y));
            }
        }
        let mut by_color: Vec<(u32, Vec<(i32, i32)>)> = Vec::new();
        for (x, y, rgb) in order.into_iter().map(|p| (p.0, p.1, last[&p])) {
            match by_color.iter_mut().find(|(c, _)| *c == rgb) {
                Some((_, cells)) => cells.push((x, y)),
                None => by_color.push((rgb, vec![(x, y)])),
            }
        }
        for (rgb, cells) in by_color {
            let path = Path::new(|b| {
                for (x, y) in cells {
                    b.rectangle(
                        Point::new(x as f32 * scale, y as f32 * scale),
                        Size::new(scale, scale),
                    );
                }
            });
            frame.fill(&path, self.color(rgb, index));
        }
        vec![frame.into_geometry()]
    }
}

/// Lado de cada bolinha e espaço entre elas (px); a onda sobe até `DOT`.
const DOT: f32 = 4.0;
const DOT_GAP: f32 = 4.0;

/// Tamanho das bolinhas de "vários trabalhando".
pub fn dots_size() -> (f32, f32) {
    (3.0 * DOT + 2.0 * DOT_GAP, 2.0 * DOT)
}

/// Três bolinhas em onda: vários agentes trabalhando ao mesmo tempo. Cada
/// uma na cor de um deles (âmbar se espera aprovação).
#[derive(Debug, Clone, Copy)]
pub struct Dots {
    pub colors: [Color; 3],
    pub t: f32,
    pub alpha: f32,
}

/// Altura da bolinha `i` no quadro `frame` (0 = no chão): sobe e desce em
/// pixels inteiros, uma atrás da outra.
fn dot_lift(frame: u32, i: u32) -> f32 {
    const WAVE: [f32; 8] = [0.0, 2.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0];
    WAVE[((frame + 8 - i * 2) % 8) as usize]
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
        let index = (self.t / FRAME.as_secs_f32()) as u32;
        for (i, color) in self.colors.into_iter().enumerate() {
            let x = i as f32 * (DOT + DOT_GAP);
            let y = DOT - dot_lift(index, i as u32);
            frame.fill_rectangle(
                Point::new(x, y),
                Size::new(DOT, DOT),
                Color {
                    a: unit(self.alpha),
                    ..color
                },
            );
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const POSES: [Pose; 18] = [
        Pose::Thinking,
        Pose::Working(Tool::Build),
        Pose::Working(Tool::Write),
        Pose::Working(Tool::Search),
        Pose::Working(Tool::Web),
        Pose::Working(Tool::Team),
        Pose::Waiting,
        Pose::Sweeping,
        Pose::Celebrating,
        Pose::Oops,
        Pose::Petted,
        Pose::Sleeping,
        Pose::Idle,
        Pose::Bored,
        Pose::Napping,
        Pose::Startled,
        Pose::Leaving,
        Pose::Cleared,
    ];
    // FNV-1a dos pixels finais de 40 quadros (ou até o fim da ação), extraídos
    // da prévia aprovada em 09/11/2026: provedor, pose e combinações cansado/noite.
    // Claude atualizado em 10/11/2026: slime arredondado com base achatada, sem alterar a escala.
    const APPROVED: [u32; 144] = [
        0x1473d5f8, 0xf929b8e1, 0x78de5514, 0x8c764e61, 0x4e355470, 0x71a06cad, 0x014fb9c8,
        0xe4e0fa55, 0xe149df8c, 0xd9230349, 0x9baed428, 0x1df2732d, 0x4f30df1d, 0x4c0cb495,
        0x82e053c9, 0x88de9b5d, 0xd8dc2005, 0x11e07561, 0xb5089d01, 0x4f2da395, 0x2b90a103,
        0xc0c1abdd, 0x22838d4b, 0x14c212cd, 0xc5dba1ec, 0xfac654ed, 0x79628934, 0x603de939,
        0x97733995, 0xfb76efc5, 0x892c6be5, 0x90f0a395, 0x06e6fef5, 0xb545be05, 0x9e5e4b21,
        0x3d0a2035, 0x1cef90dc, 0xcf537ce5, 0x79c49594, 0xdeee14ad, 0x2caab7ed, 0xa97d2d73,
        0x6e52526d, 0x03352c83, 0xaa45b445, 0x0f7a2ac5, 0xdaab3355, 0x713160e5, 0xe699df75,
        0x52e211c5, 0x9308c055, 0xcdffc1a5, 0x901f9875, 0x52e211c5, 0x35a68ded, 0xcdffc1a5,
        0x298407b5, 0x05f872fd, 0x14a37e65, 0x431517ad, 0x8985d586, 0xde900214, 0xefbb0995,
        0x41fba837, 0x9a6acb1c, 0x563aa828, 0x5b49b138, 0x24a2436c, 0x8a6bceab, 0xa2df73d3,
        0x7c714cac, 0x94b6ed3c, 0x39c7ed85, 0x44b4261d, 0xb0f31e25, 0xfd6fe33d, 0x4784db00,
        0x34ecf289, 0xf51aa408, 0xa7ab50fd, 0xfb8a717b, 0x16f40059, 0x0fdd6bf7, 0x63f880a9,
        0xdb915979, 0xb1349815, 0x91ecbcad, 0x9f006cf5, 0x0807c518, 0x2c9faf71, 0xf6a301a0,
        0xf1324ef1, 0x12820068, 0x78a16819, 0x30a3b110, 0xc61b47f1, 0xdd1b9f40, 0x1f17981d,
        0x6e5ebd40, 0xa6b366ad, 0x3918b1c5, 0xd962c5e5, 0x36ffb025, 0x88a8c785, 0x8324a4a5,
        0xb57981b5, 0xd3392705, 0xbe1b9ac5, 0x1de8bdd5, 0x4ed70409, 0x74f1ae75, 0xc6622939,
        0xc8e8fc83, 0xb7817e13, 0xefb665cb, 0x1ac080db, 0xd7846765, 0xbbae8335, 0xea88a2c5,
        0xd2476985, 0x8daf0635, 0x09714cb5, 0xf093a1b5, 0x16601cf5, 0x8a7f06c5, 0x09714cb5,
        0xcaf5e9d5, 0x16601cf5, 0xb5f8f485, 0x993bb84d, 0x56908ec5, 0x9ccbf8fd, 0x938dc09e,
        0x80513c9a, 0x5c5942dc, 0xf4a28340, 0xf48ab021, 0xfa3be251, 0xa7ea1f7b, 0x89442f03,
        0xadc34466, 0xe98ddd92, 0x2094a700, 0x4d550e3c,
    ];

    #[test]
    fn frames_match_the_approved_preview() {
        let mut reference = 0;
        for provider in [Provider::Claude, Provider::Codex] {
            for pose in POSES {
                for (tired, night) in [(false, false), (true, false), (false, true), (true, true)] {
                    let mascot = Mascot {
                        provider,
                        pose,
                        t: 0.0,
                        body: body_color(provider),
                        alpha: 1.0,
                        tired,
                        night,
                    };
                    let end = match pose {
                        Pose::Startled => 12,
                        Pose::Leaving => 14,
                        Pose::Cleared => 18,
                        _ => 39,
                    };
                    let mut hash = 2166136261u32;
                    for f in 0..=end {
                        let mut cells = [0u32; (COLS * ROWS) as usize];
                        for (x, y, ink) in pixels(provider, pose, f, tired, night) {
                            let color = mascot.color(ink, f);
                            cells[(y * COLS + x) as usize] = 0xff000000
                                | ((color.r * 255.0).round() as u32) << 16
                                | ((color.g * 255.0).round() as u32) << 8
                                | (color.b * 255.0).round() as u32;
                        }
                        for cell in cells {
                            for byte in cell.to_le_bytes() {
                                hash = (hash ^ u32::from(byte)).wrapping_mul(16777619);
                            }
                        }
                    }
                    assert_eq!(
                        hash, APPROVED[reference],
                        "{provider:?}, {pose:?}, tired={tired}, night={night}"
                    );
                    reference += 1;
                }
            }
        }
    }

    #[test]
    fn claude_keeps_a_continuous_base_without_feet() {
        for (tired, night) in [(false, false), (true, false), (false, true), (true, true)] {
            let cells = pixels(Provider::Claude, Pose::Idle, 0, tired, night);
            for x in 3..=9 {
                assert!(cells.iter().any(|&(px, py, _)| px == x && py == 10));
            }
            assert!(cells.iter().all(|&(_, y, _)| y < 11));
        }
    }

    #[test]
    fn claude_and_codex_have_the_same_daytime_silhouette_size() {
        for frame in 0..40 {
            for tired in [false, true] {
                let sizes = [Provider::Claude, Provider::Codex].map(|provider| {
                    let cells = pixels(provider, Pose::Idle, frame, tired, false);
                    let left = cells.iter().map(|p| p.0).min().unwrap();
                    let right = cells.iter().map(|p| p.0).max().unwrap();
                    let top = cells.iter().map(|p| p.1).min().unwrap();
                    let bottom = cells.iter().map(|p| p.1).max().unwrap();
                    (right - left + 1, bottom - top + 1)
                });
                assert_eq!(sizes[0], sizes[1], "frame={frame}, tired={tired}");
                assert_eq!(sizes[0], (11, 9));
            }
        }
    }

    #[test]
    fn dots_wave_one_after_another_inside_the_box() {
        let (_, h) = dots_size();
        for f in 0..16 {
            for i in 0..3 {
                let lift = dot_lift(f, i);
                assert!(lift >= 0.0 && lift + DOT <= h && lift.fract() == 0.0);
            }
        }
        // Cada bolinha chega ao topo num quadro diferente.
        let peaks: Vec<u32> = (0..3)
            .map(|i| (0..8).find(|&f| dot_lift(f, i) == DOT).unwrap())
            .collect();
        assert_eq!(peaks, vec![2, 4, 6]);
    }

    #[test]
    fn every_frame_fits_without_clipping() {
        for provider in [Provider::Claude, Provider::Codex] {
            for pose in POSES {
                for frame in 0..200 {
                    for (tired, night) in
                        [(false, false), (true, false), (false, true), (true, true)]
                    {
                        for (x, y, _) in pixels(provider, pose, frame, tired, night) {
                            assert!((0..COLS).contains(&x) && (0..ROWS).contains(&y));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn colors_remain_safe_during_fades() {
        let mascot = Mascot {
            provider: Provider::Codex,
            pose: Pose::Leaving,
            t: 0.0,
            body: Color {
                r: f32::NAN,
                g: 2.0,
                b: -1.0,
                a: 1.0,
            },
            alpha: f32::NAN,
            tired: false,
            night: false,
        };
        let c = mascot.color(BODY, 8);
        for channel in [c.r, c.g, c.b, c.a] {
            assert!(channel.is_finite() && (0.0..=1.0).contains(&channel));
        }
    }
}
