//! Vidro atrás da ilha flutuante: outra janela, logo abaixo da dela, desenhada
//! pela placa de vídeo. A ilha só deixa de pintar o fundo.
//!
//! Em prova: ligado só com a variável de ambiente `ILHA_VIDRO=1`.
mod capture;
mod gpu;

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GWLP_HINSTANCE, GetWindowLongPtrW, LWA_ALPHA, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes, SetWindowPos,
    ShowWindowAsync, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_sys::core::w;

use capture::{Area, Capture, Image};
use gpu::{Gpu, Look};

use crate::app::{BUBBLE_GAP, SURFACE};
use crate::shape::IslandShape;

/// Força do desfoque com a ilha fechada, em pixels lógicos; aberta, há mais
/// texto para ler e ela cresce até `1 + BLUR_OPEN` vezes.
const BLUR: f32 = 2.0;
const BLUR_OPEN: f32 = 0.6;
/// Alcance da ponte entre a pílula e a bolinha encostadas.
const FUSE: f32 = 24.0;
/// Força do contorno com a borda ligada nas configurações.
const BORDER: f32 = 0.45;
/// Fundo além do vidro, para o desfoque da beira.
const MARGIN: f32 = 16.0;
/// Intervalo entre capturas com a ilha parada: atrás do desfoque não se nota, e
/// cada uma custa também ao Windows.
const PACE: Duration = Duration::from_millis(11);
/// O mesmo, com o fundo parado há `STILL` capturas.
const PACE_STILL: Duration = Duration::from_millis(30);
const STILL: u32 = 20;
/// Até quando, depois do último movimento, a ilha conta como animando.
const MOVING: Duration = Duration::from_millis(60);
/// Capturas falhas seguidas até desistir do vidro.
const MISSES: u32 = 60;

#[derive(Default)]
struct State {
    /// Canto da janela na tela, em pixels.
    at: (i32, i32),
    /// `None` com a ilha escondida ou presa ao topo.
    look: Option<Look>,
    moved: Option<Instant>,
    back: Option<Arc<Image>>,
}

struct Glass {
    window: isize,
    state: Mutex<State>,
    changed: Condvar,
    /// Já há vidro na tela.
    ready: AtomicBool,
}

static GLASS: OnceLock<Glass> = OnceLock::new();

/// O vidro está na tela, e a ilha não deve pintar o próprio fundo.
pub fn active() -> bool {
    GLASS.get().is_some_and(|glass| glass.ready.load(Relaxed))
}

/// Cria a janela do vidro, na thread da ilha: em outra, o Windows juntaria as
/// filas de mensagens das duas. Quem a possui é `owner`, e ela possui a ilha: é o
/// que a mantém sempre logo abaixo.
pub fn start(owner: HWND, island: HWND, size: (i32, i32)) -> Option<HWND> {
    if std::env::var_os("ILHA_VIDRO").is_none_or(|on| on != "1") {
        return None;
    }
    // SAFETY: classe do sistema; a janela vive o programa todo.
    let window = unsafe {
        let window = CreateWindowExW(
            // Sem imagem própria (quem desenha é o DirectComposition) e
            // atravessada pelos cliques.
            WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE,
            w!("STATIC"),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            size.0,
            size.1,
            owner,
            std::ptr::null_mut(),
            GetWindowLongPtrW(island, GWLP_HINSTANCE) as _,
            std::ptr::null(),
        );
        if window.is_null() {
            return None;
        }
        SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA);
        window
    };
    let glass = Glass {
        window: window as isize,
        state: Mutex::default(),
        changed: Condvar::new(),
        ready: AtomicBool::new(false),
    };
    GLASS.set(glass).ok()?;
    let (island, size) = (island as isize, (size.0 as usize, size.1 as usize));
    std::thread::spawn(move || {
        let glass = GLASS.get().expect("criado acima");
        glass.capture(island, size);
        glass.fail("a captura parou");
    });
    std::thread::spawn(move || {
        let glass = GLASS.get().expect("criado acima");
        if let Err(err) = glass.draw((size.0 as u32, size.1 as u32)) {
            glass.fail(&err.to_string());
        }
    });
    Some(window)
}

