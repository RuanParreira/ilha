use std::cell::Cell;
use std::mem::size_of;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use cosmic::iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

use cosmic::iced::window::raw_window_handle::{RawWindowHandle, WindowHandle};
use lyon_path::iterator::PathIterator;
use windows_sys::Win32::Foundation::{
    GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, SetLastError, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DWM_TIMING_INFO, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_CLOAKED, DWMWA_COLOR_NONE,
    DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmGetCompositionTimingInfo,
    DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BLACK_BRUSH, CombineRgn, CreatePolygonRgn, DISPLAY_DEVICEW, DeleteObject, EnumDisplayDevicesW,
    EnumDisplayMonitors, GetMonitorInfoW, GetStockObject, HDC, HMONITOR, HRGN,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MONITORINFOEXW, MonitorFromWindow, RGN_OR, SetWindowRgn,
    WINDING,
};
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification,
};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Shell::{
    DefSubclassProc, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION,
    NIN_SELECT, NINF_KEY, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, SetWindowSubclass,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DestroyMenu, EDD_GET_DEVICE_INTERFACE_NAME,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_REORDER, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART,
    GCLP_HBRBACKGROUND, GWL_EXSTYLE, GWLP_HINSTANCE, GWLP_HWNDPARENT, GetClassNameW,
    GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, HWND_TOPMOST, ICON_BIG, ICON_SMALL, IMAGE_ICON, IsIconic, IsWindow,
    IsWindowVisible, LoadImageW, MB_ICONERROR, MB_OK, MF_STRING, MONITORINFOF_PRIMARY, MessageBoxW,
    OBJID_WINDOW, PBT_APMRESUMEAUTOMATIC, PostMessageW, RegisterWindowMessageW, SM_CXICON,
    SM_CXSMICON, SM_CYICON, SM_CYSMICON, SPI_SETWORKAREA, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageW, SetClassLongPtrW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CLOSE,
    WM_CONTEXTMENU, WM_DISPLAYCHANGE, WM_NCACTIVATE, WM_NCPAINT, WM_NULL, WM_POWERBROADCAST,
    WM_SETICON, WM_SETTINGCHANGE, WM_WTSSESSION_CHANGE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

use crate::app::SURFACE;
use crate::ds::PILL_HEIGHT;
use crate::shape::{FLOAT_TOP, FLOAT_TOP_MAX, IslandShape};

/// Contorno já aplicado, em pixels inteiros: ilha (largura, altura, subida,
/// flutuante), DPI, topo (centésimos), bolinha (x0, lado) e se há ponte.
type RegionKey = (i32, i32, i32, bool, u32, i32, Option<(i32, i32)>, bool);

#[cfg(test)]
thread_local! {
    /// Nos testes, no lugar da opção do Windows (cada teste tem sua thread).
    pub static TEST_ANIMATIONS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

#[cfg(test)]
pub fn animations_enabled() -> bool {
    TEST_ANIMATIONS.get()
}

#[cfg(not(test))]
pub fn animations_enabled() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut enabled = 1i32;
    // SAFETY: a consulta escreve um BOOL de 32 bits na variável local.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        );
    }
    enabled != 0
}

/// Som de timer concluído: o de lembrete do esquema de sons do Windows.
/// Assíncrono; sem o alias, toca o padrão.
pub fn alert() {
    // SAFETY: string estática terminada em NUL; sem módulo de recursos.
    unsafe {
        PlaySoundW(
            windows_sys::core::w!("Notification.Reminder"),
            std::ptr::null_mut(),
            SND_ALIAS | SND_ASYNC,
        );
    }
}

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
    last_region: Option<RegionKey>,
    /// Invisível: ainda não mostrada ou com altura zero (ver `layout`).
    hidden: bool,
}

