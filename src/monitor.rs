use crate::storage::{json::local_timestamp, Storage};
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTaskSnapshot {
    pub id: String,
    pub parent_task_id: Option<String>,
    pub agent_name: String,
    pub task_type: String,
    pub status: String,
    pub detail: Option<String>,
    pub started_at: String,
    pub completed_at: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolExecutionSnapshot {
    pub id: String,
    pub task_id: Option<String>,
    pub conversation_id: Option<String>,
    pub tool_name: String,
    pub arguments: Option<String>,
    pub status: String,
    pub result: Option<String>,
    pub error: Option<String>,
    pub started_at: String,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitoringSnapshot {
    pub tasks: Vec<AgentTaskSnapshot>,
    pub tools: Vec<ToolExecutionSnapshot>,
    pub events: Vec<serde_json::Value>,
}

pub async fn start_task(
    storage: &Storage,
    parent_task_id: Option<&str>,
    agent_name: &str,
    task_type: &str,
    detail: Option<&str>,
) -> Result<AgentTaskSnapshot> {
    let id = Uuid::new_v4().to_string();
    let timestamp = local_timestamp();
    sqlx::query(
        "INSERT INTO agent_tasks
         (id, parent_task_id, agent_name, task_type, status, detail, started_at)
         VALUES (?1, ?2, ?3, ?4, 'running', ?5, ?6)",
    )
    .bind(&id)
    .bind(parent_task_id)
    .bind(agent_name)
    .bind(task_type)
    .bind(detail)
    .bind(&timestamp)
    .execute(storage.pool())
    .await?;
    get_task(storage, &id).await
}

pub async fn finish_task(
    storage: &Storage,
    task_id: &str,
    status: &str,
    error: Option<&str>,
) -> Result<()> {
    if !matches!(status, "completed" | "failed" | "cancelled") {
        bail!("invalid task status");
    }
    let result = sqlx::query(
        "UPDATE agent_tasks SET status=?1, completed_at=?2, error=?3
         WHERE id=?4 AND status='running'",
    )
    .bind(status)
    .bind(local_timestamp())
    .bind(error)
    .bind(task_id)
    .execute(storage.pool())
    .await?;
    if result.rows_affected() != 1 {
        bail!("agent task is not running");
    }
    Ok(())
}

pub async fn start_tool(
    storage: &Storage,
    task_id: Option<&str>,
    conversation_id: Option<&str>,
    tool_name: &str,
    arguments: Option<&serde_json::Value>,
) -> Result<ToolExecutionSnapshot> {
    let id = Uuid::new_v4().to_string();
    let arguments = arguments.map(serde_json::to_string).transpose()?;
    let timestamp = local_timestamp();
    sqlx::query(
        "INSERT INTO tool_executions
         (id, task_id, conversation_id, tool_name, arguments, status, started_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'running', ?6)",
    )
    .bind(&id)
    .bind(task_id)
    .bind(conversation_id)
    .bind(tool_name)
    .bind(arguments)
    .bind(&timestamp)
    .execute(storage.pool())
    .await?;
    get_tool(storage, &id).await
}

pub async fn finish_tool(
    storage: &Storage,
    execution_id: &str,
    status: &str,
    result: Option<&serde_json::Value>,
    error: Option<&str>,
) -> Result<()> {
    if !matches!(status, "completed" | "failed" | "cancelled") {
        bail!("invalid tool status");
    }
    let result_json = result.map(serde_json::to_string).transpose()?;
    let updated = sqlx::query(
        "UPDATE tool_executions SET status=?1, result=?2, error=?3, completed_at=?4
         WHERE id=?5 AND status IN ('running', 'waiting')",
    )
    .bind(status)
    .bind(result_json)
    .bind(error)
    .bind(local_timestamp())
    .bind(execution_id)
    .execute(storage.pool())
    .await?;
    if updated.rows_affected() != 1 {
        bail!("tool execution is not running");
    }
    Ok(())
}

pub async fn set_tool_status(storage: &Storage, execution_id: &str, status: &str) -> Result<()> {
    if !matches!(status, "running" | "waiting") {
        bail!("invalid active tool status");
    }
    let updated = sqlx::query(
        "UPDATE tool_executions SET status=?1
         WHERE id=?2 AND status IN ('running', 'waiting')",
    )
    .bind(status)
    .bind(execution_id)
    .execute(storage.pool())
    .await?;
    if updated.rows_affected() != 1 {
        bail!("tool execution is not active");
    }
    Ok(())
}

pub async fn snapshot(storage: &Storage) -> Result<MonitoringSnapshot> {
    let task_rows = sqlx::query(
        "SELECT id, parent_task_id, agent_name, task_type, status, detail,
                started_at, completed_at, error
         FROM agent_tasks ORDER BY started_at DESC LIMIT 50",
    )
    .fetch_all(storage.pool())
    .await?;
    let tasks = task_rows
        .into_iter()
        .map(task_from_row)
        .collect::<Result<Vec<_>>>()?;

    let tool_rows = sqlx::query(
        "SELECT id, task_id, conversation_id, tool_name, arguments, status,
                result, error, started_at, completed_at
         FROM tool_executions ORDER BY started_at DESC LIMIT 100",
    )
    .fetch_all(storage.pool())
    .await?;
    let tools = tool_rows
        .into_iter()
        .map(tool_from_row)
        .collect::<Result<Vec<_>>>()?;

    let event_rows = sqlx::query(
        "SELECT id, conversation_id, event_type, details, timestamp
         FROM events ORDER BY timestamp DESC LIMIT 100",
    )
    .fetch_all(storage.pool())
    .await?;
    let events = event_rows
        .into_iter()
        .map(|row| {
            let details: Option<String> = row.try_get("details")?;
            Ok(serde_json::json!({
                "id": row.try_get::<String, _>("id")?,
                "conversation_id": row.try_get::<Option<String>, _>("conversation_id")?,
                "event_type": row.try_get::<String, _>("event_type")?,
                "details": details.and_then(|value| serde_json::from_str(&value).ok())
                    .unwrap_or(serde_json::json!({})),
                "timestamp": row.try_get::<String, _>("timestamp")?
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(MonitoringSnapshot {
        tasks,
        tools,
        events,
    })
}

async fn get_task(storage: &Storage, id: &str) -> Result<AgentTaskSnapshot> {
    let row = sqlx::query(
        "SELECT id, parent_task_id, agent_name, task_type, status, detail,
                started_at, completed_at, error
         FROM agent_tasks WHERE id=?1",
    )
    .bind(id)
    .fetch_optional(storage.pool())
    .await?
    .bail_if_none()?;
    task_from_row(row)
}

async fn get_tool(storage: &Storage, id: &str) -> Result<ToolExecutionSnapshot> {
    let row = sqlx::query(
        "SELECT id, task_id, conversation_id, tool_name, arguments, status,
                result, error, started_at, completed_at
         FROM tool_executions WHERE id=?1",
    )
    .bind(id)
    .fetch_optional(storage.pool())
    .await?
    .bail_if_none()?;
    tool_from_row(row)
}

trait BailIfNone<T> {
    fn bail_if_none(self) -> Result<T>;
}

impl<T> BailIfNone<T> for Option<T> {
    fn bail_if_none(self) -> Result<T> {
        self.ok_or_else(|| anyhow::anyhow!("monitoring record not found"))
    }
}

fn task_from_row(row: sqlx::sqlite::SqliteRow) -> Result<AgentTaskSnapshot> {
    Ok(AgentTaskSnapshot {
        id: row.try_get("id")?,
        parent_task_id: row.try_get("parent_task_id")?,
        agent_name: row.try_get("agent_name")?,
        task_type: row.try_get("task_type")?,
        status: row.try_get("status")?,
        detail: row.try_get("detail")?,
        started_at: row.try_get("started_at")?,
        completed_at: row.try_get("completed_at")?,
        error: row.try_get("error")?,
    })
}

fn tool_from_row(row: sqlx::sqlite::SqliteRow) -> Result<ToolExecutionSnapshot> {
    Ok(ToolExecutionSnapshot {
        id: row.try_get("id")?,
        task_id: row.try_get("task_id")?,
        conversation_id: row.try_get("conversation_id")?,
        tool_name: row.try_get("tool_name")?,
        arguments: row.try_get("arguments")?,
        status: row.try_get("status")?,
        result: row.try_get("result")?,
        error: row.try_get("error")?,
        started_at: row.try_get("started_at")?,
        completed_at: row.try_get("completed_at")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tool_can_wait_for_approval_then_finish_with_a_terminal_status() {
        let data_root =
            std::env::temp_dir().join(format!("tipo-jarvis-monitor-waiting-{}", Uuid::new_v4()));
        let storage = Storage::open(&data_root).await.unwrap();
        let tool = start_tool(
            &storage,
            None,
            None,
            "open_application",
            Some(&serde_json::json!({"name": "Calculator"})),
        )
        .await
        .unwrap();

        set_tool_status(&storage, &tool.id, "waiting")
            .await
            .unwrap();
        assert_eq!(
            get_tool(&storage, &tool.id).await.unwrap().status,
            "waiting"
        );
        finish_tool(
            &storage,
            &tool.id,
            "cancelled",
            None,
            Some("Permission was denied."),
        )
        .await
        .unwrap();
        assert_eq!(
            get_tool(&storage, &tool.id).await.unwrap().status,
            "cancelled"
        );

        storage.close().await;
        tokio::fs::remove_dir_all(data_root).await.unwrap();
    }
}
