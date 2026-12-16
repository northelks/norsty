//! A process's handle on the runtime: its syscalls. Every syscall is a point where signals
//! are seen: a stopped process waits there, a killed one ends there, a terminating one may
//! not start new work.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use norsty_core::bars::Bars;
use norsty_lfn::cache::Mode;
use norsty_lfn::{Called, Capability, Lfn};
use tokio::sync::mpsc;

use crate::memory::{Access, AsOf, Change, Fact, Memory, NewFact, Scope};
use crate::quota::Cost;
use crate::runtime::{Control, Event, Runtime, Spawn};
use crate::{Pid, ProcState, SysError};

/// What a process holds.
pub struct Ctx {
    pid: Pid,
    rt: Runtime,
    inbox: mpsc::UnboundedReceiver<serde_json::Value>,
    control: Arc<Control>,
    spec: Spawn,
}

impl std::fmt::Debug for Ctx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ctx")
            .field("pid", &self.pid)
            .field("spec", &self.spec)
            .finish_non_exhaustive()
    }
}

/// Characters per token when estimating a prompt.
const CHARS_PER_TOKEN: usize = 3;
/// The schema and framing around a prompt, in tokens.
const FRAMING_TOKENS: u64 = 600;

impl Ctx {
    pub(crate) fn new(
        pid: Pid,
        rt: Runtime,
        inbox: mpsc::UnboundedReceiver<serde_json::Value>,
        control: Arc<Control>,
        spec: Spawn,
    ) -> Self {
        Self { pid, rt, inbox, control, spec }
    }

    #[must_use]
    pub const fn pid(&self) -> Pid {
        self.pid
    }

    #[must_use]
    pub fn runtime(&self) -> &Runtime {
        &self.rt
    }

    /// Whether the process was told to wind down.
    #[must_use]
    pub fn terminating(&self) -> bool {
        self.control.flags.lock().term
    }

    /// The syscall point: waits while stopped, ends on a kill.
    async fn point(&self) -> Result<(), SysError> {
        loop {
            let wake = self.control.wake.notified();
            let (killed, stopped) = {
                let f = self.control.flags.lock();
                (f.killed, f.stopped)
            };
            if killed {
                return Err(SysError::Killed);
            }
            if !stopped {
                self.rt.set_state(self.pid, ProcState::Runnable);
                return Ok(());
            }
            self.rt.set_state(self.pid, ProcState::Stopped);
            wake.await;
        }
    }

    /// A point before new work: a terminating process starts none.
    async fn work_point(&self) -> Result<(), SysError> {
        self.point().await?;
        if self.terminating() { Err(SysError::Terminating) } else { Ok(()) }
    }

    fn require(&self, capability: Capability) -> Result<(), SysError> {
        if self.spec.capabilities.contains(&capability) {
            Ok(())
        } else {
            Err(SysError::NoCapability(capability))
        }
    }

