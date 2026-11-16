#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
#[path = "../../../src/anim.rs"]
#[allow(dead_code)]
mod anim;
#[cfg(windows)]
mod app;
#[cfg(windows)]
#[path = "../../../src/calendar.rs"]
#[allow(dead_code)]
mod calendar;
#[cfg(windows)]
mod instance;
#[cfg(windows)]
mod marquee;
#[cfg(windows)]
mod media;
#[cfg(windows)]
mod native;
#[cfg(windows)]
#[path = "../../../src/shape.rs"]
mod shape;
#[cfg(windows)]
mod time_hint;
#[cfg(windows)]
#[path = "../../../src/timer.rs"]
mod timer;
#[cfg(windows)]
mod view;
#[cfg(windows)]
#[path = "../../../src/wave.rs"]
mod wave;

#[cfg(windows)]
fn main() {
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
