//! Mascote do Claude Code em pixel art: um slime laranja com um brotinho na
//! cabeça (desenho próprio). Pensando, olha para um balão com bolinhas que
//! acendem; usando ferramentas, cada família tem um adereço (notebook nos
//! comandos, lápis ao editar, lupa ao ler/buscar, globo na web,
//! ajudantes nos subagentes); esperando aprovação, acena com um "!";
//! compactando o contexto, varre com uma vassourinha levantando poeira; ao
//! terminar um turno, pula com estrelinhas; quando uma ferramenta falha, toma
//! um susto (olhos arregalados, tremendo, gota de suor); interrompido, cai
//! sentado (achatado, boca aberta, poeirinha); clicado, pula corado com um
//! coração subindo; parado, pisca de vez em quando; parado há muito tempo,
//! senta e boceja e, depois de horas, cochila sentado; dorme (olhos fechados,
//! "z" subindo) quando o limite do plano acaba. Com o limite quase no fim fica
//! cansado em qualquer pose: olheiras, pálpebras pesadas, suando e tudo mais
//! devagar. De noite usa touquinha. Quando a sessão encerra (`/exit`), acena
//! e afunda no chão numa nuvem de poeira; no `/clear`, uma vassoura passa
//! por cima dele, ele brilha de limpo e dá pulinhos.
//!
//! A animação é por quadros (`FRAME`), como pixel art de verdade: só redesenha
//! uns 7 quadros por segundo, e só enquanto o mascote está na tela.

use std::time::Duration;

use cosmic::iced::widget::canvas::{self, Frame, Geometry, Path};
use cosmic::iced::{Color, Point, Rectangle, Size, mouse};
use cosmic::{Renderer, Theme};

use crate::claude::Tool;

/// Duração de um quadro da animação.
pub const FRAME: Duration = Duration::from_millis(150);

/// Grade total, em pixels de arte: o corpo à esquerda, espaço à direita para
/// o balão, o notebook e os "z".
pub const COLS: i32 = 17;
pub const ROWS: i32 = 11;

/// Linhas 0–1: brotinho; 2–8: corpo. `o` corpo, `h` brilho. Os olhos são
/// desenhados à parte (mudam com a pose).
const SPROUT_UP: [&str; 2] = ["...gg.gg...", ".....g....."];
/// Dormindo, as folhas caem.
const SPROUT_DOWN: [&str; 2] = [".....g.....", "...gg.gg..."];
const BODY: [&str; 7] = [
    "...ooooo...",
    "..ohooooo..",
    ".ooooooooo.",
    ".ooooooooo.",
    "ooooooooooo",
    "ooooooooooo",
    ".ooooooooo.",
];
/// Sentado depois do tombo: uma linha mais baixo e mais largo.
const SQUASHED: [&str; 6] = [
    "..ohooooo..",
    ".ooooooooo.",
    "ooooooooooo",
    "ooooooooooo",
    "ooooooooooo",
    ".ooooooooo.",
];
/// Touquinha de dormir no lugar do brotinho, a ponta caída para a direita
/// com um pompom; a faixa `w` cobre o topo do corpo.
const NIGHTCAP: [&str; 3] = ["....bbbb...", "...bbbbbbbw", "..wwwwwww.."];
/// `/clear`, em quadros: a vassoura atravessa o slime, um brilho passa pelo
/// corpo e ele dá pulinhos de alegria.
const CLEAR_SWEEP: u32 = 8;
const CLEAR_SHINE: u32 = 10;
/// Altura de cada quadro dos pulinhos depois do brilho.
const CLEAR_HOPS: [i32; 5] = [-2, -2, 0, -1, 0];
/// Quadros acenando antes de afundar na despedida.
const LEAVE_WAVE: u32 = 4;
/// Coração 5×4 do carinho.
const HEART: [&str; 4] = ["hh.hh", "hhhhh", ".hhh.", "..h.."];
/// Linha (na grade) onde o sprite começa: sobra espaço em cima para pular.
const TOP: i32 = 2;
/// Colunas dos olhos (esquerdo, direito) e a linha de cima deles, no sprite.
const EYES: [i32; 2] = [3, 7];
const EYE_ROW: i32 = 5;
/// Balão de pensamento (canto de cima à direita); `d` são as bolinhas.
const CLOUD: [&str; 4] = [".wwwww.", "wwwwwww", "wdwdwdw", ".wwwww."];
const CLOUD_AT: (i32, i32) = (10, 0);
/// Bolinha que liga a cabeça ao balão.
const BUBBLE: (i32, i32) = (9, 4);
/// "z" de 4×4 dos sonhos.
const ZED: [&str; 4] = ["zzzz", "..z.", ".z..", "zzzz"];

