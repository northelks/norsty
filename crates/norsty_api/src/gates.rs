//! The gates' views of a hand-written strategy: its scenarios, its simulation with what the
//! as-of slider needs, and the shadow check against the live tracks.

use norsty_proto::gates::{
    Case, ChartSpec, Decision, Fill, Metrics, Scenarios, Shadow, ShadowRow, Simulation, Trade,
};

use crate::{Api, convert};

/// Bars of the shadow view's window.
const SHADOW_BARS: usize = 250;
/// Days a record may lag its counterpart on the other track and still be the same decision.
const SHADOW_SLACK_DAYS: i64 = 3;

fn strategy(name: &str) -> anyhow::Result<&'static norsty_strategies::Entry> {
    norsty_strategies::find(name).ok_or_else(|| anyhow::anyhow!("no strategy {name}"))
}

impl Api {
    /// One strategy's run on a symbol. The bars come raw with their splits, so a client
    /// adjusts them only for the splits known at its bar; the steps keep their bar.
    pub fn simulation(
        &self,
        strategy_name: &str,
        symbol: &str,
        from: Option<&str>,
    ) -> anyhow::Result<Simulation> {
        use norsty_backtest::{Config, Input, run};

        let entry = strategy(strategy_name)?;
        let data = crate::bars::load(self.data(), symbol, from)?;
        let mut config = Config::default();
        config.trace = norsty_strategy::Trace::On;
        let input = Input { bars: &data.bars, times: &data.times, splits: &data.splits };
        let running =
            entry.make(&norsty_strategies::Params { box_pct: None }).map_err(anyhow::Error::msg)?;
        let spec = running.chart();
        let report = run(running, input, &config)?;
        let column =
            |field: fn(&norsty_pnf::Bar) -> f64| data.bars.iter().map(field).collect::<Vec<f64>>();
        // Buy and hold on prices adjusted as known at each bar: a split never looks like a
        // crash.
        let mut bench = Vec::with_capacity(data.bars.len());
        let mut factor = 1.0;
        let mut first = None;
        for (i, bar) in data.bars.iter().enumerate() {
            factor *= data
                .splits
                .iter()
                .filter(|split| split.bar == i)
                .map(|split| split.ratio)
                .product::<f64>();
            let close = bar.close * factor;
            let base = *first.get_or_insert(bar.open * factor);
            bench.push(config.cash * close / base);
        }
        let mut peak = f64::MIN;
        let drawdown = report
            .equity
            .iter()
            .map(|equity| {
                peak = peak.max(*equity);
                if peak > 0.0 { equity / peak - 1.0 } else { 0.0 }
            })
            .collect();
        let metrics = report.metrics;
        Ok(Simulation {
            strategy: strategy_name.to_owned(),
            symbol: symbol.to_owned(),
            time: data.times.clone(),
            open: column(|b| b.open),
            high: column(|b| b.high),
            low: column(|b| b.low),
            close: column(|b| b.close),
            chart: ChartSpec {
                box_size: spec.box_size,
                reversal: spec.reversal,
                method: format!("{:?}", spec.method),
                scale: format!("{:?}", spec.scale),
            },
            splits: data.splits.iter().map(|split| (split.bar as u64, split.ratio)).collect(),
            equity: report.equity.clone(),
            bench,
            drawdown,
            fills: report
                .fills
                .iter()
                .map(|fill| Fill {
                    bar: fill.bar as u64,
                    qty: fill.qty,
                    price: fill.price,
                    fees: fill.fees,
                })
                .collect(),
            trades: report
                .trades
                .iter()
                .map(|trade| Trade {
                    entry_bar: trade.entry_bar as u64,
                    exit_bar: trade.exit_bar as u64,
                    return_fraction: trade.ret,
                    profit: trade.pl,
                })
                .collect(),
            steps: convert(&report.trace)?,
            metrics: Metrics {
                trades: metrics.trades as u64,
                total_return: metrics.total_return,
                sharpe: metrics.sharpe,
                max_drawdown: metrics.max_drawdown,
                exposure: metrics.exposure,
                win_rate: metrics.win_rate,
                fees: metrics.fees,
            },
        })
    }

