use anyhow::Context;
use tipo_jarvis::{
    config::Config,
    storage::{logs, Storage},
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::load().context("failed to initialize configuration")?;

    let storage = Storage::open("data")
        .await
        .context("failed to initialize storage engine")?;

    logs::append_event(
        &storage,
        "system_initialized",
        "",
        serde_json::json!({"language": config.jarvis_language(), "name": config.jarvis_name()}),
    )
    .await
    .context("failed to record system initialization")?;

    println!(
        "{} initialized successfully (language: {}).",
        config.jarvis_name(),
        config.jarvis_language()
    );

    Ok(())
}
