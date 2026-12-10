//! The process table: spawning, signals, exits, events and the `/proc` view.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use norsty_lfn::{Capability, Runner};
use parking_lot::Mutex;
use serde::Serialize;
use tokio::sync::{Notify, mpsc, watch};

use crate::ctx::Ctx;
use crate::gate::Gate;
use crate::quota::Quotas;
use crate::world::World;
use crate::{Exit, Pid, Priority, ProcState, Signal};

/// Model calls in flight per model unless set ([`Runtime::with_gate`]).
pub const DEFAULT_SLOTS: usize = 2;
/// Exited processes kept in the table for `ps`.
const KEEP_EXITED: usize = 200;

/// How to start a process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spawn {
    pub name: String,
    /// The quota group.
    pub group: String,
    pub priority: Priority,
    /// The tools its functions may use; a function needing more is refused.
    pub capabilities: Vec<Capability>,
}

impl Spawn {
    #[must_use]
    pub fn new(name: &str, group: &str, priority: Priority) -> Self {
        Self { name: name.to_owned(), group: group.to_owned(), priority, capabilities: Vec::new() }
    }

    #[must_use]
    pub fn with(mut self, capability: Capability) -> Self {
        self.capabilities.push(capability);
        self
    }
}

/// One row of `ps`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProcInfo {
    pub pid: Pid,
    pub parent: Option<Pid>,
    pub name: String,
    pub group: String,
    pub priority: Priority,
    pub state: ProcState,
    pub started_ms: i64,
    pub ended_ms: Option<i64>,
    pub calls: u64,
    pub cached: u64,
    pub tokens: u64,
    pub usd: f64,
}

/// What happened in the runtime, for the journal and the host.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    Spawned {
        pid: Pid,
        parent: Option<Pid>,
        name: String,
        group: String,
        at: i64,
    },
    State {
        pid: Pid,
        state: ProcState,
        at: i64,
    },
    Signalled {
        pid: Pid,
        signal: Signal,
        at: i64,
    },
    Call {
        pid: Pid,
        function: String,
        model: String,
        /// The cache key: a replay finds the answer by it.
        key: String,
        input: serde_json::Value,
        /// The checked answer; `None` when the call failed.
        output: Option<serde_json::Value>,
        cached: bool,
        tokens: u64,
        usd: f64,
        ms: u64,
        error: Option<String>,
        at: i64,
    },
    Sent {
        from: Pid,
        to: Pid,
        at: i64,
    },
    OrderProposed {
        pid: Pid,
        proposal: serde_json::Value,
        at: i64,
    },
    Alarm {
        pid: Pid,
        what: String,
        at: i64,
    },
    /// A tool of an MCP server called, with what it returned.
    Tool {
        pid: Pid,
        server: String,
        tool: String,
        arguments: serde_json::Value,
        result: Option<serde_json::Value>,
        error: Option<String>,
        at: i64,
    },
    /// A change of memory (pid 0: the runtime's own rules).
    Memory {
        pid: Pid,
        change: crate::memory::Change,
        at: i64,
    },
}

/// The signals a process has been sent.
#[derive(Debug, Default)]
pub(crate) struct Flags {
    pub killed: bool,
    pub stopped: bool,
    pub term: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Control {
    pub flags: Mutex<Flags>,
    pub wake: Notify,
    pub abort: Mutex<Option<tokio::task::AbortHandle>>,
}

struct Proc {
    info: ProcInfo,
    mailbox: mpsc::UnboundedSender<serde_json::Value>,
    control: Arc<Control>,
    exit: watch::Receiver<Option<Exit>>,
}

pub(crate) struct Inner {
    next: AtomicU64,
    table: Mutex<BTreeMap<Pid, Proc>>,
    pub quotas: Quotas,
    gates: Mutex<BTreeMap<String, Gate>>,
    pub lfn: Arc<Runner>,
    pub world: Arc<dyn World>,
    pub clock: std::sync::OnceLock<Arc<crate::clock::RunClock>>,
    /// The runner that answers when the quota refuses a call (a local model).
    pub fallback: std::sync::OnceLock<Arc<Runner>>,
    pub memory: std::sync::OnceLock<Arc<crate::memory::Memory>>,
    pub servers: Mutex<BTreeMap<String, crate::mcp_client::Server>>,
    subscribers: Mutex<Vec<mpsc::UnboundedSender<Event>>>,
}

/// The runtime; cheap to clone.
#[derive(Clone)]
pub struct Runtime {
    pub(crate) inner: Arc<Inner>,
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime")
            .field("processes", &self.inner.table.lock().len())
            .field("world", &self.inner.world)
            .finish_non_exhaustive()
    }
}

