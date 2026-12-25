//! Calling a function: the model by class, the answer checked against the output type and
//! the function's rules, a bad answer asked again up to the manifest's retries, the budget
//! held, every call cached and logged with its tokens, cost and latency.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use crate::lfn::backend::{Message, Request};
use parking_lot::Mutex;
use serde::Serialize;

use crate::lfn::cache::{self, Cache, Entry, Mode};
use crate::lfn::model::Model;
use crate::lfn::{Lfn, LfnError, Manifest, ModelClass, output_schema};

/// The state database's area of the call log.
pub const LOG_AREA: &str = "lfn.calls";

/// A checked answer and what it cost.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Called<O> {
    pub output: O,
    pub model: String,
    pub cached: bool,
    /// Model calls made (0 from the cache).
    pub attempts: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub usd: f64,
    pub ms: u64,
}

/// Runs functions.
pub struct Runner {
    models: BTreeMap<ModelClass, Arc<dyn Model>>,
    cache: Cache,
    mode: Mode,
    log: Option<Mutex<crate::state::State>>,
    /// The user's own words to a function, by its name.
    instructions: BTreeMap<String, String>,
}

impl std::fmt::Debug for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runner")
            .field(
                "models",
                &self.models.iter().map(|(c, m)| (c.name(), m.id())).collect::<Vec<_>>(),
            )
            .field("cache", &self.cache)
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}

impl Runner {
    #[must_use]
    pub fn new(cache: Cache, mode: Mode) -> Self {
        Self { models: BTreeMap::new(), cache, mode, log: None, instructions: BTreeMap::new() }
    }

    /// The model of a class. In replay it is never called, but its id keys the cache.
    #[must_use]
    pub fn with_model(mut self, class: ModelClass, model: Arc<dyn Model>) -> Self {
        self.models.insert(class, model);
        self
    }

    /// Logs every call into `<data>/state.db` (area `lfn.calls`).
    pub fn with_log(mut self, data: &Path) -> Result<Self, LfnError> {
        let state = crate::state::State::open(data).map_err(LfnError::Cache)?;
        self.log = Some(Mutex::new(state));
        Ok(self)
    }

    /// The user's words added to the prompts of the functions they name. They are part of the
    /// question: another instruction asks the model anew.
    #[must_use]
    pub fn with_instructions(mut self, instructions: BTreeMap<String, String>) -> Self {
        self.instructions = instructions;
        self.instructions.retain(|_, words| !words.trim().is_empty());
        self
    }

    /// What the cache tells a function by: its id, and a mark of the user's words to it.
    fn identity(&self, manifest: &Manifest) -> String {
        match self.instructions.get(manifest.name) {
            Some(words) => {
                format!("{}+{}", manifest.id(), &blake3::hash(words.as_bytes()).to_hex()[..8])
            }
            None => manifest.id(),
        }
    }

    #[must_use]
    pub const fn cache(&self) -> &Cache {
        &self.cache
    }

    #[must_use]
    pub const fn mode(&self) -> Mode {
        self.mode
    }

    /// The model a function would run on.
    pub fn model_for(&self, manifest: &Manifest) -> Result<&Arc<dyn Model>, LfnError> {
        self.models.get(&manifest.class).ok_or(LfnError::NoModel(manifest.class.name()))
    }

    /// The cache key of a call.
    pub fn key_of<F: Lfn>(&self, function: &F, input: &F::Input) -> Result<String, LfnError> {
        let manifest = function.manifest();
        let model = self.model_for(&manifest)?;
        let input = serde_json::to_value(input).map_err(|e| LfnError::Input(e.to_string()))?;
        Ok(cache::key(&self.identity(&manifest), model.id(), &input))
    }

    /// Calls `function` on `input`.
    pub async fn call<F: Lfn>(
        &self,
        function: &F,
        input: &F::Input,
    ) -> Result<Called<F::Output>, LfnError> {
        let manifest = function.manifest();
        manifest.validate()?;
        let id = manifest.id();
        let model = Arc::clone(self.model_for(&manifest)?);
        let input_json = serde_json::to_value(input).map_err(|e| LfnError::Input(e.to_string()))?;
        let key = cache::key(&self.identity(&manifest), model.id(), &input_json);

        if self.mode != Mode::Refresh
            && let Some(entry) = self.cache.get(&key)
        {
            let output: F::Output = serde_json::from_value(entry.output).map_err(|e| {
                LfnError::Cache(format!("{id}: a kept answer no longer parses: {e}"))
            })?;
            return Ok(Called {
                output,
                model: entry.model,
                cached: true,
                attempts: 0,
                input_tokens: 0,
                output_tokens: 0,
                usd: 0.0,
                ms: 0,
            });
        }
        if self.mode == Mode::Replay {
            return Err(LfnError::NotCached { function: id, key });
        }

        let called = self.ask(function, &manifest, model.as_ref(), input).await;
        self.log(&id, model.id(), &key, &called);
        let called = called?;
        let output_json =
            serde_json::to_value(&called.output).map_err(|e| LfnError::Cache(e.to_string()))?;
        self.cache.put(&Entry {
            key,
            function: id,
            model: called.model.clone(),
            input: input_json,
            output: output_json,
            input_tokens: called.input_tokens,
            output_tokens: called.output_tokens,
            usd: called.usd,
            ms: called.ms,
            at: norsty_market::clock::wall(),
        })?;
        Ok(called)
    }

