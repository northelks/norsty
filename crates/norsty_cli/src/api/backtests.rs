//! A strategy tested on the history in the store: the group of stocks as it was each month,
//! the run, the group itself held in equal parts beside it, and the trial in the ledger.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;
use std::sync::Arc;

use norsty_backtest::ledger::{self, Trial};
use norsty_backtest::market::{Bar, Market, Stock};
use norsty_backtest::portfolio::{Dealing, Strategy, decisions, run};
use norsty_backtest::stats;
use norsty_backtest::strategies::{BuyAndHold, Wanted, all, by_name, known};
use norsty_data::{Adjust, SessionSel, Store, StoreError};
use norsty_market::bars::{Bars, Tf};
use norsty_market::time::ny_midnight;
use norsty_proto::strategies::{NOT_ASKED, ParamRow, Run, StrategyRow, Tested};

use crate::api::{Api, paths};

pub use norsty_market::HELD_OUT_FROM;
/// Days of history before the first traded day, for signals that look a year back.
const HISTORY: i64 = 400;

/// Whether a run may look at the held-out period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldOut {
    Closed,
    Open,
}

/// Whether a test may ask the model what function agents have not answered yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asking {
    /// Only kept answers; a missing one stops the test before it runs.
    KeptOnly,
    /// The missing ones are asked first, then the test runs on kept answers like any other.
    Missing,
}

/// What to test on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The group: this many stocks by dollar volume, chosen anew each month.
    pub group: usize,
    /// The first traded day, `YYYY-MM-DD`.
    pub from: String,
    pub held_out: HeldOut,
}

fn date(day: &str) -> anyhow::Result<jiff::civil::Date> {
    day.parse().map_err(|_| anyhow::anyhow!("{day}: a day is written YYYY-MM-DD"))
}

/// Funds and other papers that are not common stock, from the asset list.
fn not_stocks(store: &Store) -> anyhow::Result<HashSet<String>> {
    let assets = norsty_data::meta::assets(store.layout())?.into_iter();
    Ok(assets.filter(|a| !a.is_stock()).map(|a| a.row.symbol).collect())
}

/// The market a question asks about, from the store at `root`.
pub fn market(root: &Path, question: &Question) -> anyhow::Result<Market> {
    let to = match question.held_out {
        HeldOut::Closed => Some(HELD_OUT_FROM),
        HeldOut::Open => None,
    };
    if let Some(to) = to {
        anyhow::ensure!(
            question.from.as_str() < to,
            "from {to} on the history is held out: ask for it openly"
        );
    }
    group_market(root, question.group, &question.from, to)
}

