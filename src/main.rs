mod anim;
mod app;
mod battery;
mod calendar;
mod claude;
mod fullscreen;
mod media;
mod notifications;
mod shape;
mod volume;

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
