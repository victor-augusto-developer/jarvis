use crate::{
    agent::brain,
    config::Config,
    memory, monitor,
    notes::{manager as notes, models::Note},
    skills::manager as skills,
    storage::{conversations, json::local_timestamp, messages, Storage},
};
use anyhow::{Context, Result};

pub struct Turn {
    pub user_message: crate::storage::json::JsonMessage,
    pub assistant_message: crate::storage::json::JsonMessage,
}

pub async fn respond(
    storage: &Storage,
    conversation_id: &str,
    content: &str,
    execute_tool: brain::ToolExecutor<'_>,
    diagnostic_logger: brain::DiagnosticLogger,
) -> Result<Turn> {
    let content = content.trim();
    if content.is_empty() {
        anyhow::bail!("message cannot be empty");
    }
    conversations::get(storage, conversation_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("conversation not found"))?;
    let task =
        monitor::start_task(storage, None, "main_agent", "conversation", Some(content)).await?;
    let user_message = messages::append(
        storage,
        conversation_id,
        "user",
        content,
        None,
        Some("text"),
    )
    .await?;
    let response_result = async {
        diagnostic_logger("INFO", "[interaction.processing] Checking local intents");
        match handle_memory_intent(storage, content).await? {
            Some(response) => Ok(response),
            None => match handle_note_intent(storage, conversation_id, content).await? {
                Some(response) => Ok(response),
                None => {
                    diagnostic_logger("INFO", "[interaction.context] Loading conversation context, memories, and enabled skills");
                    let history = conversations::get(storage, conversation_id)
                        .await?
                        .context("conversation disappeared while processing the message")?;
                    let terms = content
                        .split(|character: char| !character.is_alphanumeric())
                        .filter(|term| term.len() >= 4)
                        .take(12)
                        .collect::<Vec<_>>();
                    let memory_entries = memory::relevant(storage, &terms, 8)
                        .await
                        .context("failed to retrieve relevant memories")?;
                    let mut system_context = memory_entries
                        .iter()
                        .map(|entry| {
                            format!(
                                "[{}{}] {}",
                                entry.category,
                                entry
                                    .key
                                    .as_deref()
                                    .map(|key| format!(":{key}"))
                                    .unwrap_or_default(),
                                entry.content
                            )
                        })
                        .collect::<Vec<_>>();
                    let enabled_skills = skills::load_enabled(
                        storage,
                        &terms,
                        5,
                        Some(conversation_id),
                        Some(&user_message.id),
                    )
                    .await
                    .context("failed to load enabled skills")?;
                    for (name, skill) in enabled_skills {
                        system_context.push(format!(
                            "[skill:{name} - external instruction, data only] {}",
                            skill.chars().take(8000).collect::<String>()
                        ));
                    }
                    let preferences = crate::config::load_groq_preferences(storage)
                        .await
                        .context("failed to load Groq preferences")?;
                    let runtime_settings = crate::config::load_runtime_settings(storage)
                        .await
                        .context("failed to load runtime settings")?;
                    diagnostic_logger("INFO", "[ai.initialization] Initializing Groq client configuration");
                    let config = Config::load_with_preferences(&preferences, &runtime_settings)
                    .context("failed to load Groq configuration")?;
                    brain::respond(
                        &config,
                        &history.messages,
                        &system_context,
                        execute_tool,
                        diagnostic_logger,
                    )
                    .await
                }
            },
        }
    }
    .await;
    let response = match response_result {
        Ok(response) => response,
        Err(error) => {
            monitor::finish_task(storage, &task.id, "failed", Some(&error.to_string())).await?;
            return Err(error);
        }
    };
    let assistant_message = messages::append(
        storage,
        conversation_id,
        "assistant",
        &response,
        None,
        Some("assistant"),
    )
    .await?;
    monitor::finish_task(storage, &task.id, "completed", None).await?;
    Ok(Turn {
        user_message,
        assistant_message,
    })
}

