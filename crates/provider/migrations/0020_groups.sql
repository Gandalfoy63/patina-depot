-- Groups (milestone 10): private to their members and invitees.

CREATE TABLE groups (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    -- A game of the group's list whose art heads the group.
    banner_game_key TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE group_members (
    group_id INTEGER NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role TEXT NOT NULL CHECK (role IN ('owner', 'moderator', 'member')),
    joined_at INTEGER NOT NULL,
    -- The newest message this member has seen, for the unread count.
    last_read_message_id INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (group_id, user_id)
);

CREATE INDEX group_members_by_user ON group_members (user_id);
-- One owner per group.
CREATE UNIQUE INDEX group_owner ON group_members (group_id) WHERE role = 'owner';

CREATE TABLE group_invites (
    group_id INTEGER NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    invited_by INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (group_id, user_id)
);

CREATE INDEX group_invites_by_user ON group_invites (user_id);

CREATE TABLE group_messages (
    id INTEGER PRIMARY KEY,
    group_id INTEGER NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    body TEXT NOT NULL,
    game_key TEXT,
    game_title TEXT,
    game_platform TEXT,
    created_at INTEGER NOT NULL,
    -- Deleted messages keep their place with an empty body.
    deleted_at INTEGER
);

CREATE INDEX group_messages_by_group ON group_messages (group_id, id);
CREATE INDEX group_messages_by_author ON group_messages (user_id, created_at);

CREATE TABLE group_games (
    group_id INTEGER NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    title TEXT NOT NULL,
    platform TEXT NOT NULL,
    added_by INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    added_at INTEGER NOT NULL,
    PRIMARY KEY (group_id, game_key)
);
