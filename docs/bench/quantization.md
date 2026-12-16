# Quantization of the P&F shapes

`crates/norsty_search/examples/shape_quant.rs` (plan Q5): the shapes collection rebuilt three
ways and searched with 200 stored shapes as queries, over the whole history and over its first
half (a `known_at` filter, as an honest search runs). Recall@10 against brute force. Apple M2,
release, 2026-12-16. The shapes are 48-dimensional (16 columns of three features).

On 254,369 shapes, the store of a full download:

| Kept as | Recall@10 | Recall@10, half the history | p50 | p95 | Build | On disk |
|---|---|---|---|---|---|---|
| brute force | 1 | 1 | 15.1 ms | 91.8 ms | — | — |
| HNSW, f32 | 1.000 | 0.986 | 0.53 ms | 1.03 ms | 12.7 s | 351 MB |
| HNSW, int8 + rescoring (×2) | 0.884 | 0.757 | 0.43 ms | 1.32 ms | 9.9 s | 363 MB |
| HNSW, binary + rescoring (×3) | 0.007 | 0.000 | 0.08 ms | 3.70 ms | 6.2 s | 380 MB |

On the demo market's 14,036 shapes all but binary find every neighbour; the collection is
under Edge's indexing threshold there, so it is searched without HNSW.

What it says:

- Keep the shapes in f32. The raw vectors are 49 MB; quantized copies are kept beside them, so
  the disk grows, and the search is no faster at 48 dimensions.
- int8 loses an eighth of the neighbours, a quarter under a time filter, even with rescoring:
  the shapes' values bunch in a narrow range that eight bits cut coarsely.
- Binary keeps a sign a dimension, and the shapes' features are mostly positive: nearly every
  shape has the same bits. It is for centred embeddings (BGE's 384), not for these.
- The news vectors (384-dimensional BGE, `ann_bench.rs`) are where int8 can pay; that is
  measured there.
