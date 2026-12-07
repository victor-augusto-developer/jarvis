use crate::config::Config;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedTask {
    pub role: String,
    pub objective: String,
}

pub async fn plan(config: &Config, objective: &str) -> Result<Vec<PlannedTask>> {
    let endpoint = format!(
        "{}/chat/completions",
        config.groq_base_url().trim_end_matches('/')
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .context("failed to initialize subagent planner")?;
    let response = client
        .post(endpoint)
        .bearer_auth(config.groq_api_key())
        .json(&serde_json::json!({
            "model": config.groq_model(),
            "temperature": 0.2,
            "response_format": {"type": "json_object"},
            "messages": [
                {"role":"system","content":"Você planeja tarefas em português brasileiro. Retorne JSON válido no formato {\"tasks\":[{\"role\":\"research|coding|system|planning|analysis\",\"objective\":\"...\"}]}. Use no máximo 4 tarefas independentes. Não use markdown."},
                {"role":"user","content": objective}
            ]
        }))
        .send()
        .await
        .context("subagent planner request failed")?;
    if !response.status().is_success() {
        anyhow::bail!("subagent planner returned HTTP {}", response.status());
    }
    let value: serde_json::Value = response
        .json()
        .await
        .context("subagent planner returned invalid JSON")?;
    let content = value
        .pointer("/choices/0/message/content")
        .and_then(serde_json::Value::as_str)
        .context("subagent planner returned no content")?;
    let parsed: serde_json::Value =
        serde_json::from_str(content).context("subagent planner response is not valid JSON")?;
    let mut tasks = parsed
        .get("tasks")
        .and_then(serde_json::Value::as_array)
        .context("subagent planner did not return a tasks array")?
        .iter()
        .take(4)
        .filter_map(|task| {
            let role = task.get("role")?.as_str()?.trim();
            let objective = task.get("objective")?.as_str()?.trim();
            if role.is_empty() || objective.is_empty() {
                return None;
            }
            if !matches!(
                role,
                "research" | "coding" | "system" | "planning" | "analysis"
            ) {
                return None;
            }
            Some(PlannedTask {
                role: role.to_string(),
                objective: objective.to_string(),
            })
        })
        .collect::<Vec<_>>();
    if tasks.is_empty() {
        anyhow::bail!("subagent planner produced no valid tasks");
    }
    tasks.dedup_by(|left, right| left.role == right.role && left.objective == right.objective);
    Ok(tasks)
}
