-- Game invites between friends, with netplay host details when there are any.
CREATE TABLE invites (
    id INTEGER PRIMARY KEY,
    from_user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    to_user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    game_title TEXT NOT NULL,
    game_platform TEXT NOT NULL,
    netplay_address TEXT,
    netplay_port INTEGER,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    -- Accepted, declined or cancelled: no longer waiting.
    closed_at INTEGER,
    CHECK (from_user_id <> to_user_id)
);

CREATE INDEX invites_to ON invites (to_user_id, expires_at);
CREATE INDEX invites_from ON invites (from_user_id, created_at);
