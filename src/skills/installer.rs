use super::validator;
use crate::storage::json::local_timestamp;
use anyhow::{bail, Context, Result};
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::fs;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillMetadata {
    pub id: String,
    pub name: String,
    pub description: String,
    pub source_url: String,
    pub file: String,
    pub installed_at: String,
    pub updated_at: String,
    pub enabled: bool,
}

pub async fn download(
    name: &str,
    source_url: &str,
    data_root: &Path,
) -> Result<(SkillMetadata, PathBuf)> {
    let normalized = normalize_name(name);
    if normalized.is_empty() {
        bail!("invalid skill name");
    }

    let validated = validator::validate_source_url(source_url).await?;
    let socket = std::net::SocketAddr::new(validated.address, validated.port);
    let client = reqwest::Client::builder()
        .redirect(Policy::none())
        .resolve(&validated.host, socket)
        .timeout(std::time::Duration::from_secs(20))
        .build()?;
    let response = client
        .get(validated.url)
        .send()
        .await
        .context("failed to download skill")?;

    if response.status().is_redirection() {
        bail!("redirect responses are not allowed");
    }
    if !response.status().is_success() {
        bail!("skill download returned HTTP {}", response.status());
    }
    validator::validate_content_length(response.content_length())?;

    let bytes = response
        .bytes()
        .await
        .context("failed to read skill content")?;
    validator::validate_markdown(&bytes)?;

    let text = std::str::from_utf8(&bytes)?;
    let description = first_markdown_description(text);
    let timestamp = local_timestamp();
    let skill_id = format!("skill_{}", uuid::Uuid::new_v4());
    let folder = data_root.join("skills").join(&normalized);
    fs::create_dir_all(&folder).await?;
    let skill_file = folder.join("SKILL.md");

    let temporary = folder.join(format!("SKILL.md.tmp-{}", uuid::Uuid::new_v4()));
    fs::write(&temporary, &bytes).await?;
    fs::rename(&temporary, &skill_file).await?;

    let metadata = SkillMetadata {
        id: skill_id,
        name: normalized,
        description,
        source_url: source_url.to_string(),
        file: "SKILL.md".to_string(),
        installed_at: timestamp.clone(),
        updated_at: timestamp,
        enabled: true,
    };
    let metadata_json = serde_json::to_vec_pretty(&metadata)?;
    let metadata_temp = folder.join(format!("metadata.json.tmp-{}", uuid::Uuid::new_v4()));
    fs::write(&metadata_temp, metadata_json).await?;
    fs::rename(&metadata_temp, folder.join("metadata.json")).await?;

    Ok((metadata, skill_file))
}

pub fn normalize_name(name: &str) -> String {
    name.trim()
        .to_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' {
                character
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn first_markdown_description(markdown: &str) -> String {
    markdown
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("# ") && line.len() > 2)
        .map(|line| line.trim_start_matches("# ").trim().to_string())
        .unwrap_or_else(|| "Skill instalada a partir de conteúdo Markdown.".to_string())
}

#[cfg(test)]
mod tests {
    use super::normalize_name;

    #[test]
    fn normalizes_skill_folder_name() {
        assert_eq!(
            normalize_name("  Python / Automation  "),
            "python-automation"
        );
    }
}