impl NativeWindow {
    /// Arrasta os arquivos juntos, como uma seleção do Explorador. `true` se
    /// foram copiados ou movidos.
    pub fn drag_files(&self, paths: &[std::path::PathBuf]) -> Result<bool, String> {
        use windows::Win32::System::Ole::{
            DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE, OleInitialize, OleUninitialize,
        };
        use windows::Win32::UI::Shell::SHDoDragDrop;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        if paths.is_empty()
            || paths
                .iter()
                .any(|path| !path.is_absolute() || !(path.is_file() || path.is_dir()))
        {
            return Err(
                "Este item não está disponível. Verifique se ele foi movido ou removido.".into(),
            );
        }
        // SAFETY: consulta o estado físico antes de iniciar um arrasto solicitado pelo usuário.
        if unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) } >= 0 {
            return Ok(false);
        }
        // SAFETY: executado no thread da janela; cada inicialização OLE bem-sucedida é balanceada abaixo.
        unsafe { OleInitialize(None) }
            .map_err(|_| "Não foi possível iniciar o arrasto de arquivos.".to_owned())?;
        let result = (|| -> windows::core::Result<bool> {
            let data = file_data_object(paths)?;
            // SAFETY: o Shell mantém os objetos vivos durante o loop modal e fornece IDropSource.
            let effect = unsafe {
                SHDoDragDrop(
                    Some(windows::Win32::Foundation::HWND(self.hwnd as _)),
                    &data,
                    None,
                    // Como um arrasto do Explorador: no mesmo disco move, em
                    // outro copia; Shift força mover e Ctrl, copiar.
                    DROPEFFECT_COPY | DROPEFFECT_MOVE,
                )?
            };
            // Solto sobre a própria ilha (que aceita arquivos): nada saiu dela.
            if cursor_over_island(self.hwnd as HWND) {
                return Ok(false);
            }
            // No mover otimizado o próprio Explorador move e pode devolver
            // DROPEFFECT_NONE; os arquivos sumidos da origem confirmam.
            Ok(effect != DROPEFFECT_NONE || paths.iter().all(|path| !path.exists()))
        })();
        unsafe {
            OleUninitialize();
        }
        result.map_err(|err| {
            tracing::warn!(%err, "arrasto de arquivo recusado pelo Windows");
            "Não foi possível arrastar este item. Tente novamente.".into()
        })
    }

    pub fn new(handle: WindowHandle<'_>) -> Result<Self, String> {
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return Err("handle da janela não é Win32".into());
        };
        let mut native = Self {
            hwnd: handle.hwnd.get(),
            previous: 0,
            last_region: None,
            // Criada invisível; o primeiro `layout` mostra (ou não, em tela cheia).
            hidden: true,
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
        // A janela do winit tem WS_CAPTION (a moldura só é escondida): o DWM
        // anima o SW_SHOW da volta da tela cheia e desenha a borda clara do
        // Windows 11, que às vezes aparecia como contorno branco. Falha (Windows
        // 10 sem a borda) não impede a ilha.
        let (off, none): (i32, u32) = (1, DWMWA_COLOR_NONE);
        // SAFETY: ponteiros para valores locais com o tamanho informado.
        unsafe {
            DwmSetWindowAttribute(
                native.hwnd as HWND,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                (&off as *const i32).cast(),
                size_of::<i32>() as u32,
            );
            DwmSetWindowAttribute(
                native.hwnd as HWND,
                DWMWA_BORDER_COLOR as u32,
                (&none as *const u32).cast(),
                size_of::<u32>() as u32,
            );
        }
        // Janela de ferramenta: fica fora do Alt+Tab. A ilha é um acessório,
        // não um app. O winit põe WS_EX_APPWINDOW, que anularia isso.
        // SAFETY: handle vivo; só troca bits do estilo estendido.
        unsafe {
            let style = GetWindowLongPtrW(native.hwnd as HWND, GWL_EXSTYLE);
            SetWindowLongPtrW(
                native.hwnd as HWND,
                GWL_EXSTYLE,
                (style | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize),
            );
        }
        // O seletor do Chrome (WebRTC) lista janela de ferramenta, mas pula as
        // que têm dono: a ilha ganha uma dona invisível que nunca aparece.
        // SAFETY: classe do sistema; a dona vive o programa todo, nesta thread.
        unsafe {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let owner = CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetWindowLongPtrW(native.hwnd as HWND, GWLP_HINSTANCE) as _,
                std::ptr::null(),
            );
            if !owner.is_null() {
                let island = native.hwnd as HWND;
                let scale = GetDpiForWindow(island) as f32 / 96.0;
                let size = (
                    (SURFACE.width * scale).round() as i32,
                    (SURFACE.height * scale).round() as i32,
                );
                let below = crate::glass::start(owner, island, size).unwrap_or(owner);
                SetWindowLongPtrW(island, GWLP_HWNDPARENT, below as isize);
                // Mensagens para todas as janelas (HWND_BROADCAST) só chegam às
                // sem dono: o pedido de encerrar e o TaskbarCreated passam pela dona.
                SetWindowSubclass(owner, Some(owner_proc), 1, 0);
            }
        }
        // SAFETY: mesma thread da janela; a função vive o programa todo.
        if unsafe { SetWindowSubclass(native.hwnd as HWND, Some(no_frame), 1, 0) } == 0 {
            return Err(error("SetWindowSubclass"));
        }
        ISLAND.store(native.hwnd, Ordering::Relaxed);
        // SAFETY: string terminada em zero, válida durante a chamada.
        let created: Vec<u16> = "TaskbarCreated\0".encode_utf16().collect();
        TASKBAR_CREATED.store(
            unsafe { RegisterWindowMessageW(created.as_ptr()) },
            Ordering::Relaxed,
        );
        let quit: Vec<u16> = "IlhaEncerrar\0".encode_utf16().collect();
        // SAFETY: igual ao de cima.
        QUIT_MESSAGE.store(
            unsafe { RegisterWindowMessageW(quit.as_ptr()) },
            Ordering::Relaxed,
        );
        // Sem ícone (Explorer fora do ar), a ilha funciona; ele volta com o TaskbarCreated.
        tray_icon(native.hwnd as HWND, NIM_ADD);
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
        watch_foreground_process();
        // SAFETY: igual ao hook acima. Sem ele, a ilha só não volta da ponta
        // quando o app que atrapalha é minimizado pela barra.
        unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_MINIMIZESTART,
                EVENT_SYSTEM_MINIMIZEEND,
                std::ptr::null_mut(),
                Some(window_minimized),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        // SAFETY: igual ao hook acima. Apps UWP (Configurações) abertos do zero
        // viram primeiro plano ainda encobertos (cloaked), sem o aviso de troca:
        // a ilha só fica sabendo quando eles aparecem.
        unsafe {
            SetWinEventHook(
                EVENT_OBJECT_UNCLOAKED,
                EVENT_OBJECT_UNCLOAKED,
                std::ptr::null_mut(),
                Some(window_uncloaked),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        // SAFETY: igual ao hook acima.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_REORDER,
                std::ptr::null_mut(),
                Some(tray_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if hook.is_null() {
            return Err(error("SetWinEventHook"));
        }
        // Bloqueio da sessão: a tela de bloqueio (LockApp) é uma janela topmost
        // comum, e a ilha, também topmost, aparecia por cima dela. Se falhar, a
        // ilha só não se esconde ao bloquear.
        // SAFETY: janela viva; o registro some com ela.
        unsafe { WTSRegisterSessionNotification(native.hwnd as HWND, NOTIFY_FOR_THIS_SESSION) };
        check_fullscreen();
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
            // Nenhum por um instante (trocando de tela): fica onde está até o
            // próximo aviso do Windows.
            let Some(monitor) = wanted_monitor() else {
                return Ok(());
            };
            SPOT.set(monitor.spot(scale));
            let bounds = monitor.bounds;
            let width = (SURFACE.width * scale).round() as i32;
            let height = (SURFACE.height * scale).round() as i32;
            let left = bounds.left + (bounds.right - bounds.left - width) / 2;
            let top = bounds.top + rest().below;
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
            crate::glass::position((left, top), (width, height));
        }
        Ok(())
    }

    /// `hide`: escondida em tela cheia, some de vez, sem ficar uma janela
    /// topmost vazia sobre o app. Decidido pelo app, não pela altura: voltando,
    /// os primeiros quadros também têm altura < 1 e, escondida de novo, a
    /// janela não recebia mais quadros e travava invisível.
    /// `bubble`: bolinha ao lado da ilha fechada (`x0`, lado), também clicável.
    pub fn layout(
        &mut self,
        shape: IslandShape,
        bubble: Option<(f32, f32)>,
        neck: Option<cosmic::iced::widget::canvas::Path>,
        hide: bool,
    ) -> Result<(), String> {
        let hwnd = self.hwnd as HWND;
        // SAFETY: janela viva; região transferida somente após sucesso.
        unsafe {
            if hide != self.hidden {
                ShowWindow(hwnd, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE });
                self.hidden = hide;
                if !hide {
                    raise();
                }
            }
            if hide {
                return Ok(());
            }
            let dpi = GetDpiForWindow(hwnd);
            if dpi == 0 {
                return Err(error("GetDpiForWindow"));
            }
            // Em pixels inteiros: a folga cobre a fração, e refazer a região
            // custa uns 0,3 ms, demais para cada quadro.
            let shape = IslandShape {
                width: shape.width.round(),
                height: shape.height.round(),
                lift: shape.lift.round(),
                ..shape
            };
            let bubble = bubble.map(|(x0, side)| (x0.round(), side.round()));
            let key = (
                shape.width as i32,
                shape.height as i32,
                shape.lift as i32,
                shape.floating,
                dpi,
                (float_top() * 100.0) as i32,
                bubble.map(|(x0, side)| (x0 as i32, side as i32)),
                // A ponte só depende disso, já na chave.
                neck.is_some(),
            );
            if self.last_region == Some(key) {
                return Ok(());
            }
            // Folga para a borda com antialias do canvas; o resto é transparente.
            let grown = IslandShape {
                width: shape.width + 4.0,
                height: shape.height + 2.0,
                ..shape
            };
            let scale = dpi as f32 / 96.0;
            let top = if shape.floating { float_top() } else { 0.0 };
            let island = region(grown.path(SURFACE.width), scale, top)?;
            let circle = bubble.map(|(x0, side)| {
                let y = bubble_center(side, shape.floating);
                bubble_path(x0, side, y, crate::app::BUBBLE_MARGIN)
            });
            let strip = shape.floating.then(|| top_strip(grown, bubble, top));
            for path in circle.into_iter().chain(neck).chain(strip) {
                let extra = match region(path, scale, top) {
                    Ok(extra) => extra,
                    Err(err) => {
                        DeleteObject(island);
                        return Err(err);
                    }
                };
                let combined = CombineRgn(island, island, extra, RGN_OR) != 0;
                DeleteObject(extra);
                if !combined {
                    DeleteObject(island);
                    return Err(error("CombineRgn"));
                }
            }
            // O renderer apresenta o quadro; não forçar um segundo repaint
            // nativo com erase entre a mudança do contorno e o desenho.
            if SetWindowRgn(hwnd, island, 0) == 0 {
                DeleteObject(island);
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
}

/// Um monitor ligado.
#[derive(Clone)]
pub struct Monitor {
    /// Caminho do dispositivo: continua o mesmo ao religar o monitor.
    pub id: String,
    /// "Tela 2 · 1920×1080".
    pub name: String,
    primary: bool,
    bounds: RECT,
    /// Altura da barra de tarefas no alto da tela, em pixels; 0 sem ela.
    bar: i32,
}

/// Identificador do monitor escolhido; `None` segue o principal.
static MONITOR: Mutex<Option<String>> = Mutex::new(None);
static DISPLAYS: Mutex<Option<UnboundedSender<()>>> = Mutex::new(None);

pub fn set_monitor(id: Option<String>) {
    *MONITOR.lock().unwrap_or_else(|e| e.into_inner()) = id;
}

impl Monitor {
    fn spot(&self, scale: f32) -> Spot {
        Spot {
            bar: self.bar,
            hidden: if self.bar > 0 {
                0
            } else {
                hidden_taskbar(self.bounds)
            },
            crowded: self.bar > 0 && icons_centered(),
            scale,
        }
    }
}

/// O monitor da ilha agora; nenhum por um instante, trocando de tela.
fn wanted_monitor() -> Option<Monitor> {
    let wanted = MONITOR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    pick_monitor(&monitors(), wanted.as_deref()).cloned()
}

/// A barra de tarefas do alto da tela, em pixels, e a escala do monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spot {
    /// Altura da barra fixa; 0 sem ela.
    bar: i32,
    /// Altura da que se oculta: os apps passam por baixo dela.
    hidden: i32,
    /// Com os ícones no centro, onde a ilha ficaria.
    crowded: bool,
    scale: f32,
}

/// Lugar da ilha fechada, em pixels lógicos.
#[derive(Debug, Clone, Copy)]
struct Rest {
    /// Distância até o alto da janela da ilha.
    top: f32,
    height: f32,
    /// Dentro da barra de tarefas fixa.
    inside: bool,
    /// Quanto a janela da ilha desce, em pixels da tela, para ficar embaixo da
    /// barra: é como se a tela começasse ali.
    below: i32,
}

thread_local! {
    // Tudo aqui roda na thread da janela; por thread, os testes não se misturam.
    static FLOATING: Cell<bool> = const { Cell::new(false) };
    static SPOT: Cell<Spot> = const {
        Cell::new(Spot { bar: 0, hidden: 0, crowded: false, scale: 1.0 })
    };
}

pub fn set_floating(on: bool) {
    FLOATING.set(on);
}

pub fn floating() -> bool {
    FLOATING.get()
}

/// Folga mínima entre a flutuante e as beiras da barra de tarefas.
const BAR_MARGIN: f32 = 3.0;
/// Mais baixa que isto, a pílula não comporta a capa e o texto.
const PILL_MIN: f32 = 24.0;

fn rest() -> Rest {
    rest_for(SPOT.get(), FLOATING.get())
}

/// Com a barra de tarefas no alto, a flutuante fica centrada nela e a presa ao
/// topo não passa da base dela; na barra fina, mais baixas. Sem lugar na barra
/// (fina demais ou com os ícones no centro), a ilha fica embaixo dela.
/// Em pixels inteiros da tela: a 125%, 7,5 px borravam as bordas da ilha.
fn rest_for(spot: Spot, floating: bool) -> Rest {
    let px = |value: f32| (value * spot.scale).round() as i32;
    let slot = if floating {
        spot.bar.max(spot.hidden)
    } else {
        spot.bar
    };
    let room = if floating {
        slot - 2 * (BAR_MARGIN * spot.scale) as i32
    } else {
        slot
    };
    let fits = !spot.crowded && room >= px(PILL_MIN);
    let height = if fits {
        px(PILL_HEIGHT).min(room)
    } else {
        px(PILL_HEIGHT)
    };
    let top = match (floating, fits) {
        (false, _) => 0,
        (true, false) => px(FLOAT_TOP),
        (true, true) => ((slot - height) / 2).min(px(FLOAT_TOP_MAX)),
    };
    Rest {
        top: top as f32 / spot.scale,
        height: height as f32 / spot.scale,
        inside: fits && spot.bar > 0,
        below: if fits { 0 } else { spot.bar },
    }
}

/// "Efeitos de transparência" do Windows; ligados se ele não diz nada.
pub fn transparency() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows_sys::core::w;
    let mut on = 1u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: textos estáticos terminados em zero; variáveis locais com o tamanho.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut on as *mut u32).cast(),
            &mut size,
        )
    };
    read != 0 || on != 0
}

