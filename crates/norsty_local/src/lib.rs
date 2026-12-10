//! Local models for LLM functions (plan L6). The `Local` class of a manifest runs here: a
//! GGUF model through mistral.rs on Metal, its decoding constrained by the function's JSON
//! Schema, so a local answer cannot break the schema. The same `lfn` runs locally and on
//! Claude; the cache keys on the model id, so their answers never mix.
//!
//! Built without the `mistralrs` feature, [`LocalModel`] answers every call with a clear
//! "not built" error, and the rest of the workspace builds fast.

use std::time::Instant;

use norsty_lfn::backend::{LlmError, Reply, Request, Usage};
use norsty_lfn::model::{Answer, Model};
use serde::{Deserialize, Serialize};

/// Which local model: a GGUF file in a Hugging Face repository and the repository of its
/// tokenizer. Files are cached by `hf-hub` (`~/.cache/huggingface`), downloaded once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spec {
    /// The id the cache and the journal key on, such as `qwen3-4b-q4km`.
    pub id: String,
    pub repo: String,
    pub file: String,
    pub tokenizer: String,
}

impl Spec {
    /// The default: Qwen3 4B, 4-bit (about 2.5 GB), which fits beside the Terminal on 24 GB.
    #[must_use]
    pub fn qwen3_4b() -> Self {
        Self {
            id: "qwen3-4b-q4km".into(),
            repo: "Qwen/Qwen3-4B-GGUF".into(),
            file: "Qwen3-4B-Q4_K_M.gguf".into(),
            tokenizer: "Qwen/Qwen3-4B".into(),
        }
    }

    /// Qwen3 1.7B, 8-bit (about 1.8 GB): the small one, for checks.
    #[must_use]
    pub fn qwen3_1_7b() -> Self {
        Self {
            id: "qwen3-1.7b-q8".into(),
            repo: "Qwen/Qwen3-1.7B-GGUF".into(),
            file: "Qwen3-1.7B-Q8_0.gguf".into(),
            tokenizer: "Qwen/Qwen3-1.7B".into(),
        }
    }

    /// Qwen3 8B, 4-bit (about 5 GB).
    #[must_use]
    pub fn qwen3_8b() -> Self {
        Self {
            id: "qwen3-8b-q4km".into(),
            repo: "Qwen/Qwen3-8B-GGUF".into(),
            file: "Qwen3-8B-Q4_K_M.gguf".into(),
            tokenizer: "Qwen/Qwen3-8B".into(),
        }
    }

    /// A spec by its short name (`4b`, `1.7b`, `8b`).
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "4b" | "qwen3-4b" => Some(Self::qwen3_4b()),
            "1.7b" | "qwen3-1.7b" => Some(Self::qwen3_1_7b()),
            "8b" | "qwen3-8b" => Some(Self::qwen3_8b()),
            _ => None,
        }
    }
}

/// A local model, loaded on its first call.
pub struct LocalModel {
    spec: Spec,
    #[cfg(feature = "mistralrs")]
    loaded: tokio::sync::OnceCell<mistralrs::Model>,
}

impl std::fmt::Debug for LocalModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalModel").field("spec", &self.spec).finish_non_exhaustive()
    }
}

impl LocalModel {
    #[must_use]
    pub fn new(spec: Spec) -> Self {
        Self {
            spec,
            #[cfg(feature = "mistralrs")]
            loaded: tokio::sync::OnceCell::new(),
        }
    }

    /// Whether this build can run local models.
    #[must_use]
    pub const fn available() -> bool {
        cfg!(feature = "mistralrs")
    }
}

impl Model for LocalModel {
    fn id(&self) -> &str {
        &self.spec.id
    }

    fn complete(&self, request: Request) -> Answer<'_> {
        Box::pin(async move {
            let started = Instant::now();
            let (text, usage) = self.generate(&request).await?;
            Ok(Reply {
                text,
                model: self.spec.id.clone(),
                stop_reason: "end_turn".into(),
                usage,
                usd: 0.0,
                backend: "local".into(),
                ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            })
        })
    }
}

#[cfg(not(feature = "mistralrs"))]
impl LocalModel {
    #[expect(clippy::unused_async, reason = "the same signature as the mistral.rs build")]
    async fn generate(&self, _request: &Request) -> Result<(String, Usage), LlmError> {
        Err(LlmError::NotConfigured(format!(
            "local model {}: this build has no local models (build norsty with --features local)",
            self.spec.id
        )))
    }
}

#[cfg(feature = "mistralrs")]
impl LocalModel {
    async fn model(&self) -> Result<&mistralrs::Model, LlmError> {
        self.loaded
            .get_or_try_init(|| async {
                tracing::info!(model = %self.spec.id, "loading the local model");
                mistralrs::GgufModelBuilder::new(&self.spec.repo, vec![self.spec.file.clone()])
                    .with_tok_model_id(&self.spec.tokenizer)
                    .build()
                    .await
                    .map_err(|e| {
                        LlmError::NotConfigured(format!("local model {}: {e}", self.spec.id))
                    })
            })
            .await
    }

    async fn generate(&self, request: &Request) -> Result<(String, Usage), LlmError> {
        use mistralrs::{Constraint, RequestBuilder, TextMessageRole};

        let model = self.model().await?;
        let mut builder = RequestBuilder::new()
            .set_sampler_max_len(usize::try_from(request.max_tokens).unwrap_or(1024))
            // Qwen3 thinks aloud by default; an lfn wants the answer only.
            .enable_thinking(false);
        if let Some(system) = &request.system {
            builder = builder.add_message(TextMessageRole::System, system);
        }
        for message in &request.messages {
            let role = if message.role == "assistant" {
                TextMessageRole::Assistant
            } else {
                TextMessageRole::User
            };
            builder = builder.add_message(role, &message.content);
        }
        if let Some(grammar) = &request.grammar {
            builder = builder.set_constraint(Constraint::Lark(grammar.clone()));
        } else if let Some(schema) = &request.schema {
            builder = builder.set_constraint(Constraint::JsonSchema(schema.clone()));
        }
        if request.seed.is_some() {
            builder = builder.set_deterministic_sampler();
        }
        let response = model.send_chat_request(builder).await.map_err(|e| LlmError::Http {
            status: 500,
            message: format!("local model {}: {e}", self.spec.id),
        })?;
        let text =
            response.choices.first().and_then(|c| c.message.content.clone()).ok_or_else(|| {
                LlmError::Http { status: 500, message: "the local model gave no text".into() }
            })?;
        let usage = Usage {
            input_tokens: u64::try_from(response.usage.prompt_tokens).unwrap_or(0),
            output_tokens: u64::try_from(response.usage.completion_tokens).unwrap_or(0),
            ..Usage::default()
        };
        Ok((text, usage))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_by_name() {
        assert_eq!(Spec::named("4b"), Some(Spec::qwen3_4b()));
        assert!(Spec::named("70b").is_none());
    }

    #[cfg(not(feature = "mistralrs"))]
    #[tokio::test]
    async fn without_the_feature_a_call_says_so() {
        let model = LocalModel::new(Spec::qwen3_4b());
        let error = model.complete(Request::new("t", "hi")).await.unwrap_err();
        assert!(error.to_string().contains("--features local"), "{error}");
    }
}
