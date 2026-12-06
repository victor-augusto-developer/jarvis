use anyhow::{Context, Result};
use tokio::fs;

pub async fn load(path: &str) -> Result<String> {
    let content = fs::read_to_string(path)
        .await
        .with_context(|| format!("failed to read skill file: {path}"))?;
    Ok(content)
}
