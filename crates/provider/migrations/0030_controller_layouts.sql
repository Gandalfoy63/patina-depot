-- Controller layouts people share per game and per kind of controller
-- (section 8.14). `layout` is the JSON of `ControllerLayout`, checked
-- before it is stored; layouts are data only, never code.
CREATE TABLE controller_layouts (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    family TEXT NOT NULL CHECK (family IN ('xbox', 'play_station', 'nintendo', 'steam_deck', 'other')),
    title TEXT NOT NULL,
    notes TEXT NOT NULL DEFAULT '',
    layout TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX controller_layouts_by_game ON controller_layouts (game_key, family);
CREATE INDEX controller_layouts_by_user ON controller_layouts (user_id);

CREATE TABLE controller_layout_ratings (
    layout_id INTEGER NOT NULL REFERENCES controller_layouts (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    is_positive INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (layout_id, user_id)
);
