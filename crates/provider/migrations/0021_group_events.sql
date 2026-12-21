-- Scheduled game nights in a group, with answers and reminders.

CREATE TABLE group_events (
    id INTEGER PRIMARY KEY,
    group_id INTEGER NOT NULL REFERENCES groups (id) ON DELETE CASCADE,
    created_by INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    game_key TEXT,
    game_title TEXT,
    game_platform TEXT,
    starts_at INTEGER NOT NULL,
    duration_minutes INTEGER NOT NULL,
    -- When the reminder and the start were announced; cleared when the time moves.
    reminded_at INTEGER,
    started_at INTEGER,
    created_at INTEGER NOT NULL
);

CREATE INDEX group_events_by_group ON group_events (group_id, starts_at);
CREATE INDEX group_events_by_start ON group_events (starts_at);

CREATE TABLE group_event_rsvps (
    event_id INTEGER NOT NULL REFERENCES group_events (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    rsvp TEXT NOT NULL CHECK (rsvp IN ('going', 'maybe', 'not_going')),
    answered_at INTEGER NOT NULL,
    PRIMARY KEY (event_id, user_id)
);