/// Os ícones da barra de tarefas ficam no centro: o padrão do Windows 11, que
/// só grava a escolha quando ela muda.
fn icons_centered() -> bool {
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows_sys::core::w;
    let mut align = 0u32;
    let mut size = size_of::<u32>() as u32;
    let mut build = [0u16; 16];
    let mut build_size = size_of_val(&build) as u32;
    // SAFETY: textos estáticos terminados em zero; variáveis locais com o tamanho.
    unsafe {
        if RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"),
            w!("TaskbarAl"),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut align as *mut u32).cast(),
            &mut size,
        ) == 0
        {
            return align == 1;
        }
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            build.as_mut_ptr().cast(),
            &mut build_size,
        );
    }
    let end = build.iter().position(|unit| *unit == 0).unwrap_or(0);
    String::from_utf16_lossy(&build[..end])
        .parse::<u32>()
        .is_ok_and(|build| build >= 22000)
}

/// Altura da barra de tarefas que se oculta no alto do monitor `m`; 0 sem ela.
fn hidden_taskbar(m: RECT) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowExW;
    use windows_sys::core::w;
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut tray = std::ptr::null_mut();
        loop {
            let mut rect = RECT::default();
            // SAFETY: só consultas; texto estático e retângulo local.
            unsafe {
                tray = FindWindowExW(std::ptr::null_mut(), tray, class, std::ptr::null());
                if tray.is_null() {
                    break;
                }
                GetWindowRect(tray, &mut rect);
            }
            if hides_at_top(rect, m) {
                return rect.bottom - rect.top;
            }
        }
    }
    0
}

/// A barra em `bar` se oculta no alto de `m`: à vista, começa nele; oculta, só
/// uma beira de poucos pixels aparece. A de baixo do monitor de cima não conta.
fn hides_at_top(bar: RECT, m: RECT) -> bool {
    let wide = (bar.left, bar.right) == (m.left, m.right);
    let peek = bar.bottom - m.top;
    wide && peek > 0 && (bar.top == m.top || (bar.top < m.top && peek <= 4))
}

/// Barra de tarefas de mentira no alto da tela, para os testes do app.
#[cfg(test)]
pub fn set_test_bar(bar: i32) {
    SPOT.set(Spot {
        bar,
        hidden: 0,
        crowded: false,
        scale: 1.0,
    });
}

/// Altura da ilha fechada (e da bolinha).
pub fn pill_height() -> f32 {
    rest().height
}

/// Distância da ilha flutuante até o alto da janela dela.
pub fn float_top() -> f32 {
    rest().top
}

/// A ilha fechada fica dentro da barra de tarefas do alto da tela.
pub fn in_taskbar() -> bool {
    rest().inside
}

/// A flutuante cabe na barra com a altura cheia (a barra padrão do Windows 11).
pub fn in_tall_taskbar() -> bool {
    FLOATING.get() && in_taskbar() && pill_height() == PILL_HEIGHT
}

/// Até onde a ilha fechada cobre janelas, em pixels lógicos a partir do topo da
/// tela. Dentro da barra, não cobre nenhuma.
fn island_depth() -> f32 {
    let rest = rest();
    if rest.inside {
        0.0
    } else {
        rest.below as f32 / SPOT.get().scale + rest.top + rest.height
    }
}

/// Escala do monitor da ilha.
pub fn scale() -> f32 {
    island_scale(ISLAND.load(Ordering::Relaxed) as HWND)
}

/// Monitor ligado, desligado ou com outra resolução, ou barra de tarefas mudada.
pub fn display_changes() -> UnboundedReceiver<()> {
    let (tx, rx) = unbounded();
    *DISPLAYS.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    rx
}

/// Pede à ilha que se posicione e se pinte de novo; de qualquer thread.
pub fn displays_changed() {
    if let Some(tx) = &*DISPLAYS.lock().unwrap_or_else(|e| e.into_inner()) {
        let _ = tx.unbounded_send(());
    }
}

/// O escolhido, se está ligado; senão, o principal.
fn pick_monitor<'a>(monitors: &'a [Monitor], wanted: Option<&str>) -> Option<&'a Monitor> {
    monitors
        .iter()
        .find(|monitor| Some(monitor.id.as_str()) == wanted)
        .or_else(|| monitors.iter().find(|monitor| monitor.primary))
        .or_else(|| monitors.first())
}

pub fn monitors() -> Vec<Monitor> {
    let mut found: Vec<Monitor> = Vec::new();
    // SAFETY: o callback só roda durante a chamada, com o vetor local vivo.
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(add_monitor),
            (&mut found as *mut Vec<Monitor>) as LPARAM,
        );
    }
    found
}

unsafe extern "system" fn add_monitor(
    handle: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    found: LPARAM,
) -> i32 {
    // SAFETY: `found` é o vetor de `monitors`; estruturas locais com o tamanho
    // informado (MONITORINFOEXW começa com um MONITORINFO).
    unsafe {
        let found = &mut *(found as *mut Vec<Monitor>);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(handle, (&mut info as *mut MONITORINFOEXW).cast()) == 0 {
            return 1;
        }
        let mut device: DISPLAY_DEVICEW = std::mem::zeroed();
        device.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        EnumDisplayDevicesW(
            info.szDevice.as_ptr(),
            0,
            &mut device,
            EDD_GET_DEVICE_INTERFACE_NAME,
        );
        let text = |units: &[u16]| {
            let end = units.iter().position(|unit| *unit == 0);
            String::from_utf16_lossy(&units[..end.unwrap_or(units.len())])
        };
        let display = text(&info.szDevice);
        let id = text(&device.DeviceID);
        let bounds = info.monitorInfo.rcMonitor;
        found.push(Monitor {
            name: format!(
                "Tela {} · {}×{}",
                display.trim_start_matches(r"\\.\DISPLAY"),
                bounds.right - bounds.left,
                bounds.bottom - bounds.top
            ),
            id: if id.is_empty() { display } else { id },
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            bounds,
            bar: info.monitorInfo.rcWork.top - bounds.top,
        });
    }
    1
}

/// Reavalia o que está sob a ilha (ela ou a janela de configurações mudou de
/// lugar: o gancho de posição não vale para o próprio processo).
pub fn refresh_cover() {
    check_fullscreen();
}

/// Ícone da ilha e barra de título escura, da cor do fundo.
pub fn dress_settings(handle: WindowHandle<'_>) {
    // Carregados uma vez: cada LoadImageW criaria outro ícone.
    static ICONS: std::sync::OnceLock<[isize; 2]> = std::sync::OnceLock::new();
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = handle.hwnd.get() as HWND;
    let color = u32::from_ne_bytes([
        crate::settings::BACKGROUND,
        crate::settings::BACKGROUND,
        crate::settings::BACKGROUND,
        0,
    ]);
    let dark = 1u32;
    // SAFETY: janela viva; ponteiros locais com o tamanho informado. No
    // Windows 10 sem esses atributos a barra só fica com a cor padrão.
    unsafe {
        for (attribute, value) in [
            (DWMWA_USE_IMMERSIVE_DARK_MODE, &dark),
            (DWMWA_CAPTION_COLOR, &color),
        ] {
            DwmSetWindowAttribute(
                hwnd,
                attribute as u32,
                (value as *const u32).cast(),
                size_of::<u32>() as u32,
            );
        }
        let instance = GetWindowLongPtrW(hwnd, GWLP_HINSTANCE);
        let icons = ICONS.get_or_init(|| {
            [(SM_CXSMICON, SM_CYSMICON), (SM_CXICON, SM_CYICON)].map(|(width, height)| {
                LoadImageW(
                    instance as _,
                    1 as _,
                    IMAGE_ICON,
                    GetSystemMetrics(width),
                    GetSystemMetrics(height),
                    0,
                ) as isize
            })
        });
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, icons[0]);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, icons[1]);
    }
}

