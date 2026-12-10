//! Calling a function: the model by class, the answer checked against the output type and
//! the function's rules, a bad answer asked again up to the manifest's retries, the budget
//! held, every call cached and logged with its tokens, cost and latency.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use crate::backend::{Message, Request};
use parking_lot::Mutex;
use serde::Serialize;

use crate::cache::{self, Cache, Entry, Mode};
use crate::model::Model;
use crate::{Lfn, LfnError, Manifest, ModelClass, output_schema};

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
    log: Option<Mutex<norsty_core::state::State>>,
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
        Self { models: BTreeMap::new(), cache, mode, log: None }
    }

    /// The model of a class. In replay it is never called, but its id keys the cache.
    #[must_use]
    pub fn with_model(mut self, class: ModelClass, model: Arc<dyn Model>) -> Self {
        self.models.insert(class, model);
        self
    }

    /// Logs every call into `<data>/state.db` (area `lfn.calls`).
    pub fn with_log(mut self, data: &Path) -> Result<Self, LfnError> {
        let state = norsty_core::state::State::open(data).map_err(LfnError::Cache)?;
        self.log = Some(Mutex::new(state));
        Ok(self)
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
        Ok(cache::key(&manifest.id(), model.id(), &input))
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
        let key = cache::key(&id, model.id(), &input_json);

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
            at: norsty_core::clock::Clock::now(&norsty_core::clock::SystemClock),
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
        let prompt = function.prompt(input);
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
            let t =
                norsty_core::clock::Clock::now_ms(&norsty_core::clock::SystemClock) as f64 / 1000.0;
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use schemars::JsonSchema;
    use serde::{Deserialize, Serialize};

    use super::*;
    use crate::model::Scripted;
    use crate::{Budget, Capability, InputTrust, Prompt};

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
    struct Verdict {
        up: bool,
        p: f64,
    }

    struct Judge {
        input: InputTrust,
        capabilities: Vec<Capability>,
    }

    impl Lfn for Judge {
        type Input = String;
        type Output = Verdict;

        fn manifest(&self) -> Manifest {
            Manifest {
                name: "judge",
                version: 1,
                class: ModelClass::Fast,
                capabilities: self.capabilities.clone(),
                input: self.input,
                budget: Budget { output_tokens: 200, usd: 0.01, wall: Duration::from_secs(5) },
                retries: 2,
            }
        }

        fn prompt(&self, input: &String) -> Prompt {
            Prompt { system: "Judge.".into(), user: input.clone() }
        }

        fn check(&self, _input: &String, output: &Verdict) -> Result<(), String> {
            if (0.0..=1.0).contains(&output.p) { Ok(()) } else { Err("p outside 0..1".into()) }
        }
    }

    const JUDGE: Judge = Judge { input: InputTrust::Trusted, capabilities: Vec::new() };

    fn runner(mode: Mode, answers: &[&str]) -> (Runner, Arc<Scripted>) {
        let model = Arc::new(Scripted::new(answers.iter().copied()));
        let runner = Runner::new(Cache::memory(), mode).with_model(ModelClass::Fast, model.clone());
        (runner, model)
    }

    #[tokio::test]
    async fn a_bad_answer_is_asked_again_then_cached() {
        let (r, model) = runner(
            Mode::Auto,
            &[
                "no json here",
                "```json\n{\"up\": true, \"p\": 7}\n```",
                "{\"up\": true, \"p\": 0.7}",
            ],
        );
        let first = r.call(&JUDGE, &"X7 O3".to_owned()).await.unwrap();
        assert_eq!(first.output, Verdict { up: true, p: 0.7 });
        assert_eq!(first.attempts, 3);
        assert!(
            model.asked()[2].messages.len() == 5,
            "the bad answers and the corrections go back"
        );
        let again = r.call(&JUDGE, &"X7 O3".to_owned()).await.unwrap();
        assert!(again.cached && again.output == first.output && again.usd == 0.0);
        assert_eq!(model.asked().len(), 3, "the second call is not sent");
    }

    #[tokio::test]
    async fn retries_run_out_into_a_typed_error() {
        let (r, _) = runner(Mode::Auto, &["{}", "{}", "{}"]);
        let e = r.call(&JUDGE, &"X7".to_owned()).await.unwrap_err();
        assert!(matches!(e, LfnError::BadAnswer { attempts: 3, .. }), "{e}");
    }

    #[tokio::test]
    async fn replay_answers_only_from_the_cache() {
        let (live, _) = runner(Mode::Auto, &["{\"up\": false, \"p\": 0.2}"]);
        live.call(&JUDGE, &"O5".to_owned()).await.unwrap();
        let kept = live.cache().of("judge@1");
        let cache = Cache::memory();
        for e in &kept {
            cache.put(e).unwrap();
        }
        let replay = Runner::new(cache, Mode::Replay)
            .with_model(ModelClass::Fast, Arc::new(Scripted::default()));
        assert!(!replay.call(&JUDGE, &"O5".to_owned()).await.unwrap().output.up);
        assert!(matches!(
            replay.call(&JUDGE, &"X9".to_owned()).await,
            Err(LfnError::NotCached { .. })
        ));
    }

    #[tokio::test]
    async fn untrusted_input_never_reaches_a_function_with_tools() {
        let (r, model) = runner(Mode::Auto, &["{\"up\": true, \"p\": 0.5}"]);
        let f = Judge { input: InputTrust::Untrusted, capabilities: vec![Capability::Search] };
        let e = r.call(&f, &"news text".to_owned()).await.unwrap_err();
        assert!(matches!(e, LfnError::UntrustedWithTools(_)));
        assert!(model.asked().is_empty(), "refused before any model call");
        let ok = Judge { input: InputTrust::Untrusted, capabilities: Vec::new() };
        assert!(r.call(&ok, &"news text".to_owned()).await.is_ok());
    }

    #[tokio::test]
    async fn the_budget_stops_a_costly_call() {
        let (r, _) = runner(Mode::Auto, &["{}"; 20]);
        let f = Judge { input: InputTrust::Trusted, capabilities: Vec::new() };
        // Each scripted answer reports $0.001; the budget is $0.01, retries 2: 3 attempts fit.
        // With $0.0005 the first bad answer already spent the budget: no retry.
        let e = r.call(&f, &"X".to_owned()).await.unwrap_err();
        assert!(matches!(e, LfnError::BadAnswer { .. }));
        let mut tight = f.manifest();
        tight.budget.usd = 0.0005;
        struct Tight(Manifest);
        impl Lfn for Tight {
            type Input = String;
            type Output = Verdict;
            fn manifest(&self) -> Manifest {
                self.0.clone()
            }
            fn prompt(&self, input: &String) -> Prompt {
                Prompt { system: String::new(), user: input.clone() }
            }
        }
        let e = r.call(&Tight(tight), &"Y".to_owned()).await.unwrap_err();
        assert!(matches!(e, LfnError::OverBudget { .. }), "{e}");
    }

    #[test]
    fn the_schema_goes_to_the_model() {
        let s = output_schema::<Judge>();
        assert_eq!(s["properties"]["p"]["type"], "number");
        assert!(s.get("$schema").is_none(), "the claude CLI refuses the meta-schema key");
        assert!(s["required"].as_array().unwrap().iter().any(|v| v == "up"));
    }
}
