//! Iniciar com o Windows: o mesmo atalho que o instalador cria na pasta
//! Inicializar. O atalho é a única fonte: nada disso fica no `config.json`.

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Startup, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink,
};
use windows::core::{HSTRING, Interface};

const SHORTCUT: &str = "Ilha.lnk";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Startup {
    Off,
    On,
    /// O atalho existe, mas o Gerenciador de Tarefas o desativou: só lá volta.
    Disabled,
}

fn shortcut() -> Result<PathBuf, String> {
    // SAFETY: o Windows aloca o texto; copiado antes de ser liberado.
    unsafe {
        let folder = SHGetKnownFolderPath(&FOLDERID_Startup, KF_FLAG_DEFAULT, None)
            .map_err(|err| err.message())?;
        let path = folder.to_string();
        CoTaskMemFree(Some(folder.0.cast()));
        path.map(|path| PathBuf::from(path).join(SHORTCUT))
            .map_err(|err| err.to_string())
    }
}

pub fn read() -> Startup {
    if !shortcut().is_ok_and(|path| path.is_file()) {
        Startup::Off
    } else if disabled_by_user() {
        Startup::Disabled
    } else {
        Startup::On
    }
}

pub fn set(on: bool) -> Result<(), String> {
    let path = shortcut()?;
    if on {
        let target = std::env::current_exe().map_err(|err| err.to_string())?;
        create(&path, &target).map_err(|err| err.message())
    } else {
        match std::fs::remove_file(path) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.to_string()),
            _ => Ok(()),
        }
    }
}

fn create(path: &Path, target: &Path) -> windows::core::Result<()> {
    let _com = crate::audio::Com::new();
    // SAFETY: COM iniciado acima; textos vivos durante as chamadas.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target))?;
        if let Some(folder) = target.parent() {
            link.SetWorkingDirectory(&HSTRING::from(folder))?;
        }
        link.cast::<IPersistFile>()?
            .Save(&HSTRING::from(path), true)
    }
}

/// Desligado na lista "Aplicativos de inicialização": o primeiro byte do
/// registro do atalho fica ímpar.
fn disabled_by_user() -> bool {
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW,
    };
    let mut data = [0u8; 32];
    let mut size = data.len() as u32;
    // SAFETY: textos estáticos terminados em zero; buffer local com o tamanho.
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            windows_sys::core::w!(
                "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder"
            ),
            windows_sys::core::w!("Ilha.lnk"),
            RRF_RT_REG_BINARY,
            std::ptr::null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
        ) == 0
    };
    found && size > 0 && data[0] & 1 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shortcut_points_to_the_program() {
        use windows::Win32::System::Com::STGM_READ;
        let dir = std::env::temp_dir().join(format!("ilha-atalho-ação-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(SHORTCUT);
        let target = std::env::current_exe().unwrap();
        create(&path, &target).unwrap();

        let _com = crate::audio::Com::new();
        let mut found = [0u16; 512];
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.cast::<IPersistFile>()
                .unwrap()
                .Load(&HSTRING::from(path.as_path()), STGM_READ)
                .unwrap();
            link.GetPath(&mut found, std::ptr::null_mut(), 0).unwrap();
        }
        let end = found.iter().position(|unit| *unit == 0).unwrap();
        let found = String::from_utf16(&found[..end]).unwrap();
        assert_eq!(
            found.to_lowercase(),
            target.to_str().unwrap().to_lowercase()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
