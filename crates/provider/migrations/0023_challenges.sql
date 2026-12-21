-- Challenges: a goal and a window, for a group or the whole Depot.

CREATE TABLE challenges (
    id INTEGER PRIMARY KEY,
    -- Empty for a Depot-wide challenge from the owner.
    group_id INTEGER REFERENCES groups (id) ON DELETE CASCADE,
    created_by INTEGER REFERENCES users (id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    -- A ChallengeGoal as JSON.
    goal TEXT NOT NULL,
    starts_at INTEGER NOT NULL,
    ends_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX challenges_by_group ON challenges (group_id, ends_at);
CREATE INDEX challenges_by_end ON challenges (ends_at);
