use crate::security::models::{Capability, Operation};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};
use tokio::{
    io::AsyncWriteExt,
    process::Command,
    time::{timeout, Duration},
};

pub async fn describe_operation(tool: &str, arguments: &Value) -> Result<(Operation, String)> {
    let arguments = arguments
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("tool arguments must be a JSON object"))?;
    match tool {
        "get_system_info" => Ok((Operation::SystemInfo, "system".to_string())),
        "open_application" => {
            let name = string_argument(arguments, "name")?;
            Ok((Operation::OpenApplication, name))
        }
        "manage_files" => {
            let operation = string_argument(arguments, "operation")?;
            let path = resolve_resource_path(&string_argument(arguments, "path")?).await?;
            let classified = match operation.as_str() {
                "list" => Operation::ListDirectory,
                "read" => Operation::ReadFile,
                "create_file" => Operation::CreateFile,
                "write" => Operation::EditFile,
                "move" => Operation::RenameFile,
                "delete" => Operation::DeleteFile,
                "create_directory" => Operation::CreateDirectory,
                _ => bail!("unsupported file operation: {operation}"),
            };
            if operation == "move" {
                let destination =
                    resolve_resource_path(&string_argument(arguments, "destination")?).await?;
                Ok((classified, format!("{path} -> {destination}")))
            } else {
                Ok((classified, path))
            }
        }
        _ => bail!("unknown automation tool: {tool}"),
    }
}

pub async fn dispatch(
    script: &Path,
    tool: &str,
    arguments: Value,
    capability: Capability,
    capability_key: &str,
) -> Result<Value> {
    let mut command = if cfg!(target_os = "windows") {
        Command::new("python")
    } else {
        Command::new("python3")
    };
    command
        .arg(script)
        .env("JARVIS_CAPABILITY_KEY", capability_key)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = command
        .spawn()
        .context("failed to start Python automation")?;
    let request = json!({
        "operation_id": capability.claims.id,
        "tool": tool,
        "arguments": arguments,
        "capability": capability
    });
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("Python automation stdin was not available"))?;
    stdin.write_all(&serde_json::to_vec(&request)?).await?;
    stdin.write_all(b"\n").await?;
    drop(stdin);

    let output = timeout(Duration::from_secs(60), child.wait_with_output())
        .await
        .context("Python automation timed out")?
        .context("failed while waiting for Python automation")?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        bail!(
            "Python automation exited unsuccessfully: {}",
            message.trim()
        );
    }
    let response: Value = serde_json::from_slice(&output.stdout)
        .context("Python automation returned invalid JSON")?;
    if response.get("operation_id").and_then(Value::as_str) != Some(capability.claims.id.as_str()) {
        bail!("Python automation returned a mismatched operation id");
    }
    if response.get("status").and_then(Value::as_str) != Some("success") {
        bail!(
            "Python automation failed: {}",
            response
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown automation error")
        );
    }
    Ok(response.get("result").cloned().unwrap_or(Value::Null))
}

fn string_argument(arguments: &serde_json::Map<String, Value>, name: &str) -> Result<String> {
    let value = arguments
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| anyhow::anyhow!("tool argument '{name}' is required"))?;
    Ok(value.to_string())
}

async fn resolve_resource_path(raw: &str) -> Result<String> {
    let expanded = expand_home(raw);
    let path = PathBuf::from(expanded);
    let absolute = if path.is_absolute() {
        path
    } else {
        std::env::current_dir()?.join(path)
    };
    let normalized = lexical_normalize(&absolute)?;
    let mut candidate = normalized.as_path();
    loop {
        if tokio::fs::try_exists(candidate).await? {
            let canonical = tokio::fs::canonicalize(candidate).await?;
            let mut resolved = canonical;
            if let Ok(suffix) = normalized.strip_prefix(candidate) {
                if !suffix.as_os_str().is_empty() {
                    resolved.push(suffix);
                }
            }
            return Ok(resolved.to_string_lossy().to_string());
        }
        candidate = candidate
            .parent()
            .ok_or_else(|| anyhow::anyhow!("path has no existing parent"))?;
    }
}

fn expand_home(raw: &str) -> PathBuf {
    if raw == "~" || raw.starts_with("~/") || raw.starts_with("~\\") {
        if let Some(home) = std::env::var_os(if cfg!(target_os = "windows") {
            "USERPROFILE"
        } else {
            "HOME"
        }) {
            let suffix = raw.strip_prefix('~').unwrap_or_default();
            return PathBuf::from(home).join(suffix.trim_start_matches(['/', '\\']));
        }
    }
    PathBuf::from(raw)
}

fn lexical_normalize(path: &Path) -> Result<PathBuf> {
    let mut output = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !output.pop() {
                    bail!("path escapes the filesystem root");
                }
            }
            other => output.push(other.as_os_str()),
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn file_operations_have_distinct_scoped_operation_descriptors() {
        let arguments = json!({"operation":"read", "path":"src/main.rs"});
        let (operation, resource) = describe_operation("manage_files", &arguments)
            .await
            .unwrap();
        assert_eq!(operation, Operation::ReadFile);
        assert!(resource.ends_with("/src/main.rs"));

        let edit = json!({"operation":"write", "path":"src/main.rs", "content":"x"});
        let (operation, _) = describe_operation("manage_files", &edit).await.unwrap();
        assert_eq!(operation, Operation::EditFile);
    }

    #[tokio::test]
    async fn move_capability_covers_both_source_and_destination() {
        let arguments =
            json!({"operation":"move", "path":"src/main.rs", "destination":"target/main.rs"});
        let (operation, resource) = describe_operation("manage_files", &arguments)
            .await
            .unwrap();
        assert_eq!(operation, Operation::RenameFile);
        assert!(resource.contains(" -> "));
    }
}
