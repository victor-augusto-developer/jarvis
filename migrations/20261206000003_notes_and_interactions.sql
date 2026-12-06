CREATE TABLE IF NOT EXISTS notes (
    id TEXT PRIMARY KEY,
    content TEXT NOT NULL,
    category TEXT,
    tags TEXT NOT NULL DEFAULT '[]',
    status TEXT NOT NULL DEFAULT 'active',
    metadata TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_notes_status_updated
    ON notes(status, updated_at DESC);

CREATE TABLE IF NOT EXISTS interaction_sessions (
    conversation_id TEXT PRIMARY KEY,
    pending_action TEXT,
    pending_note_id TEXT,
    updated_at TEXT NOT NULL,
    FOREIGN KEY(conversation_id) REFERENCES conversations(id) ON DELETE CASCADE,
    FOREIGN KEY(pending_note_id) REFERENCES notes(id) ON DELETE SET NULL
);
