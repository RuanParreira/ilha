//! Mixer: volume da saída padrão e dos apps tocando som, pelas APIs de áudio
//! do Windows (Core Audio). A ilha lê o estado só com a aba aberta; sem
//! callbacks COM nem thread própria.

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    STGM_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{Interface, PCWSTR, PWSTR};

#[derive(Debug, Clone, PartialEq)]
pub struct Mixer {
    /// Nome da saída padrão ("Alto-falantes", "Fone de ouvido"...).
    pub device: String,
    pub percent: u8,
    pub muted: bool,
    pub apps: Vec<App>,
}

/// Um app no mixer: as sessões de áudio dele somadas.
#[derive(Debug, Clone, PartialEq)]
pub struct App {
    pub name: String,
    pub percent: u8,
    pub muted: bool,
}

/// Inicia o COM na thread, se preciso, e o encerra no fim do escopo.
struct Com(bool);

impl Com {
    fn new() -> Self {
        // S_FALSE (já iniciado) também precisa do CoUninitialize; outro modo já
        // ativo (RPC_E_CHANGED_MODE) não, e o COM continua utilizável.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn device() -> windows::core::Result<IMMDevice> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        enumerator.GetDefaultAudioEndpoint(eRender, eConsole)
    }
}

fn endpoint(device: &IMMDevice) -> windows::core::Result<IAudioEndpointVolume> {
    unsafe { device.Activate(CLSCTX_ALL, None) }
}

/// Sessões tocando agora, com o nome do app de cada uma (sem os sons do sistema).
fn sessions(device: &IMMDevice) -> windows::core::Result<Vec<(String, ISimpleAudioVolume)>> {
    let mut found = Vec::new();
    unsafe {
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let list = manager.GetSessionEnumerator()?;
        for index in 0..list.GetCount()? {
            let Ok(control) = list.GetSession(index) else {
                continue;
            };
            let Ok(control) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            // S_OK: sons do sistema (o Windows não tem um app para eles aqui).
            if control.IsSystemSoundsSession().0 == 0
                || control.GetState().ok() != Some(AudioSessionStateActive)
            {
                continue;
            }
            let Ok(volume) = control.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            let display = control
                .GetDisplayName()
                .ok()
                .and_then(|name| name.to_string().ok())
                .unwrap_or_default();
            let name = if display.is_empty() || display.starts_with('@') {
                control
                    .GetProcessId()
                    .ok()
                    .and_then(process_name)
                    .unwrap_or_else(|| "App".into())
            } else {
                display
            };
            found.push((name, volume));
        }
    }
    Ok(found)
}

/// Nome do app pelo executável: a descrição do arquivo ("Google Chrome") ou,
/// sem ela, o nome do `.exe`.
fn process_name(pid: u32) -> Option<String> {
    let path = image_path(pid)?;
    file_description(&path).or_else(|| {
        let path = String::from_utf16_lossy(&path);
        let stem = std::path::Path::new(&path)
            .file_stem()?
            .to_str()?
            .to_owned();
        let mut chars = stem.chars();
        Some(chars.next()?.to_uppercase().chain(chars).collect())
    })
}

/// Caminho do executável do processo, em UTF-16.
pub(crate) fn image_path(pid: u32) -> Option<Vec<u16>> {
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let read = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        read.ok()?;
    }
    Some(path[..len as usize].to_vec())
}

