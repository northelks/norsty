# Coverage of the book (B0)

Every section of the book's contents, by chapter, mapped to where `norsty_pnf` does it and
the test that checks it, or marked **gap** with the plan step that closes it (stage B of
the working plan). Section names are our own short labels for the topics, not the book's
headings. Paths are relative to `crates/norsty_pnf/`; tests live in `tests/`.

Status: **done** (module and test), **part** (module, but part of the section missing),
**gap** (nothing yet), **n/a** (no program behaviour: history, the author's advice on
reading).

## Introduction and chapter 1: history and the idea

| Topic | Status | Where |
|---|---|---|
| Technical analysis, the origin and naming of the charts, their use over the years | n/a | — |

## Chapter 2: characteristics and construction

| Topic | Status | Where / test |
|---|---|---|
| Xs, Os, boxes, box and reversal size, no time axis, no volume | done | `construction` / `vectors.rs` `every_method_and_scale_matches_the_vectors`, `columns_alternate` |
| Price gaps drawn as boxes no bar traded | done | `params::gaps` / `stops.rs` `gaps_are_boxes_no_bar_traded` |
| 1-box charts and one-step-back | done | `construction` / `ta_props.rs` `one_step_back_marks` |
| Building a 1-box chart from data | done | `construction::build` / `vectors.rs` |
| 3-box charts, built from the 1-box chart, the asymmetric filter | done | `construction` / `vectors.rs` |
| 5-box, 2-box and other reversals | done | `construction` (any reversal) / `vectors.rs` |
| Close-only method, also on live data | done | `construction`, `construction::live` / `live_equals_build` |
| High/low method, live data and its problems | done | `construction` (`Method::HighLow`) / `vectors.rs` |
| Low/high and OHLC methods | done | `construction` (`Method::LowHigh`, `Method::Ohlc`, `ohlc_sequence`) / `ohlc_order_of_every_bar_shape`, mid-range doji tests |
| End-of-interval charts (any bar length) | done | `construction` takes any bars; intraday through the store |
| Log scale, naming, log or arithmetic, stops on log charts | done | `construction::Scale` (`ScaleKind::Log`) / `scale_price_inverts_level`, `vectors.rs` |

## Chapter 3: patterns and signals

| Topic | Status | Where / test |
|---|---|---|
| Why 1-box charts matter | n/a | — |
| Double tops and bottoms, continuation or reversal | done | `patterns::find` (`Pattern::Double`, `Context`) / `continuation_double_top`, `double_bottom_mirrors_the_top` |
| Reversal patterns on 1-box charts | done | `Pattern::SemiCatapult` / `one_box_semi_catapult_after_congestion`; `patterns::fulcrums` / `a_fulcrum_bottom_confirmed_by_the_next_buy` |
| Triple tops and bottoms on 3-box and 1-box charts | done | `Pattern::Triple`, `Pattern::Multiple` / `triple_and_multiple_tops` |
| Compound patterns | done | `Event::resistance_left` ("look left"), `patterns::control` (the times the level held) / `control_counts_the_times_a_level_held` |
| When to ignore a signal | done | `Context`, `trendlines::stance`, `Event::is_minor` (a column to the left still at the level) / `minor_signals_inside_a_bigger_pattern` |
| Control and its reassertion (which side fails short first) | done | `patterns::control` (`held`, `fell_short`, `reasserted`) / `control_sees_a_sell_won_back_inside_the_pattern`, `control_counts_columns_that_fell_short`, `control_of_a_sell_mirrors_the_buy` |
| Triangles: upside, downside, symmetrical | done | `Triangle` / `upside_triangle_before_the_breakout` |
| Breakout and pullback, 3-box and 1-box catapults | done | `Pattern::Catapult`, `Pattern::SemiCatapult` / `catapult_after_a_triple_top_and_a_pullback`, `no_catapult_when_the_pullback_gives_a_sell` |
| Traps (bull, bear), trading them, shakeouts | done | `Pattern::Trap`, `trendlines::shakeouts`, `patterns::trap_trades` / `bull_trap_then_broadening`, `a_shakeout_leaves_the_support_standing`, `a_trap_trade_loses_the_pattern_depth` |
| Broadening patterns, also on 1-box charts | done | `Pattern::Broadening` / `bull_trap_then_broadening` |
| Bullish and bearish patterns reversed | done | `Pattern::PatternReversed` / `bearish_pattern_reversed` |
| Poles, trading them, on 1-box charts, opposing poles | done | `Pattern::Pole`, `patterns::pole_trades` / `high_pole_at_half_of_the_column`, `ten_x_pole_is_made_at_the_fifth_o`, `a_pole_trade_completes_or_cancels` |
| Congestion analysis | done | `patterns::congestion`, `congestion_before` (marks per row, the busiest, accumulation or distribution) / `congestion_leans_where_its_activity_sits` |
| The fulcrum, its strength and weakness | done | `patterns::fulcrums` (`confirmed`, `failed`) / `a_fulcrum_bottom_fails_below_its_low`, `a_fulcrum_top_mirrors_the_bottom`, `fulcrums_never_see_later_bars` |
| 2-box charts | done | any reversal in `construction`; patterns are reversal-agnostic |

