//! The model backends behind the classes. Claude runs only through the `claude` CLI on the
//! user's subscription (no API key, plan L1); its calls are slow and rate limited, which is
//! what the cache and the budgets are tuned for.

use std::collections::VecDeque;
use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::backend::{Backend as _, LlmError, Reply, Request, Usage};
use parking_lot::Mutex;

/// A future a model returns.
pub type Answer<'a> = Pin<Box<dyn Future<Output = Result<Reply, LlmError>> + Send + 'a>>;

/// Something that answers a request.
pub trait Model: Send + Sync + Debug {
    /// The model id the cache keys on (`claude-opus-5-5`, `scripted`).
    fn id(&self) -> &str;

    fn complete(&self, request: Request) -> Answer<'_>;

    /// Whether an answer costs real time or a network trip (Claude, a local model), as
    /// against a scripted or simulated one; the runtime's fast pace refuses live calls.
    fn live(&self) -> bool {
        true
    }
}

/// Claude through `claude -p` (blocking, so it runs on tokio's blocking pool).
#[derive(Debug, Clone)]
pub struct ClaudeCli {
    pub model: String,
    pub effort: Option<String>,
    cli: Arc<crate::backend::cli::Cli>,
}

impl ClaudeCli {
    #[must_use]
    pub fn new(model: &str) -> Self {
        Self {
            model: model.to_owned(),
            effort: None,
            cli: Arc::new(crate::backend::cli::Cli::default()),
        }
    }
}

impl Model for ClaudeCli {
    fn id(&self) -> &str {
        &self.model
    }

    fn complete(&self, mut request: Request) -> Answer<'_> {
        request.model.clone_from(&self.model);
        if request.effort.is_none() {
            request.effort.clone_from(&self.effort);
        }
        let cli = Arc::clone(&self.cli);
        Box::pin(async move {
            tokio::task::spawn_blocking(move || cli.call(&request))
                .await
                .map_err(|e| LlmError::Network(format!("the CLI task: {e}")))?
        })
    }
}

/// A model that answers from a script, in order, for tests and golden runs without a model.
#[derive(Debug, Default)]
pub struct Scripted {
    answers: Mutex<VecDeque<String>>,
    asked: Mutex<Vec<Request>>,
}

impl Scripted {
    #[must_use]
    pub fn new<S: Into<String>>(answers: impl IntoIterator<Item = S>) -> Self {
        Self {
            answers: Mutex::new(answers.into_iter().map(Into::into).collect()),
            asked: Mutex::new(Vec::new()),
        }
    }

    /// The requests it was sent.
    #[must_use]
    pub fn asked(&self) -> Vec<Request> {
        self.asked.lock().clone()
    }
}

impl Model for Scripted {
    fn id(&self) -> &str {
        "scripted"
    }

    fn live(&self) -> bool {
        false
    }

    fn complete(&self, request: Request) -> Answer<'_> {
        let model = request.model.clone();
        self.asked.lock().push(request);
        let next = self.answers.lock().pop_front();
        Box::pin(async move {
            let text = next.ok_or_else(|| LlmError::Refused("the script is over".into()))?;
            Ok(Reply {
                text,
                model,
                stop_reason: "end_turn".into(),
                usage: Usage { input_tokens: 100, output_tokens: 20, ..Usage::default() },
                usd: 0.001,
                backend: "scripted".into(),
                ms: 1,
            })
        })
    }
}

/// A model that is never called: the id of answers recorded elsewhere (Claude Code
/// answering in a session, a person), so a replay finds them in the cache.
#[derive(Debug, Clone)]
pub struct Offline {
    pub id: String,
}

impl Offline {
    #[must_use]
    pub fn new(id: &str) -> Self {
        Self { id: id.to_owned() }
    }
}

impl Model for Offline {
    fn id(&self) -> &str {
        &self.id
    }

    fn live(&self) -> bool {
        false
    }

    fn complete(&self, _request: Request) -> Answer<'_> {
        let id = self.id.clone();
        Box::pin(async move { Err(LlmError::NotConfigured(format!("{id} answers offline only"))) })
    }
}
