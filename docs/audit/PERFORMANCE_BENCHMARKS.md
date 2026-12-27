# Performance Benchmarks Report

## Hardware & OS Environment
- **CPU:** 4 × Intel(R) Xeon(R) CPU @ 2.30GHz (x86_64)
- **RAM:** 15 GiB RAM (8 GiB Swap)
- **OS / Compiler:** Linux Ubuntu 24.04, `rustc 1.100.0` (unoptimized debug test profile)
- **Network:** Localhost loopback (`127.0.0.1`) TCP mock server

## Measured Benchmarks

| Test ID | Environment | Procedure | Expected Result | Actual Result | Evidence | Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| PERF-01A | Linux / SQLite WAL | Create & persist 50 queued download jobs sequentially | Fast SQLite WAL writes without lock contention | **50 jobs queued in 248 ms** (~4.96 ms/job) | `perf_01_concurrent_downloads_and_50_queued_sqlite_jobs` | **PASS** |
| PERF-01B | Linux / Tokio 4-conn | Run 10 concurrent 256 KB downloads (40 TCP streams total) | All 10 complete without corruption | **10 × 256 KB completed in 1039 ms** (~2.41 MB/s debug build) | `perf_01_concurrent_downloads_and_50_queued_sqlite_jobs` | **PASS** |
| PERF-02 | Linux / Tokio | Drain 10 KB/s `SpeedLimiter` bucket, acquire 2.5 KB | Sleeps >= 180 ms to enforce rate cap | Elapsed >= 250 ms | `speed_limiter_throttles_bytes` | **PASS** |
| PERF-03 | Linux / Vite 6 | Production frontend bundle (`npm run build`) | Clean TypeScript + Vite bundle | Built in **1.46 s** (`170.46 kB` JS, `22.66 kB` CSS) | `npm run build` | **PASS** |
| PERF-04 | Windows / Android | 100 GB sustained transfer, battery/thermal, cold/warm GUI startup | Stable memory & throughput | Not executed (requires native Windows/Android) | `BLOCKED` by Linux VM | **BLOCKED** |
