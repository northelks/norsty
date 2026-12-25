//! OTP-style supervisors: a supervisor is a process that starts its children, restarts
//! them by their policy (one for one), and when more than `max_restarts` happen within
//! `period` it stops the whole tree and raises an alarm instead of looping on a crash.

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinSet;

use crate::runtime::runtime::{Event, Runtime, Spawn};
use crate::runtime::{Ctx, Exit, Pid, Signal};

/// A child's body, callable again for a restart.
pub type Body =
    Arc<dyn Fn(Ctx) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send>> + Send + Sync>;

/// When a child is started again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restart {
    /// Always (a watcher that should never stop).
    Permanent,
    /// Only after a crash.
    Transient,
    /// Never.
    Temporary,
}

/// One child.
#[derive(Clone)]
pub struct Child {
    pub spawn: Spawn,
    pub restart: Restart,
    pub body: Body,
}

impl std::fmt::Debug for Child {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Child")
            .field("spawn", &self.spawn)
            .field("restart", &self.restart)
            .finish_non_exhaustive()
    }
}

/// A supervisor's settings.
#[derive(Debug, Clone)]
pub struct Supervisor {
    pub spawn: Spawn,
    pub max_restarts: usize,
    pub period: Duration,
    pub children: Vec<Child>,
}

fn restarts(policy: Restart, exit: &Exit) -> bool {
    match (policy, exit) {
        (Restart::Permanent, Exit::Normal | Exit::Crashed(_) | Exit::Terminated) => true,
        (Restart::Transient, Exit::Crashed(_)) => true,
        (Restart::Transient, Exit::Normal | Exit::Terminated)
        | (Restart::Temporary, Exit::Normal | Exit::Crashed(_) | Exit::Terminated)
        | (Restart::Permanent | Restart::Transient | Restart::Temporary, Exit::Killed) => false,
    }
}

/// Starts a supervisor process; its pid.
pub fn supervise(rt: &Runtime, parent: Option<Pid>, spec: Supervisor) -> Pid {
    let Supervisor { spawn, max_restarts, period, children } = spec;
    rt.spawn(spawn, parent, move |ctx: Ctx| async move {
        let rt = ctx.runtime().clone();
        let me = ctx.pid();
        let start = |i: usize, waits: &mut JoinSet<(usize, Pid, Option<Exit>)>| {
            let child = &children[i];
            let body = Arc::clone(&child.body);
            let pid = rt.spawn(child.spawn.clone(), Some(me), move |c| body(c));
            let rt = rt.clone();
            waits.spawn(async move { (i, pid, rt.wait(pid).await) });
            pid
        };
        let mut waits = JoinSet::new();
        let mut live: Vec<Pid> = (0..children.len()).map(|i| start(i, &mut waits)).collect();
        let mut recent: VecDeque<i64> = VecDeque::new();
        let period_ms = i64::try_from(period.as_millis()).unwrap_or(i64::MAX);
        loop {
            let next = tokio::select! {
                next = waits.join_next() => next,
                () = tokio::time::sleep(Duration::from_millis(100)) => {
                    if ctx.terminating() {
                        for pid in &live {
                            rt.signal(*pid, Signal::Term);
                        }
                        while waits.join_next().await.is_some() {}
                        return Ok(());
                    }
                    continue;
                }
            };
            let Some(joined) = next else { return Ok(()) };
            let (i, pid, exit) = joined.map_err(|e| format!("a child's wait: {e}"))?;
            live.retain(|p| *p != pid);
            let exit = exit.unwrap_or(Exit::Killed);
            if ctx.terminating() || !restarts(children[i].restart, &exit) {
                continue;
            }
            let now = rt.now();
            recent.push_back(now);
            while recent.front().is_some_and(|t| now - t > period_ms) {
                recent.pop_front();
            }
            if recent.len() > max_restarts {
                let what = format!(
                    "{} restarts within {period:?} (the last: {} {exit:?}); the tree is stopped",
                    recent.len(),
                    children[i].spawn.name
                );
                tracing::error!(supervisor = %me, %what, "alarm");
                rt.emit(Event::Alarm { pid: me, what: what.clone(), at: now });
                for pid in &live {
                    rt.signal(*pid, Signal::Kill);
                }
                return Err(what);
            }
            live.push(start(i, &mut waits));
        }
    })
}