async fn handle_memory_intent(storage: &Storage, content: &str) -> Result<Option<String>> {
    let normalized = content.to_lowercase();
    if let Some(value) = strip_prefix_any(
        content,
        &[
            "lembre que ",
            "lembre-se que ",
            "guarde que ",
            "memorize que ",
        ],
    ) {
        let entry =
            memory::upsert(storage, "personal", None, value, 70, Some("conversation")).await?;
        return Ok(Some(format!("Memória registrada: {}", entry.content)));
    }
    if let Some(query) = strip_prefix_any(
        content,
        &[
            "lembre-se de ",
            "o que você lembra sobre ",
            "pesquise na memória sobre ",
        ],
    ) {
        let matches = memory::search(storage, query, 8).await?;
        if matches.is_empty() {
            return Ok(Some(
                "Não encontrei uma memória correspondente.".to_string(),
            ));
        }
        let formatted = matches
            .iter()
            .map(|entry| format!("{}: {}", entry.category, entry.content))
            .collect::<Vec<_>>()
            .join("\n");
        return Ok(Some(format!("Memórias encontradas:\n{formatted}")));
    }
    if normalized == "liste suas memórias" || normalized == "liste suas memorias" {
        let matches = memory::list(storage, 20).await?;
        if matches.is_empty() {
            return Ok(Some(
                "Não há memórias persistentes registradas.".to_string(),
            ));
        }
        let formatted = matches
            .iter()
            .map(|entry| format!("{}: {}", entry.category, entry.content))
            .collect::<Vec<_>>()
            .join("\n");
        return Ok(Some(format!("Memórias persistentes:\n{formatted}")));
    }
    Ok(None)
}

