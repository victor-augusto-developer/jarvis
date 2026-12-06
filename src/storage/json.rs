use anyhow::{Context, Result};
use chrono::{FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::fs;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationJson {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub status: String,
    pub message_count: usize,
    pub messages: Vec<JsonMessage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub timestamp: String,
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
    #[serde(default)]
    pub origin: Option<String>,
}

impl ConversationJson {
    pub fn new(id: String, title: String, timestamp: String) -> Self {
        Self {
            id,
            title,
            created_at: timestamp.clone(),
            updated_at: timestamp,
            status: "active".to_string(),
            message_count: 0,
            messages: Vec::new(),
        }
    }

    pub fn append_message(&mut self, message: JsonMessage) {
        if self.messages.iter().all(|item| item.id != message.id) {
            self.messages.push(message);
            self.message_count = self.messages.len();
        }
    }
}

pub fn conversation_path(data_root: &Path, conversation: &ConversationJson) -> Result<PathBuf> {
    let timestamp = chrono::DateTime::parse_from_rfc3339(&conversation.created_at)
        .context("invalid conversation timestamp")?;
    let year = timestamp.format("%Y").to_string();
    let month = timestamp.format("%m").to_string();
    Ok(data_root
        .join("conversations")
        .join(year)
        .join(month)
        .join(format!("conversation_{}.json", conversation.id)))
}

pub async fn write_atomic(path: &Path, conversation: &ConversationJson) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).await?;
    }

    let serialized =
        serde_json::to_vec_pretty(conversation).context("failed to serialize conversation")?;
    let temporary = path.with_extension(format!("json.tmp-{}", uuid::Uuid::new_v4()));
    fs::write(&temporary, serialized).await?;
    #[cfg(windows)]
    fs::remove_file(path).await.ok();
    fs::rename(&temporary, path).await?;
    Ok(())
}

pub async fn read(path: &Path) -> Result<Option<ConversationJson>> {
    match fs::read(path).await {
        Ok(bytes) => {
            let conversation = serde_json::from_slice(&bytes)
                .with_context(|| format!("invalid conversation JSON: {}", path.display()))?;
            Ok(Some(conversation))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("failed to read {}", path.display())),
    }
}

pub fn local_timestamp() -> String {
    let utc_offset = FixedOffset::east_opt(local_offset_seconds())
        .unwrap_or_else(|| FixedOffset::east_opt(0).unwrap());
    Utc::now().with_timezone(&utc_offset).to_rfc3339()
}

fn local_offset_seconds() -> i32 {
    let local = chrono::Local::now();
    local.offset().local_minus_utc()
}
