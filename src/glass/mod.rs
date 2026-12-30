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

use crate::shape::IslandShape;

/// Força do desfoque com a ilha fechada, em pixels lógicos; aberta, há mais
/// texto para ler e ela cresce até `1 + BLUR_OPEN` vezes.
const BLUR: f32 = 2.0;
const BLUR_OPEN: f32 = 0.6;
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

/// O contorno deste quadro da ilha; `top` é a distância até o alto da janela.
pub fn layout(shape: IslandShape, top: f32, surface: f32, scale: f32, opacity: f32) {
    let Some(glass) = GLASS.get() else { return };
    let look = (shape.floating && opacity > 0.0).then(|| look(shape, top, surface, scale, opacity));
    let mut state = glass.lock();
    if state.look == look {
        return;
    }
    state.look = look;
    state.moved = Some(Instant::now());
    drop(state);
    glass.changed.notify_all();
}

fn look(shape: IslandShape, top: f32, surface: f32, scale: f32, opacity: f32) -> Look {
    let y = top - shape.lift + shape.height / 2.0;
    Look {
        center: [surface / 2.0 * scale, y * scale],
        size: [shape.width * scale, shape.height * scale],
        radius: shape.corner() * scale,
        scale,
        sigma: BLUR * scale * (1.0 + BLUR_OPEN * shape.openness()),
        opacity,
        ..Default::default()
    }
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
    let right = cut(cx + w / 2.0 + margin, size.0);
    let bottom = cut(cy + h / 2.0 + margin, size.1);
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

    #[test]
    fn the_captured_area_stays_inside_the_window() {
        let size = (720, 374);
        for (width, height) in [(72.0, 10.0), (288.0, 32.0), (672.0, 330.0), (700.0, 374.0)] {
            let shape = IslandShape {
                width,
                height,
                floating: true,
                lift: 0.0,
            };
            let (x, y, w, h) = area(&look(shape, 6.0, 720.0, 1.0, 1.0), size);
            assert!(x + w <= size.0 && y + h <= size.1);
            assert!(w as f32 >= width && h as f32 >= height.min(368.0));
        }
    }
}
