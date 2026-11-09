mod agenda;
mod agents;
mod alsa;
mod anim;
mod app;
mod battery;
mod calendar;
mod camera;
mod claude;
mod codex;
mod fullscreen;
mod mascot;
mod media;
mod meter;
mod notifications;
mod pets;
mod shape;
mod timer;
mod tray;
mod volume;
mod wave;

use std::process::{Command, Stdio};

use tracing_subscriber::EnvFilter;

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn,ilha=info")),
        )
        .init();

    app::run()?;
    Ok(())
}

/// Roda um comando sem esperar por ele. Não depende de estar dentro do
/// runtime do tokio (pode ser chamado do `update`) e espera o filho numa
/// thread para não deixar processo zumbi.
pub fn spawn_detached(cmd: &mut Command) -> std::io::Result<()> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}