fn file_data_object(
    paths: &[std::path::PathBuf],
) -> windows::core::Result<windows::Win32::System::Com::IDataObject> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        BHID_DataObject, ILCreateFromPathW, ILFree, SHCreateShellItemArrayFromIDLists,
    };
    let mut items: Vec<*mut ITEMIDLIST> = Vec::with_capacity(paths.len());
    let result = (|| {
        for path in paths {
            let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
            if !path.is_absolute() || wide.contains(&0) {
                return Err(windows::core::Error::from_hresult(
                    windows::Win32::Foundation::E_INVALIDARG,
                ));
            }
            let wide: Vec<u16> = wide.into_iter().chain(Some(0)).collect();
            // SAFETY: caminho UTF-16 terminado em NUL; o PIDL é liberado abaixo.
            let item = unsafe { ILCreateFromPathW(windows::core::PCWSTR(wide.as_ptr())) };
            if item.is_null() {
                return Err(windows::core::Error::from_hresult(
                    windows::Win32::Foundation::E_FAIL,
                ));
            }
            items.push(item);
        }
        let list: Vec<*const ITEMIDLIST> = items.iter().map(|item| item.cast_const()).collect();
        // SAFETY: PIDLs absolutos e vivos até o fim; o Shell copia o que precisa.
        unsafe { SHCreateShellItemArrayFromIDLists(&list)?.BindToHandler(None, &BHID_DataObject) }
    })();
    for item in items {
        // SAFETY: PIDL criado por ILCreateFromPathW acima.
        unsafe { ILFree(Some(item.cast_const())) };
    }
    result
}

fn class_name(window: HWND) -> String {
    let mut class = [0u16; 32];
    // SAFETY: buffer local com o tamanho informado.
    let len = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) }.max(0);
    String::from_utf16_lossy(&class[..len as usize])
}

/// Sobreposição topmost em primeiro plano (camada da Ferramenta de Captura,
/// por exemplo): a ilha fica embaixo dela e não a trata como tela cheia.
/// A barra de tarefas também é topmost, mas a ilha deve ficar acima dela.
fn foreground_is_overlay(island: HWND) -> bool {
    // SAFETY: só consultas.
    let (window, style) = unsafe {
        let window = GetForegroundWindow();
        (window, GetWindowLongPtrW(window, GWL_EXSTYLE))
    };
    !window.is_null()
        && window != island
        && style & WS_EX_TOPMOST as isize != 0
        && !is_taskbar(&class_name(window))
}

/// Barra de tarefas do monitor principal ou dos outros.
fn is_taskbar(class: &str) -> bool {
    matches!(class, "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// Alguma barra de tarefas está à frente da ilha na ordem das janelas.
fn taskbar_above(island: HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GW_HWNDPREV, GetWindow};
    let mut window = island;
    loop {
        // SAFETY: só consulta; handle inválido devolve nulo.
        window = unsafe { GetWindow(window, GW_HWNDPREV) };
        if window.is_null() {
            return false;
        }
        if is_taskbar(&class_name(window)) {
            return true;
        }
    }
}

/// Tela cheia = janela em primeiro plano cobrindo o monitor da ilha. Não usa
/// o aviso de appbar do shell (`ABN_FULLSCREENAPP`): ele também dispara por
/// sobreposições transparentes que cobrem a tela (gravadores, automação) e
/// chega antes de a janela nova virar primeiro plano.
fn foreground_cover(island: HWND) -> Cover {
    if foreground_is_overlay(island) {
        return Cover::Ignore;
    }
    // SAFETY: só consultas; structs e buffers locais.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() || window == island {
            return Cover::Ignore;
        }
        match class_name(window).as_str() {
            // Usando a barra de tarefas, o app maximizado continua embaixo.
            class if is_taskbar(class) => return Cover::Ignore,
            "Progman" | "WorkerW" => return Cover::None,
            _ => {}
        }
        window_cover(window, island)
    }
}

/// Como uma janela fica em relação à ilha (monitor e topo).
fn window_cover(window: HWND, island: HWND) -> Cover {
    // SAFETY: só consultas; structs locais.
    unsafe {
        let screen = MonitorFromWindow(island, MONITOR_DEFAULTTONEAREST);
        if MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) != screen {
            return Cover::None;
        }
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut rect = RECT::default();
        if GetMonitorInfoW(screen, &mut monitor) == 0 || GetWindowRect(window, &mut rect) == 0 {
            return Cover::None;
        }
        use windows_sys::Win32::UI::WindowsAndMessaging::{GWL_STYLE, IsZoomed, WS_CAPTION};
        let captioned =
            GetWindowLongPtrW(window, GWL_STYLE) & WS_CAPTION as isize == WS_CAPTION as isize;
        Cover::Window(
            window,
            rect,
            monitor.rcMonitor,
            IsZoomed(window) != 0 && captioned,
        )
    }
}

/// A janela em primeiro plano em relação à ilha.
enum Cover {
    /// A própria ilha, a barra de tarefas ou uma sobreposição: não decide.
    Ignore,
    /// Área de trabalho ou janela em outro monitor.
    None,
    /// Janela no monitor da ilha: ela, retângulo, monitor e se está maximizada.
    Window(HWND, RECT, RECT, bool),
}

/// Metade da faixa central do topo que a ilha fechada ocupa (pílula larga e
/// bolinha), em pixels lógicos.
const ISLAND_REACH: f32 = 200.0;

/// Topo da janela sob a ilha, maximizada ou não (encaixada com Win+←/→, nos
/// layouts do Snap ou só arrastada ao alto): sem recolher, a ilha cobria as
/// abas e os botões de fechar e maximizar. Com a barra de tarefas no alto, a
/// maximizada começa abaixo dela e não conta.
fn blocks_top(rect: RECT, m: RECT, scale: f32, depth: f32) -> bool {
    let center = (m.left + m.right) / 2;
    let reach = (ISLAND_REACH * scale) as i32;
    rect.top < m.top + (depth * scale) as i32
        && rect.left < center + reach
        && rect.right > center - reach
}