/// The `size` most traded stocks of each month from the day `from` to before the day `to`.
pub(crate) fn group_market(
    root: &Path,
    size: usize,
    from_day: &str,
    to: Option<&str>,
) -> anyhow::Result<Market> {
    let store = Store::open(root);
    let from = date(from_day)?;
    let history = from.checked_sub(jiff::Span::new().days(HISTORY))?.to_string();
    let to_day = to.map(date).transpose()?;
    let groups = store.top_by_dollar_volume(size, from, to_day, &not_stocks(&store)?)?;
    let symbols: BTreeSet<&String> = groups.iter().flat_map(|(_, symbols)| symbols).collect();
    anyhow::ensure!(!symbols.is_empty(), "no stocks with prices from {from_day}");

    let mut read = Vec::with_capacity(symbols.len());
    let mut days = BTreeSet::new();
    for symbol in symbols {
        let bars =
            store.bars(symbol, "1d", Some(&history), to, None, SessionSel::Rth, Adjust::Raw)?;
        days.extend(bars.t.iter().copied());
        read.push((symbol, bars));
    }
    let times: Vec<i64> = days.into_iter().collect();
    let day_of: BTreeMap<i64, usize> = times.iter().enumerate().map(|(i, t)| (*t, i)).collect();
    // The group standing on each day: the newest one chosen by then.
    let standing: Vec<Option<&Vec<String>>> = times
        .iter()
        .map(|t| groups.iter().rev().find(|(since, _)| since <= t).map(|(_, symbols)| symbols))
        .collect();

    let mut stocks = Vec::with_capacity(read.len());
    for (symbol, bars) in read {
        let mut row = vec![None; times.len()];
        for i in 0..bars.len() {
            row[day_of[&bars.t[i]]] = Some(Bar {
                open: bars.o[i],
                high: bars.h[i],
                low: bars.l[i],
                close: bars.c[i],
                volume: bars.v[i],
            });
        }
        let first = times[0];
        // An event on a day off counts from the next trading day.
        let on = |t: i64| Some(times.partition_point(|x| *x < t)).filter(|d| *d < times.len());
        let splits: Vec<(i64, f64)> =
            store.splits(symbol)?.into_iter().map(|(day, r)| (ny_midnight(day), r)).collect();
        let dividends = store
            .dividends(symbol)?
            .into_iter()
            .filter(|(t, _)| *t > first)
            // The store gives them in today's shares; the holder was paid for that day's.
            .map(|(t, amount)| {
                (t, amount * splits.iter().filter(|(s, _)| *s > t).map(|(_, r)| r).product::<f64>())
            })
            .filter_map(|(t, amount)| Some((on(t)?, amount)))
            .collect();
        stocks.push(Stock {
            symbol: symbol.clone(),
            bars: row,
            splits: splits
                .into_iter()
                .filter(|(t, _)| *t > first)
                .filter_map(|(t, ratio)| Some((on(t)?, ratio)))
                .collect(),
            dividends,
            member: standing.iter().map(|g| g.is_some_and(|g| g.contains(symbol))).collect(),
        });
    }
    let start = times.partition_point(|t| *t < ny_midnight(from));
    Ok(Market::new(times, stocks)?.starting(start))
}

/// `market` with the bars of `timeframe` over it, from its first traded day on: what came
/// before is known by days. The 5-minute bars in the store make every width.
fn with_bars(root: &Path, market: Market, timeframe: Tf) -> anyhow::Result<Market> {
    let store = Store::open(root);
    let day = |t: i64| norsty_market::time::ny_date(t).to_string();
    let (Some(first), Some(last)) = (market.days().get(market.start()), market.days().last())
    else {
        anyhow::bail!("no traded days to read bars for");
    };
    let from = day(*first);
    let to = norsty_market::time::ny_date(*last).tomorrow()?.to_string();
    let read = |stock: &Stock| -> anyhow::Result<Bars> {
        let (from, to) = (Some(from.as_str()), Some(to.as_str()));
        let (session, adjust) = (SessionSel::Rth, Adjust::Raw);
        match store.bars(&stock.symbol, timeframe.name(), from, to, None, session, adjust) {
            Err(StoreError::UnknownSymbol(_)) => Ok(Bars::default()),
            // A word a bar, for millions of bars, and all of them the regular session.
            other => Ok(Bars { s: Vec::new(), ..other? }),
        }
    };
    let bars: Vec<Bars> = market.stocks().iter().map(read).collect::<anyhow::Result<_>>()?;
    let mut times: Vec<i64> = bars.iter().flat_map(|b| b.t.iter().copied()).collect();
    times.sort_unstable();
    times.dedup();
    let rows = bars.into_iter().map(|bars| row(&times, &bars)).collect();
    let market = market.with_bars(timeframe, times, rows)?;
    complete(&market)?;
    Ok(market)
}

