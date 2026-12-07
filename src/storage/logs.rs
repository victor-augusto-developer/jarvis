use super::database::Storage;
use anyhow::{Context, Result};
use serde_json::Value;
use tokio::fs::OpenOptions;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

const MAX_LOG_BYTES: u64 = 1024 * 1024;
const LOG_BACKUPS: usize = 3;
static JSONL_LOG_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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
    let _guard = JSONL_LOG_LOCK.lock().await;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let mut line = serde_json::to_vec(value)?;
    if line.len() as u64 > MAX_LOG_BYTES {
        line = serde_json::to_vec(&serde_json::json!({
            "event_type": "oversized_log_entry",
            "original_bytes": line.len(),
            "timestamp": super::json::local_timestamp(),
        }))?;
    }
    line.push(b'\n');
    let current_size = match tokio::fs::metadata(&path).await {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error.into()),
    };
    if current_size + line.len() as u64 > MAX_LOG_BYTES {
        let oldest = rotated_path(&path, LOG_BACKUPS);
        if tokio::fs::try_exists(&oldest).await? {
            tokio::fs::remove_file(oldest).await?;
        }
        for index in (1..LOG_BACKUPS).rev() {
            let source = rotated_path(&path, index);
            if tokio::fs::try_exists(&source).await? {
                tokio::fs::rename(source, rotated_path(&path, index + 1)).await?;
            }
        }
        if tokio::fs::try_exists(&path).await? {
            tokio::fs::rename(&path, rotated_path(&path, 1)).await?;
        }
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .await?;
    file.write_all(&line).await?;
    file.flush().await?;
    Ok(())
}

fn rotated_path(path: &std::path::Path, index: usize) -> std::path::PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{index}"));
    path.with_file_name(name)
}