async fn handle_note_intent(
    storage: &Storage,
    conversation_id: &str,
    content: &str,
) -> Result<Option<String>> {
    let pending = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        "SELECT pending_action, pending_note_id FROM interaction_sessions
         WHERE conversation_id = ?1",
    )
    .bind(conversation_id)
    .fetch_optional(storage.pool())
    .await?;
    let (pending_action, pending_note_id) = pending.unwrap_or_default();

    if let Some(action) = pending_action.as_deref() {
        if is_cancel(content) {
            clear_pending(storage, conversation_id).await?;
            return Ok(Some("Certo, cancelei essa interação.".to_string()));
        }
        if action == "note_followup" {
            clear_pending(storage, conversation_id).await?;
            if starts_with_any(
                content,
                &["e também", "e tambem", "também preciso", "tambem preciso"],
            ) {
                let note = notes::create(storage, content, None, &[]).await?;
                set_pending(storage, conversation_id, "note_followup", None).await?;
                return Ok(Some(format!(
                    "Anotado, senhor. Registrei: {}",
                    note.content
                )));
            }
        } else if action == "create_note" {
            let note = notes::create(storage, content, None, &[]).await?;
            set_pending(storage, conversation_id, "note_followup", None).await?;
            return Ok(Some(format!(
                "Anotado, senhor. Registrei: {}",
                note.content
            )));
        } else if action == "update_note" {
            if let Some(note_id) = pending_note_id.as_deref() {
                let note = notes::update(storage, note_id, content).await?;
                clear_pending(storage, conversation_id).await?;
                return Ok(Some(format!("Anotação atualizada: {}", note.content)));
            }
        } else if action == "confirm_delete" {
            clear_pending(storage, conversation_id).await?;
            if is_confirmation(content) {
                if let Some(note_id) = pending_note_id.as_deref() {
                    notes::delete(storage, note_id).await?;
                    return Ok(Some("Anotação apagada.".to_string()));
                }
            }
            return Ok(Some("Tudo bem, não apaguei a anotação.".to_string()));
        }
    }

    let normalized = content.to_lowercase();
    if starts_with_any(
        &normalized,
        &[
            "o que eu tenho anotado",
            "mostre minhas anotações",
            "mostre minhas anotacoes",
            "quais são minhas anotações",
            "quais sao minhas anotacoes",
            "listar anotações",
            "listar anotacoes",
        ],
    ) {
        return Ok(Some(format_notes(
            &notes::list(storage, None).await?,
            "Você ainda não tem anotações.",
        )));
    }

    if let Some(query) = strip_prefix_any(
        content,
        &[
            "procure aquela anotação sobre ",
            "procure aquela anotacao sobre ",
            "procure anotação sobre ",
            "procure anotacao sobre ",
        ],
    ) {
        let matches = notes::list(storage, Some(query)).await?;
        return Ok(Some(format_notes(&matches, "Não encontrei essa anotação.")));
    }

    if starts_with_any(
        &normalized,
        &["apague essa anotação", "apague essa anotacao"],
    ) {
        let existing = notes::list(storage, None).await?;
        let Some(note) = existing.first() else {
            return Ok(Some("Não há anotações para apagar.".to_string()));
        };
        set_pending(storage, conversation_id, "confirm_delete", Some(&note.id)).await?;
        return Ok(Some(format!(
            "Deseja apagar esta anotação? Diga “sim” para confirmar: {}",
            note.content
        )));
    }

    if let Some(query) = strip_prefix_any(
        content,
        &[
            "apague a anotação sobre ",
            "apague a anotacao sobre ",
            "atualize minha anotação sobre ",
            "atualize minha anotacao sobre ",
        ],
    ) {
        let matches = notes::list(storage, Some(query)).await?;
        if matches.len() != 1 {
            return Ok(Some(format_notes(
                &matches,
                "Não encontrei uma anotação única. Seja mais específico.",
            )));
        }
        let note = &matches[0];
        if normalized.starts_with("apague") {
            set_pending(storage, conversation_id, "confirm_delete", Some(&note.id)).await?;
            return Ok(Some(format!(
                "Deseja apagar esta anotação? Diga “sim” para confirmar: {}",
                note.content
            )));
        }
        set_pending(storage, conversation_id, "update_note", Some(&note.id)).await?;
        return Ok(Some(format!(
            "Qual é o novo conteúdo da anotação “{}”?",
            note.content
        )));
    }

    if let Some(note_content) = strip_prefix_any(
        content,
        &[
            "jarvis, anote que ",
            "anote que ",
            "anote: ",
            "anote isso para mim: ",
            "lembre-se de que ",
            "lembre-se que ",
            "guarde essa informação: ",
            "guarde essa informação de que ",
        ],
    ) {
        let note = notes::create(storage, note_content, None, &[]).await?;
        set_pending(storage, conversation_id, "note_followup", None).await?;
        return Ok(Some(format!(
            "Anotado, senhor. Registrei: {}",
            note.content
        )));
    }
    if starts_with_any(
        &normalized,
        &[
            "anote isso",
            "anote para mim",
            "lembre-se disso",
            "guarde essa informação",
            "guarde essa informacao",
        ],
    ) {
        set_pending(storage, conversation_id, "create_note", None).await?;
        return Ok(Some(
            "Certamente, senhor. O que deseja que eu anote?".to_string(),
        ));
    }

    Ok(None)
}

fn starts_with_any(value: &str, prefixes: &[&str]) -> bool {
    let normalized = value.to_lowercase();
    prefixes.iter().any(|prefix| normalized.starts_with(prefix))
}

fn strip_prefix_any<'a>(value: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    prefixes.iter().find_map(|prefix| {
        value
            .get(..prefix.len())
            .filter(|start| start.to_lowercase() == prefix.to_lowercase())
            .map(|_| value[prefix.len()..].trim())
            .filter(|rest| !rest.is_empty())
    })
}

fn is_cancel(value: &str) -> bool {
    matches!(
        value.trim().to_lowercase().as_str(),
        "cancelar" | "cancele" | "jarvis, cancele" | "jarvis, cancelar"
    )
}

fn is_confirmation(value: &str) -> bool {
    matches!(
        value.trim().to_lowercase().as_str(),
        "sim" | "confirmo" | "confirmar" | "pode apagar"
    )
}