/// Escala do monitor da ilha (1,0 a 96 dpi).
fn island_scale(island: HWND) -> f32 {
    // SAFETY: só consulta; 0 (janela inválida) cai em 1,0.
    let dpi = unsafe { GetDpiForWindow(island) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

/// A janela cobre o monitor inteiro e não é só uma janela maximizada: com a
/// barra de tarefas oculta (ou num monitor sem ela), a maximizada passa da
/// tela pela borda invisível e a ilha sumia com qualquer app aberto.
fn covers_as_fullscreen(rect: RECT, m: RECT, maximized: bool) -> bool {
    !maximized
        && rect.left <= m.left
        && rect.top <= m.top
        && rect.right >= m.right
        && rect.bottom >= m.bottom
}

static ISLAND: AtomicIsize = AtomicIsize::new(0);
static LOCATION_HOOK: AtomicIsize = AtomicIsize::new(0);
static LOCATION_PROCESS: AtomicU32 = AtomicU32::new(0);

/// F11 e vídeo em tela cheia mudam o tamanho da janela da frente sem trocar
/// o primeiro plano. O gancho de posição vale só para o processo da frente,
/// refeito a cada troca: global, ele recebia cada movimento do cursor (~1% de
/// CPU com o mouse andando). Ainda chegam eventos de apps Chromium/Electron
/// à frente (~0,4%). O aviso de tela cheia do shell (`ABN_FULLSCREENAPP`)
/// custaria zero, mas não chegou em teste nem para janela marcada com
/// `MarkFullscreenWindow`.
/// Nome do executável da janela em primeiro plano, minúsculo e sem `.exe`
/// (ex.: `windowsterminal`, `code`, `claude`).
pub fn foreground_exe() -> Option<String> {
    let mut process = 0;
    // SAFETY: só consulta; ponteiro para variável local.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    if process == 0 {
        return None;
    }
    let path = String::from_utf16_lossy(&crate::audio::image_path(process)?);
    let stem = std::path::Path::new(&path).file_stem()?.to_str()?;
    Some(stem.to_lowercase())
}

fn watch_foreground_process() {
    let mut process = 0;
    // SAFETY: só consulta; ponteiro para variável local.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    if process == 0
        || process == std::process::id()
        || LOCATION_PROCESS.swap(process, Ordering::Relaxed) == process
    {
        return;
    }
    // SAFETY: callback fora de contexto, entregue no loop desta thread; o
    // gancho anterior, se houver, é deste mesmo código.
    unsafe {
        let hook = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            std::ptr::null_mut(),
            Some(foreground_moved),
            process,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        let old = LOCATION_HOOK.swap(hook as isize, Ordering::Relaxed);
        if old != 0 {
            UnhookWinEvent(old as HWINEVENTHOOK);
        }
    }
}

unsafe extern "system" fn foreground_moved(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    // SAFETY: só consulta o primeiro plano.
    if object == OBJID_WINDOW && hwnd == unsafe { GetForegroundWindow() } {
        check_fullscreen();
    }
}
static FULLSCREEN: Mutex<Option<UnboundedSender<bool>>> = Mutex::new(None);
static IS_FULLSCREEN: AtomicBool = AtomicBool::new(false);
static LOCKED: AtomicBool = AtomicBool::new(false);

/// Entrada (`true`) e saída de app em tela cheia no monitor da ilha.
pub fn fullscreen_events() -> UnboundedReceiver<bool> {
    let (tx, rx) = unbounded();
    if IS_FULLSCREEN.load(Ordering::Relaxed) {
        let _ = tx.unbounded_send(true);
    }
    *FULLSCREEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    rx
}

/// Avisa o app só quando o estado muda.
fn check_fullscreen() {
    let island = ISLAND.load(Ordering::Relaxed);
    if island == 0 {
        return;
    }
    let cover = foreground_cover(island as HWND);
    // Sessão bloqueada esconde como uma tela cheia.
    let full = LOCKED.load(Ordering::Relaxed)
        || matches!(cover, Cover::Window(_, rect, m, max) if covers_as_fullscreen(rect, m, max));
    if IS_FULLSCREEN.swap(full, Ordering::Relaxed) != full
        && let Some(tx) = &*FULLSCREEN.lock().unwrap_or_else(|e| e.into_inner())
    {
        let _ = tx.unbounded_send(full);
    }
    let blocked = match cover {
        Cover::Window(window, rect, m, _)
            if blocks_top(rect, m, island_scale(island as HWND), island_depth()) =>
        {
            BLOCKER.store(window as isize, Ordering::Relaxed);
            true
        }
        // Diálogo ou janela do próprio app que recolheu a ilha (Salvar como,
        // configurações): ela continua no topo, embaixo dele. As configurações
        // da ilha também não decidem: o app de trás segue sob ela.
        Cover::Window(window, ..) if owned_by_blocker(window) || own_window(window) => {
            blocker_holds(island as HWND)
        }
        // Outra janela à frente no monitor da ilha: quem decide é ela.
        Cover::Window(..) => {
            BLOCKER.store(0, Ordering::Relaxed);
            false
        }
        // Barra de tarefas, a própria ilha, área de trabalho ou outro monitor:
        // continua recolhida enquanto o app que atrapalhava ainda ocupa o topo
        // (minimizar pela barra, por exemplo, não troca o primeiro plano).
        Cover::Ignore | Cover::None => blocker_holds(island as HWND),
    };
    if IS_BLOCKED.swap(blocked, Ordering::Relaxed) != blocked
        && let Some(tx) = &*BLOCKED.lock().unwrap_or_else(|e| e.into_inner())
    {
        let _ = tx.unbounded_send(blocked);
    }
}

/// Janela com o topo sob a ilha que a fez recolher.
static BLOCKER: AtomicIsize = AtomicIsize::new(0);

/// A janela pertence à que recolheu a ilha (está na cadeia de donos dela).
/// `GetAncestor(GA_ROOTOWNER)` devolvia o próprio diálogo em teste.
fn owned_by_blocker(window: HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GW_OWNER, GetWindow};
    let blocker = BLOCKER.load(Ordering::Relaxed) as HWND;
    if blocker.is_null() {
        return false;
    }
    let mut owner = window;
    // Poucos níveis bastam (diálogo de um diálogo); evita laço infinito.
    for _ in 0..8 {
        // SAFETY: só consulta; handle inválido devolve nulo.
        owner = unsafe { GetWindow(owner, GW_OWNER) };
        if owner.is_null() {
            return false;
        }
        if owner == blocker {
            return true;
        }
    }
    false
}

fn own_window(window: HWND) -> bool {
    let mut process = 0;
    // SAFETY: só consulta; ponteiro para variável local.
    unsafe { GetWindowThreadProcessId(window, &mut process) };
    process == std::process::id()
}

/// A janela que fez a ilha recolher ainda está à vista e com o
/// topo sob a ilha.
fn blocker_holds(island: HWND) -> bool {
    let window = BLOCKER.load(Ordering::Relaxed) as HWND;
    if window.is_null() {
        return false;
    }
    let mut cloaked = 0u32;
    // SAFETY: só consultas; handle possivelmente morto é validado por `IsWindow`.
    let shown = unsafe {
        IsWindow(window) != 0
            && IsWindowVisible(window) != 0
            && IsIconic(window) == 0
            // Em outra área de trabalho virtual a janela fica "encoberta".
            && (DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                size_of::<u32>() as u32,
            ) != 0
                || cloaked == 0)
    };
    shown
        && matches!(window_cover(window, island), Cover::Window(_, rect, m, _) if blocks_top(rect, m, island_scale(island), island_depth()))
}

/// Minimizar ou restaurar uma janela fora de primeiro plano (pela barra de
/// tarefas) não chega pelos outros ganchos.
unsafe extern "system" fn window_minimized(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if object == OBJID_WINDOW {
        check_fullscreen();
    }
}

static BLOCKED: Mutex<Option<UnboundedSender<bool>>> = Mutex::new(None);
static IS_BLOCKED: AtomicBool = AtomicBool::new(false);

/// App maximizado passa a ocupar (`true`) ou deixa o topo sob a ilha.
pub fn blocked_events() -> UnboundedReceiver<bool> {
    let (tx, rx) = unbounded();
    if IS_BLOCKED.load(Ordering::Relaxed) {
        let _ = tx.unbounded_send(true);
    }
    *BLOCKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    rx
}

/// A barra de tarefas também é topmost e sobe para o topo da faixa ao ser
/// usada; com ela no alto da tela (e transparente) a ilha continua visível,
/// mas os cliques vão para a barra. Volta a ilha ao topo a cada troca de
/// janela em primeiro plano.
/// Uma janela encoberta apareceu: se é a do primeiro plano, vale como troca.
unsafe extern "system" fn window_uncloaked(
    hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    thread: u32,
    time: u32,
) {
    // SAFETY: só consulta o primeiro plano; repassa os mesmos argumentos.
    unsafe {
        if object == OBJID_WINDOW && hwnd == GetForegroundWindow() {
            raise_island(hook, event, hwnd, object, child, thread, time);
        }
    }
}

unsafe extern "system" fn raise_island(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    watch_foreground_process();
    // Alinhamento e ocultação da barra mudam sem aviso: confere ao trocar de janela.
    if wanted_monitor().is_some_and(|monitor| monitor.spot(scale()) != SPOT.get()) {
        displays_changed();
    }
    check_fullscreen();
    raise();
    watch_swallowed_click(hwnd);
}

/// Ao sair da tela cheia o Explorer reexibe a barra de tarefas no topo, já
/// depois da troca de primeiro plano: sobe a ilha de novo quando a barra
/// aparece ou muda de ordem. No Win+D quem avisa a mudança é a área de trabalho
/// (`#32769`), mãe das janelas, e não a barra.
unsafe extern "system" fn tray_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    // A barra reordena como OBJID_CLIENT; não filtrar por objeto.
    if hwnd.is_null() {
        return;
    }
    let class = class_name(hwnd);
    // Janela aberta sem permissão para tomar a frente: o Windows avisa a troca
    // de primeiro plano ao abrir, com ela ainda atrás, e não repete quando o
    // clique a traz à frente. Só esta reordenação chega nessa hora.
    if class == "#32769" {
        watch_foreground_process();
        check_fullscreen();
    }
    // Só se a barra passou à frente: subir a ilha também gera este aviso.
    if (class == "#32769" || is_taskbar(&class))
        && taskbar_above(ISLAND.load(Ordering::Relaxed) as HWND)
    {
        raise();
    }
}

static OUTSIDE_HOOK: AtomicIsize = AtomicIsize::new(0);
static OUTSIDE: Mutex<Option<UnboundedSender<()>>> = Mutex::new(None);

/// Cliques fora da ilha enquanto `watch_outside_clicks(true)`.
pub fn outside_clicks() -> UnboundedReceiver<()> {
    let (tx, rx) = unbounded();
    *OUTSIDE.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    rx
}

/// Depois de soltar um item numa pasta, o Windows não devolve o foco à ilha
/// e ela não saberia quando o usuário clica em outro lugar: um gancho de
/// mouse de baixo nível avisa os cliques fora dela, só enquanto preciso.
pub fn watch_outside_clicks(on: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL,
    };
    let hook = OUTSIDE_HOOK.load(Ordering::Relaxed);
    // SAFETY: gancho desta thread, que tem o loop de mensagens da ilha.
    unsafe {
        if on && hook == 0 {
            let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(outside_click), std::ptr::null_mut(), 0);
            OUTSIDE_HOOK.store(hook as isize, Ordering::Relaxed);
        } else if !on && hook != 0 {
            UnhookWindowsHookEx(hook as _);
            OUTSIDE_HOOK.store(0, Ordering::Relaxed);
        }
    }
}

unsafe extern "system" fn outside_click(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, MSLLHOOKSTRUCT, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN,
    };
    if code >= 0
        && matches!(
            wparam as u32,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
        )
    {
        let island = ISLAND.load(Ordering::Relaxed) as HWND;
        // SAFETY: em WH_MOUSE_LL, lParam aponta para um MSLLHOOKSTRUCT válido.
        let point = unsafe { (*(lparam as *const MSLLHOOKSTRUCT)).pt };
        if !island.is_null()
            && !over_island(island, point)
            && let Some(tx) = &*OUTSIDE.lock().unwrap_or_else(|e| e.into_inner())
        {
            let _ = tx.unbounded_send(());
        }
    }
    // SAFETY: repassa ao próximo gancho com os mesmos argumentos.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

