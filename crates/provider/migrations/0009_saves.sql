-- Save snapshots each person uploads from their launchers. The archive is
-- stored under the data folder at saves/<user_id>/<id>.zip.
CREATE TABLE save_snapshots (
    id TEXT PRIMARY KEY NOT NULL,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    saved_at INTEGER NOT NULL,
    device_name TEXT NOT NULL,
    playtime_minutes INTEGER NOT NULL,
    file_count INTEGER NOT NULL,
    size_bytes INTEGER NOT NULL,
    checksum TEXT NOT NULL
);

CREATE INDEX save_snapshots_by_game ON save_snapshots (user_id, game_key, created_at);
