#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(windows))]
compile_error!("A Ilha só roda no Windows.");

mod agenda;
mod agents;
mod agents_panel;
mod anim;
mod app;
mod audio;
mod calendar;
mod calendar_panel;
mod claude;
mod codex;
mod config;
mod ds;
mod file_drag;
mod flying_art;
mod glass;
mod instance;
mod lasso;
mod marquee;
mod mascot;
mod media;
mod meter;
mod native;
mod pets;
mod settings;
mod shape;
mod startup;
mod store;
mod time_hint;
mod timer;
mod todo;
mod tray;
mod tray_core;
mod view;
mod wave;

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

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let Some(_instance) = instance::acquire()? else {
        return Ok(());
    };
    app::run()?;
    Ok(())
}
