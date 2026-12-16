# Late interaction on the P&F shapes

`crates/norsty_search/examples/shape_maxsim.rs` (plan Q4): every symbol's daily 1% × 3 close
chart cut into stretches of 16 columns, one every four columns; 200 of them asked as queries.
The truth is our own Smith-Waterman alignment of the columns' tokens
(`norsty_pnf::sequence::align`), the ranking the sequence tools use: its ten best (ties at the
tenth all count). Recall@10 against it. Apple M2, release, 2026-12-16.

On 64,218 stretches from the store of a full download:

| Kept as | Recall@10 | p50 | p95 | Build |
|---|---|---|---|---|
| alignment, brute force (the truth) | 1 | 36.1 ms | 36.6 ms | — |
| shape vector (48 numbers, cosine) | 0.089 | 0.07 ms | 0.11 ms | 1.0 s |
| a vector a column, MaxSim | 0.002 | 0.53 ms | 0.69 ms | 17.8 s |
| a vector a column with its place, MaxSim | 0.065 | 1.12 ms | 1.33 ms | 28.0 s |
| shape vector, 50 candidates re-ranked by the alignment | 0.197 | 0.13 ms | 0.15 ms | — |
| shape vector, 200 candidates re-ranked | 0.351 | 0.32 ms | 0.34 ms | — |
| shape vector, 1000 candidates re-ranked | 0.610 | 1.37 ms | 1.48 ms | — |

On the demo market's 3,544 stretches (under Edge's indexing threshold) the order is the same:
the shape vector 0.134, MaxSim 0.017, MaxSim with places 0.135 at twenty times the latency.

What it says:

- No multivectors. A column vector carries a column's kind, size and mark; MaxSim matches
  each query column with its best column anywhere, so it loses the order that the alignment
  is about (0.002). Giving each column its place in the stretch brings it back to about the
  shape vector, for sixteen times the search time and twenty-five times the build.
- The vectors and the alignment rank differently: the shape vector finds stretches of the
  same outline, the alignment the same run of columns allowing a column more or less. Neither
  is wrong; they answer different questions.
- Where the alignment's answer is wanted, the shape vector as a first pass and the alignment
  as a re-rank of its candidates gets 61% of its top ten at 1000 candidates in 1.4 ms, a
  twenty-fifth of the brute force. That is the path if the sequence tools outgrow brute force.
