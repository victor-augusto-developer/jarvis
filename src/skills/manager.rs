use super::installer::{download, SkillMetadata};
use super::loader;
use crate::storage::Storage;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    pub source_url: String,
    pub file_path: String,
    pub version: Option<String>,
    pub enabled: bool,
    pub installed_at: String,
    pub updated_at: String,
}

pub async fn install(storage: &Storage, name: &str, source_url: &str) -> Result<SkillRecord> {
    let (metadata, file_path) = download(name, source_url, storage.data_root()).await?;
    let mut transaction = storage.pool().begin().await?;
    sqlx::query(
        "INSERT INTO skills
         (id, name, description, source_url, file_path, version, enabled, installed_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7, ?8)",
    )
    .bind(&metadata.id)
    .bind(&metadata.name)
    .bind(&metadata.description)
    .bind(&metadata.source_url)
    .bind(file_path.to_string_lossy().as_ref())
    .bind(metadata.enabled as i64)
    .bind(&metadata.installed_at)
    .bind(&metadata.updated_at)
    .execute(&mut *transaction)
    .await
    .context("failed to persist skill metadata")?;
    transaction.commit().await?;

    crate::storage::logs::append_event(
        storage,
        "skill_added",
        "",
        serde_json::json!({"skill": metadata.name}),
    )
    .await?;

    Ok(record_from_metadata(metadata, file_path))
}

pub async fn list(storage: &Storage) -> Result<Vec<SkillRecord>> {
    let rows = sqlx::query(
        "SELECT id, name, description, source_url, file_path, version,
                enabled, installed_at, updated_at
         FROM skills ORDER BY name",
    )
    .fetch_all(storage.pool())
    .await?;

    let mut skills = Vec::new();
    for row in rows {
        let enabled: i64 = row.try_get("enabled")?;
        skills.push(SkillRecord {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            source_url: row.try_get("source_url")?,
            file_path: row.try_get("file_path")?,
            version: row.try_get("version")?,
            enabled: enabled != 0,
            installed_at: row.try_get("installed_at")?,
            updated_at: row.try_get("updated_at")?,
        });
    }
    Ok(skills)
}

pub async fn set_enabled(storage: &Storage, skill_id: &str, enabled: bool) -> Result<()> {
    let result = sqlx::query("UPDATE skills SET enabled = ?1, updated_at = ?2 WHERE id = ?3")
        .bind(enabled as i64)
        .bind(crate::storage::json::local_timestamp())
        .bind(skill_id)
        .execute(storage.pool())
        .await?;
    if result.rows_affected() == 0 {
        anyhow::bail!("skill not found");
    }
    Ok(())
}

pub async fn update(storage: &Storage, skill_id: &str) -> Result<SkillRecord> {
    let row =
        sqlx::query("SELECT name, source_url, file_path, installed_at FROM skills WHERE id = ?1")
            .bind(skill_id)
            .fetch_optional(storage.pool())
            .await?;
    let Some(row) = row else {
        anyhow::bail!("skill not found");
    };
    let name: String = row.try_get("name")?;
    let source_url: String = row.try_get("source_url")?;
    let installed_at: String = row.try_get("installed_at")?;

    let (metadata, file_path) = download(&name, &source_url, storage.data_root()).await?;
    let timestamp = crate::storage::json::local_timestamp();
    sqlx::query(
        "UPDATE skills SET description = ?1, file_path = ?2, updated_at = ?3 WHERE id = ?4",
    )
    .bind(&metadata.description)
    .bind(file_path.to_string_lossy().as_ref())
    .bind(&timestamp)
    .bind(skill_id)
    .execute(storage.pool())
    .await?;
    if let Some(folder) = file_path.parent() {
        let metadata_path = folder.join("metadata.json");
        if let Ok(bytes) = tokio::fs::read(&metadata_path).await {
            if let Ok(mut metadata) = serde_json::from_slice::<SkillMetadata>(&bytes) {
                metadata.id = skill_id.to_string();
                metadata.installed_at = installed_at.clone();
                metadata.updated_at = timestamp.clone();
                let bytes = serde_json::to_vec_pretty(&metadata)?;
                tokio::fs::write(metadata_path, bytes).await?;
            }
        }
    }

    crate::storage::logs::append_event(
        storage,
        "skill_updated",
        "",
        serde_json::json!({"skill": name}),
    )
    .await?;

    Ok(SkillRecord {
        id: skill_id.to_string(),
        name,
        description: metadata.description,
        source_url,
        file_path: file_path.to_string_lossy().to_string(),
        version: None,
        enabled: true,
        installed_at,
        updated_at: timestamp,
    })
}

