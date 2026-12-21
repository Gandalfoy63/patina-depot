-- Progress launchers report: store-tracked achievements and games beaten.

CREATE TABLE game_progress (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    game_title TEXT NOT NULL,
    game_platform TEXT NOT NULL,
    achievements_total INTEGER NOT NULL,
    beaten_at INTEGER,
    reported_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, game_key)
);

CREATE TABLE progress_achievements (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    source TEXT NOT NULL CHECK (source IN ('steam', 'retroachievements')),
    api_name TEXT NOT NULL,
    title TEXT NOT NULL,
    points INTEGER,
    unlocked_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, game_key, source, api_name)
);

CREATE INDEX progress_achievements_by_time ON progress_achievements (unlocked_at);
CREATE INDEX play_sessions_by_end ON play_sessions (ended_at);
