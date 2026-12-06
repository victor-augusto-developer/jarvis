use super::database::Storage;
use super::json::{conversation_path, local_timestamp, read, write_atomic, ConversationJson};
use anyhow::{bail, Result};
use sqlx::Row;
use uuid::Uuid;

pub async fn create(storage: &Storage, title: Option<&str>) -> Result<ConversationJson> {
    let json_lock = storage.json_lock();
    let _json_guard = json_lock.lock().await;
    let id = Uuid::new_v4().to_string();
    let timestamp = local_timestamp();
    let title = title.unwrap_or("Nova conversa").to_string();

    let mut transaction = storage.pool().begin().await?;
    sqlx::query(
        "INSERT INTO conversations (id, title, status, created_at, updated_at)
         VALUES (?1, ?2, 'active', ?3, ?4)",
    )
    .bind(&id)
    .bind(&title)
    .bind(&timestamp)
    .bind(&timestamp)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;

    let conversation = ConversationJson::new(id, title, timestamp);
    let path = conversation_path(storage.data_root(), &conversation)?;
    write_atomic(&path, &conversation).await?;
    super::logs::append_event(
        storage,
        "conversation_created",
        &conversation.id,
        serde_json::json!({"title": conversation.title}),
    )
    .await?;

    Ok(conversation)
}

pub async fn list(storage: &Storage) -> Result<Vec<ConversationJson>> {
    let rows = sqlx::query(
        "SELECT id, title, status, created_at, updated_at
         FROM conversations
         ORDER BY updated_at DESC",
    )
    .fetch_all(storage.pool())
    .await?;

    let mut conversations = Vec::new();
    for row in rows {
        let id: String = row.try_get("id")?;
        let title: String = row.try_get("title")?;
        let status: String = row.try_get("status")?;
        let created_at: String = row.try_get("created_at")?;
        let updated_at: String = row.try_get("updated_at")?;
        let conversation = ConversationJson {
            id,
            title,
            created_at,
            updated_at,
            status,
            message_count: 0,
            messages: Vec::new(),
        };
        conversations.push(conversation);
    }
    Ok(conversations)
}

pub async fn rename(storage: &Storage, conversation_id: &str, title: &str) -> Result<()> {
    let json_lock = storage.json_lock();
    let _json_guard = json_lock.lock().await;
    let timestamp = local_timestamp();
    let result = sqlx::query("UPDATE conversations SET title = ?1, updated_at = ?2 WHERE id = ?3")
        .bind(title)
        .bind(&timestamp)
        .bind(conversation_id)
        .execute(storage.pool())
        .await?;
    if result.rows_affected() == 0 {
        bail!("conversation not found");
    }

    recover(storage, conversation_id).await?;
    super::logs::append_event(
        storage,
        "conversation_renamed",
        conversation_id,
        serde_json::json!({"title": title}),
    )
    .await
}

pub async fn archive(storage: &Storage, conversation_id: &str) -> Result<()> {
    let json_lock = storage.json_lock();
    let _json_guard = json_lock.lock().await;
    let timestamp = local_timestamp();
    let result =
        sqlx::query("UPDATE conversations SET status = 'archived', updated_at = ?1 WHERE id = ?2")
            .bind(&timestamp)
            .bind(conversation_id)
            .execute(storage.pool())
            .await?;
    if result.rows_affected() == 0 {
        bail!("conversation not found");
    }
    recover(storage, conversation_id).await
}

pub async fn delete(storage: &Storage, conversation_id: &str) -> Result<()> {
    let json_lock = storage.json_lock();
    let _json_guard = json_lock.lock().await;
    let conversation = get(storage, conversation_id).await?;
    if let Some(conversation) = conversation {
        let path = conversation_path(storage.data_root(), &conversation)?;
        match tokio::fs::remove_file(path).await {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    } else {
        bail!("conversation not found");
    }

    super::logs::append_event(
        storage,
        "conversation_deleted",
        conversation_id,
        serde_json::json!({}),
    )
    .await?;

    sqlx::query("DELETE FROM conversations WHERE id = ?1")
        .bind(conversation_id)
        .execute(storage.pool())
        .await?;
    Ok(())
}

pub async fn get(storage: &Storage, conversation_id: &str) -> Result<Option<ConversationJson>> {
    let row = sqlx::query(
        "SELECT id, title, status, created_at, updated_at
         FROM conversations WHERE id = ?1",
    )
    .bind(conversation_id)
    .fetch_optional(storage.pool())
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };
    let id: String = row.try_get("id")?;
    let title: String = row.try_get("title")?;
    let status: String = row.try_get("status")?;
    let created_at: String = row.try_get("created_at")?;
    let updated_at: String = row.try_get("updated_at")?;

    let mut conversation = ConversationJson {
        id,
        title,
        created_at,
        updated_at,
        status,
        message_count: 0,
        messages: Vec::new(),
    };

    let message_rows = sqlx::query(
        "SELECT id, role, content, timestamp, metadata, origin
         FROM messages WHERE conversation_id = ?1
         ORDER BY sequence_number",
    )
    .bind(conversation_id)
    .fetch_all(storage.pool())
    .await?;

    for row in message_rows {
        let metadata: Option<String> = row.try_get("metadata")?;
        conversation.append_message(super::json::JsonMessage {
            id: row.try_get("id")?,
            role: row.try_get("role")?,
            content: row.try_get("content")?,
            timestamp: row.try_get("timestamp")?,
            metadata: metadata.and_then(|value| serde_json::from_str(&value).ok()),
            origin: row.try_get("origin")?,
        });
    }
    let path = conversation_path(storage.data_root(), &conversation)?;
    if read(&path).await.ok().flatten().is_none() {
        write_atomic(&path, &conversation).await?;
    }
    Ok(Some(conversation))
}

pub async fn recover(storage: &Storage, conversation_id: &str) -> Result<()> {
    if let Some(conversation) = get(storage, conversation_id).await? {
        let path = conversation_path(storage.data_root(), &conversation)?;
        write_atomic(&path, &conversation).await?;
    }
    Ok(())
}
