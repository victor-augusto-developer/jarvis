CREATE TABLE IF NOT EXISTS memory_entries (
    id TEXT PRIMARY KEY,
    category TEXT NOT NULL,
    key TEXT,
    content TEXT NOT NULL,
    importance INTEGER NOT NULL DEFAULT 0,
    source TEXT,
    expires_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_memory_category_updated
    ON memory_entries(category, updated_at DESC);

CREATE TABLE IF NOT EXISTS agent_tasks (
    id TEXT PRIMARY KEY,
    parent_task_id TEXT,
    agent_name TEXT NOT NULL,
    task_type TEXT NOT NULL,
    status TEXT NOT NULL,
    detail TEXT,
    started_at TEXT NOT NULL,
    completed_at TEXT,
    error TEXT
);

CREATE INDEX IF NOT EXISTS idx_agent_tasks_status
    ON agent_tasks(status, started_at DESC);

CREATE TABLE IF NOT EXISTS tool_executions (
    id TEXT PRIMARY KEY,
    task_id TEXT,
    conversation_id TEXT,
    tool_name TEXT NOT NULL,
    arguments TEXT,
    status TEXT NOT NULL,
    result TEXT,
    error TEXT,
    started_at TEXT NOT NULL,
    completed_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_tool_executions_task
    ON tool_executions(task_id, started_at DESC);