    /// `llm`: calls an LLM function through the quota, the scheduler and the runner. A
    /// cached answer costs nothing and skips the quota.
    pub async fn llm<F: Lfn>(
        &self,
        function: &F,
        input: &F::Input,
    ) -> Result<Called<F::Output>, SysError> {
        self.work_point().await?;
        let manifest = function.manifest();
        for capability in &manifest.capabilities {
            self.require(*capability)?;
        }
        let runner = &self.rt.inner.lfn;
        let model = runner.model_for(&manifest)?.id().to_owned();
        let mut key = runner.key_of(function, input)?;
        let input_json = serde_json::to_value(input).unwrap_or_default();
        let cached = runner.mode() != Mode::Refresh && runner.cache().get(&key).is_some();
        if !cached
            && runner.mode() != Mode::Replay
            && self.rt.clock().pace() == crate::clock::Pace::Fast
            && runner.model_for(&manifest)?.live()
        {
            return Err(SysError::LiveInFastTime);
        }
        // The clock stands still while the model thinks (at a replay's speed).
        let _hold = self.rt.clock().hold();

        let result = if cached {
            runner.call(function, input).await
        } else {
            let prompt = function.prompt(input);
            let input_tokens = ((prompt.system.len() + prompt.user.len()) / CHARS_PER_TOKEN) as u64
                + FRAMING_TOKENS;
            let attempts = u64::from(manifest.retries) + 1;
            let worst = Cost {
                tokens: (input_tokens + u64::from(manifest.budget.output_tokens)) * attempts,
                usd: manifest.budget.usd,
            };
            match self.rt.quotas().reserve(&self.spec.group, worst, self.rt.now()) {
                Ok(reservation) => {
                    self.rt.set_state(self.pid, ProcState::WaitingModel);
                    let result = {
                        let _slot = self.rt.gate(&model).enter(self.spec.priority).await;
                        runner.call(function, input).await
                    };
                    let spent = result.as_ref().map_or(Cost::default(), |c| Cost {
                        tokens: c.input_tokens + c.output_tokens,
                        usd: c.usd,
                    });
                    reservation.settle(spent, self.rt.now());
                    result
                }
                // The quota is spent: the fallback (a local model, free) answers instead,
                // when the host gave one; a replay of such a run needs the same fallback.
                Err(refused) => {
                    let Some(local) = self.rt.fallback() else { return Err(refused.into()) };
                    tracing::info!(function = %manifest.id(), %refused, "the quota is spent: the fallback model answers");
                    key = local.key_of(function, input)?;
                    let local_model = local.model_for(&manifest)?.id().to_owned();
                    self.rt.set_state(self.pid, ProcState::WaitingModel);
                    let _slot = self.rt.gate(&local_model).enter(self.spec.priority).await;
                    local.call(function, input).await
                }
            }
        };

        let event = match &result {
            Ok(c) => Event::Call {
                pid: self.pid,
                function: manifest.id(),
                model: c.model.clone(),
                key,
                input: input_json,
                output: serde_json::to_value(&c.output).ok(),
                cached: c.cached,
                tokens: c.input_tokens + c.output_tokens,
                usd: c.usd,
                ms: c.ms,
                error: None,
                at: self.rt.now(),
            },
            Err(e) => Event::Call {
                pid: self.pid,
                function: manifest.id(),
                model,
                key,
                input: input_json,
                output: None,
                cached: false,
                tokens: 0,
                usd: 0.0,
                ms: 0,
                error: Some(e.to_string()),
                at: self.rt.now(),
            },
        };
        self.rt.emit(event);
        if let Ok(c) = &result {
            self.rt.count_call(self.pid, c.cached, c.input_tokens + c.output_tokens, c.usd);
        }
        // A kill that came during the call ends the process here, after the call.
        self.point().await?;
        Ok(result?)
    }

    /// `bars`: bars of `symbol` that closed by the world's now.
    pub async fn bars(&self, symbol: &str, tf: &str) -> Result<Bars, SysError> {
        self.work_point().await?;
        self.require(Capability::Bars)?;
        self.rt.inner.world.bars(symbol, tf, self.rt.now()).map_err(SysError::World)
    }

    /// `headlines`: headlines about `symbol` from the last `days` that were available by the
    /// runtime's now, newest first. Needs the search capability; the text is untrusted.
    pub async fn headlines(&self, symbol: &str, days: i64) -> Result<Vec<String>, SysError> {
        self.work_point().await?;
        self.require(Capability::Search)?;
        let now = self.rt.now();
        let since = now.saturating_sub(days.saturating_mul(86_400_000));
        self.rt.inner.world.headlines(symbol, since, now).map_err(SysError::World)
    }

    /// `send`: a message to another process's mailbox.
    pub async fn send(&self, to: Pid, message: serde_json::Value) -> Result<(), SysError> {
        self.point().await?;
        let mailbox = self.rt.mailbox(to).ok_or(SysError::NoProcess(to))?;
        mailbox.send(message).map_err(|_| SysError::NoProcess(to))?;
        self.rt.emit(Event::Sent { from: self.pid, to, at: self.rt.now() });
        Ok(())
    }

    /// `recv`: the next message, or `None` when every sender is gone.
    pub async fn recv(&mut self) -> Result<Option<serde_json::Value>, SysError> {
        self.point().await?;
        self.rt.set_state(self.pid, ProcState::Blocked);
        let message = self.inbox.recv().await;
        self.point().await?;
        Ok(message)
    }

    /// `sleep`: for `duration` of the runtime's clock.
    pub async fn sleep(&self, duration: Duration) -> Result<(), SysError> {
        self.point().await?;
        self.rt.set_state(self.pid, ProcState::Sleeping);
        self.rt.clock().sleep(duration).await;
        self.point().await
    }

    /// `sleep_until`: until the runtime's clock reads `at_ms` (epoch ms).
    pub async fn sleep_until(&self, at_ms: i64) -> Result<(), SysError> {
        self.point().await?;
        self.rt.set_state(self.pid, ProcState::Sleeping);
        self.rt.clock().sleep_until(at_ms).await;
        self.point().await
    }

