//! Câmera em uso, para o indicador de privacidade.
//!
//! inotify em cada `/dev/video*` avisa quando alguém abre ou fecha a câmera;
//! em `/dev`, só criação e remoção (câmera plugada depois). A cada aviso,
//! `/proc/*/fd` diz quem está com ela aberta agora: contar aberturas não
//! funciona (o inotify junta eventos iguais seguidos) e programas abrem a
//! câmera só para ler os formatos e fecham logo. Sem polling.

use std::path::Path;
use std::time::Duration;

use futures::SinkExt;
use futures::channel::mpsc::Sender;
use inotify::{Inotify, WatchMask};

/// Espera a rajada de eventos de uma abertura passar antes de olhar o `/proc`.
const DEBOUNCE: Duration = Duration::from_millis(300);

/// Stream com os apps usando a câmera sempre que a lista muda. O primeiro
/// valor é o estado inicial.
pub fn watch() -> impl futures::Stream<Item = Vec<String>> {
    cosmic::iced::stream::channel(4, |mut tx: Sender<Vec<String>>| async move {
        let (events_tx, mut events) = tokio::sync::mpsc::unbounded_channel::<()>();
        // Leitura bloqueante numa thread; ela termina no primeiro evento
        // depois que a stream for descartada.
        std::thread::spawn(move || {
            if let Err(err) = follow(&events_tx) {
                tracing::warn!(?err, "inotify indisponível; indicador da câmera desativado");
            }
        });

        let mut last = scan().await;
        let _ = tx.send(last.clone()).await;
        while events.recv().await.is_some() {
            tokio::time::sleep(DEBOUNCE).await;
            while events.try_recv().is_ok() {}
            let current = scan().await;
            if current != last {
                if tx.send(current.clone()).await.is_err() {
                    return;
                }
                last = current;
            }
        }
    })
}

fn follow(events: &tokio::sync::mpsc::UnboundedSender<()>) -> std::io::Result<()> {
    let mut inotify = Inotify::init()?;
    let mut watches = inotify.watches();
    let device = WatchMask::OPEN | WatchMask::CLOSE;
    watches.add("/dev", WatchMask::CREATE | WatchMask::DELETE)?;
    for entry in std::fs::read_dir("/dev")?.flatten() {
        if is_camera(&entry.file_name().to_string_lossy()) {
            let _ = watches.add(entry.path(), device);
        }
    }

    let mut buf = [0; 1024];
    loop {
        let mut changed = false;
        for event in inotify.read_events_blocking(&mut buf)? {
            match event.name {
                // Evento em `/dev`: só interessa câmera chegando ou saindo.
                Some(name) => {
                    let name = name.to_string_lossy();
                    if is_camera(&name) {
                        changed = true;
                        if event.mask.contains(inotify::EventMask::CREATE) {
                            let _ = watches.add(Path::new("/dev").join(&*name), device);
                        }
                    }
                }
                // Evento no próprio `/dev/videoN`.
                None => changed = true,
            }
        }
        if changed && events.send(()).is_err() {
            return Ok(());
        }
    }
}

fn is_camera(name: &str) -> bool {
    name.strip_prefix("video")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Apps com algum `/dev/video*` aberto (nomes de `/proc/<pid>/comm`).
async fn scan() -> Vec<String> {
    tokio::task::spawn_blocking(|| {
        let mut apps = Vec::new();
        let Ok(procs) = std::fs::read_dir("/proc") else {
            return apps;
        };
        for proc in procs.flatten() {
            let pid = proc.path();
            if !proc
                .file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
            {
                continue;
            }
            // Só os processos do usuário são legíveis; os outros dão erro.
            let Ok(fds) = std::fs::read_dir(pid.join("fd")) else {
                continue;
            };
            let open = fds.flatten().any(|fd| {
                std::fs::read_link(fd.path()).is_ok_and(|target| {
                    target
                        .file_name()
                        .is_some_and(|n| is_camera(&n.to_string_lossy()))
                        && target.starts_with("/dev")
                })
            });
            if open && let Ok(comm) = std::fs::read_to_string(pid.join("comm")) {
                apps.push(comm.trim().to_owned());
            }
        }
        apps.sort();
        apps.dedup();
        apps
    })
    .await
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_camera_devices() {
        assert!(is_camera("video0"));
        assert!(is_camera("video12"));
        assert!(!is_camera("video"));
        assert!(!is_camera("video0p1"));
        assert!(!is_camera("vhci"));
    }
}