static FLYOUT_HOOK: AtomicIsize = AtomicIsize::new(0);
/// Clique sobre a ilha visto pelo gancho (`x`, `y` na tela); `i64::MIN` = nenhum.
static SWALLOWED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(i64::MIN);

/// Com o Iniciar, a pesquisa ou outro painel do shell em primeiro plano, o
/// Windows consome o clique que o fecha, mesmo em cima da ilha: ela não
/// recebe nem o botão nem a ativação, e o clique se perdia. Enquanto um
/// painel desses está à frente, um gancho de mouse de baixo nível anota o
/// clique sobre a ilha; quando o painel fecha, a ilha repete o clique em si.
fn watch_swallowed_click(foreground: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL,
    };
    let flyout = !foreground.is_null() && class_name(foreground) == "Windows.UI.Core.CoreWindow";
    let hook = FLYOUT_HOOK.load(Ordering::Relaxed);
    // SAFETY: gancho desta thread, que tem o loop de mensagens da ilha.
    unsafe {
        if flyout && hook == 0 {
            let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(flyout_click), std::ptr::null_mut(), 0);
            FLYOUT_HOOK.store(hook as isize, Ordering::Relaxed);
        } else if !flyout && hook != 0 {
            UnhookWindowsHookEx(hook as _);
            FLYOUT_HOOK.store(0, Ordering::Relaxed);
        }
    }
    let at = SWALLOWED.swap(i64::MIN, Ordering::Relaxed);
    if flyout || at == i64::MIN {
        return;
    }
    let island = ISLAND.load(Ordering::Relaxed) as HWND;
    if island.is_null() || foreground == island {
        return;
    }
    let (island, point) = (
        island as isize,
        POINT {
            x: (at >> 32) as i32,
            y: at as i32,
        },
    );
    // O painel ainda está fechando quando o primeiro plano muda: antes disso
    // o Windows ainda não vê a ilha sob o cursor e o clique se perderia de novo.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(80));
        send_click(island as HWND, point);
    });
}

/// Repete o clique como entrada real: uma mensagem simulada abria a ilha, mas
/// o Windows recusava o foco a ela, e clicar fora não a fechava mais.
fn send_click(island: HWND, point: POINT) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
        SendInput,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, WindowFromPoint};
    let mut now = POINT { x: 0, y: 0 };
    // SAFETY: só consultas, com ponteiro local.
    let still_there = unsafe {
        GetCursorPos(&mut now) != 0
            && WindowFromPoint(now) == island
            && (now.x - point.x).abs() <= 4
            && (now.y - point.y).abs() <= 4
    };
    if !still_there {
        return;
    }
    let click = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [click(MOUSEEVENTF_LEFTDOWN), click(MOUSEEVENTF_LEFTUP)];
    // SAFETY: vetor local com o tamanho de cada item informado.
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
}

/// Cursor agora sobre a forma da ilha.
fn cursor_over_island(island: HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: só consulta, com ponteiro local.
    let found = unsafe { GetCursorPos(&mut point) != 0 };
    found && over_island(island, point)
}

/// Ponto da tela dentro da forma da ilha (a região da janela).
fn over_island(island: HWND, point: POINT) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, GetWindowRgn, PtInRegion};
    let mut rect = RECT::default();
    // SAFETY: região criada e apagada aqui; janela viva.
    unsafe {
        if GetWindowRect(island, &mut rect) == 0 {
            return false;
        }
        let region = CreateRectRgn(0, 0, 0, 0);
        let inside = GetWindowRgn(island, region) != 0
            && PtInRegion(region, point.x - rect.left, point.y - rect.top) != 0;
        DeleteObject(region);
        inside
    }
}

unsafe extern "system" fn flyout_click(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, MSLLHOOKSTRUCT, WM_LBUTTONDOWN,
    };
    if code >= 0 && wparam as u32 == WM_LBUTTONDOWN {
        let island = ISLAND.load(Ordering::Relaxed) as HWND;
        // SAFETY: em WH_MOUSE_LL, lParam aponta para um MSLLHOOKSTRUCT válido.
        let point = unsafe { (*(lparam as *const MSLLHOOKSTRUCT)).pt };
        if !island.is_null() && over_island(island, point) {
            let at = (i64::from(point.x) << 32) | i64::from(point.y as u32);
            SWALLOWED.store(at, Ordering::Relaxed);
        }
    }
    // SAFETY: repassa ao próximo gancho com os mesmos argumentos.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

fn raise() {
    let island = ISLAND.load(Ordering::Relaxed);
    if island != 0 && !foreground_is_overlay(island as HWND) {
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

/// Mensagem que a bandeja do sistema manda à ilha (clique no ícone).
const TRAY_MESSAGE: u32 = WM_APP + 1;
const MENU_QUIT: usize = 1;
const MENU_SETTINGS: usize = 2;
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
/// Pedido de encerrar vindo de fora (instalador, `windows.ps1`), antes do
/// `taskkill /F`: assim a ilha tira o ícone da bandeja em vez de deixá-lo lá.
static QUIT_MESSAGE: AtomicU32 = AtomicU32::new(0);
/// Enter ou espaço no ícone escolhido pelo teclado (falta no windows-sys).
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;
static TRAY_CLICKS: Mutex<Option<UnboundedSender<Tray>>> = Mutex::new(None);

/// O que o usuário pediu pelo ícone da bandeja ("Encerrar" vai por `QUIT`).
#[derive(Debug, Clone, Copy)]
pub enum Tray {
    /// Clique ou Enter no ícone.
    Click,
    Settings,
}

fn send_tray(event: Tray) {
    if let Some(tx) = &*TRAY_CLICKS.lock().unwrap_or_else(|e| e.into_inner()) {
        let _ = tx.unbounded_send(event);
    }
}

pub fn tray_events() -> UnboundedReceiver<Tray> {
    let (tx, rx) = unbounded();
    *TRAY_CLICKS.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    rx
}

/// Janela-dona invisível da ilha: recebe o que vai a todas as janelas
/// (HWND_BROADCAST chega só às sem dono): pedido de encerrar e TaskbarCreated.
unsafe extern "system" fn owner_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let island = ISLAND.load(Ordering::Relaxed) as HWND;
    if msg != 0 && msg == QUIT_MESSAGE.load(Ordering::Relaxed) {
        request_quit(island);
        return 0;
    }
    // Barra de tarefas trocou de lado, de altura ou passou a se ocultar.
    // Sem número, é um aviso com nome: entre eles, o da transparência.
    if msg == WM_SETTINGCHANGE && matches!(wparam as u32, SPI_SETWORKAREA | 0) {
        displays_changed();
    }
    // Explorer reiniciado: a bandeja nova não conhece o ícone.
    if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) {
        tray_icon(island, NIM_ADD);
        return 0;
    }
    // SAFETY: repassa a mensagem recebida para a mesma janela.
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// Encerra de verdade: o WM_CLOSE comum (Alt+F4) só fecha o painel.
fn request_quit(hwnd: HWND) {
    QUIT.store(true, Ordering::Relaxed);
    // SAFETY: só posta uma mensagem para a própria janela.
    unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
}
/// "Encerrar" escolhido no menu: o WM_CLOSE que segue é para encerrar de verdade.
static QUIT: AtomicBool = AtomicBool::new(false);

/// Põe (`NIM_ADD`) ou tira (`NIM_DELETE`) o ícone da ilha da bandeja do sistema.
fn tray_icon(hwnd: HWND, action: u32) {
    // SAFETY: estrutura zerada e preenchida aqui, válida durante as chamadas;
    // o ícone vem do recurso 1 do .exe (build.rs) e vive o programa todo.
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = 1;
        if action == NIM_ADD {
            let instance = GetWindowLongPtrW(hwnd, GWLP_HINSTANCE);
            data.hIcon = LoadImageW(
                instance as _,
                1 as _,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                0,
            ) as _;
            data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            data.uCallbackMessage = TRAY_MESSAGE;
            for (slot, unit) in data.szTip.iter_mut().zip("Ilha".encode_utf16()) {
                *slot = unit;
            }
            if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
                tracing::warn!("ícone da bandeja recusado");
                return;
            }
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &data);
        } else {
            Shell_NotifyIconW(NIM_DELETE, &data);
        }
    }
}

/// Tira o ícone ao encerrar; senão ele fica na bandeja até o mouse passar.
pub fn remove_tray_icon() {
    let island = ISLAND.load(Ordering::Relaxed) as HWND;
    if !island.is_null() {
        tray_icon(island, NIM_DELETE);
    }
}

/// O pedido de fechar a janela veio do "Encerrar" da bandeja (e não do Alt+F4).
pub fn quit_requested() -> bool {
    QUIT.load(Ordering::Relaxed)
}

