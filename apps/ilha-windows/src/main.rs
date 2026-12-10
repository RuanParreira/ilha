#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "../../../src/agenda.rs"]
#[allow(dead_code)]
mod agenda;
#[cfg(windows)]
#[path = "../../../src/agents.rs"]
#[allow(dead_code)]
mod agents;
#[cfg(windows)]
mod agents_panel;
#[cfg(windows)]
#[path = "../../../src/anim.rs"]
#[allow(dead_code)]
mod anim;
#[cfg(windows)]
mod app;
#[cfg(windows)]
mod audio;
#[cfg(windows)]
#[path = "../../../src/calendar.rs"]
#[allow(dead_code)]
mod calendar;
#[cfg(windows)]
mod calendar_panel;
#[cfg(windows)]
#[path = "../../../src/claude.rs"]
mod claude;
#[cfg(windows)]
#[path = "../../../src/codex.rs"]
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
#[path = "../../../src/mascot.rs"]
#[allow(dead_code)]
mod mascot;
#[cfg(windows)]
mod media;
#[cfg(windows)]
#[path = "../../../src/meter.rs"]
mod meter;
#[cfg(windows)]
mod native;
#[cfg(windows)]
#[path = "../../../src/pets.rs"]
#[allow(dead_code)]
mod pets;
#[cfg(windows)]
#[path = "../../../src/shape.rs"]
mod shape;
#[cfg(windows)]
mod time_hint;
#[cfg(windows)]
#[path = "../../../src/timer.rs"]
mod timer;
#[cfg(windows)]
mod todo;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
#[path = "../../../src/tray.rs"]
#[allow(dead_code)]
mod tray_core;
#[cfg(windows)]
mod view;
#[cfg(windows)]
#[path = "../../../src/wave.rs"]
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
