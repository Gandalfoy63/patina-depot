-- Builds (docs/decisions.md, 2026-12-21). Each row is one build of a game,
-- with its own folder and files. `family_id` is the game as launchers know
-- it: the id of its first build. `build_key` finds later builds by name.
ALTER TABLE games ADD COLUMN family_id TEXT NOT NULL DEFAULT '';
UPDATE games SET family_id = id;
CREATE INDEX games_family ON games (family_id);
ALTER TABLE games ADD COLUMN build_key TEXT NOT NULL DEFAULT '';
CREATE INDEX games_build_key ON games (platform, format, build_key);
-- Set when the owner typed the version, so scans never replace it. Versions
-- stored before this migration may have been typed: they are kept as they are.
ALTER TABLE games ADD COLUMN is_version_manual INTEGER NOT NULL DEFAULT 0;
UPDATE games SET is_version_manual = 1 WHERE version IS NOT NULL;

-- Access is given per game (family), which outlives any one build: deleting
-- a previous build must never take a game away from someone.
CREATE TABLE user_games_by_family (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_id TEXT NOT NULL,
    PRIMARY KEY (user_id, game_id)
);
INSERT INTO user_games_by_family (user_id, game_id) SELECT user_id, game_id FROM user_games;
DROP TABLE user_games;
ALTER TABLE user_games_by_family RENAME TO user_games;