    /// `spawn`: a child process; it ends when this one does.
    pub async fn spawn<B, Fut>(&self, spec: Spawn, body: B) -> Result<Pid, SysError>
    where
        B: FnOnce(Ctx) -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), String>> + Send + 'static,
    {
        self.work_point().await?;
        Ok(self.rt.spawn(spec, Some(self.pid), body))
    }

    fn memory(&self) -> Result<&Arc<Memory>, SysError> {
        self.require(Capability::Memory)?;
        self.rt.memory().ok_or(SysError::NoMemory)
    }

    fn journal_changes(&self, changes: Vec<Change>) {
        let at = self.rt.now();
        for change in changes {
            self.rt.emit(Event::Memory { pid: self.pid, change, at });
        }
    }

    /// `remember`: writes a fact, known from the world's now; its id when it changed memory.
    pub async fn remember(&self, scope: &Scope, fact: &NewFact) -> Result<Option<u64>, SysError> {
        self.work_point().await?;
        let memory = self.memory()?;
        let stored = memory.check(&self.spec.group, scope, Access::Write)?;
        let source = format!("{} {}", self.pid, self.spec.name);
        let changes = memory.remember(&stored, fact, &source, self.rt.now())?;
        let id = changes.iter().rev().find_map(|c| match c {
            Change::Asserted { fact } => Some(fact.id),
            Change::Retracted { .. } => None,
        });
        self.journal_changes(changes);
        Ok(id)
    }

    /// `forget`: a fact stops being known from now (the past still reads it).
    pub async fn forget(&self, scope: &Scope, id: u64) -> Result<(), SysError> {
        self.work_point().await?;
        let memory = self.memory()?;
        let stored = memory.check(&self.spec.group, scope, Access::Write)?;
        let changes = memory.forget(&stored, id, self.rt.now())?;
        self.journal_changes(changes);
        Ok(())
    }

    /// `facts`: the facts known and true at the world's now about `subject` (all when `None`).
    pub async fn facts(
        &self,
        scope: &Scope,
        subject: Option<&str>,
        key: Option<&str>,
    ) -> Result<Vec<Fact>, SysError> {
        self.point().await?;
        let memory = self.memory()?;
        let stored = memory.check(&self.spec.group, scope, Access::Read)?;
        Ok(memory.facts(&stored, subject, key, AsOf::at(self.rt.now()))?)
    }

    /// `recall`: the facts nearest in meaning to `text`, as of the world's now.
    pub async fn recall(
        &self,
        scope: &Scope,
        text: &str,
        k: usize,
    ) -> Result<Vec<(Fact, f32)>, SysError> {
        self.point().await?;
        let memory = self.memory()?;
        let stored = memory.check(&self.spec.group, scope, Access::Read)?;
        Ok(memory.recall(&stored, text, AsOf::at(self.rt.now()), k)?)
    }

    /// `tool`: calls `tool` on the allowed MCP server `server`; the tool's result. Its
    /// output is data for an `lfn` input: a function given fetched text must declare the
    /// input untrusted, and then it holds no capability.
    pub async fn tool(
        &self,
        server: &str,
        tool: &str,
        arguments: serde_json::Value,
    ) -> Result<serde_json::Value, SysError> {
        self.work_point().await?;
        self.require(Capability::McpTool)?;
        // A tool answers as of the real now, so on history it would show a later world.
        if self.rt.clock().pace() != crate::clock::Pace::Live {
            return Err(SysError::ToolOnHistory);
        }
        let allowed =
            self.rt.server(server).ok_or_else(|| SysError::NoServer(server.to_owned()))?;
        self.rt.set_state(self.pid, ProcState::Blocked);
        let (name, args) = (tool.to_owned(), arguments.clone());
        let result =
            tokio::task::spawn_blocking(move || crate::mcp_client::call(&allowed, &name, &args))
                .await
                .map_err(|e| SysError::Tool(e.to_string()))
                .and_then(|r| r.map_err(SysError::Tool));
        self.rt.emit(Event::Tool {
            pid: self.pid,
            server: server.to_owned(),
            tool: tool.to_owned(),
            arguments,
            result: result.as_ref().ok().cloned(),
            error: result.as_ref().err().map(ToString::to_string),
            at: self.rt.now(),
        });
        self.point().await?;
        result
    }

    /// `order.propose`: hands an order proposal to the host, which sends it through the
    /// order path's limits or not at all. Only with the capability.
    pub async fn propose_order(&self, proposal: serde_json::Value) -> Result<(), SysError> {
        self.work_point().await?;
        self.require(Capability::ProposeOrder)?;
        self.rt.emit(Event::OrderProposed { pid: self.pid, proposal, at: self.rt.now() });
        Ok(())
    }
}
