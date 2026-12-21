-- Games found in the storage paths.
CREATE TABLE games (
    -- A UUID, also written as the id in the game's .patina/game.json.
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    -- Platform folder name, such as ps2 or pc.
    platform TEXT NOT NULL,
    format TEXT NOT NULL,
    storage_path TEXT NOT NULL,
    -- The game's folder, relative to the storage path, '/' separated.
    folder TEXT NOT NULL,
    -- What identifies the game in the storage path: its main file or folder.
    source_key TEXT NOT NULL,
    version TEXT,
    executable TEXT,
    arguments TEXT NOT NULL DEFAULT '[]',
    setup TEXT,
    -- review or ready.
    status TEXT NOT NULL,
    -- hash, manual or title.
    match_kind TEXT NOT NULL,
    is_missing INTEGER NOT NULL DEFAULT 0,
    added_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (storage_path, source_key)
);

CREATE TABLE game_files (
    game_id TEXT NOT NULL REFERENCES games (id) ON DELETE CASCADE,
    -- Relative to the game folder, '/' separated.
    path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    modified_at INTEGER NOT NULL,
    -- Lowercase hex, NULL until hashed.
    blake3 TEXT,
    PRIMARY KEY (game_id, path)
);

CREATE INDEX game_files_unhashed ON game_files (blake3) WHERE blake3 IS NULL;

ALTER TABLE users ADD COLUMN can_see_all_games INTEGER NOT NULL DEFAULT 1;

-- Games a user may see when can_see_all_games is 0.
CREATE TABLE user_games (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_id TEXT NOT NULL REFERENCES games (id) ON DELETE CASCADE,
    PRIMARY KEY (user_id, game_id)
);

-- One row per file request, for the dashboard.
CREATE TABLE downloads (
    id INTEGER PRIMARY KEY,
    user_id INTEGER REFERENCES users (id) ON DELETE SET NULL,
    key_id INTEGER REFERENCES client_keys (id) ON DELETE SET NULL,
    game_id TEXT REFERENCES games (id) ON DELETE SET NULL,
    bytes INTEGER NOT NULL,
    requested_at INTEGER NOT NULL
);

CREATE INDEX downloads_requested_at ON downloads (requested_at);

-- Setup checklists sent back by players.
CREATE TABLE setup_reports (
    id INTEGER PRIMARY KEY,
    game_id TEXT NOT NULL REFERENCES games (id) ON DELETE CASCADE,
    user_id INTEGER REFERENCES users (id) ON DELETE SET NULL,
    setup TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    resolved_at INTEGER
);
