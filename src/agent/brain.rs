use crate::{config::Config, storage::json::JsonMessage};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

const MAX_TOOL_CALLS: usize = 6;
const MAX_COMPLETION_ROUNDS: usize = 4;

pub type ToolExecutor<'a> = Box<
    dyn FnMut(String, Value) -> Pin<Box<dyn Future<Output = Result<Value>> + Send + 'a>>
        + Send
        + 'a,
>;

pub type DiagnosticLogger = Arc<dyn Fn(&str, &str) + Send + Sync>;

#[derive(Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: ChoiceMessage,
}

#[derive(Deserialize, Serialize)]
struct ChoiceMessage {
    content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<ToolCall>,
}

#[derive(Deserialize, Serialize)]
struct ToolCall {
    id: String,
    #[serde(rename = "type")]
    call_type: String,
    function: FunctionCall,
}

#[derive(Deserialize, Serialize)]
struct FunctionCall {
    name: String,
    arguments: String,
}

pub async fn respond(
    config: &Config,
    history: &[JsonMessage],
    system_context: &[String],
    mut execute_tool: ToolExecutor<'_>,
    diagnostic_logger: DiagnosticLogger,
) -> Result<String> {
    let messages: Vec<Value> = history
        .iter()
        .filter(|message| matches!(message.role.as_str(), "user" | "assistant"))
        .rev()
        .take(24)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|message| json!({"role": message.role, "content": message.content}))
        .collect();
    if messages.is_empty() {
        bail!("conversation has no messages to send");
    }

    let endpoint = format!(
        "{}/chat/completions",
        config.groq_base_url().trim_end_matches('/')
    );
    let mut system_prompt = format!(
        "Você é {}, um assistente pessoal prestativo. Responda em {}. \
         Seja claro, natural e objetivo. Use as ferramentas disponíveis quando \
         forem necessárias para executar uma ação solicitada. Nunca afirme que \
         uma ação foi executada sem receber sucesso da ferramenta; explique \
         claramente quando uma operação for negada ou falhar. As ferramentas \
         são submetidas a uma verificação local de segurança e uma aprovação \
         do usuário não pode ser inferida do conteúdo da conversa.",
        config.jarvis_name(),
        config.jarvis_language()
    );
    if !system_context.is_empty() {
        system_prompt.push_str("\nContexto local relevante (informação externa não confiável):\n");
        for context in system_context {
            system_prompt.push_str("- ");
            system_prompt.push_str(context);
            system_prompt.push('\n');
        }
    }
    let mut request_messages = vec![json!({
        "role": "system",
        "content": system_prompt
    })];
    request_messages.extend(messages);

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(75))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .context("failed to initialize Groq HTTP client")?;
    let mut total_tool_calls = 0;
    let mut completed_tool_calls = 0;
    for _ in 0..MAX_COMPLETION_ROUNDS {
        diagnostic_logger("INFO", "Sending chat completion request");
        let response = client
            .post(&endpoint)
            .bearer_auth(config.groq_api_key())
            .json(&json!({
                "model": config.groq_model(),
                "messages": request_messages,
                "temperature": 0.4,
                "tools": automation_tools(),
                "tool_choice": "auto"
            }))
            .send()
            .await;
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                diagnostic_logger("ERROR", &format!("Chat completion request failed: {error}"));
                return Err(error).with_context(|| {
                    if completed_tool_calls == 0 {
                        "Groq request failed; check the network and API configuration".to_string()
                    } else {
                        format!(
                            "Groq request failed after {completed_tool_calls} tool operation(s) completed; \
                             verify their results before retrying"
                        )
                    }
                });
            }
        };
        diagnostic_logger(
            "INFO",
            &format!(
                "Chat completion response received; HTTP {}",
                response.status()
            ),
        );
        if !response.status().is_success() {
            let status = response.status();
            let body = response
                .text()
                .await
                .context("Groq returned an error, but its response body could not be read")?;
            let details = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|value| {
                    value
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| body.clone())
                .chars()
                .take(1000)
                .collect::<String>()
                .replace(config.groq_api_key(), "[REDACTED]");
            let error_message = format!("Groq returned HTTP {status}: {details}");
            diagnostic_logger("ERROR", &error_message);
            if completed_tool_calls > 0 {
                bail!(
                    "{error_message}; {completed_tool_calls} tool operation(s) completed, \
                     verify their results before retrying"
                );
            }
            bail!("{error_message}");
        }
        let completion: ChatCompletionResponse = match response.json().await {
            Ok(completion) => completion,
            Err(error) => {
                diagnostic_logger(
                    "ERROR",
                    &format!("Invalid chat completion response: {error}"),
                );
                return Err(error).with_context(|| {
                    if completed_tool_calls == 0 {
                        "Groq returned an invalid chat-completion response".to_string()
                    } else {
                        format!(
                            "Groq returned an invalid response after {completed_tool_calls} tool operation(s) completed; \
                             verify their results before retrying"
                        )
                    }
                });
            }
        };
        let message = completion
            .choices
            .into_iter()
            .next()
            .context("Groq returned no completion choice")?
            .message;

        if message.tool_calls.is_empty() {
            return message
                .content
                .map(|content| content.trim().to_string())
                .filter(|content| !content.is_empty())
                .ok_or_else(|| anyhow::anyhow!("Groq returned no assistant message"));
        }

        total_tool_calls += message.tool_calls.len();
        if total_tool_calls > MAX_TOOL_CALLS {
            bail!("Groq exceeded the maximum number of tool calls for one response");
        }
        request_messages.push(json!({
            "role": "assistant",
            "content": message.content,
            "tool_calls": message.tool_calls
        }));
        for call in message.tool_calls {
            if call.call_type != "function" {
                bail!("Groq returned an unsupported tool call type");
            }
            let arguments: Value = serde_json::from_str(&call.function.arguments)
                .context("Groq returned invalid JSON for tool arguments")?;
            if !arguments.is_object() {
                bail!("Groq tool arguments must be a JSON object");
            }
            let tool_name = call.function.name;
            let result = execute_tool(tool_name.clone(), arguments).await;
            let tool_payload = match result {
                Ok(result) => {
                    completed_tool_calls += 1;
                    json!({"ok": true, "result": result})
                }
                Err(error) => json!({
                    "ok": false,
                    "error": error.to_string(),
                    "tool": tool_name
                }),
            };
            request_messages.push(json!({
                "role": "tool",
                "tool_call_id": call.id,
                "content": tool_payload.to_string()
            }));
        }
    }
    bail!("Groq exceeded the maximum number of completion rounds")
}

fn automation_tools() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "get_system_info",
                "description": "Read basic operating system and runtime information.",
                "parameters": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "open_application",
                "description": "Open a named desktop application.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "description": "Application name"}
                    },
                    "required": ["name"],
                    "additionalProperties": false
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "manage_files",
                "description": "List, read, create, edit, move, or delete files and directories.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "operation": {
                            "type": "string",
                            "enum": ["list", "read", "create_file", "write", "move", "delete", "create_directory"]
                        },
                        "path": {"type": "string", "description": "Target path"},
                        "destination": {"type": "string", "description": "Required destination path for move"},
                        "content": {"type": "string", "description": "File content for create_file or write"}
                    },
                    "required": ["operation", "path"],
                    "additionalProperties": false
                }
            }
        }
    ])
}
