-- Modpacks: mod profiles people share. Mods are listed by their source
-- (mod.io or Nexus Mods); the Depot stores no mod files. Mods and config
-- files are JSON, checked by patina_core::modpacks before they are saved.
CREATE TABLE modpacks (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    game_title TEXT NOT NULL,
    game_platform TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    game_version TEXT,
    mods TEXT NOT NULL,
    mod_count INTEGER NOT NULL,
    config_files TEXT NOT NULL DEFAULT '[]',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX modpacks_by_game ON modpacks (game_key, updated_at);
CREATE INDEX modpacks_by_user ON modpacks (user_id);

CREATE TABLE modpack_ratings (
    modpack_id INTEGER NOT NULL REFERENCES modpacks (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    is_positive INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (modpack_id, user_id)
);

CREATE TABLE modpack_comments (
    id INTEGER PRIMARY KEY,
    modpack_id INTEGER NOT NULL REFERENCES modpacks (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    body TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX modpack_comments_by_modpack ON modpack_comments (modpack_id, created_at);
