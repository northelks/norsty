//! A test in the size a model can read: its figures and newest decision, or one decision by
//! its day. The Terminal gets the whole run (`strategies.test`).

use norsty_market::time::ny_date;
use norsty_proto::strategies::{
    DatedFill, Decided, Decision, DecisionArgs, Newest, Period, Run, Summary, Tested,
};

use crate::api::Api;

/// The day of one of the run's bars.
fn day(run: &Run, bar: usize) -> Option<jiff::civil::Date> {
    run.times.get(bar.checked_sub(run.start)?).map(|&time| ny_date(time))
}

fn written(day: Option<jiff::civil::Date>) -> String {
    day.map(|day| day.to_string()).unwrap_or_default()
}

/// The returns over each stretch of days that `name` gives one name, from the close before it.
/// Both runs are over the same days.
fn periods(run: &Run, group: &Run, name: &str) -> Vec<Period> {
    let named = |time: &i64| ny_date(*time).strftime(name).to_string();
    let brought = |account: &[f64], first: usize, last: usize| {
        // The first day is counted from its own close, where the account starts.
        let before = account.get(first.saturating_sub(1))?;
        let after = account.get(last)?;
        (*before > 0.0).then(|| ((after / before - 1.0) * 10_000.0).round() / 10_000.0)
    };
    let mut first = 0;
    let mut out = Vec::new();
    for days in run.days.chunk_by(|a, b| named(a) == named(b)) {
        let last = first + days.len() - 1;
        if let (Some(strategy), Some(group)) =
            (brought(&run.equity, first, last), brought(&group.equity, first, last))
        {
            out.push(Period { period: named(&days[0]), strategy, group });
        }
        first = last + 1;
    }
    out
}

fn newest(run: &Run, decided: &Decided) -> Newest {
    let held: Vec<_> = decided.choices.iter().filter(|c| c.weight != 0.0).cloned().collect();
    Newest { date: written(day(run, decided.bar)), left: decided.choices.len() - held.len(), held }
}

/// What a model gets of a test.
#[must_use]
pub fn summary(tested: Tested) -> Summary {
    let Tested { run, group, tries, best_beats_luck } = tested;
    Summary {
        from: written(run.times.first().map(|&time| ny_date(time))),
        to: written(run.times.last().map(|&time| ny_date(time))),
        metrics: run.metrics,
        group: group.metrics,
        tries,
        best_beats_luck,
        years: periods(&run, &group, "%Y"),
        months: periods(&run, &group, "%Y-%m"),
        decisions: run.decisions.len(),
        fills: run.fills.len(),
        newest: run.decisions.last().map(|decided| newest(&run, decided)),
        strategy: run.strategy,
        settings: run.settings,
        timeframe: run.timeframe,
    }
}

impl Api {
    /// `strategies.decision`: the test is run again, which gives the same decisions. It goes
    /// through the ledger too, so settings nobody has tested cannot be looked at uncounted.
    pub fn strategy_decision(&self, args: &DecisionArgs) -> anyhow::Result<Decision> {
        let asked: jiff::civil::Date = args
            .date
            .parse()
            .map_err(|_| anyhow::anyhow!("{}: a day is written YYYY-MM-DD", args.date))?;
        let run = self.strategy_test(&args.test)?.run;
        let index = run
            .decisions
            .iter()
            .rposition(|decided| day(&run, decided.bar).is_some_and(|day| day <= asked))
            .ok_or_else(|| {
                let first = run.decisions.first().and_then(|decided| day(&run, decided.bar));
                anyhow::anyhow!(
                    "no decision on {asked} or before it; the first is of {}",
                    first.map_or_else(|| "no day".to_owned(), |day| day.to_string())
                )
            })?;
        let decided = &run.decisions[index];
        // A decision is made at a close, so its own bar's fills belong to the one before.
        let next = run.decisions.get(index + 1).map_or(usize::MAX, |next| next.bar);
        let fills = run.fills.iter().filter(|fill| fill.bar > decided.bar && fill.bar <= next);
        Ok(Decision {
            date: written(day(&run, decided.bar)),
            choices: decided.choices.clone(),
            fills: fills
                .map(|fill| DatedFill {
                    date: written(day(&run, fill.bar)),
                    symbol: fill.symbol.clone(),
                    qty: fill.qty,
                    price: fill.price,
                    fees: fill.fees,
                    cause: fill.cause,
                })
                .collect(),
        })
    }
}
