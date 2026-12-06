use super::models::{
    Authorization, Capability, CapabilityClaims, Operation, OperationRequest, PermissionGrant,
    PermissionRequest, PermissionScope, Risk, SecurityAuditEntry, SecurityMode,
};
use crate::storage::{json::local_timestamp, Storage};
use anyhow::{bail, Context, Result};
use chrono::{Duration, Utc};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use sqlx::{sqlite::SqliteRow, Row};
use std::path::{Component, Path};
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;
const MAX_PENDING_PERMISSION_REQUESTS: i64 = 64;

pub struct PermissionManager {
    session_id: String,
    capability_key: [u8; 32],
}

impl Default for PermissionManager {
    fn default() -> Self {
        let mut capability_key = [0; 32];
        capability_key[..16].copy_from_slice(Uuid::new_v4().as_bytes());
        capability_key[16..].copy_from_slice(Uuid::new_v4().as_bytes());
        Self {
            session_id: Uuid::new_v4().to_string(),
            capability_key,
        }
    }
}

impl PermissionManager {
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn capability_key_hex(&self) -> String {
        hex_encode(&self.capability_key)
    }

    pub async fn mode(&self, storage: &Storage) -> Result<SecurityMode> {
        let value: String = sqlx::query_scalar("SELECT mode FROM security_settings WHERE id = 1")
            .fetch_one(storage.pool())
            .await?;
        SecurityMode::parse(&value)
    }