fn tray_menu(hwnd: HWND, x: i32, y: i32) {
    // SAFETY: menu criado e destruído aqui; a ilha vira primeiro plano só
    // para o menu fechar ao clicar fora (exigência do Windows).
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let settings: Vec<u16> = "Configurações\0".encode_utf16().collect();
        AppendMenuW(menu, MF_STRING, MENU_SETTINGS, settings.as_ptr());
        let quit: Vec<u16> = "Encerrar a ilha\0".encode_utf16().collect();
        AppendMenuW(menu, MF_STRING, MENU_QUIT, quit.as_ptr());
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            x,
            y,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match chosen as usize {
            MENU_SETTINGS => send_tray(Tray::Settings),
            MENU_QUIT => request_quit(hwnd),
            _ => {}
        }
    }
}

/// O Windows ativa a ilha quando o app à frente é minimizado e pinta a
/// moldura nativa (azul-clara) sobre a área sem decoração. O renderer só
/// redesenha o que mudou, então a moldura ficava até o próximo clique.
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
            WM_WTSSESSION_CHANGE
                if matches!(wparam as u32, WTS_SESSION_LOCK | WTS_SESSION_UNLOCK) =>
            {
                let locked = wparam as u32 == WTS_SESSION_LOCK;
                LOCKED.store(locked, Ordering::Relaxed);
                check_fullscreen();
                if !locked {
                    crate::glass::retry();
                }
                0
            }
            WM_POWERBROADCAST if wparam as u32 == PBT_APMRESUMEAUTOMATIC => {
                crate::glass::retry();
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            WM_DISPLAYCHANGE => {
                crate::glass::retry();
                displays_changed();
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            TRAY_MESSAGE => {
                // NOTIFYICON_VERSION_4: evento na palavra baixa de lParam,
                // posição da âncora em wParam.
                if lparam as u32 & 0xFFFF == WM_CONTEXTMENU {
                    let x = (wparam & 0xFFFF) as i16 as i32;
                    let y = ((wparam >> 16) & 0xFFFF) as i16 as i32;
                    tray_menu(hwnd, x, y);
                } else if matches!(lparam as u32 & 0xFFFF, NIN_SELECT | NIN_KEYSELECT) {
                    send_tray(Tray::Click);
                }
                0
            }
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }
}

/// Altura do centro da bolinha, no meio da ilha fechada. Crescendo no hover, a
/// da ilha presa ao topo desce para não passar da borda da tela.
pub fn bubble_center(side: f32, floating: bool) -> f32 {
    if floating {
        pill_height() / 2.0
    } else {
        pill_height().max(side) / 2.0
    }
}

/// Bolinha redonda e solta, começando em `x0`, com o centro na altura `y`:
/// cresce a partir dele. `margin` aumenta só o raio (a região
/// clicável tem folga para o antialias), com o mesmo centro do desenho.
pub fn bubble_path(x0: f32, side: f32, y: f32, margin: f32) -> cosmic::iced::widget::canvas::Path {
    cosmic::iced::widget::canvas::Path::circle(
        cosmic::iced::Point::new(x0 + side / 2.0, y),
        side / 2.0 + margin,
    )
}

/// Ponte líquida (metaball) entre a ponta direita da ilha, em `edge`, e a
/// bolinha: afina com a distância e some quando o vão chega a `reach`.
/// Só o pescoço; a ilha e o círculo são desenhados à parte. `inset` o afina
/// por igual, para a borda.
pub fn bubble_neck(
    edge: f32,
    x0: f32,
    side: f32,
    y: f32,
    reach: f32,
    inset: f32,
) -> Option<cosmic::iced::widget::canvas::Path> {
    use cosmic::iced::Point;
    use std::f32::consts::PI;
    let r1 = pill_height() / 2.0;
    let r2 = side / 2.0;
    let gap = x0 - edge;
    if r2 < 1.0 || gap >= reach {
        return None;
    }
    // Ponta da ilha como um círculo do raio da pílula, na mesma altura.
    let (c1, c2) = (Point::new(edge - r1, r1), Point::new(x0 + r2, y));
    let d = c1.distance(c2);
    if d <= (r1 - r2).abs() {
        return None;
    }
    // Mais perto, mais grossa: espalha 0,5 encostada e 0 no fim do alcance.
    let v = 0.5 * (1.0 - gap.max(0.0) / reach);
    let (u1, u2) = if d < r1 + r2 {
        (
            ((r1 * r1 + d * d - r2 * r2) / (2.0 * r1 * d))
                .clamp(-1.0, 1.0)
                .acos(),
            ((r2 * r2 + d * d - r1 * r1) / (2.0 * r2 * d))
                .clamp(-1.0, 1.0)
                .acos(),
        )
    } else {
        (0.0, 0.0)
    };
    let between = (c2.y - c1.y).atan2(c2.x - c1.x);
    let spread = ((r1 - r2) / d).clamp(-1.0, 1.0).acos();
    let a1 = between + u1 + (spread - u1) * v;
    let a2 = between - u1 - (spread - u1) * v;
    let a3 = between + PI - u2 - (PI - u2 - spread) * v;
    let a4 = between - PI + u2 + (PI - u2 - spread) * v;
    let at = |c: Point, r: f32, a: f32| Point::new(c.x + r * a.cos(), c.y + r * a.sin());
    let (p1, p2, p3, p4) = (
        at(c1, r1 - inset, a1),
        at(c1, r1 - inset, a2),
        at(c2, r2 - inset, a3),
        at(c2, r2 - inset, a4),
    );
    let handle = (v * 2.4).min(p1.distance(p3) / (r1 + r2)) * (d * 2.0 / (r1 + r2)).min(1.0);
    let (h1, h2) = (r1 * handle, r2 * handle);
    Some(cosmic::iced::widget::canvas::Path::new(|p| {
        p.move_to(p1);
        p.bezier_curve_to(at(p1, h1, a1 - PI / 2.0), at(p3, h2, a3 + PI / 2.0), p3);
        p.line_to(p4);
        p.bezier_curve_to(at(p4, h2, a4 - PI / 2.0), at(p2, h1, a2 + PI / 2.0), p2);
        p.close();
    }))
}

/// Vão invisível entre a ilha flutuante (com a bolinha) e o topo da tela: o
/// mouse jogado na beira ainda a alcança. Desce até o meio da pílula, para os
/// cantos redondos não soltarem o mouse no caminho.
fn top_strip(
    shape: IslandShape,
    bubble: Option<(f32, f32)>,
    top: f32,
) -> cosmic::iced::widget::canvas::Path {
    let left = (SURFACE.width - shape.width) / 2.0;
    let right = bubble.map_or(0.0, |(x0, side)| x0 + side);
    let right = right.max(left + shape.width);
    // Encolhida no meio da barra de tarefas, a ilha desce (`lift` negativo).
    let bottom = shape.height.min(pill_height()) / 2.0 - shape.lift.min(0.0);
    cosmic::iced::widget::canvas::Path::rectangle(
        cosmic::iced::Point::new(left, -top),
        cosmic::iced::Size::new(right - left, top + bottom),
    )
}

