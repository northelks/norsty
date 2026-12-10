//! A seeded model: its answers come from a function of the request and a seeded generator,
//! with seeded latency, failures and malformed answers, so slow, failing and confused models
//! are part of a world and repeat exactly.

use std::sync::Arc;
use std::time::Duration;

use norsty_lfn::backend::{LlmError, Reply, Request, Usage};
use norsty_lfn::model::{Answer, Model};
use parking_lot::Mutex;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

/// The good answer to a request.
pub type Answerer = Arc<dyn Fn(&Request, &mut ChaCha8Rng) -> String + Send + Sync>;

/// How a seeded model behaves.
#[derive(Clone)]
pub struct Behaviour {
    /// Latency in ms, drawn uniformly from the range.
    pub latency_ms: (u64, u64),
    /// The share of calls that fail outright.
    pub fail_rate: f64,
    /// The share of answers that break the schema.
    pub bad_rate: f64,
    /// Dollars a call (notional).
    pub usd: f64,
    pub answer: Answerer,
}

impl std::fmt::Debug for Behaviour {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Behaviour")
            .field("latency_ms", &self.latency_ms)
            .field("fail_rate", &self.fail_rate)
            .field("bad_rate", &self.bad_rate)
            .finish_non_exhaustive()
    }
}

/// The model.
#[derive(Debug)]
pub struct Seeded {
    id: String,
    rng: Mutex<ChaCha8Rng>,
    behaviour: Behaviour,
}

impl Seeded {
    #[must_use]
    pub fn new(id: &str, seed: u64, behaviour: Behaviour) -> Self {
        Self { id: id.to_owned(), rng: Mutex::new(ChaCha8Rng::seed_from_u64(seed)), behaviour }
    }
}

impl Model for Seeded {
    fn id(&self) -> &str {
        &self.id
    }

    /// Its latency is a sleep on the runtime's clock, so it runs in virtual time.
    fn live(&self) -> bool {
        false
    }

    fn complete(&self, request: Request) -> Answer<'_> {
        // Every draw happens now, in call order, so the outcome does not hang on timing.
        let (latency, fails, bad, text) = {
            let mut rng = self.rng.lock();
            let (lo, hi) = self.behaviour.latency_ms;
            let latency = rng.random_range(lo..=hi.max(lo));
            let fails = rng.random::<f64>() < self.behaviour.fail_rate;
            let bad = rng.random::<f64>() < self.behaviour.bad_rate;
            let text = (self.behaviour.answer)(&request, &mut rng);
            (latency, fails, bad, text)
        };
        let (id, usd) = (self.id.clone(), self.behaviour.usd);
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(latency)).await;
            if fails {
                return Err(LlmError::Http { status: 529, message: "overloaded (seeded)".into() });
            }
            Ok(Reply {
                text: if bad { "not json".into() } else { text },
                model: id,
                stop_reason: "end_turn".into(),
                usage: Usage { input_tokens: 500, output_tokens: 60, ..Usage::default() },
                usd,
                backend: "seeded".into(),
                ms: latency,
            })
        })
    }
}
