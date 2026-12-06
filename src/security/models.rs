use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityMode {
    FullAutonomy,
    Interactive,
    ReadOnly,
}

impl Default for SecurityMode {
    fn default() -> Self {
        Self::ReadOnly
    }
}

impl SecurityMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FullAutonomy => "full_autonomy",
            Self::Interactive => "interactive",
            Self::ReadOnly => "read_only",
        }
    }

    pub fn parse(value: &str) -> anyhow::Result<Self> {
        match value {
            "full_autonomy" => Ok(Self::FullAutonomy),
            "interactive" => Ok(Self::Interactive),
            "read_only" => Ok(Self::ReadOnly),
            _ => anyhow::bail!("unknown security mode: {value}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    ReadFile,
    ListDirectory,
    SearchFiles,
    CreateFile,
    EditFile,
    RenameFile,
    DeleteFile,
    CreateDirectory,
    ExecuteScript,
    OpenApplication,
    CloseApplication,
    QueryProcesses,
    TerminateProcess,
    SystemInfo,
    ModifySettings,
    InstallProgram,
}

impl Operation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadFile => "read_file",
            Self::ListDirectory => "list_directory",
            Self::SearchFiles => "search_files",
            Self::CreateFile => "create_file",
            Self::EditFile => "edit_file",
            Self::RenameFile => "rename_file",
            Self::DeleteFile => "delete_file",
            Self::CreateDirectory => "create_directory",
            Self::ExecuteScript => "execute_script",
            Self::OpenApplication => "open_application",
            Self::CloseApplication => "close_application",
            Self::QueryProcesses => "query_processes",
            Self::TerminateProcess => "terminate_process",
            Self::SystemInfo => "system_info",
            Self::ModifySettings => "modify_settings",
            Self::InstallProgram => "install_program",
        }
    }

    pub fn is_read_only(self) -> bool {
        matches!(
            self,
            Self::ReadFile
                | Self::ListDirectory
                | Self::SearchFiles
                | Self::QueryProcesses
                | Self::SystemInfo
        )
    }

    pub fn requires_explicit_confirmation(self) -> bool {
        matches!(
            self,
            Self::DeleteFile | Self::TerminateProcess | Self::InstallProgram
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Low,
    Medium,
    High,
    Critical,
}

impl Risk {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionScope {
    SingleOperation,
    Task,
    Session,
    Permanent,
}

impl PermissionScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SingleOperation => "single_operation",
            Self::Task => "task",
            Self::Session => "session",
            Self::Permanent => "permanent",
        }
    }

    pub fn parse(value: &str) -> anyhow::Result<Self> {
        match value {
            "single_operation" => Ok(Self::SingleOperation),
            "task" => Ok(Self::Task),
            "session" => Ok(Self::Session),
            "permanent" => Ok(Self::Permanent),
            _ => anyhow::bail!("unknown permission scope: {value}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationRequest {
    pub agent_id: String,
    pub task_id: String,
    pub conversation_id: Option<String>,
    pub operation: Operation,
    pub resource: String,
    pub reason: String,
    pub risk: Risk,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub id: String,
    pub agent_id: String,
    pub task_id: String,
    pub conversation_id: Option<String>,
    pub operation: Operation,
    pub resource: String,
    pub reason: String,
    pub risk: Risk,
    pub status: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionGrant {
    pub id: String,
    pub operation: Operation,
    pub resource: String,
    pub scope: PermissionScope,
    pub task_id: Option<String>,
    pub expires_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityAuditEntry {
    pub id: String,
    pub agent_id: String,
    pub task_id: String,
    pub conversation_id: Option<String>,
    pub operation: Operation,
    pub resource: String,
    pub mode: SecurityMode,
    pub authorization_id: Option<String>,
    pub decision: String,
    pub result: String,
    pub error: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilityClaims {
    pub id: String,
    pub operation: String,
    pub resource: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capability {
    pub claims: CapabilityClaims,
    pub signature: String,
}

#[derive(Debug, Clone)]
pub enum Authorization {
    Granted {
        permission_id: Option<String>,
        capability: Capability,
    },
    RequiresApproval(PermissionRequest),
    Denied(String),
}