/// Notebook de perfil no chão, à direita, aberto para o slime: só o traço
/// cinza da tampa inclinada para trás e da base (`m`), com o brilho na
/// quina (`h`). De frente para a câmera, ele parecia digitar num notebook
/// virado para a gente; com tela colorida, parecia outra coisa; de perfil na
/// altura da boca, um cigarro.
const LAPTOP: [&str; 6] = [
    "......h", "......m", ".....hm", ".....m.", ".....m.", ".mmmmm.",
];
const LAPTOP_AT: (i32, i32) = (10, 5);
/// Patinha (2 px) ligada ao corpo: batendo, fica sobre o teclado; entre uma
/// tecla e outra, levanta uma linha.
const PAW_X: i32 = 11;
const KEYS_ROW: i32 = LAPTOP_AT.1 + 4;
/// Digitação em rajadas: `TYPE_BURST` quadros batendo, o resto parado.
const TYPE_CYCLE: u32 = 8;
const TYPE_BURST: u32 = 6;
/// Globo da web em traço, como o ícone de "internet": contorno, equador e
/// meridianos. Fica parado (girar só os meridianos parecia o miolo
/// escorregando); quem se mexe é o slime, olhando para ele.
const GLOBE: [&str; 7] = [
    "..###..", ".#.#.#.", "#..#..#", "#######", "#..#..#", ".#.#.#.", "..###..",
];
const GLOBE_AT: (i32, i32) = (10, 0);
/// Lugares do globo onde um pontinho "achado" acende, um por vez.
const PINGS: [(i32, i32); 4] = [(2, 2), (4, 4), (5, 2), (1, 4)];
/// Ajudante (subagente): mini slime 3×3 com um olho.
const BUDDY: [&str; 3] = [".m.", "mem", "mmm"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    /// Vez do modelo: pensando ou escrevendo.
    Thinking,
    /// Usando uma ferramenta; cada família tem seu adereço.
    Working(Tool),
    /// Esperando você aprovar algo.
    Waiting,
    /// Compactando o contexto (`/compact`): varrendo.
    Sweeping,
    /// Acabou um turno.
    Celebrating,
    /// Uma ferramenta acabou de falhar.
    Oops,
    /// Você interrompeu o turno: cai sentado.
    Startled,
    /// Clicaram nele.
    Petted,
    /// A sessão encerrou: acena e afunda (o quadro conta do encerramento).
    Leaving,
    /// `/clear`: uma vassoura passa por cima, ele brilha de limpo e dá
    /// pulinhos (o quadro conta do encerramento).
    Cleared,
    Idle,
    /// Parado há um tempo: sentado, bocejando de vez em quando.
    Bored,
    /// Parado há horas: cochilando sentado (sem o "z", que é do limite).
    Napping,
    /// Limite do plano esgotado.
    Sleeping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ink {
    Body,
    Shine,
    Eye,
    Sprout,
    Yellow,
    Handle,
    Metal,
    Cloud,
    /// Bolinha do balão ainda apagada; texto no papel.
    Dot,
    /// Poeirinha e os "z".
    Mark,
    /// Exclamação e estrelinhas.
    Alert,
    /// Ajudante azul (o outro é verde, `Sprout`).
    Buddy,
    /// Gota de suor.
    Sweat,
    /// Olheiras.
    Bags,
    /// Coração e bochechas coradas.
    Heart,
    /// Touquinha de dormir.
    Cap,
}

/// Desenha `art` com o canto em (`x0`, `y0`); `.` é vazio.
fn stamp(out: &mut Vec<(i32, i32, Ink)>, art: &[&str], x0: i32, y0: i32, ink: fn(char) -> Ink) {
    for (y, row) in art.iter().enumerate() {
        for (x, c) in row.chars().enumerate() {
            if c != '.' {
                out.push((x0 + x as i32, y0 + y as i32, ink(c)));
            }
        }
    }
}

/// Pixels (coluna, linha, tinta) da `pose` no quadro `frame`; `tired` com o
/// limite do plano quase no fim; `night` de noite (touquinha); `squash` no
/// quadro em que a pose acabou de mudar (achata, como quem toma impulso).
fn pixels(pose: Pose, frame: u32, tired: bool, night: bool, squash: bool) -> Vec<(i32, i32, Ink)> {
    let mut out = Vec::with_capacity(128);
    // Cansado, tudo anda na metade da velocidade.
    // Menos as de duração fixa (despedida, limpeza, carinho), que a ilha
    // tira da tela no tempo delas.
    let slow = tired && !matches!(pose, Pose::Petted | Pose::Leaving | Pose::Cleared);
    let frame = if slow { frame / 2 } else { frame };
    let phase = |every: u32| (frame / every) % 2 == 1;
    // Quanto o corpo sobe neste quadro.
    let dy = match pose {
        Pose::Waiting if phase(4) => -1,
        // Pulos de alegria.
        Pose::Celebrating if phase(2) => -2,
        Pose::Petted if phase(2) => -1,
        // Na web: lê um tempo e dá um pulinho curioso olhando para o globo.
        Pose::Working(Tool::Web) if frame % 8 == 4 || frame % 8 == 5 => -1,
        // Depois de acenar, afunda duas linhas por quadro.
        Pose::Leaving if frame >= LEAVE_WAVE => 2 * (frame - LEAVE_WAVE + 1) as i32,
        Pose::Cleared if frame >= CLEAR_SHINE => CLEAR_HOPS
            .get((frame - CLEAR_SHINE) as usize)
            .copied()
            .unwrap_or(0),
        _ => 0,
    };
    // Tremendo de susto, em rajadas, de um lado para o outro.
    let dx = match pose {
        Pose::Oops if !phase(4) => [0, 1, 0, -1][(frame % 4) as usize],
        _ => 0,
    };
    let first = out.len();

    // Sentado no chão: corpo e brotinho uma linha abaixo (os olhos ficam).
    let sit = i32::from(squash || matches!(pose, Pose::Startled | Pose::Bored | Pose::Napping));
    // Bocejo: uns 2 s a cada 6.
    let yawn = pose == Pose::Bored && frame % 40 >= 26;
    // Cabeça: touquinha ou brotinho (murcho dormindo).
    match pose {
        _ if night => {}
        Pose::Sleeping | Pose::Napping => {
            stamp(&mut out, &SPROUT_DOWN, 0, TOP + sit + dy, |_| Ink::Sprout)
        }
        _ => stamp(&mut out, &SPROUT_UP, 0, TOP + sit + dy, |_| Ink::Sprout),
    }
    let body: &[&str] = if sit == 1 { &SQUASHED } else { &BODY };
    stamp(&mut out, body, 0, TOP + 2 + sit + dy, |c| match c {
        'h' => Ink::Shine,
        _ => Ink::Body,
    });
    if night {
        stamp(&mut out, &NIGHTCAP, 0, TOP + sit + dy, |c| match c {
            'w' => Ink::Cloud,
            _ => Ink::Cap,
        });
    }
    // Olhos: abertos têm 2 pixels de altura; fechados, 2 de largura na linha
    // de baixo (piscando ou dormindo); felizes, um "^".
    let blink = matches!(pose, Pose::Idle | Pose::Thinking) && frame % 27 == 26;
    let closed = blink || yawn || matches!(pose, Pose::Sleeping | Pose::Napping);
    // Olha para o adereço à direita.
    let look = match pose {
        Pose::Thinking | Pose::Working(_) | Pose::Sweeping => 1,
        _ => 0,
    };
    for (i, col) in EYES.into_iter().enumerate() {
        let x = col + look;
        // Na web, olha para cima, para o globo, no pulinho.
        let up = i32::from(pose == Pose::Working(Tool::Web) && frame % 8 >= 4);
        let y = TOP + EYE_ROW + dy - up;
        if matches!(pose, Pose::Petted | Pose::Leaving)
            || (pose == Pose::Cleared && frame >= CLEAR_SWEEP)
        {
            // Felizes (^) e corados por fora.
            let outer = if i == 0 { x - 1 } else { x + 1 };
            out.extend([
                (x - 1, y + 1, Ink::Eye),
                (x, y, Ink::Eye),
                (x + 1, y + 1, Ink::Eye),
                (outer, y + 2, Ink::Heart),
            ]);
        } else if pose == Pose::Oops {
            // Arregalados: 2×2.
            let inner = if i == 0 { x + 1 } else { x - 1 };
            out.extend([
                (x, y, Ink::Eye),
                (x, y + 1, Ink::Eye),
                (inner, y, Ink::Eye),
                (inner, y + 1, Ink::Eye),
            ]);
        } else if pose == Pose::Celebrating {
            out.extend([
                (x - 1, y + 1, Ink::Eye),
                (x, y, Ink::Eye),
                (x + 1, y + 1, Ink::Eye),
            ]);
        } else if closed || (tired && pose != Pose::Waiting) {
            // Fechados, ou pálpebras pesadas de cansaço.
            // Fechados crescem para fora, para continuar simétricos.
            if !closed {
                out.push((x, y + 1, Ink::Eye));
                continue;
            }
            let outer = if i == 0 { x - 1 } else { x + 1 };
            out.push((outer, y + 1, Ink::Eye));
            out.push((x, y + 1, Ink::Eye));
        } else {
            out.push((x, y, Ink::Eye));
            out.push((x, y + 1, Ink::Eye));
        }
    }

    for p in &mut out[first..] {
        p.0 += dx;
    }
    if tired && pose != Pose::Sleeping {
        // Olheiras embaixo dos olhos e uma gota de suor na testa.
        let y = TOP + EYE_ROW + 2 + dy;
        out.extend(EYES.map(|x| (x + dx, y, Ink::Bags)));
        if pose != Pose::Oops {
            out.extend([
                (1 + dx, TOP + 3 + dy, Ink::Sweat),
                (1 + dx, TOP + 4 + dy, Ink::Sweat),
            ]);
        }
    }

    match pose {
        // Bolinhas do balão acendendo uma por vez (e apagando juntas).
        Pose::Thinking => {
            let lit = ((frame / 2) % 4) as usize;
            let mut dots = 0;
            for (y, row) in CLOUD.iter().enumerate() {
                for (x, c) in row.chars().enumerate() {
                    let ink = match c {
                        'w' => Ink::Cloud,
                        'd' => {
                            dots += 1;
                            if dots <= lit { Ink::Eye } else { Ink::Dot }
                        }
                        _ => continue,
                    };
                    out.push((CLOUD_AT.0 + x as i32, CLOUD_AT.1 + y as i32, ink));
                }
            }
            out.push((BUBBLE.0, BUBBLE.1, Ink::Cloud));
        }
        // Programando: a patinha bate no teclado em rajadas.
        Pose::Working(Tool::Build) => {
            stamp(&mut out, &LAPTOP, LAPTOP_AT.0, LAPTOP_AT.1, |c| match c {
                'h' => Ink::Cloud,
                _ => Ink::Metal,
            });
            let pressing = frame % TYPE_CYCLE < TYPE_BURST && frame % 2 == 0;
            let y = if pressing { KEYS_ROW } else { KEYS_ROW - 1 };
            out.extend([(PAW_X, y, Ink::Body), (PAW_X + 1, y, Ink::Body)]);
        }
        // Lápis escrevendo uma linha num papel.
        Pose::Working(Tool::Write) => {
            for x in 11..COLS {
                for y in 8..ROWS {
                    out.push((x, y, Ink::Cloud));
                }
            }
            let x = 12 + ((frame / 2) % 4) as i32;
            out.extend((12..x).map(|lx| (lx, 9, Ink::Dot)));
            out.extend([
                (x, 9, Ink::Eye),
                (x, 8, Ink::Yellow),
                (x + 1, 7, Ink::Yellow),
                (x + 1, 6, Ink::Shine),
            ]);
        }
        // Lupa passeando de um lado para o outro.
        Pose::Working(Tool::Search) => {
            let cx = 13 + [0, 1, 0, -1][((frame / 3) % 4) as usize];
            let cy = 4;
            out.extend([
                (cx, cy - 1, Ink::Metal),
                (cx - 1, cy, Ink::Metal),
                (cx + 1, cy, Ink::Metal),
                (cx, cy + 1, Ink::Metal),
                (cx, cy, Ink::Cloud),
                (cx - 1, cy + 1, Ink::Handle),
                (cx - 2, cy + 2, Ink::Handle),
            ]);
        }
        // Globo parado; um pontinho acende em um lugar diferente a cada
        // pulinho do slime, como quem achou alguma coisa.
        Pose::Working(Tool::Web) => {
            stamp(&mut out, &GLOBE, GLOBE_AT.0, GLOBE_AT.1, |_| Ink::Cloud);
            if frame % 8 >= 4 {
                let (x, y) = PINGS[(frame / 8) as usize % PINGS.len()];
                out.push((GLOBE_AT.0 + x, GLOBE_AT.1 + y, Ink::Alert));
            }
        }
        // Dois ajudantes pulando alternados.
        Pose::Working(Tool::Team) => {
            for (i, (x, ink)) in [(11, Ink::Buddy), (14, Ink::Sprout)]
                .into_iter()
                .enumerate()
            {
                let hop = -i32::from((frame / 2 + i as u32) % 2 == 1);
                for (y, row) in BUDDY.iter().enumerate() {
                    for (dx, c) in row.chars().enumerate() {
                        let pixel = match c {
                            'm' => ink,
                            'e' => Ink::Eye,
                            _ => continue,
                        };
                        out.push((x + dx as i32, 8 + y as i32 + hop, pixel));
                    }
                }
            }
        }
        // Braço levantado acenando e um "!" piscando.
        Pose::Waiting => {
            let hand = if phase(3) { (11, 5) } else { (12, 5) };
            out.extend([
                (10, 7 + dy, Ink::Body),
                (11, 6 + dy, Ink::Body),
                (hand.0, hand.1 + dy, Ink::Body),
            ]);
            if frame % 4 != 3 {
                out.extend([
                    (14, 0, Ink::Alert),
                    (14, 1, Ink::Alert),
                    (14, 2, Ink::Alert),
                ]);
                out.push((14, 4, Ink::Alert));
            }
        }
        // Estrelinhas piscando em volta.
        Pose::Celebrating => {
            let stars: [(i32, i32); 3] = if phase(2) {
                [(12, 1), (15, 4), (11, 7)]
            } else {
                [(14, 0), (12, 5), (16, 8)]
            };
            out.extend(stars.map(|(x, y)| (x, y, Ink::Alert)));
        }
        // Vassoura de pé atravessando da direita para a esquerda, poeira
        // atrás; depois um brilho em diagonal cruza o corpo; nos pulinhos,
        // estrelinhas como na comemoração.
        Pose::Cleared => {
            if frame < CLEAR_SWEEP {
                let x = 13 - 2 * frame as i32;
                out.extend((2..=7).map(|y| (x, y, Ink::Handle)));
                out.extend((x - 1..=x + 1).map(|bx| (bx, 8, Ink::Yellow)));
                out.extend((x - 2..=x + 2).map(|bx| (bx, 9, Ink::Yellow)));
                out.extend([(x + 3, 9, Ink::Dot), (x + 4, 8, Ink::Dot)]);
            } else if frame < CLEAR_SHINE {
                let x0 = if frame == CLEAR_SWEEP { 2 } else { 6 };
                out.extend((0..3).map(|i| (x0 + i, TOP + 6 - i, Ink::Cloud)));
                out.extend([
                    (12, 2, Ink::Cloud),
                    (11, 3, Ink::Alert),
                    (13, 3, Ink::Alert),
                ]);
            } else {
                let stars: [(i32, i32); 3] = if phase(1) {
                    [(12, 1), (15, 4), (11, 7)]
                } else {
                    [(14, 0), (12, 5), (16, 8)]
                };
                out.extend(stars.map(|(x, y)| (x, y, Ink::Alert)));
            }
        }
        // Acena e, afundando, levanta poeira no chão.
        Pose::Leaving => {
            if frame < LEAVE_WAVE {
                let hand = if phase(1) { (11, 5) } else { (12, 5) };
                out.extend([
                    (10, 7, Ink::Body),
                    (11, 6, Ink::Body),
                    (hand.0, hand.1, Ink::Body),
                ]);
            } else {
                let puff = i32::from(phase(1));
                out.extend([
                    (11 + puff, ROWS - 1, Ink::Cloud),
                    (13 - puff, ROWS - 2, Ink::Mark),
                    (14, ROWS - 1, Ink::Dot),
                ]);
            }
        }
        // Coração subindo devagar a partir do clique.
        Pose::Petted => {
            let y = 4 - (frame / 2).min(4) as i32;
            stamp(&mut out, &HEART, 11, y, |_| Ink::Heart);
        }
        // Vassoura indo e voltando rente ao chão, poeira do lado oposto.
        Pose::Sweeping => {
            let s = if phase(2) { 2 } else { 0 };
            out.extend([
                (11 + s, 5, Ink::Handle),
                (11 + s, 6, Ink::Handle),
                (12 + s, 7, Ink::Handle),
                (12 + s, 8, Ink::Handle),
            ]);
            out.extend((11 + s..=13 + s).map(|x| (x, 9, Ink::Yellow)));
            out.extend((10 + s..=14 + s).map(|x| (x, 10, Ink::Yellow)));
            let dust: [(i32, i32); 2] = if s == 0 {
                [(16, 9), (15, 7)]
            } else {
                [(10, 8), (11, 7)]
            };
            out.extend(dust.map(|(x, y)| (x, y, Ink::Dot)));
        }
        // Bocejo: boca bem aberta.
        Pose::Bored if yawn => {
            out.extend([
                (5, TOP + EYE_ROW + 2, Ink::Eye),
                (4, TOP + EYE_ROW + 2, Ink::Eye),
                (6, TOP + EYE_ROW + 2, Ink::Eye),
                (5, TOP + EYE_ROW + 3, Ink::Eye),
            ]);
        }
        Pose::Bored | Pose::Napping => {}
        // Boca aberta, "!" piscando e poeirinha do tombo.
        Pose::Startled => {
            out.push((5, TOP + EYE_ROW + 2, Ink::Eye));
            if frame % 4 != 3 {
                out.extend([
                    (14, 0, Ink::Alert),
                    (14, 1, Ink::Alert),
                    (14, 3, Ink::Alert),
                ]);
            }
            let puff = i32::from(phase(2));
            out.extend([
                (12 + puff, ROWS - 1, Ink::Cloud),
                (13 + puff, ROWS - 2, Ink::Mark),
            ]);
        }
        // Gota de suor escorrendo do lado da cabeça e um "!" curto.
        Pose::Oops => {
            let drop = ((frame / 2) % 4) as i32;
            out.extend([
                (11 + dx, 3 + drop, Ink::Sweat),
                (11 + dx, 4 + drop, Ink::Sweat),
                (12 + dx, 4 + drop, Ink::Sweat),
            ]);
            if !phase(4) {
                out.extend([
                    (14, 0, Ink::Alert),
                    (14, 1, Ink::Alert),
                    (14, 3, Ink::Alert),
                ]);
            }
        }
        // Um "z" subindo devagar (um passo a cada 3 quadros).
        Pose::Sleeping => {
            let y0 = 5 - ((frame / 3) % 5) as i32;
            stamp(&mut out, &ZED, 11, y0 - 3, |_| Ink::Mark);
        }
        Pose::Idle => {}
    }
    // O "z" sai por cima da grade antes de recomeçar.
    out.retain(|&(x, y, _)| (0..COLS).contains(&x) && (0..ROWS).contains(&y));
    out
}

/// Tamanho do mascote com pixels de arte de `scale` px.
/// Recuo à esquerda que centraliza o corpo: a grade sobra só à direita.
pub fn center_inset(scale: f32) -> f32 {
    (COLS - BODY[0].len() as i32) as f32 * scale
}

pub fn size(scale: f32) -> (f32, f32) {
    (COLS as f32 * scale, ROWS as f32 * scale)
}

#[derive(Debug, Clone, Copy)]
pub struct Mascot {
    pub pose: Pose,
    /// Tempo da animação, em segundos.
    pub t: f32,
    pub body: Color,
    pub alpha: f32,
    /// Limite do plano quase no fim.
    pub tired: bool,
    /// De noite: touquinha.
    pub night: bool,
    /// A pose acabou de mudar.
    pub squash: bool,
}

impl Mascot {
    fn color(&self, ink: Ink) -> Color {
        let rgb = match ink {
            Ink::Body => self.body,
            Ink::Shine => Color::from_rgb(1.0, 0.86, 0.76),
            Ink::Eye => Color::from_rgb(0.16, 0.1, 0.08),
            Ink::Sprout => Color::from_rgb(0.45, 0.78, 0.42),
            Ink::Yellow => Color::from_rgb(0.98, 0.76, 0.18),
            Ink::Handle => Color::from_rgb(0.58, 0.38, 0.22),
            Ink::Metal => Color::from_rgb(0.7, 0.73, 0.78),
            Ink::Cloud => Color::from_rgb(0.95, 0.95, 0.95),
            Ink::Dot => Color::from_rgb(0.72, 0.72, 0.74),
            Ink::Mark => Color::from_rgb(0.92, 0.92, 0.92),
            Ink::Alert => Color::from_rgb(1.0, 0.74, 0.22),
            Ink::Buddy => Color::from_rgb(0.45, 0.56, 0.96),
            Ink::Sweat => Color::from_rgb(0.55, 0.8, 1.0),
            Ink::Bags => Color::from_rgb(0.5, 0.22, 0.2),
            Ink::Heart => Color::from_rgb(1.0, 0.42, 0.55),
            Ink::Cap => Color::from_rgb(0.38, 0.48, 0.9),
        };
        // O tiny-skia entra em pânico com canal fora de 0..1 (ou NaN): o
        // alpha vem do fade da ilha, e a cor do corpo, de mistura de tons.
        let unit = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        Color {
            r: unit(rgb.r),
            g: unit(rgb.g),
            b: unit(rgb.b),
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
        let mut frame = Frame::new(renderer, bounds.size());
        // Pixel inteiro: pixel art borrada perde a graça.
        let scale = (bounds.width / COLS as f32).floor().max(1.0);
        let index = (self.t / FRAME.as_secs_f32()) as u32;
        for (x, y, ink) in pixels(self.pose, index, self.tired, self.night, self.squash) {
            let px = Path::rectangle(
                Point::new(x as f32 * scale, y as f32 * scale),
                Size::new(scale, scale),
            );
            frame.fill(&px, self.color(ink));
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
        Pose::Startled,
        Pose::Petted,
        Pose::Leaving,
        Pose::Cleared,
        Pose::Idle,
        Pose::Bored,
        Pose::Napping,
        Pose::Sleeping,
    ];

    #[test]
    fn every_frame_stays_inside_the_grid() {
        for pose in POSES {
            for frame in 0..200 {
                for (tired, night) in [(false, false), (true, false), (false, true), (true, true)] {
                    for (x, y, _) in pixels(pose, frame, tired, night, false) {
                        assert!((0..COLS).contains(&x) && (0..ROWS).contains(&y));
                    }
                }
            }
        }
    }

    #[test]
    fn resting_sprite_is_symmetric() {
        let px = pixels(Pose::Idle, 0, false, false, false);
        for &(x, y, ink) in &px {
            if ink == Ink::Shine {
                continue;
            }
            let mirror = 10 - x;
            assert!(
                px.iter().any(|&(mx, my, mi)| mx == mirror
                    && my == y
                    && (mi == ink || mi == Ink::Shine)),
                "sem espelho para ({x}, {y})"
            );
        }
    }

    #[test]
    fn sleeping_has_closed_eyes_and_a_z() {
        let px = pixels(Pose::Sleeping, 0, false, false, false);
        let eyes: Vec<_> = px.iter().filter(|p| p.2 == Ink::Eye).collect();
        assert_eq!(eyes.len(), 4);
        assert!(eyes.iter().all(|p| p.1 == TOP + EYE_ROW + 1));
        assert!(px.iter().any(|p| p.2 == Ink::Mark));
    }

    #[test]
    fn thinking_lights_the_dots_one_by_one() {
        let lit = |frame| {
            pixels(Pose::Thinking, frame, false, false, false)
                .iter()
                .filter(|p| p.2 == Ink::Eye && p.1 == CLOUD_AT.1 + 2)
                .count()
        };
        assert_eq!([lit(0), lit(2), lit(4), lit(6), lit(8)], [0, 1, 2, 3, 0]);
    }

    #[test]
    fn every_pose_has_its_own_look() {
        let frames: Vec<_> = POSES
            .iter()
            .map(|p| pixels(*p, 4, false, false, false))
            .collect();
        for (i, a) in frames.iter().enumerate() {
            for b in &frames[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn working_types_on_the_notebook() {
        let at = |frame| pixels(Pose::Working(Tool::Build), frame, false, false, false);
        // A patinha bate digitando e descansa entre as rajadas.
        let down = |frame| at(frame).contains(&(PAW_X, KEYS_ROW, Ink::Body));
        assert!(down(0) && !down(1) && down(2));
        assert!(!down(TYPE_BURST));
        // Tampa e base não mudam.
        let metal = |frame| {
            at(frame)
                .into_iter()
                .filter(|p| matches!(p.2, Ink::Metal | Ink::Cloud))
                .collect::<Vec<_>>()
        };
        assert_eq!(metal(0), metal(5));
    }

    #[test]
    fn web_looks_up_at_the_still_globe() {
        let at = |frame| pixels(Pose::Working(Tool::Web), frame, false, false, false);
        let globe = |frame: u32| -> Vec<_> {
            at(frame)
                .into_iter()
                .filter(|p| p.0 >= GLOBE_AT.0 && p.2 == Ink::Cloud)
                .collect()
        };
        // O globo não mexe; o pontinho acende e muda de lugar.
        assert_eq!(globe(0), globe(5));
        let ping = |frame| at(frame).into_iter().find(|p| p.2 == Ink::Alert);
        assert!(ping(0).is_none());
        assert!(ping(4).is_some() && ping(4) != ping(12));
        // No pulinho, o corpo sobe e os olhos olham para cima.
        let top_eye = |frame| {
            at(frame)
                .into_iter()
                .filter(|p| p.2 == Ink::Eye)
                .map(|p| p.1)
                .min()
        };
        assert!(top_eye(4) < top_eye(0));
    }

    #[test]
    fn tired_has_bags_and_heavy_eyes() {
        let px = pixels(Pose::Thinking, 0, true, false, false);
        assert_eq!(px.iter().filter(|p| p.2 == Ink::Bags).count(), 2);
        assert!(px.iter().any(|p| p.2 == Ink::Sweat));
        let eyes: Vec<_> = px.iter().filter(|p| p.2 == Ink::Eye && p.0 < 10).collect();
        assert_eq!(eyes.len(), 2);
        assert!(eyes.iter().all(|p| p.1 == TOP + EYE_ROW + 1));
        // Metade da velocidade: as bolinhas do balão acendem a cada 4 quadros.
        let lit = |frame| {
            pixels(Pose::Thinking, frame, true, false, false)
                .iter()
                .filter(|p| p.2 == Ink::Eye && p.1 == CLOUD_AT.1 + 2)
                .count()
        };
        assert_eq!([lit(0), lit(4), lit(8), lit(12)], [0, 1, 2, 3]);
    }

    #[test]
    fn oops_has_wide_eyes_and_sweat() {
        let px = pixels(Pose::Oops, 0, false, false, false);
        assert_eq!(px.iter().filter(|p| p.2 == Ink::Eye).count(), 8);
        assert!(px.iter().any(|p| p.2 == Ink::Sweat));
    }

    #[test]
    fn startled_sits_lower_with_an_open_mouth() {
        let top =
            |px: &[(i32, i32, Ink)]| px.iter().filter(|p| p.2 == Ink::Body).map(|p| p.1).min();
        let idle = pixels(Pose::Idle, 0, false, false, false);
        let sat = pixels(Pose::Startled, 0, false, false, false);
        assert!(top(&sat) > top(&idle));
        assert_eq!(sat.iter().filter(|p| p.2 == Ink::Eye).count(), 5);
    }

    #[test]
    fn petted_heart_rises() {
        let heart_top = |frame| {
            pixels(Pose::Petted, frame, false, false, false)
                .iter()
                .filter(|p| p.2 == Ink::Heart && p.0 > 10)
                .map(|p| p.1)
                .min()
        };
        assert!(heart_top(8) < heart_top(0));
    }

    #[test]
    fn bored_sits_and_yawns_now_and_then() {
        let mouth = |frame| {
            pixels(Pose::Bored, frame, false, false, false)
                .iter()
                .filter(|p| p.2 == Ink::Eye && p.1 >= TOP + EYE_ROW + 2)
                .count()
        };
        assert_eq!(mouth(0), 0);
        assert_eq!(mouth(30), 4);
        let top =
            |px: &[(i32, i32, Ink)]| px.iter().filter(|p| p.2 == Ink::Body).map(|p| p.1).min();
        assert!(
            top(&pixels(Pose::Bored, 0, false, false, false))
                > top(&pixels(Pose::Idle, 0, false, false, false))
        );
    }

    #[test]
    fn night_swaps_the_sprout_for_a_cap() {
        let px = pixels(Pose::Idle, 0, false, true, false);
        assert!(px.iter().any(|p| p.2 == Ink::Cap));
        assert!(px.iter().all(|p| p.2 != Ink::Sprout));
    }

    #[test]
    fn sweeping_moves_the_broom() {
        let bristles = |frame| {
            pixels(Pose::Sweeping, frame, false, false, false)
                .iter()
                .filter(|p| p.2 == Ink::Yellow)
                .map(|p| p.0)
                .min()
        };
        assert_ne!(bristles(0), bristles(2));
    }

    #[test]
    fn squash_flattens_without_leaving_the_grid() {
        let top =
            |px: &[(i32, i32, Ink)]| px.iter().filter(|p| p.2 == Ink::Body).map(|p| p.1).min();
        let bottom =
            |px: &[(i32, i32, Ink)]| px.iter().filter(|p| p.2 == Ink::Body).map(|p| p.1).max();
        for pose in POSES {
            let normal = pixels(pose, 0, false, false, false);
            let squashed = pixels(pose, 0, false, false, true);
            assert!(top(&squashed) >= top(&normal));
            // Sentado ou achatado, o corpo continua inteiro na grade.
            assert_eq!(bottom(&squashed), Some(ROWS - 1));
        }
    }

    #[test]
    fn leaving_waves_then_sinks_out_of_sight() {
        let body = |frame| {
            pixels(Pose::Leaving, frame, false, false, false)
                .iter()
                .filter(|p| p.2 == Ink::Body)
                .count()
        };
        assert!(body(0) > 0);
        assert!(body(LEAVE_WAVE + 2) < body(0));
        assert_eq!(body(LEAVE_WAVE + 6), 0);
    }

    #[test]
    fn clear_sweeps_the_broom_across() {
        let broom = |frame| {
            pixels(Pose::Cleared, frame, false, false, false)
                .iter()
                .filter(|p| p.2 == Ink::Handle)
                .map(|p| p.0)
                .min()
        };
        assert!(broom(6) < broom(0));
        assert_eq!(broom(CLEAR_SWEEP), None);
        // Brilho no corpo e, depois, um pulinho.
        let shine = pixels(Pose::Cleared, CLEAR_SWEEP, false, false, false);
        assert!(shine.iter().any(|p| p.2 == Ink::Cloud && p.0 < 10));
        let top = |frame| {
            pixels(Pose::Cleared, frame, false, false, false)
                .iter()
                .filter(|p| p.2 == Ink::Body)
                .map(|p| p.1)
                .min()
        };
        assert!(top(CLEAR_SHINE) < top(CLEAR_SWEEP));
    }

    #[test]
    fn timed_animations_keep_their_pace_when_tired() {
        for pose in [Pose::Leaving, Pose::Cleared, Pose::Petted] {
            for frame in [0, 3, 9, 12] {
                let strip = |px: Vec<(i32, i32, Ink)>| -> Vec<_> {
                    px.into_iter()
                        .filter(|p| !matches!(p.2, Ink::Bags | Ink::Sweat | Ink::Eye))
                        .collect()
                };
                assert_eq!(
                    strip(pixels(pose, frame, true, false, false)),
                    strip(pixels(pose, frame, false, false, false))
                );
            }
        }
    }
}