/// Refuses a market where stocks of the group lack their bars on days they traded: left out
/// silently, they would make the test one of the stocks somebody happened to download.
fn complete(market: &Market) -> anyhow::Result<()> {
    let mut traded = vec![vec![false; market.days().len()]; market.stocks().len()];
    for bar in 0..market.times().len() {
        for (stock, days) in traded.iter_mut().enumerate() {
            days[market.day_of(bar)] |= market.bar(stock, bar).is_some();
        }
    }
    let first = market.first_day();
    let mut lacking = Vec::new();
    for (stock, days) in market.stocks().iter().zip(&traded) {
        let wanted = |day: &usize| {
            stock.member.get(*day).copied().unwrap_or(true) && stock.bars[*day].is_some()
        };
        let member = (first..days.len()).filter(wanted).count();
        let absent = (first..days.len()).filter(wanted).filter(|day| !days[*day]).count();
        // A day or two may lack trades in the regular session.
        if absent * 50 > member {
            lacking.push(stock.symbol.as_str());
        }
    }
    anyhow::ensure!(
        lacking.is_empty(),
        "{} stocks of the group have no 5-minute bars for days they were in it: norsty ingest minutes --symbols {}",
        lacking.len(),
        lacking.join(",")
    );
    Ok(())
}

/// `bars` laid out over `times`, which hold every time they have.
fn row(times: &[i64], bars: &Bars) -> Vec<Option<Bar>> {
    let mut next = 0;
    times
        .iter()
        .map(|t| {
            let i = next;
            (bars.t.get(i) == Some(t)).then(|| {
                next += 1;
                Bar {
                    open: bars.o[i],
                    high: bars.h[i],
                    low: bars.l[i],
                    close: bars.c[i],
                    volume: bars.v[i],
                }
            })
        })
        .collect()
}

/// The strategies there are, those of the user's folder that wait to be built last.
#[must_use]
pub fn strategies() -> Vec<StrategyRow> {
    all()
        .map(|known| StrategyRow {
            name: known.name.to_owned(),
            what: known.what.to_owned(),
            timeframes: known.timeframes.iter().map(|t| t.name().to_owned()).collect(),
            params: known
                .params
                .iter()
                .map(|p| ParamRow {
                    name: p.name.to_owned(),
                    what: p.what.to_owned(),
                    usual: p.usual,
                    least: p.least,
                    most: p.most,
                    step: p.step,
                })
                .collect(),
            functions: known.functions.iter().map(|&f| f.to_owned()).collect(),
            origin: super::own::origin(known.name),
        })
        .chain(super::own::not_built())
        .collect()
}

/// A timeframe by the name a person or a client gives.
pub fn timeframe(name: Option<&str>) -> anyhow::Result<Option<Tf>> {
    name.map(|name| Tf::parse(name).ok_or_else(|| anyhow::anyhow!("no timeframe {name}")))
        .transpose()
}

/// The ledger's family of a strategy; the prefix is from when every strategy was a daily one.
#[must_use]
pub fn family(strategy: &str) -> String {
    format!("daily/{strategy}")
}

impl Api {
    /// `strategies.test`: a named strategy with its own settings, never on the held-out
    /// period.
    pub fn strategy_test(
        &self,
        args: &norsty_proto::strategies::TestArgs,
    ) -> anyhow::Result<Tested> {
        let wanted = Wanted {
            timeframe: timeframe(args.timeframe.as_deref())?,
            settings: args.settings.clone(),
            ..Wanted::default()
        };
        let question = Question {
            group: args.group.unwrap_or(100),
            from: args.from.clone().unwrap_or_else(|| "2018-01-01".to_owned()),
            held_out: HeldOut::Closed,
        };
        let asking = if args.ask { Asking::Missing } else { Asking::KeptOnly };
        self.test(&args.name, wanted, &question, &Dealing::default(), asking)
    }