/// Região do contorno, `top` abaixo do alto da janela.
fn region(path: cosmic::iced::widget::canvas::Path, scale: f32, top: f32) -> Result<HRGN, String> {
    let points: Vec<POINT> = path
        .raw()
        .iter()
        .flattened(0.25 / scale)
        .filter_map(|event| match event {
            lyon_path::Event::Begin { at } | lyon_path::Event::Line { to: at, .. } => Some(POINT {
                x: (at.x * scale).round() as i32,
                y: ((at.y + top) * scale).round() as i32,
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

    #[test]
    #[ignore = "consulta o objeto de arquivo nativo do Shell Windows"]
    fn shell_file_drag_exposes_hdrop_for_a_unicode_path_without_changing_the_file() {
        use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
        use windows::Win32::System::Ole::{CF_HDROP, OleInitialize, OleUninitialize};
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("ilha-arrasto-Ação com espaços-{stamp}.txt"));
        std::fs::write(&path, "original intacto").unwrap();
        unsafe {
            OleInitialize(None).unwrap();
        }
        {
            // Dois itens de pastas diferentes, como uma seleção da bandeja.
            let data = file_data_object(&[path.clone(), std::env::current_exe().unwrap()]).unwrap();
            let format = FORMATETC {
                cfFormat: CF_HDROP.0,
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
                ..Default::default()
            };
            unsafe {
                data.QueryGetData(&format).ok().unwrap();
            }
        }
        unsafe {
            OleUninitialize();
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "original intacto");
        std::fs::remove_file(path).unwrap();
    }
    use windows_sys::Win32::Graphics::Gdi::PtInRegion;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, IsWindowVisible, WS_POPUP,
    };

    #[test]
    fn a_disconnected_monitor_falls_back_to_the_primary() {
        let monitor = |id: &str, primary| Monitor {
            id: id.into(),
            name: String::new(),
            primary,
            bounds: RECT::default(),
            bar: 0,
        };
        let all = [monitor("a", false), monitor("b", true)];
        let id = |wanted| pick_monitor(&all, wanted).map(|monitor| monitor.id.as_str());
        assert_eq!(id(Some("a")), Some("a"));
        assert_eq!(id(Some("sumiu")), Some("b"));
        assert_eq!(id(None), Some("b"));
        assert!(pick_monitor(&[], None).is_none());
    }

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
            hidden: false,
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
            native
                .layout(
                    IslandShape {
                        width,
                        height,
                        floating: false,
                        lift: 0.0,
                    },
                    None,
                    None,
                    false,
                )
                .unwrap();
            assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
        }
    }

    #[test]
    fn a_maximized_window_over_a_hidden_taskbar_is_not_fullscreen() {
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let monitor = rect(0, 0, 1920, 1080);
        // Maximizada sem barra visível: passa 8 px de cada lado.
        assert!(!covers_as_fullscreen(
            rect(-8, -8, 1928, 1088),
            monitor,
            true
        ));
        // Tela cheia (F11, vídeo, jogo): o monitor exato, sem maximizar.
        assert!(covers_as_fullscreen(monitor, monitor, false));
        // Janela comum menor que o monitor.
        assert!(!covers_as_fullscreen(
            rect(0, 0, 1920, 1032),
            monitor,
            false
        ));
        // Atrapalha a janela com o topo sob a ilha: com a barra de tarefas no
        // alto, a maximizada começa abaixo dela.
        assert!(blocks_top(rect(-8, -8, 1928, 1040), monitor, 1.0, 32.0));
        assert!(!blocks_top(rect(-8, 40, 1928, 1088), monitor, 1.0, 32.0));
        // Encaixada à esquerda: fechar e maximizar ficavam sob a pílula.
        assert!(blocks_top(rect(-7, 0, 967, 1047), monitor, 1.0, 32.0));
        // No canto, longe da pílula, ou mais abaixo: não atrapalha.
        assert!(!blocks_top(rect(-7, 0, 700, 540), monitor, 1.0, 32.0));
        assert!(!blocks_top(rect(600, 100, 1300, 700), monitor, 1.0, 32.0));
        // Flutuante, a ilha desce 6 px a mais.
        assert!(!blocks_top(rect(600, 34, 1300, 700), monitor, 1.0, 32.0));
        assert!(blocks_top(rect(600, 34, 1300, 700), monitor, 1.0, 38.0));
        // A 150%, a pílula desce até 48 px.
        assert!(blocks_top(rect(600, 40, 1300, 700), monitor, 1.5, 32.0));
    }

    #[test]
    fn bubble_neck_thins_out_and_breaks_at_its_reach() {
        let edge = 520.0;
        assert!(
            bubble_neck(edge, edge + 8.0, 32.0, 16.0, 8.0, 0.0).is_none(),
            "em casa, solta"
        );
        assert!(bubble_neck(edge, edge + 20.0, 32.0, 16.0, 8.0, 0.0).is_none());
        for gap in [-12.0, 0.0, 3.0, 7.5] {
            let neck = bubble_neck(edge, edge + gap, 32.0, 16.0, 8.0, 0.0).expect("perto, ligada");
            // Pontos finitos e uma região de verdade, como a janela usa.
            assert!(neck.raw().iter().flattened(0.25).all(|event| match event {
                lyon_path::Event::Begin { at } | lyon_path::Event::Line { to: at, .. } => {
                    at.x.is_finite() && at.y.is_finite()
                }
                _ => true,
            }));
            let region = region(neck, 1.0, 0.0).unwrap();
            unsafe { DeleteObject(region) };
        }
    }

    #[test]
    fn a_floating_island_is_reached_from_the_screen_edge() {
        let shape = IslandShape {
            width: 72.0,
            height: 10.0,
            floating: true,
            lift: 0.0,
        };
        let inside = |path, x: f32, y: f32| unsafe {
            let region = region(path, 1.0, FLOAT_TOP).unwrap();
            let inside = PtInRegion(region, x as i32, y as i32) != 0;
            DeleteObject(region);
            inside
        };
        let center = SURFACE.width / 2.0;
        assert!(!inside(shape.path(SURFACE.width), center, 0.0));
        assert!(inside(shape.path(SURFACE.width), center, FLOAT_TOP + 5.0));
        assert!(inside(top_strip(shape, None, FLOAT_TOP), center, 0.0));
        assert!(!inside(
            top_strip(shape, None, FLOAT_TOP),
            center + 40.0,
            0.0
        ));
        let low = IslandShape {
            lift: -8.0,
            ..shape
        };
        assert!((0..18).all(|y| inside(top_strip(low, None, FLOAT_TOP), center, y as f32)));
        let bubble = Some((center + 44.0, 32.0));
        assert!(inside(
            top_strip(shape, bubble, FLOAT_TOP),
            center + 60.0,
            0.0
        ));
    }

    fn spot(bar: i32) -> Spot {
        Spot {
            bar,
            hidden: 0,
            crowded: false,
            scale: 1.0,
        }
    }

    #[test]
    fn the_island_rests_on_whole_pixels_inside_any_taskbar() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            // Sem barra em cima, fina demais, fina, padrão e alta.
            for size in [0.0, 20.0, 30.0, 32.0, 40.0, 48.0, 72.0, 200.0] {
                for floating in [true, false] {
                    let bar = (size * scale) as i32;
                    let rest = rest_for(Spot { scale, ..spot(bar) }, floating);
                    let case = format!("{scale} {bar} {floating}: {rest:?}");
                    assert_eq!(rest.inside, size >= 30.0, "{case}");
                    assert_eq!(rest.below, if size == 20.0 { bar } else { 0 }, "{case}");
                    if rest.inside {
                        let left = bar as f32 / scale - rest.top - rest.height;
                        assert!(left >= if floating { 2.0 } else { 0.0 }, "{case}");
                        let even = (left - rest.top).abs() < 1.1;
                        assert!(!floating || size > 100.0 || even, "{case}");
                    }
                    for edge in [rest.top * scale, rest.height * scale] {
                        assert!((edge - edge.round()).abs() < 0.001, "{case}");
                    }
                    assert!(rest.top <= FLOAT_TOP_MAX + 0.5, "{case}");
                }
            }
        }
    }

    #[test]
    fn the_island_goes_inside_or_below_a_taskbar_at_the_top() {
        let place = |spot, floating| {
            let rest = rest_for(spot, floating);
            (rest.top, rest.height, rest.below)
        };
        assert_eq!(place(spot(0), true), (FLOAT_TOP, 32.0, 0));
        assert_eq!(place(spot(32), true), (3.0, 26.0, 0));
        assert_eq!(place(spot(48), true), (8.0, 32.0, 0));
        assert_eq!(place(spot(96), true), (32.0, 32.0, 0));
        assert_eq!(place(spot(30), false), (0.0, 30.0, 0));
        // Fina demais para o conteúdo ou com os ícones no meio: embaixo dela.
        assert_eq!(place(spot(28), true), (FLOAT_TOP, 32.0, 28));
        let crowded = Spot {
            crowded: true,
            ..spot(48)
        };
        assert_eq!(place(crowded, true), (FLOAT_TOP, 32.0, 48));
        assert_eq!(place(crowded, false), (0.0, 32.0, 48));
        // A que se oculta: centrada nela, mas ainda sobre os apps.
        let hidden = Spot {
            hidden: 32,
            ..spot(0)
        };
        assert_eq!(place(hidden, true), (3.0, 26.0, 0));
        assert_eq!(place(hidden, false), (0.0, 32.0, 0));

        // A maximizada logo abaixo da barra (com a sobra invisível de 8 px para
        // cima) só faz a ilha recolher se ela está sobre os apps.
        let rect = |top| RECT {
            left: -8,
            top,
            right: 1928,
            bottom: 1088,
        };
        let monitor = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let covers = |spot: Spot| {
            SPOT.set(spot);
            blocks_top(rect(spot.bar - 8), monitor, 1.0, island_depth())
        };
        for floating in [true, false] {
            set_floating(floating);
            assert!([30, 32, 48].iter().all(|bar| !covers(spot(*bar))));
            assert!([spot(0), spot(20), crowded, hidden].into_iter().all(covers));
            // Uma janela mais abaixo não atrapalha a que está embaixo da barra.
            SPOT.set(crowded);
            assert!(!blocks_top(rect(90), monitor, 1.0, island_depth()));
        }
    }

    #[test]
    fn a_hidden_taskbar_is_told_apart_from_the_monitor_above() {
        let bar = |top, bottom| RECT {
            left: 0,
            top,
            right: 1920,
            bottom,
        };
        let m = bar(1080, 2160);
        assert!(hides_at_top(bar(1034, 1082), m));
        assert!(hides_at_top(bar(1080, 1128), m));
        // Fixa e oculta embaixo do monitor de cima; embaixo deste.
        assert!(!hides_at_top(bar(1032, 1080), m));
        assert!(!hides_at_top(bar(1078, 1126), m));
        assert!(!hides_at_top(bar(2158, 2206), m));
        // Barra na lateral.
        assert!(!hides_at_top(RECT { right: 48, ..m }, m));
    }

    #[test]
    fn input_region_excludes_surface_and_rounded_corners_at_each_scale() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for (width, height) in [(160.0, 32.0), (672.0, 176.0)] {
                let region = region(
                    IslandShape {
                        width,
                        height,
                        floating: false,
                        lift: 0.0,
                    }
                    .path(SURFACE.width),
                    scale,
                    0.0,
                )
                .unwrap();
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