## Chapter 4: trend lines

| Topic | Status | Where / test |
|---|---|---|
| Trend line breaks | done | `trendlines::Break` / `bullish_support_from_the_low_and_its_break` |
| 45° support and resistance: rationale, where, drawing rules | done | `trendlines::main_lines` / same |
| Different reversals and log scale | done | `main_lines` on any chart / `lines_never_see_later_bars` |
| Internal 45° lines | done | `trendlines::internal_lines` / `internal_line_from_a_reaction_low` |
| Measuring the strength of 45° lines | done | `trendlines::strength` (touches, near touches, the cluster around), `strongest_at` / `strength_counts_touches_known_by_the_bar`, `reactions_one_box_short_are_near_touches`, `a_touched_internal_line_outranks_an_untouched_main_one`, `strength_never_sees_later_bars` |
| Parallel lines | done | `trendlines::parallel` / `parallel_through_the_top_after_the_longest_reaction` |
| Signals read against the line | done | `trendlines::stance`, `confirmation` / `signals_read_against_the_line` |
| 45° or subjective lines | done | 45° only, by design; a break counts with a signal (`trendlines::confirmation`), as the chapter's summary asks; without one the reader judges (`Confirmation::None`, `Break::depth`) |

## Chapter 5: price targets

| Topic | Status | Where / test |
|---|---|---|
| 1-box horizontal counts | done | `counts::one_box`, `one_box_by` (`RowRule`: busiest, middle, breakout, breakout base) / `one_box_count_across_the_busiest_row`, `the_four_row_rules_agree_closely` |
| 3-box vertical counts, up and down, establishment and activation | done | `counts::vertical` / `vertical_count_off_a_bottom_through_its_life`, `downside_vertical_count_mirrors`, `second_move_off_a_bottom_after_a_short_first` |
| 3-box horizontal counts | done | `counts::horizontal` / `horizontal_count_across_a_base` |
| No time scale; nearest counts first | done | `Count::open_at` |
| Clusters of counts | done | `counts::clusters` / `clusters_and_retracements` |
| Negated counts | done | `Count` life / `a_count_below_its_anchor_is_negated` |
| Opposing counts | done | `counts::opposing_at` / `counts_read_the_trend_and_the_counter` |
| Trend strength from counts | done | `counts::trend_counts` (`TrendCounts`) / `counts_read_the_trend_and_the_counter` |
| Unfulfilled counts | done | `counts::unfulfilled_at` / `counts_read_the_trend_and_the_counter` |
| Improbable and impossible counts | done | `Count::impossible` / `impossible_downside_count` |
| Counts on different time horizons | done | `horizons::shared_targets` (open targets of several charts homing in) / `targets_shared_across_horizons_group_together` |
| A good or a bad counter (its record) | done | `counts::record_at` (met, negated, open as known at a bar) / `counts_read_the_trend_and_the_counter` |
| Counts on close, high/low, low/high, OHLC charts | done | `counts::find` takes any chart |
| Counts on other reversals | done | `counts::find` |
| Counts on log charts and their accuracy | done | `log_scale_counts_follow_the_log_rule` |
| De Villiers and Taylor horizontal count | done | `counts::de_villiers_taylor` (`Measure::RowTimesReversal`) / `de_villiers_taylor_counts_the_row_times_the_reversal` |
| Risk:reward from vertical and horizontal counts, 3-box and 1-box | done | `Count::reward_to_risk` |
| Risk:reward on shorts | done | `Count::reward_to_risk` reads both sides / `reward_to_risk_on_the_short_side` |
| Fibonacci retracements | done | `counts::retracements` / `clusters_and_retracements` |