    /// Tests the strategy `name`. One that asks function agents is rehearsed first, without
    /// dealing, to learn what it will ask; the run itself meets only kept answers, so it is
    /// the same every time.
    pub fn test(
        &self,
        name: &str,
        mut wanted: Wanted,
        question: &Question,
        dealing: &Dealing,
        asking: Asking,
    ) -> anyhow::Result<Tested> {
        let days = market(self.data(), question)?;
        // The group is held by days whatever the strategy's bars, so its figures are the same
        // beside every strategy.
        let group = run(&mut BuyAndHold::new(Tf::D1), &days, dealing)?;
        let timeframe = by_name(name, &wanted)?.timeframe();
        let market = if timeframe == Tf::D1 {
            days
        } else {
            anyhow::ensure!(
                !norsty_data::demo::is_demo(self.data()),
                "the demo market has bars finer than a day only for its last {} days: a test on them needs your own Alpaca data",
                norsty_data::demo::MINUTE_DAYS
            );
            with_bars(self.data(), days, timeframe)?
        };
        let functions = known(name)?.functions;
        if !functions.is_empty() {
            let answers = Arc::new(crate::api::answers::Answers::open(self.data())?);
            wanted.functions = answers.clone();
            decisions(by_name(name, &wanted)?.as_mut(), &market);
            let missing = answers.missing();
            if missing > 0 {
                anyhow::ensure!(
                    asking == Asking::Missing,
                    "{NOT_ASKED}{missing} answers of {}; ask for them (--ask), each is kept and asked once",
                    functions.join(", ")
                );
                answers.ask()?;
                decisions(by_name(name, &wanted)?.as_mut(), &market);
                anyhow::ensure!(
                    answers.missing() == 0,
                    "{} answers of {} are still missing",
                    answers.missing(),
                    functions.join(", ")
                );
            }
        }
        self.test_on(by_name(name, &wanted)?.as_mut(), &market, group, question, dealing)
    }

    /// Runs `strategy` and writes the try to the ledger, whatever it showed.
    fn test_on(
        &self,
        strategy: &mut dyn Strategy,
        market: &Market,
        group: Run,
        question: &Question,
        dealing: &Dealing,
    ) -> anyhow::Result<Tested> {
        let report = run(strategy, market, dealing)?;
        let returns = stats::equity_returns(&report.equity, dealing.cash);
        // One family whatever the timeframe: trying another one is another try.
        let family = family(&report.strategy);
        let world = match question.held_out {
            HeldOut::Closed => "history",
            HeldOut::Open => "held-out",
        };
        let path = paths::trials(self.data());
        ledger::append(
            &path,
            &[Trial {
                family: family.clone(),
                symbol: format!("top{}", question.group),
                params: report.settings.clone(),
                at: crate::api::now_ms() / 1000,
                bars: report.equity.len(),
                sharpe: stats::sharpe(&returns),
                total_return: report.metrics.total_return,
                trades: report.metrics.trades,
                world: world.to_owned(),
                identity: Some(format!(
                    "{family} {} top{} from {} {world} {}",
                    report.settings,
                    question.group,
                    question.from,
                    ledger::fingerprint(&report)
                )),
            }],
        )?;
        let trials = ledger::load(&path)?;
        let tried = ledger::one_per_identity(trials.iter().filter(|t| t.family == family));
        let sharpes: Vec<f64> = tried.iter().map(|t| t.sharpe).collect();
        let best = sharpes.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        // Only the best try can be judged, and only the run at hand has its returns.
        let is_best = stats::sharpe(&returns) >= best;
        Ok(Tested {
            tries: tried.len(),
            best_beats_luck: is_best.then(|| stats::deflated_sharpe(&returns, &sharpes)).flatten(),
            run: report,
            group,
        })
    }
}

impl Api {
    /// The stocks that were among the `n` most traded of any month since the day `from`.
    pub fn most_traded(&self, n: usize, from: jiff::civil::Date) -> anyhow::Result<Vec<String>> {
        let store = Store::open(self.data());
        let months = store.top_by_dollar_volume(n, from, None, &not_stocks(&store)?)?;
        let symbols: BTreeSet<String> = months.into_iter().flat_map(|(_, s)| s).collect();
        Ok(symbols.into_iter().collect())
    }
}
