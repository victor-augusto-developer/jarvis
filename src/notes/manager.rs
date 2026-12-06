use super::models::Note;
use crate::storage::{json::local_timestamp, Storage};
use anyhow::{bail, Result};
use serde_json::Value;
use sqlx::Row;
use uuid::Uuid;

pub async fn create(
    storage: &Storage,
    content: &str,
    category: Option<&str>,
    tags: &[String],
) -> Result<Note> {
    let content = content.trim();
    if content.is_empty() {
        bail!("note content cannot be empty");
    }

    let id = Uuid::new_v4().to_string();
    let timestamp = local_timestamp();
    let tags_json = serde_json::to_string(tags)?;
    let metadata = "{}";
    sqlx::query(
        "INSERT INTO notes
         (id, content, category, tags, status, metadata, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'active', ?5, ?6, ?6)",
    )
    .bind(&id)
    .bind(content)
    .bind(category)
    .bind(tags_json)
    .bind(metadata)
    .bind(&timestamp)
    .execute(storage.pool())
    .await?;

    Ok(Note {
        id,
        content: content.to_string(),
        created_at: timestamp.clone(),
        updated_at: timestamp,
        category: category.map(str::to_string),
        tags: tags.to_vec(),
        status: "active".to_string(),
        metadata: serde_json::from_str(metadata)?,
    })
}

pub async fn list(storage: &Storage, search: Option<&str>) -> Result<Vec<Note>> {
    let rows = if let Some(search) = search.filter(|value| !value.trim().is_empty()) {
        let query = format!("%{}%", search.trim());
        sqlx::query(
            "SELECT id, content, created_at, updated_at, category, tags, status, metadata
             FROM notes
             WHERE status = 'active' AND content LIKE ?1 COLLATE NOCASE
             ORDER BY updated_at DESC",
        )
        .bind(query)
        .fetch_all(storage.pool())
        .await?
    } else {
        sqlx::query(
            "SELECT id, content, created_at, updated_at, category, tags, status, metadata
             FROM notes WHERE status = 'active' ORDER BY updated_at DESC",
        )
        .fetch_all(storage.pool())
        .await?
    };

    rows.into_iter().map(note_from_row).collect()
}

pub async fn update(storage: &Storage, note_id: &str, content: &str) -> Result<Note> {
    let content = content.trim();
    if content.is_empty() {
        bail!("note content cannot be empty");
    }
    let timestamp = local_timestamp();
    let result = sqlx::query(
        "UPDATE notes SET content = ?1, updated_at = ?2
         WHERE id = ?3 AND status = 'active'",
    )
    .bind(content)
    .bind(timestamp)
    .bind(note_id)
    .execute(storage.pool())
    .await?;
    if result.rows_affected() == 0 {
        bail!("note not found");
    }

    get(storage, note_id).await
}

pub async fn delete(storage: &Storage, note_id: &str) -> Result<()> {
    let result = sqlx::query("DELETE FROM notes WHERE id = ?1")
        .bind(note_id)
        .execute(storage.pool())
        .await?;
    if result.rows_affected() == 0 {
        bail!("note not found");
    }
    Ok(())
}

pub async fn get(storage: &Storage, note_id: &str) -> Result<Note> {
    let row = sqlx::query(
        "SELECT id, content, created_at, updated_at, category, tags, status, metadata
         FROM notes WHERE id = ?1",
    )
    .bind(note_id)
    .fetch_optional(storage.pool())
    .await?
    .ok_or_else(|| anyhow::anyhow!("note not found"))?;
    note_from_row(row)
}

fn note_from_row(row: sqlx::sqlite::SqliteRow) -> Result<Note> {
    let tags: String = row.try_get("tags")?;
    let metadata: String = row.try_get("metadata")?;
    Ok(Note {
        id: row.try_get("id")?,
        content: row.try_get("content")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        category: row.try_get("category")?,
        tags: serde_json::from_str(&tags)?,
        status: row.try_get("status")?,
        metadata: serde_json::from_str::<Value>(&metadata)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn note_crud_is_persisted_in_sqlite() {
        let data_root = std::env::temp_dir().join(format!("tipo-jarvis-notes-{}", Uuid::new_v4()));
        let storage = Storage::open(&data_root).await.unwrap();

        let note = create(
            &storage,
            "  Revisar Rust amanhã  ",
            Some("trabalho"),
            &["rust".to_string()],
        )
        .await
        .unwrap();
        assert_eq!(note.content, "Revisar Rust amanhã");
        assert_eq!(list(&storage, Some("RUST")).await.unwrap().len(), 1);
        assert_eq!(
            update(&storage, &note.id, "Estudar Rust")
                .await
                .unwrap()
                .content,
            "Estudar Rust"
        );
        delete(&storage, &note.id).await.unwrap();
        assert!(list(&storage, None).await.unwrap().is_empty());

        storage.close().await;
        tokio::fs::remove_dir_all(data_root).await.unwrap();
    }

    #[tokio::test]
    async fn rejects_empty_notes_and_missing_ids() {
        let data_root = std::env::temp_dir().join(format!("tipo-jarvis-notes-{}", Uuid::new_v4()));
        let storage = Storage::open(&data_root).await.unwrap();

        assert!(create(&storage, "  ", None, &[]).await.is_err());
        assert!(delete(&storage, "missing").await.is_err());
        assert!(update(&storage, "missing", "content").await.is_err());

        storage.close().await;
        tokio::fs::remove_dir_all(data_root).await.unwrap();
    }
}
