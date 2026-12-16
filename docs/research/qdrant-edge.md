# What Qdrant Edge 0.9 offers the research index

Read from the `qdrant-edge` 0.9.0 crate's source on 2026-12-16 (plan Q0), for the steps of
stage Q. Each item names where it sits in the crate; check again on an upgrade.

| Feature | In Edge 0.9 | For |
|---|---|---|
| Nearest search, filters, a time window | yes (`QueryEnum::Nearest`, filters) | in use: shapes, news, memory |
| Recommendation from liked and disliked points | yes (`RecommendBestScore`, `RecommendSumScores`) | in use: `Search::like`, `unlike` |
| Discovery: a target and context pairs (positive, negative) | yes (`QueryEnum::Discover`, `DiscoverQuery`) | Q3: "like this breakout, unlike these failed ones" |
| Context search: pairs only, no target | yes (`QueryEnum::Context`) | Q3: exploring between examples |
| Multivectors compared by MaxSim | yes (`EdgeVectorParams::multivector_config`, `MultiVectorComparator`) | Q4: a stretch as one vector per column |
| Quantization per vector | yes (`QuantizationConfig`: scalar, product, binary, turbo) | Q5: the shapes collection |
| A distance matrix of sampled points | yes (`SearchMatrixRequest`: sample size, neighbours per sample, a filter) | Q6: the shape map's projection |
| Grouping and facets | yes (`GroupRequest`, `FacetRequest`) | Q1: event studies by symbol |
| Sparse vectors, BM25 | yes (`EdgeSparseVectorParams`, `bm25`) | in use: hybrid search |

Nothing stage Q needs is missing; none of it needs a server.
