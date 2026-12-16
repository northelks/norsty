# Chapter 8's optimisation over the universe

`norsty optimise --top 100 --entry basic|triple|catapult` (plan B7): the book's grid (0.5% to
5% by 0.1%, close and high/low, 3-box: 92 points) with the chapter's dealing (1.5% each way
at the middle of the bar, closed trades only), run for each of the top 100 symbols of the
store's universe by dollar volume on the daily bars before 2024; the chosen parameters (the
most profitable point with at least ten trades) are then run on 2024 onwards. Every grid
point of every symbol is a try: 8,740. The best is judged by the deflated Sharpe (per trade)
against the tries with at least ten trades. Run 2026-12-16 on a full download.

The universe is today's top 100: symbols that fell out of the market are missing, so every
figure here leans optimistic (survivorship bias, as breadth's).

| Entry | Symbols | Tries with ≥ 10 trades | Luck's best Sharpe | Best (Sharpe / trade, deflated) | Bests beating luck | Held out: chosen vs the grid's mean | Chosen beat the mean |
|---|---|---|---|---|---|---|---|
| any basic top | 94 | 3,510 | 1.12 | NVDA 2% close, 12 trades, 0.71, 0.036 | 0 | +67.8% vs +63.1% | 56 of 94 |
| triple top | 78 | 469 | 1.46 | SMH 0.8% high/low, 10 trades, 0.57, 0.004 | 0 | −1.6% vs +8.3% | 22 of 78 |
| catapult | 0 | 0 | — | no point traded ten times | — | — | — |

What it says:

- No symbol's best parameters beat what the best of as many tries gives by luck. The book's
  advice to optimise per instrument finds parameters that fit the past; with every try
  counted, none stands out.
- Out of sample the chosen parameters do about as well as any on the grid for basic tops
  (56 of 94, a few points better on average, in a rising market), and worse for triple tops
  (22 of 78): the triple's best point is fitted to its few trades.
- Catapults are too rare on daily bars to optimise at all: no grid point closes ten trades.
- What holds is the chapter's own caution: a parameter set is a choice to revisit on
  overlapping windows (`optimise::rolling`), not a discovery. Shorts are analysed by the same
  code (`Direction::Short`) and never traded.

`--record` appends the 8,740 tries to the store's ledger as the family `book/optimise/<entry>`;
this run did not.
