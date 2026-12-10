---
name: honest-research
description: Judging whether a strategy's result is real, with the trial ledger, the deflated Sharpe and overfitting checks. Load before saying a strategy works or comparing variants.
---

# Honest research

Every backtest and every grid point is a trial in the ledger (`data/trials.jsonl`). A
result means nothing without the number of tries behind it.

- Read the run's honest report (the backtest of P4) warnings first. Deflated Sharpe under 0.95 after many trials:
  likely luck. The probability of backtest overfitting over 0.5: the grid found noise.
- Compare against buy and hold on each symbol, and count the symbols it beats.
- Costs: the report recomputes Alpaca's fees and slippage on the real fills; a strategy
  that assumes less than that is optimistic.
- Recorded model answers: coverage under 90 % means the rules often did not see an answer.
- Before adding a rule, write down what it should change and check it on the same data;
  after it, the trial count went up, so the bar for "better" did too.
- A result must be made again from its pinned strategy version and data.
Say "may be luck" when the numbers say so. A smaller honest result beats a big lucky one.
