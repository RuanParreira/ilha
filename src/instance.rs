use std::fs::{File, TryLockError};
use std::io;
use std::path::Path;

/// O arquivo pode permanecer no disco: o Windows libera o lock ao encerrar
/// o processo, inclusive após falha ou interrupção.
pub fn acquire() -> io::Result<Option<File>> {
    let root = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| io::Error::other("LOCALAPPDATA indisponível"))?;
    let directory = Path::new(&root).join("Ilha");
    std::fs::create_dir_all(&directory)?;
    lock(&directory.join("instance.lock"))
}

fn lock(path: &Path) -> io::Result<Option<File>> {
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_instance_is_rejected_and_existing_file_can_be_reused_after_exit() {
        let path =
            std::env::temp_dir().join(format!("ilha-instance-test-{}.lock", std::process::id()));
        let first = lock(&path).unwrap().unwrap();
        assert!(lock(&path).unwrap().is_none());
        drop(first);
        let restarted = lock(&path).unwrap().unwrap();
        drop(restarted);
        std::fs::remove_file(path).unwrap();
    }
}