pub async fn remove(storage: &Storage, skill_id: &str) -> Result<()> {
    let row = sqlx::query("SELECT name, file_path FROM skills WHERE id = ?1")
        .bind(skill_id)
        .fetch_optional(storage.pool())
        .await?;
    let Some(row) = row else {
        anyhow::bail!("skill not found");
    };
    let name: String = row.try_get("name")?;
    let file_path: String = row.try_get("file_path")?;
    if let Some(folder) = std::path::Path::new(&file_path).parent() {
        if tokio::fs::try_exists(folder).await? {
            let skills_root = tokio::fs::canonicalize(storage.data_root().join("skills")).await?;
            let folder = tokio::fs::canonicalize(folder).await?;
            if !folder.starts_with(&skills_root) {
                anyhow::bail!("skill files must be inside the skills directory");
            }
            tokio::fs::remove_dir_all(folder).await?;
        }
    }
    sqlx::query("DELETE FROM skills WHERE id = ?1")
        .bind(skill_id)
        .execute(storage.pool())
        .await?;
    crate::storage::logs::append_event(
        storage,
        "skill_removed",
        "",
        serde_json::json!({"skill": name}),
    )
    .await?;
    Ok(())
}

pub async fn load(storage: &Storage, skill_id: &str) -> Result<String> {
    let row = sqlx::query("SELECT name, file_path, enabled FROM skills WHERE id = ?1")
        .bind(skill_id)
        .fetch_optional(storage.pool())
        .await?;
    let Some(row) = row else {
        anyhow::bail!("skill not found");
    };
    let enabled: i64 = row.try_get("enabled")?;
    if enabled == 0 {
        anyhow::bail!("skill is disabled");
    }
    let file_path: String = row.try_get("file_path")?;
    let content = loader::load(&file_path).await?;
    Ok(content)
}

pub async fn load_enabled(
    storage: &Storage,
    terms: &[&str],
    limit: i64,
    conversation_id: Option<&str>,
    message_id: Option<&str>,
) -> Result<Vec<(String, String)>> {
    let rows = sqlx::query(
        "SELECT id, name, description, file_path
         FROM skills WHERE enabled=1 ORDER BY updated_at DESC LIMIT ?1",
    )
    .bind(limit.clamp(1, 10))
    .fetch_all(storage.pool())
    .await?;
    let normalized_terms: Vec<String> = terms.iter().map(|term| term.to_lowercase()).collect();
    let mut loaded = Vec::new();
    for row in rows {
        let id: String = row.try_get("id")?;
        let name: String = row.try_get("name")?;
        let description: String = row.try_get("description")?;
        let file_path: String = row.try_get("file_path")?;
        let content = tokio::fs::read_to_string(&file_path).await?;
        let haystack = format!("{name} {description} {}", content.to_lowercase());
        let relevant = normalized_terms.is_empty()
            || normalized_terms.iter().any(|term| haystack.contains(term));
        if relevant {
            record_usage(storage, &id, conversation_id, message_id).await?;
            loaded.push((name, content));
        }
    }
    loaded.truncate(limit.clamp(1, 5) as usize);
    Ok(loaded)
}

pub async fn record_usage(
    storage: &Storage,
    skill_id: &str,
    conversation_id: Option<&str>,
    message_id: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO skill_usage (id, skill_id, conversation_id, message_id, loaded_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(skill_id)
    .bind(conversation_id)
    .bind(message_id)
    .bind(crate::storage::json::local_timestamp())
    .execute(storage.pool())
    .await?;
    Ok(())
}

fn record_from_metadata(metadata: SkillMetadata, file_path: std::path::PathBuf) -> SkillRecord {
    SkillRecord {
        id: metadata.id,
        name: metadata.name,
        description: metadata.description,
        source_url: metadata.source_url,
        file_path: file_path.to_string_lossy().to_string(),
        version: None,
        enabled: metadata.enabled,
        installed_at: metadata.installed_at,
        updated_at: metadata.updated_at,
    }
}