    /// Every synthetic case of a strategy run through its driver, each with its verdict,
    /// its closes on made-up days, its decisions and its trace.
    pub fn scenarios(&self, strategy_name: &str) -> anyhow::Result<Scenarios> {
        use norsty_sim::scenario::{self, Arrival};

        let entry = strategy(strategy_name)?;
        let params = norsty_strategies::Params { box_pct: None };
        let mut cases = Vec::new();
        for case in entry.scenarios {
            let arrival = match case.arrival {
                Arrival::Steady => "steady",
                Arrival::Gap => "gap",
            };
            let mut out = Case {
                name: case.name.to_owned(),
                tokens: case.tokens.to_owned(),
                arrival: arrival.to_owned(),
                ok: false,
                error: None,
                close: None,
                decisions: None,
                steps: None,
            };
            match entry.make(&params).and_then(|running| scenario::run(running, case)) {
                Ok(ran) => {
                    let verdict = (case.expect)(&ran);
                    out.ok = verdict.is_ok();
                    out.error = verdict.err();
                    out.close = Some(ran.bars.iter().map(|bar| bar.close).collect());
                    out.decisions = Some(
                        ran.decisions
                            .iter()
                            .map(|d| Decision { bar: d.bar as u64, target: d.target })
                            .collect(),
                    );
                    out.steps = Some(convert(&ran.trace)?);
                }
                Err(e) => out.error = Some(format!("the case does not build: {e}")),
            }
            cases.push(out);
        }
        let passed = cases.iter().filter(|case| case.ok).count() as u64;
        Ok(Scenarios { strategy: strategy_name.to_owned(), passed, cases })
    }

    /// What the strategy decided in simulation over the last bars of a symbol against what
    /// was recorded live, on three tracks: the simulation, the shadow agent's decisions
    /// (memory) and the filled orders of the Alpaca paper account (read only). Each record
    /// says whether the other side has the same decision within a few days.
    pub fn shadow(&self, strategy_name: &str, symbol: &str) -> anyhow::Result<Shadow> {
        use norsty_backtest::{Config, Input, run};

        let entry = strategy(strategy_name)?;
        let data = crate::bars::load(self.data(), symbol, None)?;
        let input = Input { bars: &data.bars, times: &data.times, splits: &data.splits };
        let report = run(
            entry.make(&norsty_strategies::Params { box_pct: None }).map_err(anyhow::Error::msg)?,
            input,
            &Config::default(),
        )?;
        let from = data.times.len().saturating_sub(SHADOW_BARS);
        let start = data.times.get(from).copied().unwrap_or(0);
        let end = data.times.last().copied().unwrap_or(0);
        // (time, target) of each track.
        let sim: Vec<(i64, f64)> = report
            .decisions
            .iter()
            .filter(|d| d.bar >= from)
            .filter_map(|d| Some((*data.times.get(d.bar)?, d.target)))
            .collect();
        let memory = crate::memory::open(self.data())?;
        let key = format!("shadow:{strategy_name}");
        let mut live: Vec<(i64, f64)> = memory
            .all()?
            .into_iter()
            .filter(|fact| fact.subject == symbol && fact.key == key && fact.known_to.is_none())
            .filter_map(|fact| Some((fact.value["t"].as_i64()?, fact.value["target"].as_f64()?)))
            .filter(|(t, _)| *t >= start)
            .collect();
        live.sort_by_key(|(t, _)| *t);
        live.dedup();
        let after = jiff::Timestamp::from_second(start)?.to_string();
        let orders = format!(
            "/v2/orders?status=closed&symbols={symbol}&after={after}&limit=500&direction=asc"
        );
        let (paper, paper_note): (Vec<(i64, f64, f64)>, Option<String>) =
            match self.paper_get(&orders) {
                Ok(orders) => (
                    orders
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|order| order["status"] == "filled")
                        .filter_map(|order| {
                            let at: jiff::Timestamp = order["filled_at"].as_str()?.parse().ok()?;
                            let price: f64 = order["filled_avg_price"].as_str()?.parse().ok()?;
                            let target = if order["side"] == "buy" { 1.0 } else { 0.0 };
                            Some((at.as_second(), target, price))
                        })
                        .collect(),
                    None,
                ),
                Err(e) => (Vec::new(), Some(format!("paper orders not read: {e}"))),
            };
        let near = |track: &[(i64, f64)], t: i64, target: f64| {
            track.iter().any(|(u, g)| {
                (u - t).abs() <= SHADOW_SLACK_DAYS * 86_400 && (g - target).abs() < 1e-9
            })
        };
        let mut live_all = live.clone();
        live_all.extend(paper.iter().map(|(t, g, _)| (*t, *g)));
        let row = |time: i64, target: f64, matched: bool| ShadowRow {
            time,
            target,
            matched,
            price: None,
        };
        Ok(Shadow {
            strategy: strategy_name.to_owned(),
            symbol: symbol.to_owned(),
            from: start,
            to: end,
            slack_days: SHADOW_SLACK_DAYS,
            sim: sim.iter().map(|(t, g)| row(*t, *g, near(&live_all, *t, *g))).collect(),
            shadow: live.iter().map(|(t, g)| row(*t, *g, near(&sim, *t, *g))).collect(),
            paper: paper
                .iter()
                .map(|(t, g, price)| ShadowRow {
                    price: Some(*price),
                    ..row(*t, *g, near(&sim, *t, *g))
                })
                .collect(),
            paper_note,
            live_started: live
                .first()
                .map(|(t, _)| *t)
                .or_else(|| paper.first().map(|(t, _, _)| *t)),
        })
    }
}
