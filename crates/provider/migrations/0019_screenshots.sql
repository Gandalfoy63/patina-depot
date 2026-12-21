-- Screenshots each person keeps, stored at screenshots/<user_id>/<id>.<extension>.
CREATE TABLE screenshots (
    id TEXT PRIMARY KEY NOT NULL,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    taken_at INTEGER NOT NULL,
    uploaded_at INTEGER NOT NULL,
    size_bytes INTEGER NOT NULL,
    -- png, jpeg or webp.
    format TEXT NOT NULL,
    checksum TEXT NOT NULL,
    UNIQUE (user_id, checksum)
);

CREATE INDEX screenshots_by_game ON screenshots (user_id, game_key, taken_at);
