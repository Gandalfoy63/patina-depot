-- Remote installs: launchers report themselves and their library drives
-- (one row per client key), and a person's devices queue installs of Depot
-- games on their own PCs. Drives are JSON, checked by patina_core::remote.
CREATE TABLE device_reports (
    key_id INTEGER PRIMARY KEY REFERENCES client_keys (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    platform TEXT NOT NULL CHECK (platform IN ('windows', 'linux', 'steam_deck')),
    drives TEXT NOT NULL,
    reported_at INTEGER NOT NULL
);

CREATE TABLE remote_installs (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    device_key_id INTEGER NOT NULL REFERENCES client_keys (id) ON DELETE CASCADE,
    game_id TEXT NOT NULL,
    game_title TEXT NOT NULL,
    drive_id TEXT NOT NULL,
    drive_label TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'queued'
        CHECK (state IN ('queued', 'downloading', 'installed', 'failed', 'cancelled')),
    progress_bytes INTEGER NOT NULL DEFAULT 0,
    total_bytes INTEGER NOT NULL DEFAULT 0,
    error TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX remote_installs_by_user ON remote_installs (user_id, created_at);
CREATE INDEX remote_installs_by_device ON remote_installs (device_key_id, state);
