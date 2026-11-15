use std::mem::size_of;
use std::sync::atomic::{AtomicIsize, Ordering};

use cosmic::iced::window::raw_window_handle::{RawWindowHandle, WindowHandle};
use lyon_path::iterator::PathIterator;
use windows_sys::Win32::Foundation::{
    GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SetLastError, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
use windows_sys::Win32::Graphics::Gdi::{
    BLACK_BRUSH, CreatePolygonRgn, DeleteObject, GetMonitorInfoW, GetStockObject, HRGN,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, SetWindowRgn, WINDING,
};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EVENT_SYSTEM_FOREGROUND, GCLP_HBRBACKGROUND, GWL_EXSTYLE, GetForegroundWindow,
    GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, IsWindow, MB_ICONERROR, MB_OK, MessageBoxW,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetClassLongPtrW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, WINEVENT_OUTOFCONTEXT,
    WM_NCACTIVATE, WM_NCPAINT, WS_EX_NOACTIVATE,
};

use crate::app::SURFACE;
use crate::shape::IslandShape;

pub fn show_error(message: &str) {
    eprintln!("Ilha: {message}");
    let message: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    // SAFETY: strings UTF-16 terminadas em NUL, válidas durante a chamada.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            windows_sys::core::w!("Ilha"),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[derive(Debug, Clone)]
pub struct NativeWindow {
    // O runtime mantém a janela viva; isize permite transportar o handle no Task.
    hwnd: isize,
    previous: isize,
    last_region: Option<(u32, u32, u32)>,
}

impl NativeWindow {
    pub fn new(handle: WindowHandle<'_>) -> Result<Self, String> {
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return Err("handle da janela não é Win32".into());
        };
        let mut native = Self {
            hwnd: handle.hwnd.get(),
            previous: 0,
            last_region: None,
        };
        // SAFETY: brush do sistema, sem transferência de propriedade. Evita
        // apagar áreas recém-expostas com uma cor diferente da ilha.
        unsafe {
            SetLastError(0);
            if SetClassLongPtrW(
                native.hwnd as HWND,
                GCLP_HBRBACKGROUND,
                GetStockObject(BLACK_BRUSH) as isize,
            ) == 0
                && GetLastError() != 0
            {
                return Err(error("SetClassLongPtrW"));
            }
        }
        // SAFETY: mesma thread da janela; a função vive o programa todo.
        if unsafe { SetWindowSubclass(native.hwnd as HWND, Some(no_frame), 1, 0) } == 0 {
            return Err(error("SetWindowSubclass"));
        }
        ISLAND.store(native.hwnd, Ordering::Relaxed);
        // SAFETY: callback fora de contexto, entregue no loop desta thread.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                std::ptr::null_mut(),
                Some(raise_island),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_null() {
            return Err(error("SetWinEventHook"));
        }
        native.set_open(false)?;
        Ok(native)
    }

    pub fn set_open(&mut self, open: bool) -> Result<(), String> {
        let hwnd = self.hwnd as HWND;
        // SAFETY: handle obtido da janela viva do runtime, no seu event loop.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            // O clique em uma ilha inativa deve ativar a janela normalmente.
            // Somente ShowWindow usa NOACTIVATE, para não roubar foco no login.
            let next = style & !(WS_EX_NOACTIVATE as isize);
            SetLastError(0);
            if SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next) == 0 && GetLastError() != 0 {
                return Err(error("SetWindowLongPtrW"));
            }
            if open {
                self.remember_focus();
                // O Windows pode recusar ativação; a ilha continua funcional.
                SetForegroundWindow(hwnd);
            } else if GetForegroundWindow() == hwnd
                && self.previous != 0
                && IsWindow(self.previous as HWND) != 0
            {
                SetForegroundWindow(self.previous as HWND);
            }
        }
        Ok(())
    }

    pub fn remember_focus(&mut self) {
        // SAFETY: apenas consulta o foco, sem ativar janelas.
        let foreground = unsafe { GetForegroundWindow() } as isize;
        if foreground != 0 && foreground != self.hwnd {
            self.previous = foreground;
        }
    }

    pub fn position(&self) -> Result<(), String> {
        let hwnd = self.hwnd as HWND;
        // SAFETY: structs inicializadas, ponteiros válidos e janela do runtime.
        unsafe {
            let dpi = GetDpiForWindow(hwnd);
            if dpi == 0 {
                return Err(error("GetDpiForWindow"));
            }
            let scale = dpi as f32 / 96.0;
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            ) == 0
            {
                return Err(error("GetMonitorInfoW"));
            }
            let bounds = monitor.rcMonitor;
            let width = (SURFACE.width * scale).round() as i32;
            let height = (SURFACE.height * scale).round() as i32;
            let left = bounds.left + (bounds.right - bounds.left - width) / 2;
            let top = bounds.top;
            let mut current = RECT::default();
            if GetWindowRect(hwnd, &mut current) == 0 {
                return Err(error("GetWindowRect"));
            }
            if (
                current.left,
                current.top,
                current.right - current.left,
                current.bottom - current.top,
            ) != (left, top, width, height)
                && SetWindowPos(hwnd, HWND_TOPMOST, left, top, width, height, SWP_NOACTIVATE) == 0
            {
                return Err(error("SetWindowPos"));
            }
        }
        Ok(())
    }

    pub fn layout(&mut self, shape: IslandShape) -> Result<(), String> {
        let hwnd = self.hwnd as HWND;
        // SAFETY: janela viva; região transferida somente após sucesso.
        unsafe {
            let dpi = GetDpiForWindow(hwnd);
            if dpi == 0 {
                return Err(error("GetDpiForWindow"));
            }
            let key = (shape.width.to_bits(), shape.height.to_bits(), dpi);
            if self.last_region == Some(key) {
                return Ok(());
            }
            // Folga para a borda com antialias do canvas; o resto é transparente.
            let grown = IslandShape {
                width: shape.width + 4.0,
                height: shape.height + 2.0,
            };
            let region = region(grown, dpi as f32 / 96.0)?;
            // O renderer apresenta o quadro; não forçar um segundo repaint
            // nativo com erase entre a mudança do contorno e o desenho.
            if SetWindowRgn(hwnd, region, 0) == 0 {
                DeleteObject(region);
                return Err(error("SetWindowRgn"));
            }
            // SetWindowRgn transfere a propriedade da região ao Windows.
            self.last_region = Some(key);
        }
        Ok(())
    }

    /// Dorme até o próximo vblank do DWM, no máximo um período. Sem isso o
    /// runtime gera quadros sem limite (~1000/s, sem vsync) e o contorno muda
    /// várias vezes entre duas composições: a animação engasga e pisca.
    /// `DwmFlush` não serve: sem outra mudança na tela ele bloqueia o loop
    /// de eventos sem prazo, e os cliques param de chegar.
    pub fn wait_for_compositor(&self) {
        let mut info = DWM_TIMING_INFO {
            cbSize: size_of::<DWM_TIMING_INFO>() as u32,
            ..Default::default()
        };
        let (mut now, mut freq) = (0i64, 0i64);
        // SAFETY: ponteiros para variáveis locais; hwnd nulo = tempos globais.
        let ok = unsafe {
            DwmGetCompositionTimingInfo(std::ptr::null_mut(), &mut info) == 0
                && QueryPerformanceCounter(&mut now) != 0
                && QueryPerformanceFrequency(&mut freq) != 0
        };
        let period = info.qpcRefreshPeriod as i64;
        if !ok || period <= 0 || freq <= 0 {
            return;
        }
        let behind = (now - info.qpcVBlank as i64).rem_euclid(period);
        let wait = (period - behind) as f64 / freq as f64;
        std::thread::sleep(std::time::Duration::from_secs_f64(wait.min(0.05)));
    }

    pub fn show(&self) {
        // SAFETY: chamada uma vez, após preparar posição e região.
        unsafe {
            ShowWindow(self.hwnd as HWND, SW_SHOWNOACTIVATE);
        }
    }
}

