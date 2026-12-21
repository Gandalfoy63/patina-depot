-- Social features between people on the Depot (milestone 8).

-- A person's profile text and privacy. A missing row means the defaults.
CREATE TABLE profiles (
    user_id INTEGER PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    status_message TEXT NOT NULL DEFAULT '',
    bio TEXT NOT NULL DEFAULT '',
    profile_visibility TEXT NOT NULL DEFAULT 'friends'
        CHECK (profile_visibility IN ('community', 'friends', 'me')),
    stats_visibility TEXT NOT NULL DEFAULT 'friends'
        CHECK (stats_visibility IN ('community', 'friends', 'me')),
    activity_visibility TEXT NOT NULL DEFAULT 'friends'
        CHECK (activity_visibility IN ('community', 'friends', 'me')),
    played_together_visibility TEXT NOT NULL DEFAULT 'friends'
        CHECK (played_together_visibility IN ('community', 'friends', 'me')),
    is_invisible INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);

-- One row per friendship, the smaller id first.
CREATE TABLE friendships (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    friend_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, friend_id),
    CHECK (user_id < friend_id)
);

CREATE INDEX friendships_by_friend ON friendships (friend_id);

CREATE TABLE friend_requests (
    from_user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    to_user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (from_user_id, to_user_id),
    CHECK (from_user_id <> to_user_id)
);

CREATE INDEX friend_requests_to ON friend_requests (to_user_id);

-- Games a person keeps out of presence, the feed, stats and recaps.
CREATE TABLE hidden_games (
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    PRIMARY KEY (user_id, game_key)
);

-- The latest presence report per person; stale rows mean offline.
CREATE TABLE presence (
    user_id INTEGER PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    state TEXT NOT NULL CHECK (state IN ('online', 'away', 'playing')),
    game_key TEXT,
    game_title TEXT,
    game_platform TEXT,
    since INTEGER NOT NULL,
    reported_at INTEGER NOT NULL
);

-- Play the Depot saw through presence, for profiles, the feed and played together.
CREATE TABLE play_sessions (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    game_title TEXT NOT NULL,
    game_platform TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    ended_at INTEGER NOT NULL
);

CREATE INDEX play_sessions_by_user ON play_sessions (user_id, ended_at);
CREATE INDEX play_sessions_by_game ON play_sessions (game_key, ended_at);
