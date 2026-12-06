use super::database::Storage;
use anyhow::{Context, Result};
use serde_json::Value;
use tokio::fs::OpenOptions;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

pub async fn append_event(
    storage: &Storage,
    event_type: &str,
    conversation_id: &str,
    details: Value,
) -> Result<()> {
    let timestamp = super::json::local_timestamp();
    let id = Uuid::new_v4().to_string();

    let conversation_id_value = if conversation_id.trim().is_empty() {
        None
    } else {
        Some(conversation_id.to_string())
    };

    sqlx::query(
        "INSERT INTO events (id, conversation_id, event_type, details, timestamp)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )
    .bind(&id)
    .bind(conversation_id_value)
    .bind(event_type)
    .bind(details.to_string())
    .bind(&timestamp)
    .execute(storage.pool())
    .await
    .context("failed to persist agent event")?;

    append_jsonl(
        storage.data_root().join("logs").join("system.log"),
        &serde_json::json!({
            "id": id,
            "timestamp": timestamp,
            "event_type": event_type,
            "conversation_id": conversation_id,
            "details": details
        }),
    )
    .await
}

pub async fn append_jsonl(path: std::path::PathBuf, value: &Value) -> Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .await?;
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    file.write_all(&line).await?;
    file.flush().await?;
    Ok(())
}
