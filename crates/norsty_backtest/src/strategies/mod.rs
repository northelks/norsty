//! The strategies: the ones that come with Norsty ([`BUILT_IN`]) and the user's own, which a
//! program built from their folder adds with [`register`]. Each describes itself with a
//! [`Known`], the only thing a new one needs beside its code.

mod buy_and_hold;
mod first_half_hour;
mod judged_dips;
mod momentum;
mod settings;
mod steady_momentum;

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

pub use buy_and_hold::BuyAndHold;
pub use first_half_hour::FirstHalfHour;
pub use judged_dips::JudgedDips;
pub use momentum::Momentum;
pub use settings::{Param, Settings};
pub use steady_momentum::SteadyMomentum;

use norsty_market::bars::Tf;

use crate::asked::{Functions, Nobody};
use crate::market::View;
use crate::portfolio::Strategy;

/// Makes a strategy that decides on these bars, with these numbers, and asks these functions.
pub type Make = fn(Tf, &Settings, Arc<dyn Functions>) -> Box<dyn Strategy>;

/// A strategy there is.
#[derive(Debug, Clone, Copy)]
pub struct Known {
    pub name: &'static str,
    pub what: &'static str,
    /// The timeframes it runs on, its usual one first.
    pub timeframes: &'static [Tf],
    /// The numbers of it that may be turned.
    pub params: &'static [Param],
    /// The function agents it asks.
    pub functions: &'static [&'static str],
    /// Its own file, as it was when this was built.
    pub code: &'static str,
    pub make: Make,
}

/// The bars a strategy with days in mind runs on. On finer ones it still counts days; it
/// decides and deals within the day instead of after its close.
pub const ANY: [Tf; 5] = [Tf::D1, Tf::H1, Tf::M30, Tf::M15, Tf::M5];

/// The strategies that come with Norsty.
pub const BUILT_IN: [Known; 5] = [
    Known {
        name: "buy_and_hold",
        what: "Every stock of the group in equal parts, evened out once a year",
        timeframes: &ANY,
        params: &[],
        functions: &[],
        code: include_str!("buy_and_hold.rs"),
        make: |bars, _, _| Box::new(BuyAndHold::new(bars)),
    },
    Known {
        name: "momentum",
        what: "Each month the strongest stocks of the past year, the last month left out",
        timeframes: &ANY,
        params: &momentum::PARAMS,
        functions: &[],
        code: include_str!("momentum.rs"),
        make: |bars, settings, _| Box::new(Momentum::new(bars, settings)),
    },
    Known {
        name: "first_half_hour",
        what: "Each day the stocks that rose most in the first half hour, sold before the close",
        timeframes: &[Tf::M30, Tf::H1, Tf::M15, Tf::M5],
        params: &first_half_hour::PARAMS,
        functions: &[],
        code: include_str!("first_half_hour.rs"),
        make: |bars, settings, _| Box::new(FirstHalfHour::new(bars, settings)),
    },
    Known {
        name: "steady_momentum",
        what: "Momentum with all, half or none of the capital, as a function agent reads the market",
        timeframes: &ANY,
        params: &steady_momentum::PARAMS,
        functions: &["read_market"],
        code: include_str!("steady_momentum.rs"),
        make: |bars, settings, functions| Box::new(SteadyMomentum::new(bars, settings, functions)),
    },
    Known {
        name: "judged_dips",
        what: "Each month the falls inside a rising year that a function agent finds worth buying",
        timeframes: &ANY,
        params: &judged_dips::PARAMS,
        functions: &["pick_dips"],
        code: include_str!("judged_dips.rs"),
        make: |bars, settings, functions| Box::new(JudgedDips::new(bars, settings, functions)),
    },
];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoStrategy {
    #[error(
        "no strategy {0}: see norsty strategy list; one of your own needs norsty strategy build"
    )]
    Unknown(String),
    #[error("two strategies are named {0}")]
    Twice(&'static str),
    #[error("{name} runs on {usual}, not on {asked}")]
    Timeframe { name: &'static str, usual: String, asked: &'static str },
    #[error("{strategy} has no setting {name}")]
    Setting { strategy: &'static str, name: String },
    #[error("{name} goes from {least} to {most}, not {asked}")]
    Range { name: &'static str, least: usize, most: usize, asked: usize },
}

/// How a strategy is wanted: by default as it usually runs, with nobody to ask.
#[derive(Debug, Clone)]
pub struct Wanted {
    /// The bars it decides on, when not its usual ones.
    pub timeframe: Option<Tf>,
    /// The numbers that differ from its usual ones.
    pub settings: BTreeMap<String, usize>,
    pub functions: Arc<dyn Functions>,
}

impl Default for Wanted {
    fn default() -> Self {
        Self { timeframe: None, settings: BTreeMap::new(), functions: Arc::new(Nobody) }
    }
}

static OWN: OnceLock<&'static [Known]> = OnceLock::new();

/// Adds the user's own strategies to this program, once, before anything asks for one.
pub fn register(own: &'static [Known]) -> Result<(), NoStrategy> {
    let mut names = std::collections::BTreeSet::new();
    for known in BUILT_IN.iter().chain(own) {
        if !names.insert(known.name) {
            return Err(NoStrategy::Twice(known.name));
        }
    }
    OWN.get_or_init(|| own);
    Ok(())
}

/// Every strategy of this program, the user's own last.
pub fn all() -> impl Iterator<Item = &'static Known> {
    static FIRST: [Known; 5] = BUILT_IN;
    FIRST.iter().chain(OWN.get().copied().unwrap_or_default())
}

/// Whether `name` came with Norsty.
#[must_use]
pub fn built_in(name: &str) -> bool {
    BUILT_IN.iter().any(|known| known.name == name)
}

/// What there is to know of the strategy `name`.
pub fn known(name: &str) -> Result<&'static Known, NoStrategy> {
    all().find(|k| k.name == name).ok_or_else(|| NoStrategy::Unknown(name.to_owned()))
}

