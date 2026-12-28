CREATE TABLE IF NOT EXISTS download_headers (
    download_id TEXT PRIMARY KEY NOT NULL,
    headers_json TEXT NOT NULL,
    FOREIGN KEY(download_id) REFERENCES downloads(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS browser_bookmarks (
    url TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS browser_history (
    url TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    visited_at INTEGER NOT NULL
);
