CREATE TABLE IF NOT EXISTS torrents (
    info_hash TEXT PRIMARY KEY NOT NULL,
    source TEXT NOT NULL,
    name TEXT NOT NULL,
    destination TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