## Chapter 6: analysing charts

| Topic | Status | Where / test |
|---|---|---|
| What changing reversal, box, time frame or method does | n/a | — (the effect is the construction itself) |
| Choosing the parameters: horizon, reversal, box, method, time frame, scale | done | `params::pct_box`, `params::volatility_box`, `ta::atr_box` / `box_sizes`, `atr_box_examples` |
| Consistency, showing gaps | done | `params::gaps` / `gaps_are_boxes_no_bar_traded` |
| Volatility-based box sizes | done | `params::volatility_box`, `ta::atr_box` |
| Analysing 3-box charts | done | `reading::read` (chapter 11's order) |
| Flipping charts | done | `flip` (prices, `Mirror`), `BlindChart::flipped` / `tests/flip.rs` (every fact mirrors), `norsty lfn flip read_chart` |
| A shorter-term view (3-box and 1-box); changing time frames | done | `horizons::Horizon` (a chart, its log and its bar times), `trends_at` / `each_horizon_trends_as_its_own_chart_by_then`, `an_intraday_horizon_knows_its_hours_up_to_the_moment` |
| Analysing 1-box and 2-box charts | done | `reading::read` on any chart; the 1-box facts of B2: `fulcrums`, `congestion_before`, semi-catapults |
| Stops: limiting a loss | done | `stops::signal_stop` / `signal_stop_is_a_box_below_the_last_o_column` |
| Trailing stops, volatility-based, column changes | done | `stops::trailing`, `column_change_reversal` / `percent_trailing_stop_steps_with_new_highs_and_breaks`, `distance_stop_uses_the_value_at_the_bar`, `column_change_stop_reversal` |
| Low-risk entries | done | `stops::low_risk_entries` / `low_risk_entry_off_a_higher_base_in_an_uptrend` |

## Chapter 7: charts of indicators

| Topic | Status | Where / test |
|---|---|---|
| P&F of relative strength | done | `indicators::relative_strength`, `indicators::chart` / `relative_strength_starts_at_100` |
| Counts on relative-strength charts | done | `counts::find` on `indicators::chart`, read by `reading::read_with_relative` / `an_outperformer_reads_bullish_on_both_charts` |
| RS readings beside the price chart's | done | `scan` reports the RS side; `reading::Readings` (the RS chart's lines, signal, stance and counts beside the price's, `agree`) / `an_outperformer_reads_bullish_on_both_charts` |
| P&F of on-balance volume | done | `indicators::obv` / `obv_adds_on_up_closes`, `obv_box_is_a_share_of_the_range_so_far` |
| P&F of oscillators | done | `indicators::momentum` / `momentum_is_a_percentage_change` |

## Chapter 8: optimisation

| Topic | Status | Where / test |
|---|---|---|
| For and against; the approach; test parameters | done | `norsty_backtest::optimise::Grid::book` / `the_book_grid` |
| Data consistency and adaptability | done | `norsty_backtest::optimise::rolling` / `optimise_ranks_and_rolling_sees_only_its_window` |
| Alternative exits | done | `norsty_backtest::optimise::Exit` / `a_tight_stop_closes_before_the_signal` |
| Index constituents for longs (FTSE 100, S&P 100) | **gap** | B7 (S&P 100 on the user's downloads, through the ledger) |
| Optimising for shorts | done | `norsty_backtest::optimise::Direction` (analysed, never traded); universe runs: `norsty optimise` (B7) |
| Specific patterns: catapult and triple-top entries | done | `norsty_backtest::optimise::Entry` (basic, triple, catapult) / `optimising_for_triple_tops_and_catapults` |

## Chapter 9: market breadth

| Topic | Status | Where / test |
|---|---|---|
| A caveat on breadth | done | `breadth::Survivorship` on every `BreadthLine` (`marked_line`); ours is `Biased` (no membership history) |
| Bullish Percent as a line, divergence | done | `breadth::line` (`Measure::BullishPercent`), `divergences` / `bullish_percent_counts_the_last_signal`, `a_new_high_without_breadth_is_a_divergence` |
| Bullish Percent's sensitivity | done | `Constituent::drawn` (one box for every member) / `a_smaller_box_makes_bullish_percent_quicker` |
| Bullish Percent as a P&F chart; on other construction methods | done | `breadth::zone`, `crossings`, `breadth::chart` (points box, reversal) / `zones_and_crossings`, `bullish_percent_as_its_own_chart` |
| Bullish Trend Percent | done | `Measure::BullishTrendPercent` / `bullish_trend_percent_uses_the_standing_line` |
| X-Column Percent | done | `Measure::XColumnPercent` / `x_column_percent_follows_the_current_column` |
| Other P&F breadth measures | done | the chapter's two besides Bullish Percent: `Measure::BullishTrendPercent`, `Measure::XColumnPercent` |
| Breadth on other markets | n/a | US stocks only |

## Chapter 10: advanced techniques

| Topic | Status | Where / test |
|---|---|---|
| Moving averages on 3-box and 1-box charts, fine-tuning | done | `overlays::column_average`, `crossovers` / `centres_and_averages_run_over_columns`, `a_crossover_is_known_when_its_column_is_complete` |
| Parabolic SAR, earlier signals | done | `overlays::parabolic`, `filtered` / `parabolic_switches_down_after_the_top`, `the_switch_lets_through_the_next_signal_its_way` |
| Parabolic on 1-box charts; its acceleration factor | done | `overlays::parabolic(chart, step, max)` / `the_parabolic_on_one_box_charts_and_its_factor` |
| Parabolic with trend lines | done | `overlays::switch_stance` / `a_parabolic_sell_above_the_support_only_closes_a_long` |
| Bollinger Bands: overbought, oversold, the squeeze | done | `overlays::bollinger`, `squeezes` / `bands_and_squeezes` |
| Price-level activity and volume-at-price histograms | done | `overlays::price_activity`, `volume_at_price` / `activity_counts_marks_known_by_the_bar` |
| The effect of gaps on the histograms | done | `overlays::price_activity_traded` (gap boxes left out) / `gaps_are_left_out_of_traded_activity` |

## Chapter 11: chart examples

| Topic | Status | Where / test |
|---|---|---|
| Reading a chart in order (line, signal, stance, counts, column) | done | `reading::read` / `reading_follows_the_books_order` |
| The worked instruments (currencies, gold, oil, indices, futures, yields, stocks) | n/a | US stocks only; the acceptance run on the book's US names is B11 (the user's) |

## Chapter 12: bullish and bearish stocks

| Topic | Status | Where / test |
|---|---|---|
| Buy, sell and watch lists | done | `scan::classify` / `a_fresh_buy_with_trend_and_short_confirmation_is_a_buy`, `a_correcting_short_chart_puts_it_on_the_watchlist`, `an_old_signal_is_not_fresh` |
| Adding relative strength | done | `scan` / `relative_strength_side_is_reported` |

## Appendices

| Topic | Status | Where / test |
|---|---|---|
| A: building 2-box charts | done | `construction` / `vectors.rs` |
| B: building 1-box high/low charts | done | `construction` / `vectors.rs` |
| C: building log charts | done | `construction::Scale` / `vectors.rs`, `scale_price_inverts_level` |

## The gaps by step

| Step | Gaps |
|---|---|
| B2 | the fulcrum, congestion analysis, control, the strength of a level, early pole entries and traps as trade facts |
| B3 | the strength of 45° lines, the depth rule for unconfirmed breaks |
| B4 | De Villiers and Taylor, other 1-box widths, opposing and unfulfilled counts, trend strength from counts, the counter's record, time horizons, short reward:risk |
| B5 | the shorter-term view, informing charts |
| B6 | RS counts, RS in `Reading` |
| B7 | constituents, specific-pattern entries, shorts analysed |
| B8 | Bullish Percent's sensitivity, the other breadth measures |
| B9 | gaps in histograms, the 1-box parabolic and its acceleration factor, parabolic with lines |
