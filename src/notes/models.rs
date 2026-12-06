use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    pub id: String,
    pub content: String,
    pub created_at: String,
    pub updated_at: String,
    pub category: Option<String>,
    pub tags: Vec<String>,
    pub status: String,
    pub metadata: serde_json::Value,
}