fn file_description(path: &[u16]) -> Option<String> {
    let path: Vec<u16> = path.iter().copied().chain([0]).collect();
    let path = PCWSTR(path.as_ptr());
    unsafe {
        let size = GetFileVersionInfoSizeW(path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(path, None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |key: &str| -> Option<&[u16]> {
            let key: Vec<u16> = key.encode_utf16().chain([0]).collect();
            let mut value = std::ptr::null_mut();
            let mut len = 0u32;
            VerQueryValueW(
                data.as_ptr().cast(),
                PCWSTR(key.as_ptr()),
                &mut value,
                &mut len,
            )
            .as_bool()
            .then(|| std::slice::from_raw_parts(value.cast::<u16>(), len as usize))
        };
        let translation = query("\\VarFileInfo\\Translation")?;
        let (language, codepage) = (*translation.first()?, *translation.get(1)?);
        let text = query(&format!(
            "\\StringFileInfo\\{language:04x}{codepage:04x}\\FileDescription"
        ))?;
        let text = String::from_utf16_lossy(text);
        let text = text.trim_end_matches('\0').trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

fn percent(scalar: f32) -> u8 {
    (scalar.clamp(0.0, 1.0) * 100.0).round() as u8
}

/// Junta as sessões de um mesmo app numa linha: volume da primeira, mudo só
/// se todas estiverem mudas. Ordem de chegada, como o mixer do Windows.
fn group(sessions: impl IntoIterator<Item = (String, f32, bool)>) -> Vec<App> {
    let mut apps: Vec<App> = Vec::new();
    for (name, volume, muted) in sessions {
        match apps.iter_mut().find(|app| app.name == name) {
            Some(app) => app.muted &= muted,
            None => apps.push(App {
                name,
                percent: percent(volume),
                muted,
            }),
        }
    }
    apps
}

pub fn snapshot() -> Result<Mixer, String> {
    let _com = Com::new();
    let read = || -> windows::core::Result<Mixer> {
        let device = device()?;
        let endpoint = endpoint(&device)?;
        let name = unsafe {
            device
                .OpenPropertyStore(STGM_READ)
                .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName))
                .map(|value| value.to_string())
                .unwrap_or_default()
        };
        // "Monitor (AMD High Definition Audio Device)": o parêntese é o driver
        // e cortava o nome; fica só "Monitor", como nas configurações rápidas.
        let name = name.split(" (").next().unwrap_or_default().to_owned();
        let apps = sessions(&device)?
            .into_iter()
            .filter_map(|(name, volume)| unsafe {
                Some((
                    name,
                    volume.GetMasterVolume().ok()?,
                    volume.GetMute().ok()?.as_bool(),
                ))
            });
        Ok(Mixer {
            device: name,
            percent: percent(unsafe { endpoint.GetMasterVolumeLevelScalar()? }),
            muted: unsafe { endpoint.GetMute()? }.as_bool(),
            apps: group(apps),
        })
    };
    read().map_err(|error| format!("Áudio indisponível: {}", error.message()))
}

/// Volume geral (`None` mantém) e mudo (`None` mantém).
pub fn set_system(percent: Option<u8>, muted: Option<bool>) {
    let _com = Com::new();
    let result = (|| -> windows::core::Result<()> {
        let endpoint = endpoint(&device()?)?;
        unsafe {
            if let Some(percent) = percent {
                endpoint
                    .SetMasterVolumeLevelScalar(f32::from(percent) / 100.0, std::ptr::null())?;
            }
            if let Some(muted) = muted {
                endpoint.SetMute(muted, std::ptr::null())?;
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        tracing::warn!("volume geral: {error}");
    }
}

/// Volume e mudo de todas as sessões do app `name`.
pub fn set_app(name: &str, percent: Option<u8>, muted: Option<bool>) {
    let _com = Com::new();
    let result = (|| -> windows::core::Result<()> {
        for (_, volume) in sessions(&device()?)?
            .into_iter()
            .filter(|(session, _)| session == name)
        {
            unsafe {
                if let Some(percent) = percent {
                    volume.SetMasterVolume(f32::from(percent) / 100.0, std::ptr::null())?;
                }
                if let Some(muted) = muted {
                    volume.SetMute(muted, std::ptr::null())?;
                }
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        tracing::warn!("volume de {name}: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_of_one_app_share_a_row() {
        let apps = group([
            ("Chrome".to_owned(), 0.5, true),
            ("Spotify".to_owned(), 1.0, false),
            ("Chrome".to_owned(), 0.2, false),
        ]);
        assert_eq!(
            apps,
            vec![
                App {
                    name: "Chrome".into(),
                    percent: 50,
                    muted: false,
                },
                App {
                    name: "Spotify".into(),
                    percent: 100,
                    muted: false,
                },
            ]
        );
        assert_eq!(percent(0.335), 34);
        assert_eq!(percent(1.2), 100);
    }

    /// Consulta o mixer real (somente leitura).
    #[test]
    #[ignore]
    fn live_mixer_snapshot() {
        println!("{:#?}", snapshot());
    }
}
