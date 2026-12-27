CREATE INDEX IF NOT EXISTS idx_downloads_status_created ON downloads(status, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_segments_download_id ON download_segments(download_id, segment_index);
CREATE INDEX IF NOT EXISTS idx_activity_logs_created ON activity_logs(created_at DESC);
