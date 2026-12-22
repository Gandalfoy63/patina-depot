-- Emulator data people share (section 8.14). Shader caches are archives
-- stored as files under the data folder, never unpacked or run here.
-- Settings are JSON variants checked by patina_core::emulator_data.
CREATE TABLE shader_caches (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    emulator_id TEXT NOT NULL,
    emulator_version TEXT NOT NULL,
    serial TEXT NOT NULL,
    -- Both set when the cache only works with the GPU family that built it.
    gpu_vendor TEXT,
    gpu_driver TEXT,
    size_bytes INTEGER NOT NULL,
    blake3 TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX shader_caches_by_game ON shader_caches (emulator_id, serial, emulator_version);
CREATE INDEX shader_caches_by_user ON shader_caches (user_id);
CREATE UNIQUE INDEX shader_caches_once ON shader_caches (user_id, blake3);

CREATE TABLE emulator_configs (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    emulator_id TEXT NOT NULL,
    serial TEXT NOT NULL,
    title TEXT NOT NULL,
    notes TEXT NOT NULL DEFAULT '',
    variants TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX emulator_configs_by_game ON emulator_configs (emulator_id, serial);
CREATE INDEX emulator_configs_by_user ON emulator_configs (user_id);

CREATE TABLE emulator_config_ratings (
    config_id INTEGER NOT NULL REFERENCES emulator_configs (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    is_positive INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (config_id, user_id)
);
