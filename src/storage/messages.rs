use super::database::Storage;
use super::json::{conversation_path, local_timestamp, JsonMessage};
use anyhow::{bail, Result};
use serde_json::Value;
use uuid::Uuid;

pub async fn append(
    storage: &Storage,
    conversation_id: &str,
    role: &str,
    content: &str,
    metadata: Option<&Value>,
    origin: Option<&str>,
) -> Result<JsonMessage> {
    if !matches!(role, "user" | "assistant" | "tool" | "system") {
        bail!("unsupported message role: {role}");
    }

    let id = Uuid::new_v4().to_string();
    let timestamp = local_timestamp();
    let metadata_json = metadata.map(serde_json::to_string).transpose()?;

    let json_lock = storage.json_lock();
    let _json_guard = json_lock.lock().await;

    let mut transaction = storage.pool().begin().await?;
    let sequence: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(sequence_number), 0) + 1
         FROM messages WHERE conversation_id = ?1",
    )
    .bind(conversation_id)
    .fetch_one(&mut *transaction)
    .await?;

    sqlx::query(
        "INSERT INTO messages
         (id, conversation_id, role, content, timestamp, metadata, origin, sequence_number)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )
    .bind(&id)
    .bind(conversation_id)
    .bind(role)
    .bind(content)
    .bind(&timestamp)
    .bind(metadata_json)
    .bind(origin)
    .bind(sequence)
    .execute(&mut *transaction)
    .await?;

    sqlx::query("UPDATE conversations SET updated_at = ?1 WHERE id = ?2")
        .bind(&timestamp)
        .bind(conversation_id)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;

    let message = JsonMessage {
        id,
        role: role.to_string(),
        content: content.to_string(),
        timestamp,
        metadata: metadata.cloned(),
        origin: origin.map(str::to_string),
    };

    if let Some(mut conversation) = super::conversations::get(storage, conversation_id).await? {
        conversation.append_message(message.clone());
        let path = conversation_path(storage.data_root(), &conversation)?;
        super::json::write_atomic(&path, &conversation).await?;
    }

    super::logs::append_event(
        storage,
        "message_added",
        conversation_id,
        serde_json::json!({"role": role, "message_id": message.id}),
    )
    .await?;

    Ok(message)
}