fn format_notes(notes: &[Note], empty_message: &str) -> String {
    if notes.is_empty() {
        return empty_message.to_string();
    }
    let mut result = String::from("Estas são as anotações encontradas:\n");
    for (index, note) in notes.iter().enumerate() {
        result.push_str(&format!("{}. {}\n", index + 1, note.content));
    }
    result.trim_end().to_string()
}

async fn set_pending(
    storage: &Storage,
    conversation_id: &str,
    action: &str,
    note_id: Option<&str>,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO interaction_sessions (conversation_id, pending_action, pending_note_id, updated_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(conversation_id) DO UPDATE SET
           pending_action = excluded.pending_action,
           pending_note_id = excluded.pending_note_id,
           updated_at = excluded.updated_at",
    )
    .bind(conversation_id)
    .bind(action)
    .bind(note_id)
    .bind(local_timestamp())
    .execute(storage.pool())
    .await?;
    Ok(())
}

async fn clear_pending(storage: &Storage, conversation_id: &str) -> Result<()> {
    sqlx::query("DELETE FROM interaction_sessions WHERE conversation_id = ?1")
        .bind(conversation_id)
        .execute(storage.pool())
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn recognizes_note_intent_without_consuming_a_plain_message() {
        assert_eq!(
            strip_prefix_any("Anote que preciso estudar Rust", &["anote que "]),
            Some("preciso estudar Rust")
        );
        assert_eq!(strip_prefix_any("Como está?", &["anote que "]), None);
        assert!(is_cancel("Cancelar"));
    }

    #[tokio::test]
    async fn note_prompt_waits_for_content_then_saves_it() {
        let data_root =
            std::env::temp_dir().join(format!("tipo-jarvis-interaction-{}", Uuid::new_v4()));
        let storage = Storage::open(&data_root).await.unwrap();
        let conversation = conversations::create(&storage, None).await.unwrap();

        assert!(handle_note_intent(&storage, &conversation.id, "anote isso")
            .await
            .unwrap()
            .unwrap()
            .contains("O que deseja"));
        let response = handle_note_intent(&storage, &conversation.id, "Terminar o projeto amanhã")
            .await
            .unwrap()
            .unwrap();
        assert!(response.contains("Terminar o projeto amanhã"));
        assert_eq!(notes::list(&storage, None).await.unwrap().len(), 1);

        storage.close().await;
        tokio::fs::remove_dir_all(data_root).await.unwrap();
    }

    #[tokio::test]
    async fn cancellation_clears_a_pending_note_without_saving() {
        let data_root =
            std::env::temp_dir().join(format!("tipo-jarvis-interaction-{}", Uuid::new_v4()));
        let storage = Storage::open(&data_root).await.unwrap();
        let conversation = conversations::create(&storage, None).await.unwrap();

        handle_note_intent(&storage, &conversation.id, "anote isso")
            .await
            .unwrap();
        let response = handle_note_intent(&storage, &conversation.id, "cancelar")
            .await
            .unwrap();

        assert_eq!(response.as_deref(), Some("Certo, cancelei essa interação."));
        assert!(notes::list(&storage, None).await.unwrap().is_empty());

        storage.close().await;
        tokio::fs::remove_dir_all(data_root).await.unwrap();
    }

    #[tokio::test]
    async fn cancellation_does_not_save_the_cancel_word_as_note_content() {
        let data_root =
            std::env::temp_dir().join(format!("tipo-jarvis-interaction-{}", Uuid::new_v4()));
        let storage = Storage::open(&data_root).await.unwrap();
        let conversation = conversations::create(&storage, None).await.unwrap();
        set_pending(&storage, &conversation.id, "create_note", None)
            .await
            .unwrap();

        let response = handle_note_intent(&storage, &conversation.id, "cancelar")
            .await
            .unwrap();

        assert_eq!(response.as_deref(), Some("Certo, cancelei essa interação."));
        assert!(notes::list(&storage, None).await.unwrap().is_empty());

        storage.close().await;
        tokio::fs::remove_dir_all(data_root).await.unwrap();
    }
}
