use crate::config::Config;
use anyhow::{Context, Result};
use serde_json::Value;
use std::time::Duration;

pub async fn execute(config: &Config, role: &str, objective: &str) -> Result<String> {
    let role = match role {
        "research" => "Pesquisador técnico",
        "coding" => "Especialista em código",
        "system" => "Especialista em sistema local",
        "planning" => "Planejador",
        "analysis" => "Analista",
        _ => anyhow::bail!("unknown subagent role"),
    };
    let endpoint = format!(
        "{}/chat/completions",
        config.groq_base_url().trim_end_matches('/')
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .context("failed to initialize subagent executor")?;
    let response = client
        .post(endpoint)
        .bearer_auth(config.groq_api_key())
        .json(&serde_json::json!({
            "model": config.groq_model(),
            "temperature": 0.3,
            "messages": [
                {"role":"system","content":format!("Você é um subagente {role}. Execute somente análise textual baseada na tarefa. Não execute comandos, não solicite permissões e não afirme ações não realizadas.")},
                {"role":"user","content":objective}
            ]
        }))
        .send()
        .await
        .context("subagent execution request failed")?;
    if !response.status().is_success() {
        anyhow::bail!("subagent returned HTTP {}", response.status());
    }
    let value: Value = response
        .json()
        .await
        .context("subagent returned invalid JSON")?;
    value
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|content| !content.is_empty())
        .map(str::to_string)
        .context("subagent returned no result")
}