/// O Windows ativa a ilha quando o app à frente é minimizado e pinta a
/// moldura nativa (azul-clara) sobre a área sem decoração. O renderer só
/// redesenha o que mudou, então a moldura ficava até o próximo clique.
static ISLAND: AtomicIsize = AtomicIsize::new(0);

/// A barra de tarefas também é topmost e sobe para o topo da faixa ao ser
/// usada; com ela no alto da tela (e transparente) a ilha continua visível,
/// mas os cliques vão para a barra. Volta a ilha ao topo a cada troca de
/// janela em primeiro plano.
unsafe extern "system" fn raise_island(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let island = ISLAND.load(Ordering::Relaxed);
    if island != 0 {
        // SAFETY: janela da ilha, viva enquanto o loop de eventos roda.
        unsafe {
            SetWindowPos(
                island as HWND,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

unsafe extern "system" fn no_frame(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // SAFETY: repassa a mensagem recebida para a mesma janela.
    unsafe {
        match msg {
            // lParam -1: atualiza o estado ativo sem repintar a moldura.
            WM_NCACTIVATE => DefSubclassProc(hwnd, msg, wparam, -1),
            WM_NCPAINT => 0,
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }
}

fn region(shape: IslandShape, scale: f32) -> Result<HRGN, String> {
    let path = shape.path(SURFACE.width);
    let points: Vec<POINT> = path
        .raw()
        .iter()
        .flattened(0.25 / scale)
        .filter_map(|event| match event {
            lyon_path::Event::Begin { at } | lyon_path::Event::Line { to: at, .. } => Some(POINT {
                x: (at.x * scale).round() as i32,
                y: (at.y * scale).round() as i32,
            }),
            _ => None,
        })
        .collect();
    // SAFETY: pontos válidos durante a chamada; o Windows copia o polígono.
    let region = unsafe { CreatePolygonRgn(points.as_ptr(), points.len() as i32, WINDING) };
    if region.is_null() {
        Err(error("CreatePolygonRgn"))
    } else {
        Ok(region)
    }
}

fn error(api: &str) -> String {
    format!("{api}: {}", std::io::Error::last_os_error())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::PtInRegion;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, IsWindowVisible, WS_POPUP,
    };

    #[test]
    fn updating_region_never_shows_a_hidden_window() {
        // Classe interna do Windows; janela permanece invisível durante o teste.
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                0,
                720,
                340,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null(), "{}", std::io::Error::last_os_error());
        struct HiddenWindow(HWND);
        impl Drop for HiddenWindow {
            fn drop(&mut self) {
                unsafe {
                    DestroyWindow(self.0);
                }
            }
        }
        let _window = HiddenWindow(hwnd);
        let mut native = NativeWindow {
            hwnd: hwnd as isize,
            previous: 0,
            last_region: None,
        };
        // Um fechamento anterior não pode exigir ativação externa antes do clique.
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, WS_EX_NOACTIVATE as isize);
        }
        for open in [false, true, false, true, false] {
            native.set_open(open).unwrap();
            assert_eq!(
                unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } & WS_EX_NOACTIVATE as isize,
                0
            );
        }
        for (width, height) in [(160.0, 32.0), (160.0, 32.0), (672.0, 176.0), (672.0, 176.0)] {
            native.layout(IslandShape { width, height }).unwrap();
            assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
        }
    }

    #[test]
    fn input_region_excludes_surface_and_rounded_corners_at_each_scale() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for (width, height) in [(160.0, 32.0), (672.0, 176.0)] {
                let region = region(IslandShape { width, height }, scale).unwrap();
                let inside = |x: f32, y: f32| unsafe {
                    PtInRegion(
                        region,
                        (x * scale).round() as i32,
                        (y * scale).round() as i32,
                    ) != 0
                };
                let left = (SURFACE.width - width) / 2.0;
                assert!(inside(SURFACE.width / 2.0, height / 2.0));
                assert!(!inside(0.0, 0.0));
                assert!(!inside(SURFACE.width / 2.0, height + 1.0));
                assert!(!inside(left + 1.0, height - 1.0));
                unsafe {
                    DeleteObject(region);
                }
            }
        }
    }
}
