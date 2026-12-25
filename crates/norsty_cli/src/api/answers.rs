//! What function agents answered a strategy. While a strategy runs it meets only kept
//! answers; a question nobody answered is put aside, and [`Answers::ask`] asks all of them
//! at once afterwards. The same questions then find their answers, on any day, at no cost.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use norsty_agents::functions::pick_dips::PickDips;
use norsty_agents::functions::read_market::ReadMarket;
use norsty_agents::lfn::cache::Mode;
use norsty_agents::lfn::{Lfn, Runner};
use norsty_backtest::asked::Functions;
use norsty_proto::functions::{Breadth, Dips, Picks, Posture};
use parking_lot::Mutex;

/// Questions with the model at once.
const AT_ONCE: usize = 6;

#[derive(Debug, Default)]
struct Open {
    markets: BTreeMap<String, Breadth>,
    dips: BTreeMap<String, Dips>,
}

#[derive(Debug)]
pub struct Answers {
    runner: Arc<Runner>,
    open: Mutex<Open>,
}

impl Answers {
    pub fn open(data: &Path) -> anyhow::Result<Self> {
        let runner = Arc::new(crate::agents::models::runner_at(data, Mode::Auto)?);
        Ok(Self { runner, open: Mutex::default() })
    }

    /// The kept answer, or the question's key when there is none.
    fn kept<F: Lfn>(&self, function: &F, input: &F::Input) -> Result<F::Output, String> {
        let key = self.runner.key_of(function, input).map_err(|e| e.to_string())?;
        let answer =
            self.runner.cache().get(&key).and_then(|e| serde_json::from_value(e.output).ok());
        answer.ok_or(key)
    }

    /// How many different questions have no answer yet.
    #[must_use]
    pub fn missing(&self) -> usize {
        let open = self.open.lock();
        open.markets.len() + open.dips.len()
    }

    /// Asks the model every open question and keeps the answers.
    pub fn ask(&self) -> anyhow::Result<()> {
        let open = std::mem::take(&mut *self.open.lock());
        let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
        runtime.block_on(async {
            each(&self.runner, ReadMarket, open.markets.into_values()).await?;
            each(&self.runner, PickDips, open.dips.into_values()).await
        })
    }
}

/// Asks `function` each of `inputs`, a few at once; stops at the first that fails, with the
/// answers so far kept.
async fn each<F>(
    runner: &Arc<Runner>,
    function: F,
    inputs: impl Iterator<Item = F::Input>,
) -> anyhow::Result<()>
where
    F: Lfn + Copy + 'static,
    F::Input: 'static,
{
    let mut inputs = inputs;
    let mut asked = tokio::task::JoinSet::new();
    loop {
        while asked.len() < AT_ONCE
            && let Some(input) = inputs.next()
        {
            let runner = Arc::clone(runner);
            asked.spawn(async move { runner.call(&function, &input).await.map(|_| ()) });
        }
        match asked.join_next().await {
            Some(done) => done??,
            None => return Ok(()),
        }
    }
}

impl Functions for Answers {
    fn read_market(&self, market: &Breadth) -> Option<Posture> {
        self.kept(&ReadMarket, market)
            .map_err(|key| self.open.lock().markets.insert(key, *market))
            .ok()
    }

    fn pick_dips(&self, dips: &Dips) -> Option<Picks> {
        self.kept(&PickDips, dips)
            .map_err(|key| self.open.lock().dips.insert(key, dips.clone()))
            .ok()
    }
}
