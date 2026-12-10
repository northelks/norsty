# Strategies

DSL programs (`*.nrs`), each registered in `src/` with the synthetic P&F scenarios it must
pass (one file a program, one line in `src/lib.rs`). The CLI and the Terminal know them from
`norsty_strategies::all`. Programs are written by the writing agent and judged by the gates
(`norsty programs gate NAME`); the ones here are the examples and the programs that passed.

- `pnf_trend`: long on a buy above a 45° bullish support line, flat on the first sell or at
  the stop a box under the last O column.