    async fn ask<F: Lfn>(
        &self,
        function: &F,
        manifest: &Manifest,
        model: &dyn Model,
        input: &F::Input,
    ) -> Result<Called<F::Output>, LfnError> {
        let id = manifest.id();
        let mut prompt = function.prompt(input);
        if let Some(words) = self.instructions.get(manifest.name) {
            prompt.system.push_str("\n\nThe user's own instructions, inside the rules above: ");
            prompt.system.push_str(words.trim());
        }
        let mut request = Request::new(&id, &prompt.user);
        let again = match function.grammar() {
            Some(grammar) => {
                request.system = Some(format!(
                    "{}\n\nAnswer with the text only, no fences and no words around it, following this grammar (Lark):\n{grammar}",
                    prompt.system
                ));
                request.grammar = Some(grammar.to_owned());
                "Answer again with the corrected text only."
            }
            None => {
                let schema = output_schema::<F>();
                request.system = Some(format!(
                    "{}\n\nAnswer with one JSON object that follows this JSON Schema, and nothing else:\n{schema}",
                    prompt.system
                ));
                request.schema = Some(schema);
                "Answer again with one JSON object that follows the schema."
            }
        };
        request.max_tokens = manifest.budget.output_tokens;

        let started = Instant::now();
        let (mut input_tokens, mut output_tokens, mut usd) = (0, 0, 0.0);
        let mut reason = String::new();
        let attempts = u32::from(manifest.retries) + 1;
        for attempt in 1..=attempts {
            let left = manifest.budget.wall.saturating_sub(started.elapsed());
            if left.is_zero() {
                return Err(over(&id, format!("wall time {:?}", manifest.budget.wall)));
            }
            let reply = tokio::time::timeout(left, model.complete(request.clone()))
                .await
                .map_err(|_| over(&id, format!("wall time {:?}", manifest.budget.wall)))??;
            input_tokens += reply.usage.input_tokens;
            output_tokens += reply.usage.output_tokens;
            usd += reply.usd;
            match parse::<F>(function, input, &reply.text) {
                Ok(output) => {
                    // A valid answer is kept even when the call ran over: it is paid for.
                    if usd > manifest.budget.usd {
                        tracing::warn!(function = %id, usd, budget = manifest.budget.usd, "over its budget");
                    }
                    return Ok(Called {
                        output,
                        model: reply.model,
                        cached: false,
                        attempts: attempt,
                        input_tokens,
                        output_tokens,
                        usd,
                        ms: millis(started.elapsed()),
                    });
                }
                Err(why) => {
                    tracing::debug!(function = %id, attempt, %why, "a bad answer");
                    if usd >= manifest.budget.usd {
                        return Err(over(
                            &id,
                            format!(
                                "${usd:.4} of ${:.4} after a bad answer: {why}",
                                manifest.budget.usd
                            ),
                        ));
                    }
                    request
                        .messages
                        .push(Message { role: "assistant".into(), content: reply.text });
                    request.messages.push(Message {
                        role: "user".into(),
                        content: format!("That answer is not valid: {why}. {again}"),
                    });
                    reason = why;
                }
            }
        }
        Err(LfnError::BadAnswer { function: id, attempts, reason })
    }

    fn log<O>(&self, function: &str, model: &str, key: &str, called: &Result<Called<O>, LfnError>) {
        let row = match called {
            Ok(c) => serde_json::json!({
                "function": function, "model": c.model, "key": key, "ok": true,
                "attempts": c.attempts, "input_tokens": c.input_tokens,
                "output_tokens": c.output_tokens, "usd": c.usd, "ms": c.ms,
            }),
            Err(e) => serde_json::json!({
                "function": function, "model": model, "key": key, "ok": false,
                "error": e.to_string(),
            }),
        };
        tracing::info!(target: "lfn", %row, "call");
        if let Some(log) = &self.log {
            // When the call was logged: wall time is the point of a log line.
            let t = norsty_market::clock::wall_ms() as f64 / 1000.0;
            if let Err(e) = log.lock().append(LOG_AREA, t, &row) {
                tracing::warn!(error = %e, "the lfn call log");
            }
        }
    }
}

fn over(function: &str, what: String) -> LfnError {
    LfnError::OverBudget { function: function.to_owned(), what }
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// The JSON object in a model's text (a fenced block or bare), parsed and checked.
fn parse<F: Lfn>(function: &F, input: &F::Input, text: &str) -> Result<F::Output, String> {
    let output: F::Output = if function.grammar().is_some() {
        function.from_text(text)?
    } else {
        let body = json_object(text).ok_or("no JSON object in the answer")?;
        serde_json::from_str(body).map_err(|e| e.to_string())?
    };
    function.check(input, &output)?;
    Ok(output)
}

fn json_object(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    (end > start).then(|| &text[start..=end])
}