    pub async fn set_mode(&self, storage: &Storage, mode: SecurityMode) -> Result<()> {
        let timestamp = local_timestamp();
        let mut transaction = storage.pool().begin().await?;
        sqlx::query(
            "INSERT INTO security_settings (id, mode, updated_at) VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET mode = excluded.mode, updated_at = excluded.updated_at",
        )
        .bind(mode.as_str())
        .bind(&timestamp)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO security_audit_logs
             (id, agent_id, task_id, operation, resource, mode, decision, result, created_at)
             VALUES (?1, 'user', 'settings', 'modify_settings', 'security_mode', ?2,
                     'mode_changed', 'success', ?3)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(mode.as_str())
        .bind(timestamp)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    pub async fn authorize(
        &self,
        storage: &Storage,
        request: &OperationRequest,
    ) -> Result<Authorization> {
        let mut verified_request = request.clone();
        verified_request.risk = classify_risk(request.operation, &request.resource);
        validate_request(&verified_request)?;
        let request = &verified_request;
        if is_sensitive_resource(&request.resource) {
            self.audit(
                storage,
                request,
                "denied_sensitive_resource",
                None,
                Some("Sensitive resources are blocked."),
            )
            .await?;
            return Ok(Authorization::Denied(
                "O acesso a arquivos de credenciais e dados protegidos está bloqueado.".to_string(),
            ));
        }

        let mode = self.mode(storage).await?;
        if mode == SecurityMode::ReadOnly {
            if !request.operation.is_read_only() {
                self.audit(storage, request, "denied_read_only_mode", None, None)
                    .await?;
                return Ok(Authorization::Denied(
                    "O modo Somente leitura bloqueia esta operação.".to_string(),
                ));
            }
            if !self.is_trusted_resource(storage, request).await? {
                self.audit(storage, request, "denied_untrusted_resource", None, None)
                    .await?;
                return Ok(Authorization::Denied(
                    "O recurso não está em um local confiável autorizado.".to_string(),
                ));
            }
            let capability = self.issue_capability(request.operation, &request.resource);
            self.audit(storage, request, "allowed_read_only", None, None)
                .await?;
            return Ok(Authorization::Granted {
                permission_id: None,
                capability,
            });
        }

        let force_confirmation =
            request.operation.requires_explicit_confirmation() || request.risk == Risk::Critical;
        if let Some(grant) = self.find_grant(storage, request).await? {
            if !force_confirmation || grant.scope == PermissionScope::SingleOperation {
                if grant.scope == PermissionScope::SingleOperation
                    && !self.consume_grant(storage, &grant.id).await?
                {
                    self.audit(
                        storage,
                        request,
                        "denied_grant_already_used",
                        Some(&grant.id),
                        None,
                    )
                    .await?;
                    return Ok(Authorization::Denied(
                        "A autorização de uso único já foi consumida.".to_string(),
                    ));
                }
                let capability = self.issue_capability(request.operation, &request.resource);
                self.audit(storage, request, "allowed_by_grant", Some(&grant.id), None)
                    .await?;
                return Ok(Authorization::Granted {
                    permission_id: Some(grant.id),
                    capability,
                });
            }
        }

        let must_prompt = mode == SecurityMode::Interactive
            || force_confirmation
            || request.risk == Risk::Critical;
        if mode == SecurityMode::FullAutonomy && !must_prompt {
            let capability = self.issue_capability(request.operation, &request.resource);
            self.audit(storage, request, "allowed_full_autonomy", None, None)
                .await?;
            return Ok(Authorization::Granted {
                permission_id: None,
                capability,
            });
        }

        let prompt = self.create_request(storage, request).await?;
        Ok(Authorization::RequiresApproval(prompt))
    }

    pub async fn decide_request(
        &self,
        storage: &Storage,
        request_id: &str,
        allow: bool,
        scope: Option<PermissionScope>,
    ) -> Result<Option<PermissionGrant>> {
        let mut transaction = storage.pool().begin().await?;
        let row = sqlx::query(
            "SELECT id, agent_id, task_id, conversation_id, operation, resource,
                    reason, risk, status, created_at
             FROM permission_requests WHERE id = ?1",
        )
        .bind(request_id)
        .fetch_optional(&mut *transaction)
        .await?
        .ok_or_else(|| anyhow::anyhow!("permission request not found"))?;
        let request = permission_request_from_row(row)?;
        if request.status != "pending" {
            bail!("permission request has already been resolved");
        }

        let timestamp = local_timestamp();
        let permission = if allow {
            let scope = scope.context("an approval scope is required")?;
            if (request.operation.requires_explicit_confirmation()
                || request.risk == Risk::Critical)
                && scope != PermissionScope::SingleOperation
            {
                bail!("critical operations can only receive one-operation approval");
            }
            let id = Uuid::new_v4().to_string();
            let expires_at = (scope == PermissionScope::SingleOperation)
                .then(|| (Utc::now() + Duration::minutes(5)).to_rfc3339());
            let task_id = matches!(
                scope,
                PermissionScope::SingleOperation | PermissionScope::Task
            )
            .then_some(request.task_id.clone());
            let session_id = (scope == PermissionScope::Session).then(|| self.session_id.clone());
            sqlx::query(
                "INSERT INTO permissions
                 (id, operation, resource, scope, task_id, session_id, expires_at, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )
            .bind(&id)
            .bind(request.operation.as_str())
            .bind(&request.resource)
            .bind(scope.as_str())
            .bind(task_id)
            .bind(session_id)
            .bind(&expires_at)
            .bind(&timestamp)
            .execute(&mut *transaction)
            .await?;
            Some(PermissionGrant {
                id,
                operation: request.operation,
                resource: request.resource.clone(),
                scope,
                task_id: matches!(
                    scope,
                    PermissionScope::SingleOperation | PermissionScope::Task
                )
                .then_some(request.task_id.clone()),
                expires_at,
                created_at: timestamp.clone(),
            })
        } else {
            None
        };

        let updated = sqlx::query(
            "UPDATE permission_requests SET status = ?1, resolved_at = ?2
             WHERE id = ?3 AND status = 'pending'",
        )
        .bind(if allow { "approved" } else { "denied" })
        .bind(&timestamp)
        .bind(request_id)
        .execute(&mut *transaction)
        .await?;
        if updated.rows_affected() != 1 {
            bail!("permission request was resolved concurrently");
        }
        sqlx::query(
            "INSERT INTO permission_decisions
             (id, request_id, decision, scope, permission_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(request_id)
        .bind(if allow { "allowed" } else { "denied" })
        .bind(scope.map(PermissionScope::as_str))
        .bind(permission.as_ref().map(|grant| grant.id.as_str()))
        .bind(&timestamp)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(
            "INSERT INTO security_audit_logs
             (id, agent_id, task_id, conversation_id, operation, resource, mode,
              authorization_id, decision, result, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6,
                     (SELECT mode FROM security_settings WHERE id = 1), ?7, ?8, ?9, ?10)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&request.agent_id)
        .bind(&request.task_id)
        .bind(&request.conversation_id)
        .bind(request.operation.as_str())
        .bind(&request.resource)
        .bind(permission.as_ref().map(|grant| grant.id.as_str()))
        .bind(if allow { "user_allowed" } else { "user_denied" })
        .bind(if allow { "approved" } else { "blocked" })
        .bind(&timestamp)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(permission)
    }

    pub async fn revoke(&self, storage: &Storage, permission_id: &str) -> Result<()> {
        let result = sqlx::query("UPDATE permissions SET active = 0 WHERE id = ?1 AND active = 1")
            .bind(permission_id)
            .execute(storage.pool())
            .await?;
        if result.rows_affected() == 0 {
            bail!("active permission not found");
        }
        let mode = self.mode(storage).await?;
        sqlx::query(
            "INSERT INTO security_audit_logs
             (id, agent_id, task_id, operation, resource, mode, decision, result, created_at)
             VALUES (?1, 'user', 'settings', 'modify_settings', ?2, ?3,
                     'permission_revoked', 'success', ?4)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(permission_id)
        .bind(mode.as_str())
        .bind(local_timestamp())
        .execute(storage.pool())
        .await?;
        Ok(())
    }

    pub async fn cancel_request(&self, storage: &Storage, request_id: &str) -> Result<()> {
        let result = sqlx::query(
            "UPDATE permission_requests SET status = 'cancelled', resolved_at = ?1
             WHERE id = ?2 AND status = 'pending'",
        )
        .bind(local_timestamp())
        .bind(request_id)
        .execute(storage.pool())
        .await?;
        if result.rows_affected() == 0 {
            bail!("pending permission request not found");
        }
        Ok(())
    }

    pub async fn reset(&self, storage: &Storage) -> Result<()> {
        let mut transaction = storage.pool().begin().await?;
        sqlx::query("UPDATE permissions SET active = 0 WHERE active = 1")
            .execute(&mut *transaction)
            .await?;
        sqlx::query("DELETE FROM trusted_resources")
            .execute(&mut *transaction)
            .await?;
        sqlx::query(
            "UPDATE permission_requests SET status = 'cancelled', resolved_at = ?1
             WHERE status = 'pending'",
        )
        .bind(local_timestamp())
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    pub async fn add_trusted_root(&self, storage: &Storage, path: &Path) -> Result<String> {
        let path = tokio::fs::canonicalize(path)
            .await
            .context("trusted location must exist")?;
        if !path.is_dir() {
            bail!("trusted location must be a directory");
        }
        let path_string = path.to_string_lossy().to_string();
        if is_sensitive_resource(&path_string) {
            bail!("credential and protected-data locations cannot be trusted");
        }
        sqlx::query(
            "INSERT INTO trusted_resources (id, path, created_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(path) DO NOTHING",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&path_string)
        .bind(local_timestamp())
        .execute(storage.pool())
        .await?;
        Ok(path_string)
    }

    pub async fn remove_trusted_root(&self, storage: &Storage, path: &str) -> Result<()> {
        let result = sqlx::query("DELETE FROM trusted_resources WHERE path = ?1")
            .bind(path)
            .execute(storage.pool())
            .await?;
        if result.rows_affected() == 0 {
            bail!("trusted location not found");
        }
        Ok(())
    }

    pub async fn trusted_roots(&self, storage: &Storage) -> Result<Vec<String>> {
        Ok(
            sqlx::query_scalar("SELECT path FROM trusted_resources ORDER BY path")
                .fetch_all(storage.pool())
                .await?,
        )
    }

    pub async fn pending_requests(&self, storage: &Storage) -> Result<Vec<PermissionRequest>> {
        let rows = sqlx::query(
            "SELECT id, agent_id, task_id, conversation_id, operation, resource,
                    reason, risk, status, created_at
             FROM permission_requests WHERE status = 'pending' ORDER BY created_at",
        )
        .fetch_all(storage.pool())
        .await?;
        rows.into_iter().map(permission_request_from_row).collect()
    }

    pub async fn grants(&self, storage: &Storage) -> Result<Vec<PermissionGrant>> {
        let rows = sqlx::query(
            "SELECT id, operation, resource, scope, task_id, expires_at, created_at
             FROM permissions WHERE active = 1 ORDER BY created_at DESC",
        )
        .fetch_all(storage.pool())
        .await?;
        rows.into_iter().map(permission_grant_from_row).collect()
    }

    pub async fn audit_history(&self, storage: &Storage) -> Result<Vec<SecurityAuditEntry>> {
        let rows = sqlx::query(
            "SELECT id, agent_id, task_id, conversation_id, operation, resource, mode,
                    authorization_id, decision, result, error, created_at
             FROM security_audit_logs ORDER BY created_at DESC LIMIT 100",
        )
        .fetch_all(storage.pool())
        .await?;
        rows.into_iter().map(audit_from_row).collect()
    }

    pub async fn cancel_stale_requests(&self, storage: &Storage) -> Result<()> {
        sqlx::query(
            "UPDATE permission_requests SET status = 'cancelled', resolved_at = ?1
             WHERE status = 'pending'",
        )
        .bind(local_timestamp())
        .execute(storage.pool())
        .await?;
        Ok(())
    }

    pub async fn record_result(
        &self,
        storage: &Storage,
        request: &OperationRequest,
        permission_id: Option<&str>,
        result: Result<()>,
    ) -> Result<()> {
        let mode = self.mode(storage).await?;
        sqlx::query(
            "INSERT INTO security_audit_logs
             (id, agent_id, task_id, conversation_id, operation, resource, mode,
              authorization_id, decision, result, error, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'executed', ?9, ?10, ?11)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&request.agent_id)
        .bind(&request.task_id)
        .bind(&request.conversation_id)
        .bind(request.operation.as_str())
        .bind(&request.resource)
        .bind(mode.as_str())
        .bind(permission_id)
        .bind(if result.is_ok() { "success" } else { "error" })
        .bind(result.as_ref().err().map(|error| error.to_string()))
        .bind(local_timestamp())
        .execute(storage.pool())
        .await?;
        Ok(())
    }

    fn issue_capability(&self, operation: Operation, resource: &str) -> Capability {
        let claims = CapabilityClaims {
            id: Uuid::new_v4().to_string(),
            operation: operation.as_str().to_string(),
            resource: resource.to_string(),
            expires_at: (Utc::now() + Duration::seconds(30)).timestamp(),
        };
        let payload = serde_json::to_vec(&claims).expect("serializing fixed capability claims");
        let mut mac = HmacSha256::new_from_slice(&self.capability_key)
            .expect("HMAC accepts keys of any length");
        mac.update(&payload);
        Capability {
            claims,
            signature: hex_encode(&mac.finalize().into_bytes()),
        }
    }

    async fn create_request(
        &self,
        storage: &Storage,
        request: &OperationRequest,
    ) -> Result<PermissionRequest> {
        let id = Uuid::new_v4().to_string();
        let created_at = local_timestamp();
        let inserted = sqlx::query(
            "INSERT INTO permission_requests
             (id, agent_id, task_id, conversation_id, operation, resource, reason, risk,
              status, created_at)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', ?9
             WHERE (SELECT COUNT(*) FROM permission_requests WHERE status = 'pending') < ?10",
        )
        .bind(&id)
        .bind(&request.agent_id)
        .bind(&request.task_id)
        .bind(&request.conversation_id)
        .bind(request.operation.as_str())
        .bind(&request.resource)
        .bind(&request.reason)
        .bind(request.risk.as_str())
        .bind(&created_at)
        .bind(MAX_PENDING_PERMISSION_REQUESTS)
        .execute(storage.pool())
        .await?;
        if inserted.rows_affected() != 1 {
            bail!("too many pending permission requests (limit {MAX_PENDING_PERMISSION_REQUESTS})");
        }
        self.audit(storage, request, "approval_requested", None, None)
            .await?;
        Ok(PermissionRequest {
            id,
            agent_id: request.agent_id.clone(),
            task_id: request.task_id.clone(),
            conversation_id: request.conversation_id.clone(),
            operation: request.operation,
            resource: request.resource.clone(),
            reason: request.reason.clone(),
            risk: request.risk,
            status: "pending".to_string(),
            created_at,
        })
    }

    async fn is_trusted_resource(
        &self,
        storage: &Storage,
        request: &OperationRequest,
    ) -> Result<bool> {
        if request.operation == Operation::SystemInfo {
            return Ok(true);
        }
        let resource = Path::new(&request.resource);
        let roots: Vec<String> = sqlx::query_scalar("SELECT path FROM trusted_resources")
            .fetch_all(storage.pool())
            .await?;
        Ok(roots
            .iter()
            .any(|root| resource.starts_with(Path::new(root))))
    }

    async fn find_grant(
        &self,
        storage: &Storage,
        request: &OperationRequest,
    ) -> Result<Option<PermissionGrant>> {
        let rows = sqlx::query(
            "SELECT id, operation, resource, scope, task_id, session_id,
                    expires_at, created_at
             FROM permissions WHERE active = 1 AND operation = ?1 AND resource = ?2
             ORDER BY created_at DESC",
        )
        .bind(request.operation.as_str())
        .bind(&request.resource)
        .fetch_all(storage.pool())
        .await?;
        for row in rows {
            let scope = PermissionScope::parse(&row.try_get::<String, _>("scope")?)?;
            let valid_scope = match scope {
                PermissionScope::SingleOperation | PermissionScope::Task => {
                    row.try_get::<Option<String>, _>("task_id")?.as_deref()
                        == Some(request.task_id.as_str())
                }
                PermissionScope::Session => {
                    row.try_get::<Option<String>, _>("session_id")?.as_deref()
                        == Some(self.session_id.as_str())
                }
                PermissionScope::Permanent => true,
            };
            if !valid_scope {
                continue;
            }
            let expires_at: Option<String> = row.try_get("expires_at")?;
            if expires_at.as_deref().is_some_and(|value| {
                chrono::DateTime::parse_from_rfc3339(value)
                    .map(|expiration| expiration <= Utc::now())
                    .unwrap_or(true)
            }) {
                sqlx::query("UPDATE permissions SET active = 0 WHERE id = ?1")
                    .bind(row.try_get::<String, _>("id")?)
                    .execute(storage.pool())
                    .await?;
                continue;
            }
            return Ok(Some(permission_grant_from_row(row)?));
        }
        Ok(None)
    }

    async fn consume_grant(&self, storage: &Storage, id: &str) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE permissions SET active = 0, used_at = ?1
             WHERE id = ?2 AND active = 1 AND scope = 'single_operation'",
        )
        .bind(local_timestamp())
        .bind(id)
        .execute(storage.pool())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    async fn audit(
        &self,
        storage: &Storage,
        request: &OperationRequest,
        decision: &str,
        authorization_id: Option<&str>,
        error: Option<&str>,
    ) -> Result<()> {
        let mode = self.mode(storage).await?;
        sqlx::query(
            "INSERT INTO security_audit_logs
             (id, agent_id, task_id, conversation_id, operation, resource, mode,
              authorization_id, decision, result, error, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(&request.agent_id)
        .bind(&request.task_id)
        .bind(&request.conversation_id)
        .bind(request.operation.as_str())
        .bind(&request.resource)
        .bind(mode.as_str())
        .bind(authorization_id)
        .bind(decision)
        .bind(if decision.starts_with("allowed") {
            "authorized"
        } else {
            "blocked"
        })
        .bind(error)
        .bind(local_timestamp())
        .execute(storage.pool())
        .await?;
        Ok(())
    }
}

fn validate_request(request: &OperationRequest) -> Result<()> {
    if request.agent_id.trim().is_empty()
        || request.task_id.trim().is_empty()
        || request.resource.trim().is_empty()
        || request.reason.trim().is_empty()
    {
        bail!("agent, task, resource and reason are required");
    }
    if request.reason.len() > 2000 || request.resource.len() > 4096 {
        bail!("permission request fields exceed their size limits");
    }
    Ok(())
}

fn classify_risk(operation: Operation, resource: &str) -> Risk {
    if is_sensitive_resource(resource)
        || (!operation.is_read_only() && is_protected_system_path(resource))
    {
        return Risk::Critical;
    }
    match operation {
        Operation::SystemInfo
        | Operation::ReadFile
        | Operation::ListDirectory
        | Operation::SearchFiles
        | Operation::QueryProcesses => Risk::Low,
        Operation::CreateFile
        | Operation::EditFile
        | Operation::RenameFile
        | Operation::CreateDirectory
        | Operation::OpenApplication
        | Operation::CloseApplication => Risk::Medium,
        Operation::DeleteFile | Operation::ExecuteScript | Operation::TerminateProcess => {
            Risk::High
        }
        Operation::ModifySettings | Operation::InstallProgram => Risk::Critical,
    }
}

fn is_protected_system_path(resource: &str) -> bool {
    let normalized = resource.replace('\\', "/").to_ascii_lowercase();
    normalized.split('/').any(|component| {
        matches!(
            component,
            "system32"
                | "windows"
                | "program files"
                | "program files (x86)"
                | "etc"
                | "boot"
                | "usr"
                | "bin"
                | "sbin"
                | "lib"
                | "lib64"
        )
    })
}

pub fn is_sensitive_resource(resource: &str) -> bool {
    let path = Path::new(resource);
    let sensitive_names = [
        ".env",
        ".netrc",
        "id_rsa",
        "id_ed25519",
        "credentials",
        "credentials.json",
        "secrets",
        "secrets.json",
        "known_hosts",
    ];
    let sensitive_dirs = [
        ".ssh",
        ".gnupg",
        ".aws",
        ".azure",
        ".kube",
        ".pki",
        "keychains",
    ];
    for component in path.components() {
        if let Component::Normal(value) = component {
            let value = value.to_string_lossy().to_ascii_lowercase();
            if sensitive_dirs.contains(&value.as_str())
                || sensitive_names.contains(&value.as_str())
                || value.ends_with(".pem")
                || value.ends_with(".p12")
                || value.ends_with(".pfx")
                || value.ends_with(".key")
            {
                return true;
            }
        }
    }
    false
}

fn permission_request_from_row(row: SqliteRow) -> Result<PermissionRequest> {
    Ok(PermissionRequest {
        id: row.try_get("id")?,
        agent_id: row.try_get("agent_id")?,
        task_id: row.try_get("task_id")?,
        conversation_id: row.try_get("conversation_id")?,
        operation: parse_operation(&row.try_get::<String, _>("operation")?)?,
        resource: row.try_get("resource")?,
        reason: row.try_get("reason")?,
        risk: parse_risk(&row.try_get::<String, _>("risk")?)?,
        status: row.try_get("status")?,
        created_at: row.try_get("created_at")?,
    })
}

fn permission_grant_from_row(row: SqliteRow) -> Result<PermissionGrant> {
    Ok(PermissionGrant {
        id: row.try_get("id")?,
        operation: parse_operation(&row.try_get::<String, _>("operation")?)?,
        resource: row.try_get("resource")?,
        scope: PermissionScope::parse(&row.try_get::<String, _>("scope")?)?,
        task_id: row.try_get("task_id")?,
        expires_at: row.try_get("expires_at")?,
        created_at: row.try_get("created_at")?,
    })
}

fn audit_from_row(row: SqliteRow) -> Result<SecurityAuditEntry> {
    Ok(SecurityAuditEntry {
        id: row.try_get("id")?,
        agent_id: row.try_get("agent_id")?,
        task_id: row.try_get("task_id")?,
        conversation_id: row.try_get("conversation_id")?,
        operation: parse_operation(&row.try_get::<String, _>("operation")?)?,
        resource: row.try_get("resource")?,
        mode: SecurityMode::parse(&row.try_get::<String, _>("mode")?)?,
        authorization_id: row.try_get("authorization_id")?,
        decision: row.try_get("decision")?,
        result: row.try_get("result")?,
        error: row.try_get("error")?,
        created_at: row.try_get("created_at")?,
    })
}

fn parse_operation(value: &str) -> Result<Operation> {
    serde_json::from_str(&format!("\"{value}\"")).context("invalid stored operation")
}

fn parse_risk(value: &str) -> Result<Risk> {
    serde_json::from_str(&format!("\"{value}\"")).context("invalid stored risk")
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

pub fn verify_capability(capability: &Capability, key_hex: &str) -> Result<()> {
    if capability.claims.expires_at <= Utc::now().timestamp() {
        bail!("authorization capability expired");
    }
    let key = hex_decode(key_hex)?;
    let mut mac = HmacSha256::new_from_slice(&key).context("invalid capability key")?;
    mac.update(&serde_json::to_vec(&capability.claims)?);
    let signature = hex_decode(&capability.signature)?;
    mac.verify_slice(&signature)
        .map_err(|_| anyhow::anyhow!("invalid authorization capability"))
}

fn hex_decode(value: &str) -> Result<Vec<u8>> {
    if value.len() % 2 != 0 {
        bail!("invalid hexadecimal value");
    }
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let pair = std::str::from_utf8(pair)?;
            Ok(u8::from_str_radix(pair, 16)?)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn operation_request(operation: Operation, resource: String) -> OperationRequest {
        OperationRequest {
            agent_id: "main_agent".to_string(),
            task_id: "task-1".to_string(),
            conversation_id: None,
            operation,
            resource,
            reason: "Test authorization".to_string(),
            risk: Risk::Low,
        }
    }

    async fn storage() -> (Storage, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("jarvis-security-{}", Uuid::new_v4()));
        (Storage::open(&root).await.unwrap(), root)
    }

    #[test]
    fn protects_credential_paths() {
        assert!(is_sensitive_resource("/home/user/.ssh/id_ed25519"));
        assert!(is_sensitive_resource("/workspace/project/.env"));
        assert!(!is_sensitive_resource("/workspace/project/src/main.rs"));
    }

    #[tokio::test]
    async fn read_only_mode_allows_reads_only_inside_trusted_roots() {
        let (storage, root) = storage().await;
        let manager = PermissionManager::default();
        let project = root.join("project");
        tokio::fs::create_dir_all(&project).await.unwrap();
        manager.add_trusted_root(&storage, &project).await.unwrap();

        let read = operation_request(
            Operation::ReadFile,
            project.join("a.txt").display().to_string(),
        );
        assert!(matches!(
            manager.authorize(&storage, &read).await.unwrap(),
            Authorization::Granted { .. }
        ));
        let write = operation_request(
            Operation::EditFile,
            project.join("a.txt").display().to_string(),
        );
        assert!(matches!(
            manager.authorize(&storage, &write).await.unwrap(),
            Authorization::Denied(_)
        ));

        storage.close().await;
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn interactive_denial_and_one_time_grants_are_enforced() {
        let (storage, root) = storage().await;
        let manager = PermissionManager::default();
        manager
            .set_mode(&storage, SecurityMode::Interactive)
            .await
            .unwrap();
        let request = operation_request(Operation::EditFile, "/tmp/test.txt".to_string());
        let prompt = match manager.authorize(&storage, &request).await.unwrap() {
            Authorization::RequiresApproval(prompt) => prompt,
            _ => panic!("interactive edits must ask for permission"),
        };
        manager
            .decide_request(&storage, &prompt.id, false, None)
            .await
            .unwrap();
        assert!(matches!(
            manager.authorize(&storage, &request).await.unwrap(),
            Authorization::RequiresApproval(_)
        ));

        let second = match manager.authorize(&storage, &request).await.unwrap() {
            Authorization::RequiresApproval(prompt) => prompt,
            _ => panic!("approval must be requested again after denial"),
        };
        manager
            .decide_request(
                &storage,
                &second.id,
                true,
                Some(PermissionScope::SingleOperation),
            )
            .await
            .unwrap();
        assert!(matches!(
            manager.authorize(&storage, &request).await.unwrap(),
            Authorization::Granted { .. }
        ));
        assert!(matches!(
            manager.authorize(&storage, &request).await.unwrap(),
            Authorization::RequiresApproval(_)
        ));
        storage.close().await;
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn task_grants_do_not_cross_task_boundaries_and_full_mode_confirms_deletes() {
        let (storage, root) = storage().await;
        let manager = PermissionManager::default();
        manager
            .set_mode(&storage, SecurityMode::Interactive)
            .await
            .unwrap();
        let request = operation_request(Operation::EditFile, "/tmp/test.txt".to_string());
        let prompt = match manager.authorize(&storage, &request).await.unwrap() {
            Authorization::RequiresApproval(prompt) => prompt,
            _ => panic!("interactive edits must ask for permission"),
        };
        manager
            .decide_request(&storage, &prompt.id, true, Some(PermissionScope::Task))
            .await
            .unwrap();
        assert!(matches!(
            manager.authorize(&storage, &request).await.unwrap(),
            Authorization::Granted { .. }
        ));
        let mut other_task = request.clone();
        other_task.task_id = "task-2".to_string();
        assert!(matches!(
            manager.authorize(&storage, &other_task).await.unwrap(),
            Authorization::RequiresApproval(_)
        ));

        manager
            .set_mode(&storage, SecurityMode::FullAutonomy)
            .await
            .unwrap();
        let delete = operation_request(Operation::DeleteFile, "/tmp/test.txt".to_string());
        let delete_prompt = match manager.authorize(&storage, &delete).await.unwrap() {
            Authorization::RequiresApproval(prompt) => prompt,
            _ => panic!("destructive operations must always request confirmation"),
        };
        manager
            .decide_request(
                &storage,
                &delete_prompt.id,
                true,
                Some(PermissionScope::SingleOperation),
            )
            .await
            .unwrap();
        assert!(matches!(
            manager.authorize(&storage, &delete).await.unwrap(),
            Authorization::Granted { .. }
        ));
        assert!(matches!(
            manager.authorize(&storage, &delete).await.unwrap(),
            Authorization::RequiresApproval(_)
        ));
        let mut delete_other_task = delete.clone();
        delete_other_task.task_id = "task-2".to_string();
        assert!(matches!(
            manager
                .authorize(&storage, &delete_other_task)
                .await
                .unwrap(),
            Authorization::RequiresApproval(_)
        ));

        storage.close().await;
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn expired_and_revoked_grants_require_new_approval_and_sessions_are_isolated() {
        let (storage, root) = storage().await;
        let manager = PermissionManager::default();
        manager
            .set_mode(&storage, SecurityMode::Interactive)
            .await
            .unwrap();
        let request = operation_request(Operation::EditFile, "/tmp/scoped.txt".to_string());
        let prompt = match manager.authorize(&storage, &request).await.unwrap() {
            Authorization::RequiresApproval(prompt) => prompt,
            _ => panic!("the initial operation must request approval"),
        };
        let grant = manager
            .decide_request(
                &storage,
                &prompt.id,
                true,
                Some(PermissionScope::SingleOperation),
            )
            .await
            .unwrap()
            .unwrap();
        sqlx::query("UPDATE permissions SET expires_at = '2000-01-01T00:00:00Z' WHERE id = ?1")
            .bind(&grant.id)
            .execute(storage.pool())
            .await
            .unwrap();
        assert!(matches!(
            manager.authorize(&storage, &request).await.unwrap(),
            Authorization::RequiresApproval(_)
        ));

        let session_prompt = match manager.authorize(&storage, &request).await.unwrap() {
            Authorization::RequiresApproval(prompt) => prompt,
            _ => panic!("expired grants must not authorize operations"),
        };
        let session_grant = manager
            .decide_request(
                &storage,
                &session_prompt.id,
                true,
                Some(PermissionScope::Session),
            )
            .await
            .unwrap()
            .unwrap();
        let another_session = PermissionManager::default();
        assert!(matches!(
            another_session.authorize(&storage, &request).await.unwrap(),
            Authorization::RequiresApproval(_)
        ));
        assert!(matches!(
            manager.authorize(&storage, &request).await.unwrap(),
            Authorization::Granted { .. }
        ));
        manager.revoke(&storage, &session_grant.id).await.unwrap();
        assert!(matches!(
            manager.authorize(&storage, &request).await.unwrap(),
            Authorization::RequiresApproval(_)
        ));

        storage.close().await;
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn concurrent_authorizations_consume_a_single_operation_grant_once() {
        let (storage, root) = storage().await;
        let manager = PermissionManager::default();
        manager
            .set_mode(&storage, SecurityMode::Interactive)
            .await
            .unwrap();
        let request = operation_request(Operation::EditFile, "/tmp/concurrent.txt".to_string());
        let prompt = match manager.authorize(&storage, &request).await.unwrap() {
            Authorization::RequiresApproval(prompt) => prompt,
            _ => panic!("the initial operation must request approval"),
        };
        manager
            .decide_request(
                &storage,
                &prompt.id,
                true,
                Some(PermissionScope::SingleOperation),
            )
            .await
            .unwrap();

        let (first, second) = tokio::join!(
            manager.authorize(&storage, &request),
            manager.authorize(&storage, &request)
        );
        let first = first.unwrap();
        let second = second.unwrap();
        let granted = [&first, &second]
            .iter()
            .filter(|result| matches!(result, Authorization::Granted { .. }))
            .count();
        assert_eq!(granted, 1, "one-time grant must be consumed atomically");

        storage.close().await;
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn pending_permission_requests_have_a_hard_limit() {
        let (storage, root) = storage().await;
        let manager = PermissionManager::default();
        manager
            .set_mode(&storage, SecurityMode::Interactive)
            .await
            .unwrap();
        for index in 0..MAX_PENDING_PERMISSION_REQUESTS {
            let mut request = operation_request(Operation::EditFile, "/tmp/queued.txt".to_string());
            request.task_id = format!("task-{index}");
            assert!(matches!(
                manager.authorize(&storage, &request).await.unwrap(),
                Authorization::RequiresApproval(_)
            ));
        }
        let mut excess = operation_request(Operation::EditFile, "/tmp/queued.txt".to_string());
        excess.task_id = "task-over-limit".to_string();
        assert!(manager.authorize(&storage, &excess).await.is_err());

        let pending: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM permission_requests WHERE status = 'pending'")
                .fetch_one(storage.pool())
                .await
                .unwrap();
        assert_eq!(pending, MAX_PENDING_PERMISSION_REQUESTS);

        storage.close().await;
        tokio::fs::remove_dir_all(root).await.unwrap();
    }
}
