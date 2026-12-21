-- How well a game runs in an emulator, one report per person, game and emulator.
CREATE TABLE compat_reports (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    game_title TEXT NOT NULL,
    game_platform TEXT NOT NULL,
    emulator_id TEXT NOT NULL,
    -- perfect, playable, in_game, menus or broken.
    rating TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, game_key, emulator_id)
);

CREATE INDEX compat_reports_by_game ON compat_reports (game_key, updated_at);
