-- Profile pictures, small enough to live with the profile and its backups.
CREATE TABLE avatars (
    user_id INTEGER PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    image BLOB NOT NULL,
    changed_at INTEGER NOT NULL
);
-- The RetroAchievements username, whose public data the Depot reads.
ALTER TABLE profiles ADD COLUMN retro_user TEXT;
