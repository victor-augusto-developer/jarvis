use crate::storage::{json::local_timestamp, Storage};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryEntry {
    pub id: String,
    pub category: String,
    pub key: Option<String>,
    pub content: String,
    pub importance: i64,
    pub source: Option<String>,
    pub expires_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

pub async fn upsert(
    storage: &Storage,
    category: &str,
    key: Option<&str>,
    content: &str,
    importance: i64,
    source: Option<&str>,
) -> Result<MemoryEntry> {
    let category = category.trim();
    let content = content.trim();
    if category.is_empty() || content.is_empty() {
        bail!("memory category and content are required");
    }
    if !matches!(
        category,
        "preference" | "personal" | "project" | "instruction" | "fact"
    ) {
        bail!("unsupported memory category");
    }
    if importance < 0 || importance > 100 {
        bail!("memory importance must be between 0 and 100");
    }
    let timestamp = local_timestamp();
    if let Some(key) = key.map(str::trim).filter(|value| !value.is_empty()) {
        let id: Option<String> = sqlx::query_scalar("SELECT id FROM memory_entries WHERE key = ?1")
            .bind(key)
            .fetch_optional(storage.pool())
            .await?;
        if let Some(id) = id {
            sqlx::query(
                "UPDATE memory_entries SET category=?1, content=?2, importance=?3,
                 source=?4, updated_at=?5 WHERE id=?6",
            )
            .bind(category)
            .bind(content)
            .bind(importance)
            .bind(source)
            .bind(&timestamp)
            .bind(&id)
            .execute(storage.pool())
            .await?;
            return get(storage, &id).await;
        }
    }
    let id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO memory_entries
         (id, category, key, content, importance, source, expires_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?7)",
    )
    .bind(&id)
    .bind(category)
    .bind(key)
    .bind(content)
    .bind(importance)
    .bind(source)
    .bind(&timestamp)
    .execute(storage.pool())
    .await?;
    get(storage, &id).await
}

pub async fn get(storage: &Storage, id: &str) -> Result<MemoryEntry> {
    let row = sqlx::query(
        "SELECT id, category, key, content, importance, source, expires_at, created_at, updated_at
         FROM memory_entries WHERE id=?1",
    )
    .bind(id)
    .fetch_optional(storage.pool())
    .await?
    .context("memory entry not found")?;
    memory_from_row(row)
}

pub async fn search(storage: &Storage, query: &str, limit: i64) -> Result<Vec<MemoryEntry>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let limit = limit.clamp(1, 20);
    let pattern = format!("%{}%", query);
    let rows = sqlx::query(
        "SELECT id, category, key, content, importance, source, expires_at, created_at, updated_at
         FROM memory_entries
         WHERE content LIKE ?1 COLLATE NOCASE
           OR COALESCE(key, '') LIKE ?1 COLLATE NOCASE
         ORDER BY importance DESC, updated_at DESC
         LIMIT ?2",
    )
    .bind(pattern)
    .bind(limit)
    .fetch_all(storage.pool())
    .await?;
    rows.into_iter().map(memory_from_row).collect()
}

pub async fn relevant(storage: &Storage, terms: &[&str], limit: i64) -> Result<Vec<MemoryEntry>> {
    let mut entries = Vec::new();
    for term in terms.iter().take(12) {
        for entry in search(storage, term, limit).await? {
            if !entries.iter().any(|item: &MemoryEntry| item.id == entry.id) {
                entries.push(entry);
            }
        }
    }
    entries.sort_by(|left, right| {
        right
            .importance
            .cmp(&left.importance)
            .then_with(|| right.updated_at.cmp(&left.updated_at))
    });
    entries.truncate(limit.clamp(1, 20) as usize);
    Ok(entries)
}

pub async fn list(storage: &Storage, limit: i64) -> Result<Vec<MemoryEntry>> {
    let rows = sqlx::query(
        "SELECT id, category, key, content, importance, source, expires_at, created_at, updated_at
         FROM memory_entries
         ORDER BY importance DESC, updated_at DESC
         LIMIT ?1",
    )
    .bind(limit.clamp(1, 100))
    .fetch_all(storage.pool())
    .await?;
    rows.into_iter().map(memory_from_row).collect()
}

pub async fn remove(storage: &Storage, id: &str) -> Result<()> {
    let result = sqlx::query("DELETE FROM memory_entries WHERE id=?1")
        .bind(id)
        .execute(storage.pool())
        .await?;
    if result.rows_affected() != 1 {
        bail!("memory entry not found");
    }
    Ok(())
}

fn memory_from_row(row: sqlx::sqlite::SqliteRow) -> Result<MemoryEntry> {
    Ok(MemoryEntry {
        id: row.try_get("id")?,
        category: row.try_get("category")?,
        key: row.try_get("key")?,
        content: row.try_get("content")?,
        importance: row.try_get("importance")?,
        source: row.try_get("source")?,
        expires_at: row.try_get("expires_at")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn memory_is_persisted_upserted_and_searched() {
        let root = std::env::temp_dir().join(format!("tipo-jarvis-memory-{}", Uuid::new_v4()));
        let storage = Storage::open(&root).await.unwrap();
        let entry = upsert(
            &storage,
            "preference",
            Some("reply-style"),
            "Prefer respostas curtas",
            80,
            Some("test"),
        )
        .await
        .unwrap();
        let updated = upsert(
            &storage,
            "preference",
            Some("reply-style"),
            "Prefer respostas objetivas",
            90,
            Some("test"),
        )
        .await
        .unwrap();
        assert_eq!(entry.id, updated.id);
        assert_eq!(
            search(&storage, "objetivas", 10).await.unwrap()[0].id,
            updated.id
        );
        storage.close().await;
        tokio::fs::remove_dir_all(root).await.unwrap();
    }
}
