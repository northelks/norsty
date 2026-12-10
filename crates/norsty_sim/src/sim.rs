//! A simulation run: a fresh single-threaded tokio runtime on a paused clock (the runtime's
//! fast pace), a seeded
//! world and model, the agents, and the journal of everything that happened. The same seed
//! gives the same journal to the bit.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use norsty_core::bars::Bars;
use norsty_lfn::cache::{Cache, Mode};
use norsty_lfn::{ModelClass, Runner};
use norsty_runtime::Runtime;
use norsty_runtime::clock::RunClock;
use norsty_runtime::journal::Journal;
use norsty_runtime::memory::{Memory, Rules};
use norsty_runtime::quota::Quotas;

use crate::model::{Behaviour, Seeded};
use crate::world::SimWorld;

/// What a simulation runs in.
#[derive(Debug, Clone)]
pub struct Sim {
    pub seed: u64,
    pub start_ms: i64,
    pub feeds: BTreeMap<String, Bars>,
    /// Windows (ms) in which the stream is down.
    pub gaps: Vec<(i64, i64)>,
    pub quotas: Quotas,
    pub model: Behaviour,
    /// The simulation ends here (virtual ms after the start) if the agents have not.
    pub horizon_ms: i64,
    /// The agents' memory (in memory, rebuilt from the journal afterwards); none when `None`.
    pub memory: Option<Rules>,
}

/// Why a simulation could not run.
#[derive(Debug, thiserror::Error)]
pub enum SimError {
    #[error("the simulation's runtime: {0}")]
    Runtime(String),
    #[error("{0}")]
    Journal(#[from] norsty_runtime::journal::JournalError),
}

impl Sim {
    /// Runs `agents` (they spawn processes on the runtime) and returns the journal's events.
    pub fn run(&self, agents: impl FnOnce(&Runtime)) -> Result<Vec<serde_json::Value>, SimError> {
        let tokio = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .map_err(|e| SimError::Runtime(e.to_string()))?;
        tokio.block_on(async {
            let world = SimWorld::new(self.feeds.clone(), self.gaps.clone());
            let model: Arc<Seeded> = Arc::new(Seeded::new("seeded", self.seed, self.model.clone()));
            let runner = Runner::new(Cache::memory(), Mode::Auto)
                .with_model(ModelClass::Fast, model.clone())
                .with_model(ModelClass::Smart, model.clone())
                .with_model(ModelClass::Local, model);
            let mut rt = Runtime::new(Arc::new(runner), Arc::new(world), self.quotas.clone())
                .with_clock(Arc::new(RunClock::fast(self.start_ms)));
            if let Some(rules) = self.memory {
                rt = rt.with_memory(Arc::new(
                    Memory::in_memory(rules).map_err(|e| SimError::Runtime(e.to_string()))?,
                ));
            }
            let journal = Arc::new(Journal::in_memory()?);
            let run = journal.begin(&serde_json::json!({ "seed": self.seed }), self.start_ms)?;
            let writer = journal.attach(&rt, &run);
            agents(&rt);
            let horizon = Duration::from_millis(u64::try_from(self.horizon_ms).unwrap_or(0));
            if tokio::time::timeout(horizon, rt.wait_all()).await.is_err() {
                rt.shutdown();
                while rt.live() > 0 {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            }
            rt.detach();
            writer.await.map_err(|e| SimError::Runtime(e.to_string()))?;
            Ok(journal.events(&run)?)
        })
    }
}