/// Acompanha a janela da ilha.
// shortcut: placa e captura ficam no tamanho em que nasceram; refazer as duas
// quando a escala da tela mudar, antes de o vidro virar opção.
pub fn position(left: i32, top: i32) {
    let Some(glass) = GLASS.get() else { return };
    // SAFETY: janela viva, desta thread.
    unsafe {
        SetWindowPos(
            glass.window as HWND,
            std::ptr::null_mut(),
            left,
            top,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
        );
    }
    glass.lock().at = (left, top);
    glass.changed.notify_all();
}

/// A ilha num quadro, em pixels lógicos.
pub struct Body {
    pub shape: IslandShape,
    /// Bolinha ao lado (`x0`, lado).
    pub bubble: Option<(f32, f32)>,
    /// Ela está saindo da pílula ou voltando: as duas se juntam numa ponte.
    pub joining: bool,
    /// Distância até o alto da janela.
    pub top: f32,
    pub border: bool,
    pub opacity: f32,
}

pub fn layout(body: &Body, scale: f32) {
    let Some(glass) = GLASS.get() else { return };
    let look = (body.shape.floating && body.opacity > 0.0).then(|| look(body, scale));
    let mut state = glass.lock();
    if state.look == look {
        return;
    }
    state.look = look;
    state.moved = Some(Instant::now());
    drop(state);
    glass.changed.notify_all();
}

fn look(body: &Body, scale: f32) -> Look {
    let shape = body.shape;
    let y = body.top - shape.lift + shape.height / 2.0;
    let edge = (SURFACE.width + shape.width) / 2.0;
    // Já toda dentro da ilha, não muda o contorno.
    let bubble = body.bubble.filter(|(x0, side)| x0 + side > edge);
    let (x0, side) = bubble.unwrap_or_default();
    Look {
        bubble: [
            (x0 + side / 2.0) * scale,
            (body.top + crate::native::bubble_center(side, true)) * scale,
        ],
        bubble_radius: side / 2.0 * scale,
        fuse: if body.joining && bubble.is_some() {
            fuse(x0 - edge, side) * scale
        } else {
            0.0
        },
        border: if body.border { BORDER } else { 0.0 },
        center: [SURFACE.width / 2.0 * scale, y * scale],
        size: [shape.width * scale, shape.height * scale],
        radius: shape.corner() * scale,
        scale,
        sigma: BLUR * scale * (1.0 + BLUR_OPEN * shape.openness()),
        opacity: body.opacity,
        ..Default::default()
    }
}

/// Alcance da ponte com a bolinha a `gap` da borda (negativo, já dentro dela):
/// maior com as duas encostadas. Acaba com ela no lugar e, para a pílula não
/// inchar em volta, com ela toda dentro.
fn fuse(gap: f32, side: f32) -> f32 {
    let reach = if gap > 0.0 { BUBBLE_GAP } else { side };
    FUSE * (1.0 - gap.abs() / reach).max(0.0)
}

/// O fundo que o vidro usa: ele e uma folga, sem sair da janela.
fn area(look: &Look, size: (usize, usize)) -> Area {
    let cut = |v: f32, max: usize| (v.max(0.0) as usize).min(max);
    let margin = MARGIN * look.scale;
    let ([cx, cy], [w, h]) = (look.center, look.size);
    let (x, y) = (
        cut(cx - w / 2.0 - margin, size.0),
        cut(cy - h / 2.0 - margin, size.1),
    );
    let end = (cx + w / 2.0).max(look.bubble[0] + look.bubble_radius);
    let right = cut(end + margin, size.0);
    let end = (cy + h / 2.0).max(look.bubble[1] + look.bubble_radius);
    let bottom = cut(end + margin, size.1);
    (x, y, right - x, bottom - y)
}

impl Glass {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sem vidro, a ilha volta a pintar o próprio fundo.
    fn fail(&self, why: &str) {
        tracing::error!(why, "vidro desligado");
        self.ready.store(false, Relaxed);
        self.show(false);
    }

    fn show(&self, on: bool) {
        // SAFETY: janela viva; sem esperar a thread dela.
        unsafe {
            ShowWindowAsync(
                self.window as HWND,
                if on { SW_SHOWNOACTIVATE } else { SW_HIDE },
            )
        };
    }

