-- IsThereAnyDeal answers (patina_core::prices::PriceHistory as JSON), one
-- per game and country, so many launchers asking cost one request.
CREATE TABLE itad_prices (
    cache_key TEXT PRIMARY KEY NOT NULL,
    answer TEXT NOT NULL,
    fetched_at INTEGER NOT NULL
);
