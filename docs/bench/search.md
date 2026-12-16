# Search speed: the research index

`crates/norsty_search/benches/search_speed.rs` (plan C11): 20,000 points of 48 numbers (the
shape vector's size), each with a symbol (200 of them) and a `known_at`, in one Qdrant Edge
shard built once. Apple M2, rustc 1.100.0, release, 2026-12-16. Medians of 100 samples.

| Benchmark | Median | What it does |
|---|---|---|
| `nearest_ten` | 409 µs | the ten nearest, the whole history |
| `nearest_ten_half_the_history` | 226 µs | the same known by half the history (`known_at` filter) |
| `one_per_symbol` | 486 µs | the ten nearest, one per symbol (`group_by`) |
| `diverse_ten` | 567 µs | the ten nearest re-ranked for diversity (MMR, λ 0.7) |

20,000 points is under Edge's indexing threshold, so these are full scans: the cost of the
research index at the demo's size, and the floor the HNSW numbers of `quantization.md`
(0.5 ms on 254,000 shapes) are measured against. The time filter halves the scan; grouping
and MMR add a fifth and two fifths.
