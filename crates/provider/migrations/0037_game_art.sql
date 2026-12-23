-- Artwork the Depot found for a game, kept in its data folder under
-- art/<family_id>/. Each column is the picture's file name there, NULL when
-- none was found. One row per game that was looked up.
CREATE TABLE game_art (
    family_id TEXT PRIMARY KEY NOT NULL,
    -- The title looked up: a new title is looked up again.
    title TEXT NOT NULL,
    cover TEXT,
    hero TEXT,
    logo TEXT,
    looked_up_at INTEGER NOT NULL
);
