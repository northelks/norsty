# The retrieval eval: analogues beside the blind chart (plan A2r.4)

**Question.** Does `read_chart` read a chart better when it also sees the stretches of
other symbols most like the chart's last finished stretch, and what followed them?

**Method.** `norsty lfn retrieval read_chart [--cases N] [--local MODEL]`.

- Charts: from the store in use, in rounds: each symbol's 1% x 3 blind chart at bar 250,
  then every 60 bars after (its charts barely overlap), until N (40 by default). A chart is
  built from the closes up to its bar only.
- Analogues: `Api::analogues` as of the chart's bar: the five nearest stretches of other
  symbols in the shape index (hybrid: dense shape and token words), without their names
  or dates; the move twenty bars after a stretch shows only when it was known by the
  chart's bar. Charts with no analogue are skipped.
- Arms: the same chart read twice by the same model, without the analogues and with them.
- Score against the close twenty bars after the chart's bar: up is right at +3% or more,
  down at -3% or less, flat under 3% either way. "Confident" is the researcher's rule
  (up or down with confidence 0.55 or more: a thesis would be stated); `confident_right`
  is what matters for the theses.
- Answers are cached in `data/state.db`: a second run costs nothing, `--replay` makes no
  call at all.

**Caveat.** The outcome gate found that similar shapes do not predict returns on their
own; the prompt says so. The eval asks whether they help the reader, not whether they
forecast. Forty charts is a small sample: a difference of a few readings is noise.

**Numbers.** Not run yet: the run calls Claude and waits for the user's word.
