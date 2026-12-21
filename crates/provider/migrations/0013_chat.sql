-- Direct messages between friends, blocks, reports and owner moderation.
CREATE TABLE messages (
    id INTEGER PRIMARY KEY,
    from_user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    to_user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    body TEXT NOT NULL,
    game_key TEXT,
    game_title TEXT,
    game_platform TEXT,
    created_at INTEGER NOT NULL,
    read_at INTEGER,
    -- Deleted messages keep their place with an empty body.
    deleted_at INTEGER,
    CHECK (from_user_id <> to_user_id)
);

CREATE INDEX messages_between ON messages (from_user_id, to_user_id, id);
CREATE INDEX messages_to ON messages (to_user_id, read_at);

CREATE TABLE chat_blocks (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    blocked_user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, blocked_user_id)
);

-- Messages a recipient reported: the only ones the owner reads.
CREATE TABLE chat_reports (
    id INTEGER PRIMARY KEY,
    message_id INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    reporter_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    resolved_at INTEGER,
    UNIQUE (message_id, reporter_id)
);

ALTER TABLE users ADD COLUMN chat_muted_until INTEGER;
ALTER TABLE client_keys ADD COLUMN can_chat INTEGER NOT NULL DEFAULT 1;