impl Runtime {
    #[must_use]
    pub fn new(lfn: Arc<Runner>, world: Arc<dyn World>, quotas: Quotas) -> Self {
        Self {
            inner: Arc::new(Inner {
                next: AtomicU64::new(1),
                table: Mutex::new(BTreeMap::new()),
                quotas,
                gates: Mutex::new(BTreeMap::new()),
                lfn,
                world,
                clock: std::sync::OnceLock::new(),
                fallback: std::sync::OnceLock::new(),
                memory: std::sync::OnceLock::new(),
                servers: Mutex::new(BTreeMap::new()),
                subscribers: Mutex::new(Vec::new()),
            }),
        }
    }

    /// The runtime's clock (the wall clock unless set); set it before any process spawns
    /// and before the first `now`.
    #[must_use]
    pub fn with_clock(self, clock: Arc<crate::clock::RunClock>) -> Self {
        if self.inner.clock.set(clock).is_err() {
            tracing::warn!("the runtime's clock was read or set already; the new one is ignored");
        }
        self
    }

    /// The runner that answers when the quota refuses a call: a local model, free and
    /// slower (plan R5: Claude writes, a local model under the grammar takes over).
    #[must_use]
    pub fn with_fallback(self, runner: Arc<Runner>) -> Self {
        if self.inner.fallback.set(runner).is_err() {
            tracing::warn!("the runtime already has a fallback; the new one is ignored");
        }
        self
    }

    pub(crate) fn fallback(&self) -> Option<&Arc<Runner>> {
        self.inner.fallback.get()
    }

    /// The agents' memory (the `remember` and `recall` syscalls fail without one).
    #[must_use]
    pub fn with_memory(self, memory: Arc<crate::memory::Memory>) -> Self {
        if self.inner.memory.set(memory).is_err() {
            tracing::warn!("the runtime already has a memory; the new one is ignored");
        }
        self
    }

    /// Allows processes with the `McpTool` capability to call the server `name`, started by
    /// `command`.
    #[must_use]
    pub fn with_mcp_server(self, name: &str, command: Vec<String>) -> Self {
        self.inner
            .servers
            .lock()
            .insert(name.to_owned(), crate::mcp_client::Server { name: name.to_owned(), command });
        self
    }

    pub(crate) fn server(&self, name: &str) -> Option<crate::mcp_client::Server> {
        self.inner.servers.lock().get(name).cloned()
    }

    #[must_use]
    pub fn memory(&self) -> Option<&Arc<crate::memory::Memory>> {
        self.inner.memory.get()
    }

    /// Applies memory's rules now (time to live, caps) and journals what they changed.
    pub fn consolidate(&self) -> Result<usize, crate::memory::MemoryError> {
        let Some(memory) = self.memory() else { return Ok(0) };
        let now = self.now();
        let changes = memory.consolidate(now)?;
        let n = changes.len();
        for change in changes {
            self.emit(Event::Memory { pid: Pid(0), change, at: now });
        }
        Ok(n)
    }

    pub(crate) fn gate(&self, model: &str) -> Gate {
        self.inner
            .gates
            .lock()
            .entry(model.to_owned())
            .or_insert_with(|| Gate::new(DEFAULT_SLOTS))
            .clone()
    }

    #[must_use]
    pub fn quotas(&self) -> &Quotas {
        &self.inner.quotas
    }

    #[must_use]
    pub fn now(&self) -> i64 {
        self.clock().now_ms()
    }

    #[must_use]
    pub fn clock(&self) -> &Arc<crate::clock::RunClock> {
        self.inner.clock.get_or_init(|| Arc::new(crate::clock::RunClock::live()))
    }

