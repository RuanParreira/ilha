#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
#[allow(dead_code)]
mod agenda;
#[cfg(windows)]
#[allow(dead_code)]
mod agents;
#[cfg(windows)]
mod agents_panel;
#[cfg(windows)]
#[allow(dead_code)]
mod anim;
#[cfg(windows)]
mod app;
#[cfg(windows)]
mod audio;
#[cfg(windows)]
#[allow(dead_code)]
mod calendar;
#[cfg(windows)]
mod calendar_panel;
#[cfg(windows)]
mod claude;
#[cfg(windows)]
mod codex;
#[cfg(windows)]
mod ds;
#[cfg(windows)]
mod file_drag;
#[cfg(windows)]
mod instance;
#[cfg(windows)]
mod lasso;
#[cfg(windows)]
mod marquee;
#[cfg(windows)]
#[allow(dead_code)]
mod mascot;
#[cfg(windows)]
mod media;
#[cfg(windows)]
mod meter;
#[cfg(windows)]
mod native;
#[cfg(windows)]
#[allow(dead_code)]
mod pets;
#[cfg(windows)]
mod shape;
#[cfg(windows)]
mod time_hint;
#[cfg(windows)]
mod timer;
#[cfg(windows)]
mod todo;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
#[allow(dead_code)]
mod tray_core;
#[cfg(windows)]
mod view;
#[cfg(windows)]
mod wave;

#[cfg(windows)]
fn main() {
    // Sem console no release: sem isso um pânico fecha a ilha sem aviso.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default_hook(info);
        static SHOWN: std::sync::Once = std::sync::Once::new();
        SHOWN.call_once(|| native::show_error(&format!("Erro inesperado: {info}")));
    }));
    if let Err(err) = run() {
        native::show_error(&err.to_string());
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let Some(_instance) = instance::acquire()? else {
        return Ok(());
    };
    app::run()?;
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Este aplicativo requer Windows. Para COSMIC, use o pacote ilha.");
    std::process::exit(1);
}