/// A strategy ready to run.
pub fn by_name(name: &str, wanted: &Wanted) -> Result<Box<dyn Strategy>, NoStrategy> {
    let known = known(name)?;
    let timeframe = match (wanted.timeframe, known.timeframes) {
        (None, [usual, ..]) => *usual,
        (Some(asked), runs_on) if runs_on.contains(&asked) => asked,
        (Some(asked), runs_on) => {
            let usual = runs_on.iter().map(|t| t.name()).collect::<Vec<_>>().join(", ");
            return Err(NoStrategy::Timeframe { name: known.name, usual, asked: asked.name() });
        }
        (None, []) => return Err(NoStrategy::Unknown(name.to_owned())),
    };
    let settings = Settings::of(known.name, known.params, &wanted.settings)?;
    Ok((known.make)(timeframe, &settings, Arc::clone(&wanted.functions)))
}

/// A strategy's settings with its bars; the usual daily ones go without saying, as they did
/// in the tries written before there were others.
#[must_use]
pub fn on(timeframe: Tf, settings: String) -> String {
    if timeframe == Tf::D1 {
        settings
    } else {
        format!("timeframe={} {settings}", timeframe.name())
    }
}

/// The New York `(year, month)` of a bar.
fn month(time: i64) -> (i16, i8) {
    let date = norsty_market::time::zoned(time).date();
    (date.year(), date.month())
}

/// Whether this is the first bar of a month, known from the bars so far.
#[must_use]
pub fn new_month(today: &View<'_>) -> bool {
    today.time_before().is_none_or(|before| month(before) != month(today.time()))
}

/// Whether this is the first bar of a year.
#[must_use]
pub fn new_year(today: &View<'_>) -> bool {
    today.time_before().is_none_or(|before| month(before).0 != month(today.time()).0)
}
