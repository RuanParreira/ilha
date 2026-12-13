//! Gravação dos dados da ilha (agenda, tarefas, bandeja).

use std::io::Write;
use std::path::{Path, PathBuf};

/// `%LOCALAPPDATA%\Ilha\<nome>`: dados, marcas dos agentes e o lock, num lugar
/// só (em vez de criar `~/.cache` no perfil).
pub fn data_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|root| PathBuf::from(root).join("Ilha").join(name))
}

/// Lê um JSON gravado por `save_json`; sem o arquivo, o valor vazio. Ilegível
/// é erro, para quem chama não sobrescrever o que o usuário tinha.
pub fn load_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> std::io::Result<T> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(err) => Err(err),
    }
}

/// Grava num temporário e renomeia: uma falha no meio não corrompe o arquivo.
pub fn save_json<T: serde::Serialize + ?Sized>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(tmp, path)
}
