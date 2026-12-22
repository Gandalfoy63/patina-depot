-- Session summaries people share (section 8.14). Each person keeps the
-- latest few per game; the game page groups them by hardware and settings.
CREATE TABLE performance_reports (
    id INTEGER PRIMARY KEY NOT NULL,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    device TEXT NOT NULL,
    cpu TEXT NOT NULL,
    gpu TEXT NOT NULL,
    emulator_id TEXT,
    settings_preset TEXT,
    average_fps REAL NOT NULL,
    low_fps REAL NOT NULL,
    stutter_count INTEGER NOT NULL,
    duration_seconds INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX performance_reports_game ON performance_reports (game_key, created_at);
CREATE INDEX performance_reports_user ON performance_reports (user_id, game_key, created_at);
