# Performance Report

## Scope
Performance characteristics of the Rust async download engine, SQLite storage, and React frontend.

## Measured Observations
- **Frontend Production Bundle (`npm run build`):** Built in `1.46s`; `dist/assets/index-DO0v9T8r.js` = `170.46 kB` (`52.81 kB` gzip), CSS = `22.66 kB` (`4.88 kB` gzip).
- **Speed Limiter Verification:** `speed_limiter_throttles_bytes` verified token-bucket throttling at 10 KB/s (`>= 180ms` for 2.5 KB after bucket drain).
- **Database Write Batching:** Segment progress flushes to SQLite every `256 KB` rather than every network chunk, reducing write amplification.

## Remaining Limitations
- 100 GB sustained throughput, memory-leak profiling, and 10-concurrent-download benchmarks on Windows NTFS / Android flash storage have not yet been executed.
