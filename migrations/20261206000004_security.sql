CREATE TABLE IF NOT EXISTS security_settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    mode TEXT NOT NULL DEFAULT 'read_only',
    updated_at TEXT NOT NULL
);

INSERT OR IGNORE INTO security_settings (id, mode, updated_at)
VALUES (1, 'read_only', CURRENT_TIMESTAMP);

CREATE TABLE IF NOT EXISTS trusted_resources (
    id TEXT PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS permissions (
    id TEXT PRIMARY KEY,
    operation TEXT NOT NULL,
    resource TEXT NOT NULL,
    scope TEXT NOT NULL,
    task_id TEXT,
    session_id TEXT,
    expires_at TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    used_at TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_permissions_lookup
    ON permissions(operation, resource, active);

CREATE TABLE IF NOT EXISTS permission_requests (
    id TEXT PRIMARY KEY,
    agent_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    conversation_id TEXT,
    operation TEXT NOT NULL,
    resource TEXT NOT NULL,
    reason TEXT NOT NULL,
    risk TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL,
    resolved_at TEXT,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE SET NULL
);

CREATE INDEX IF NOT EXISTS idx_permission_requests_status
    ON permission_requests(status, created_at);

CREATE TABLE IF NOT EXISTS permission_decisions (
    id TEXT PRIMARY KEY,
    request_id TEXT NOT NULL,
    decision TEXT NOT NULL,
    scope TEXT,
    permission_id TEXT,
    created_at TEXT NOT NULL,
    FOREIGN KEY (request_id) REFERENCES permission_requests(id) ON DELETE CASCADE,
    FOREIGN KEY (permission_id) REFERENCES permissions(id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS security_audit_logs (
    id TEXT PRIMARY KEY,
    agent_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    conversation_id TEXT,
    operation TEXT NOT NULL,
    resource TEXT NOT NULL,
    mode TEXT NOT NULL,
    authorization_id TEXT,
    decision TEXT NOT NULL,
    result TEXT NOT NULL,
    error TEXT,
    created_at TEXT NOT NULL,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE SET NULL,
    FOREIGN KEY (authorization_id) REFERENCES permissions(id) ON DELETE SET NULL
);

CREATE INDEX IF NOT EXISTS idx_security_audit_created
    ON security_audit_logs(created_at DESC);
