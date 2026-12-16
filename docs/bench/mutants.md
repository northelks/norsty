# Mutation testing

`cargo mutants -p <crate> --jobs 3 --timeout 120` (cargo-mutants 27.1), Apple M2, 2026-12-16
(plan C9). Caught: a test failed on the mutant; missed: every test passed; unviable: the
mutant did not build. The score is caught over caught and missed.

| Crate | Run | Mutants | Caught | Missed | Score | What changed |
|---|---|---|---|---|---|---|
| `norsty_dsl` | first | 378 | 210 | 115 | 65% | — |
| `norsty_dsl` | after `tests/semantics.rs` and v1's tests | 510 | 382 | 69 | 85% | conditions that block, comparisons, a box's move, the checker's refusals, v1's exits and conditions |
| `norsty_pnf` (construction, patterns, counts) | first | 808 | 674 | 89 | 88% | — |
| `norsty_pnf` (the same) | after `tests/construction_edges.rs` | 808 | 702 | 61 | 92% | a bar moving both ways, `price_columns`, the congestion's tie, single row and lean edges |

What still survives in `norsty_dsl`: the terminal colours of `highlight` (cosmetic), and the
English of a few `explain` phrasings; the count arithmetic and the reported stop are tested
since (`min_reward_risk_reads_the_count_exactly`, `the_running_program_tells_the_driver_its_stop_and_name`).

What still survives in `norsty_pnf`'s core: comparisons at an exact `EPS` or an always-true
`marks > 0` (equivalent mutants), and the boundaries of the chapter's judgement in
`fulcrums`, `semi_catapults`, `control` and `pole_trades` (whether two times the mean, or two
tests, is in or out), which the synthetic charts do not land on exactly. The other modules of
`norsty_pnf` (1,245 mutants: overlays, sequences, stops, breadth, the TA readers) have not run
yet.