    /// Waits until every process has exited.
    pub async fn wait_all(&self) {
        loop {
            let live: Vec<Pid> = self
                .ps()
                .into_iter()
                .filter(|p| !matches!(p.state, crate::ProcState::Exited(_)))
                .map(|p| p.pid)
                .collect();
            if live.is_empty() {
                return;
            }
            for pid in live {
                self.wait(pid).await;
            }
        }
    }

    /// Every event from now on.
    #[must_use]
    pub fn subscribe(&self) -> mpsc::UnboundedReceiver<Event> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.inner.subscribers.lock().push(tx);
        rx
    }

    /// Drops every subscriber, so the tasks reading events (the journal) finish once they
    /// have written what was sent.
    pub fn detach(&self) {
        self.inner.subscribers.lock().clear();
    }

    pub(crate) fn emit(&self, event: Event) {
        self.inner.subscribers.lock().retain(|s| s.send(event.clone()).is_ok());
    }

    pub(crate) fn set_state(&self, pid: Pid, state: ProcState) {
        if let Some(p) = self.inner.table.lock().get_mut(&pid) {
            if p.info.state == state {
                return;
            }
            p.info.state = state.clone();
        }
        self.emit(Event::State { pid, state, at: self.now() });
    }

    pub(crate) fn count_call(&self, pid: Pid, cached: bool, tokens: u64, usd: f64) {
        if let Some(p) = self.inner.table.lock().get_mut(&pid) {
            p.info.calls += 1;
            p.info.cached += u64::from(cached);
            p.info.tokens += tokens;
            p.info.usd += usd;
        }
    }

    pub(crate) fn mailbox(&self, pid: Pid) -> Option<mpsc::UnboundedSender<serde_json::Value>> {
        self.inner.table.lock().get(&pid).map(|p| p.mailbox.clone())
    }

    /// Starts a process running `body`.
    pub fn spawn<F, Fut>(&self, spec: Spawn, parent: Option<Pid>, body: F) -> Pid
    where
        F: FnOnce(Ctx) -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), String>> + Send + 'static,
    {
        let pid = Pid(self.inner.next.fetch_add(1, Ordering::Relaxed));
        let (mailbox, inbox) = mpsc::unbounded_channel();
        let (exit_tx, exit_rx) = watch::channel(None);
        let control = Arc::new(Control::default());
        let now = self.now();
        let info = ProcInfo {
            pid,
            parent,
            name: spec.name.clone(),
            group: spec.group.clone(),
            priority: spec.priority,
            state: ProcState::Runnable,
            started_ms: now,
            ended_ms: None,
            calls: 0,
            cached: 0,
            tokens: 0,
            usd: 0.0,
        };
        self.inner
            .table
            .lock()
            .insert(pid, Proc { info, mailbox, control: Arc::clone(&control), exit: exit_rx });
        self.emit(Event::Spawned {
            pid,
            parent,
            name: spec.name.clone(),
            group: spec.group.clone(),
            at: now,
        });

        let ctx = Ctx::new(pid, self.clone(), inbox, Arc::clone(&control), spec);
        let work = tokio::spawn(body(ctx));
        *control.abort.lock() = Some(work.abort_handle());
        let rt = self.clone();
        tokio::spawn(async move {
            let result = work.await;
            let flags = {
                let f = control.flags.lock();
                (f.killed, f.term)
            };
            let exit = match (result, flags) {
                (_, (true, _)) => Exit::Killed,
                (Ok(Ok(())), (false, true)) => Exit::Terminated,
                (Ok(Ok(())), (false, false)) => Exit::Normal,
                (Ok(Err(e)), (false, true)) if e == crate::SysError::Terminating.to_string() => {
                    Exit::Terminated
                }
                (Ok(Err(e)), (false, _)) => Exit::Crashed(e),
                (Err(e), (false, _)) if e.is_panic() => Exit::Crashed(format!("panic: {e}")),
                (Err(_), (false, _)) => Exit::Killed,
            };
            rt.exited(pid, exit, &exit_tx);
        });
        pid
    }

    fn exited(&self, pid: Pid, exit: Exit, exit_tx: &watch::Sender<Option<Exit>>) {
        let now = self.now();
        let children: Vec<Pid> = {
            let mut table = self.inner.table.lock();
            if let Some(p) = table.get_mut(&pid) {
                p.info.state = ProcState::Exited(exit.clone());
                p.info.ended_ms = Some(now);
            }
            let children = table
                .values()
                .filter(|p| {
                    p.info.parent == Some(pid) && !matches!(p.info.state, ProcState::Exited(_))
                })
                .map(|p| p.info.pid)
                .collect();
            let mut exited: Vec<(i64, Pid)> =
                table.values().filter_map(|p| p.info.ended_ms.map(|t| (t, p.info.pid))).collect();
            if exited.len() > KEEP_EXITED {
                exited.sort_unstable();
                for (_, old) in &exited[..exited.len() - KEEP_EXITED] {
                    table.remove(old);
                }
            }
            children
        };
        self.emit(Event::State { pid, state: ProcState::Exited(exit.clone()), at: now });
        if exit_tx.send(Some(exit)).is_err() {
            tracing::debug!(%pid, "no one waits on the exit");
        }
        // A process takes its children with it, as closing the host takes every agent.
        for child in children {
            self.signal(child, Signal::Kill);
        }
    }

    /// Sends a signal; false when there is no such live process.
    pub fn signal(&self, pid: Pid, signal: Signal) -> bool {
        let Some((control, state)) = self
            .inner
            .table
            .lock()
            .get(&pid)
            .filter(|p| !matches!(p.info.state, ProcState::Exited(_)))
            .map(|p| (Arc::clone(&p.control), p.info.state.clone()))
        else {
            return false;
        };
        self.emit(Event::Signalled { pid, signal, at: self.now() });
        {
            let mut f = control.flags.lock();
            match signal {
                Signal::Kill => f.killed = true,
                Signal::Stop => f.stopped = true,
                Signal::Cont => f.stopped = false,
                Signal::Term => f.term = true,
            }
        }
        control.wake.notify_waiters();
        // A model call is never cut: a process inside one sees the kill when it returns.
        if signal == Signal::Kill
            && state != ProcState::WaitingModel
            && let Some(abort) = control.abort.lock().as_ref()
        {
            abort.abort();
        }
        true
    }

    /// Waits for a process to end.
    pub async fn wait(&self, pid: Pid) -> Option<Exit> {
        let mut exit = self.inner.table.lock().get(&pid).map(|p| p.exit.clone())?;
        loop {
            if let Some(e) = exit.borrow().clone() {
                return Some(e);
            }
            if exit.changed().await.is_err() {
                return exit.borrow().clone();
            }
        }
    }

    /// The process table.
    #[must_use]
    pub fn ps(&self) -> Vec<ProcInfo> {
        self.inner.table.lock().values().map(|p| p.info.clone()).collect()
    }

    /// Live processes.
    #[must_use]
    pub fn live(&self) -> usize {
        self.inner
            .table
            .lock()
            .values()
            .filter(|p| !matches!(p.info.state, ProcState::Exited(_)))
            .count()
    }

    /// Kills every live process.
    pub fn shutdown(&self) {
        let pids: Vec<Pid> = self.ps().iter().map(|p| p.pid).collect();
        for pid in pids {
            self.signal(pid, Signal::Kill);
        }
    }
}

impl Event {
    /// The process it is about.
    #[must_use]
    pub const fn pid(&self) -> Pid {
        match self {
            Self::Spawned { pid, .. }
            | Self::State { pid, .. }
            | Self::Signalled { pid, .. }
            | Self::Call { pid, .. }
            | Self::OrderProposed { pid, .. }
            | Self::Alarm { pid, .. }
            | Self::Tool { pid, .. }
            | Self::Memory { pid, .. } => *pid,
            Self::Sent { from, .. } => *from,
        }
    }

    /// When it happened, world milliseconds.
    #[must_use]
    pub const fn at(&self) -> i64 {
        match self {
            Self::Spawned { at, .. }
            | Self::State { at, .. }
            | Self::Signalled { at, .. }
            | Self::Call { at, .. }
            | Self::Sent { at, .. }
            | Self::OrderProposed { at, .. }
            | Self::Alarm { at, .. }
            | Self::Tool { at, .. }
            | Self::Memory { at, .. } => *at,
        }
    }
}
