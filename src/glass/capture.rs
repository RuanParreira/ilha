//! O que está atrás da ilha, pela API de Lupa do Windows: ela deixa excluir as
//! nossas janelas sem que elas sumam dos prints.
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::HRGN;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Magnification::{
    MAGIMAGEHEADER, MW_FILTERMODE_EXCLUDE, MagInitialize, MagSetImageScalingCallback,
    MagSetWindowFilterList, MagSetWindowSource, MagUninitialize, WC_MAGNIFIER,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, WS_CHILD,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_sys::core::{BOOL, w};

/// Imagem BGRX; `x`, `y` é onde ela começa, em pixels da janela do vidro.
#[derive(PartialEq)]
pub struct Image {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

/// Pedaço da janela, em pixels: x, y, largura e altura.
pub type Area = (usize, usize, usize, usize);

/// Tamanho da Lupa e o pedaço dela que interessa.
static WANTED: Mutex<((usize, usize), Area)> = Mutex::new(((0, 0), (0, 0, 0, 0)));
static FRAME: Mutex<Option<Image>> = Mutex::new(None);

unsafe extern "system" fn on_frame(
    _: HWND,
    src: *mut core::ffi::c_void,
    head: MAGIMAGEHEADER,
    _: *mut core::ffi::c_void,
    _: MAGIMAGEHEADER,
    _: RECT,
    _: RECT,
    _: HRGN,
) -> BOOL {
    let (w, h) = (head.width as usize, head.height as usize);
    let Ok(wanted) = WANTED.lock() else { return 0 };
    let (size, (x, y, cw, ch)) = *wanted;
    let fits = (w, h) == size && x + cw <= w && y + ch <= h;
    if !fits || head.offset != 0 || src.is_null() {
        return 1;
    }
    if head.stride as usize != w * 4 || head.cbSize < w * h * 4 {
        return 0;
    }
    // SAFETY: o Windows garante `cbSize` bytes a partir de `src`.
    let px = unsafe { std::slice::from_raw_parts(src.cast::<u32>(), w * h) };
    let rows = px.chunks_exact(w).skip(y).take(ch);
    let px = rows.flat_map(|row| &row[x..x + cw]).copied().collect();
    if let Ok(mut frame) = FRAME.lock() {
        *frame = Some(Image {
            x,
            y,
            w: cw,
            h: ch,
            px,
        });
    }
    1
}

/// Uma Lupa só, porque cada uma pesa uns 50 MB, e de tamanho fixo, porque
/// redimensioná-la derruba o programa.
pub struct Capture {
    host: HWND,
    lens: HWND,
    exclude: [HWND; 2],
    size: (usize, usize),
}

impl Capture {
    /// Usada só na thread que a criou.
    pub fn new(exclude: [HWND; 2], size: (usize, usize)) -> Option<Self> {
        // SAFETY: janelas criadas e usadas só nesta thread.
        unsafe {
            if MagInitialize() == 0 {
                return None;
            }
            let instance = GetModuleHandleW(std::ptr::null());
            // Nunca aparece.
            let host = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            let lens = CreateWindowExW(
                0,
                WC_MAGNIFIER,
                std::ptr::null(),
                WS_CHILD,
                0,
                0,
                size.0 as i32,
                size.1 as i32,
                host,
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            // Daqui em diante o `Drop` desfaz tudo, também se a Lupa não veio.
            let capture = Self {
                host,
                lens,
                exclude,
                size,
            };
            (!lens.is_null() && MagSetImageScalingCallback(lens, Some(on_frame)) != 0)
                .then_some(capture)
        }
    }

    /// Atende o Windows: sem isto, um aviso a todas as janelas espera por esta
    /// thread, e quem o mandou trava junto.
    pub fn answer(&self) {
        // SAFETY: mensagens das janelas desta thread.
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
        }
    }

    /// O pedaço `part` do que está atrás da janela, que começa em `at` na tela.
    pub fn grab(&mut self, at: (i32, i32), part: Area) -> Option<Image> {
        *WANTED.lock().ok()? = (self.size, part);
        *FRAME.lock().ok()? = None;
        // SAFETY: a Lupa vive enquanto a captura existir; o quadro chega antes
        // de `MagSetWindowSource` voltar.
        unsafe {
            // A cada quadro: registrada antes de a janela aparecer, a exclusão é
            // ignorada sem erro e o vidro captura a si mesmo.
            if MagSetWindowFilterList(
                self.lens,
                MW_FILTERMODE_EXCLUDE,
                self.exclude.len() as i32,
                self.exclude.as_mut_ptr(),
            ) == 0
            {
                return None;
            }
            MagSetWindowSource(
                self.lens,
                RECT {
                    left: at.0,
                    top: at.1,
                    right: at.0 + self.size.0 as i32,
                    bottom: at.1 + self.size.1 as i32,
                },
            );
        }
        FRAME.lock().ok()?.take()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // SAFETY: na thread que criou as janelas; a Lupa vai junto com `host`.
        unsafe {
            DestroyWindow(self.host);
            MagUninitialize();
        }
    }
}
