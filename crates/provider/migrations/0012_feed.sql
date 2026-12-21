-- The activity feed: automatic events and posts, with reactions and comments.
CREATE TABLE activity (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL
        CHECK (kind IN ('played', 'played_together', 'new_game', 'request_fulfilled', 'post')),
    -- The author; empty for new_game and played_together, whose people are below.
    user_id INTEGER REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT,
    game_title TEXT,
    game_platform TEXT,
    -- The Depot game family, for new_game and request_fulfilled.
    depot_game_id TEXT,
    body TEXT NOT NULL DEFAULT '',
    -- Who may see a post: community or friends.
    visibility TEXT CHECK (visibility IN ('community', 'friends')),
    -- Played time window and minutes, for played and played_together.
    started_at INTEGER,
    ended_at INTEGER,
    minutes INTEGER,
    -- For played: the played_together entry that tells the same story.
    together_id INTEGER REFERENCES activity (id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX activity_by_time ON activity (created_at);
CREATE INDEX activity_by_game ON activity (kind, game_key, ended_at);
-- One new_game event per game family.
CREATE UNIQUE INDEX activity_new_game ON activity (depot_game_id) WHERE kind = 'new_game';

-- The people in a played_together event.
CREATE TABLE activity_people (
    activity_id INTEGER NOT NULL REFERENCES activity (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    PRIMARY KEY (activity_id, user_id)
);

CREATE TABLE activity_reactions (
    activity_id INTEGER NOT NULL REFERENCES activity (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    reaction TEXT NOT NULL CHECK (reaction IN ('like', 'gg', 'wow', 'laugh')),
    PRIMARY KEY (activity_id, user_id, reaction)
);

CREATE TABLE activity_comments (
    id INTEGER PRIMARY KEY,
    activity_id INTEGER NOT NULL REFERENCES activity (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    body TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX activity_comments_by_activity ON activity_comments (activity_id, created_at);

-- Reviews on game pages: thumbs up or down, with optional text.
CREATE TABLE reviews (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    game_title TEXT NOT NULL,
    game_platform TEXT NOT NULL,
    is_positive INTEGER NOT NULL,
    body TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, game_key)
);

CREATE INDEX reviews_by_game ON reviews (game_key, updated_at);