    /// Em thread própria: cada captura espera a tela, e a animação não pode
    /// esperar junto. Volta se a captura falhar.
    fn capture(&self, island: isize, size: (usize, usize)) {
        let Some(mut capture) = Capture::new([self.window as HWND, island as HWND], size) else {
            return;
        };
        let (mut still, mut misses) = (0, 0);
        while misses < MISSES {
            let begin = Instant::now();
            let state = self.lock();
            let moving = state.moved.is_some_and(|at| at.elapsed() < MOVING);
            let Some(look) = state.look else {
                // Escondida: nada a capturar, mas a Lupa ainda recebe mensagens.
                drop(self.changed.wait_timeout(state, Duration::from_millis(250)));
                continue;
            };
            let at = state.at;
            drop(state);
            // Mexendo, a ilha pode já ter crescido quando a imagem chegar.
            let part = if moving {
                (0, 0, size.0, size.1)
            } else {
                area(&look, size)
            };
            match capture.grab(at, part) {
                Some(image) => {
                    misses = 0;
                    let mut state = self.lock();
                    if state.back.as_deref() == Some(&image) {
                        still += 1;
                    } else {
                        still = 0;
                        state.back = Some(Arc::new(image));
                        drop(state);
                        self.changed.notify_all();
                    }
                }
                None => misses += 1,
            }
            let pace = match () {
                () if moving && still <= STILL => Duration::ZERO,
                () if moving || still <= STILL => PACE,
                () => PACE_STILL,
            };
            let wait = pace.saturating_sub(begin.elapsed());
            std::thread::sleep(wait.max(Duration::from_millis(1)));
        }
    }

    fn draw(&self, size: (u32, u32)) -> windows::core::Result<()> {
        let mut gpu = Gpu::new(
            windows::Win32::Foundation::HWND(self.window as *mut _),
            size,
        )?;
        let mut seen: Option<(Look, Arc<Image>)> = None;
        let mut state = self.lock();
        loop {
            if let (Some(look), Some(back)) = (state.look, state.back.clone()) {
                let same = seen.as_ref().is_some_and(|(_, b)| Arc::ptr_eq(b, &back));
                if !same || seen.as_ref().is_some_and(|(l, _)| *l != look) {
                    drop(state);
                    if !same {
                        gpu.set_back(&back);
                    }
                    gpu.draw(&look)?;
                    if seen.is_none() {
                        self.show(true);
                        self.ready.store(true, Relaxed);
                    }
                    seen = Some((look, back));
                    state = self.lock();
                    continue;
                }
            } else if seen.take().is_some() {
                self.show(false);
                self.ready.store(false, Relaxed);
                // Ao voltar, o fundo é outro.
                state.back = None;
            }
            state = self.changed.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(width: f32, height: f32, bubble: Option<(f32, f32)>) -> Body {
        Body {
            shape: IslandShape {
                width,
                height,
                floating: true,
                lift: 0.0,
            },
            bubble,
            joining: true,
            top: 6.0,
            border: false,
            opacity: 1.0,
        }
    }

    #[test]
    fn the_captured_area_covers_the_glass_and_stays_inside_the_window() {
        let size = (SURFACE.width as usize, SURFACE.height as usize);
        for (width, height) in [(72.0, 10.0), (288.0, 32.0), (672.0, 330.0), (700.0, 374.0)] {
            let (x, y, w, h) = area(&look(&body(width, height, None), 1.0), size);
            assert!(x + w <= size.0 && y + h <= size.1);
            assert!(w as f32 >= width && h as f32 >= height.min(368.0));
        }
        let (x, _, w, _) = area(&look(&body(288.0, 32.0, Some((512.0, 32.0))), 1.0), size);
        assert!(x + w >= 544, "a bolinha fica dentro do fundo capturado");
    }

    #[test]
    fn the_bubble_joins_only_on_its_way() {
        // A borda da pílula de 288 fica em 504.
        let fuse = |x0| look(&body(288.0, 32.0, Some((x0, 32.0))), 1.0).fuse;
        assert_eq!(fuse(504.0), FUSE);
        assert_eq!(fuse(504.0 + BUBBLE_GAP), 0.0, "no lugar, solta");
        assert!(fuse(500.0) < FUSE && fuse(500.0) > 0.0);
        let inside = look(&body(288.0, 32.0, Some((400.0, 32.0))), 1.0);
        assert_eq!((inside.fuse, inside.bubble_radius), (0.0, 0.0));
        let still = Body {
            joining: false,
            ..body(288.0, 32.0, Some((508.0, 32.0)))
        };
        assert_eq!(look(&still, 1.0).fuse, 0.0);
    }
}
