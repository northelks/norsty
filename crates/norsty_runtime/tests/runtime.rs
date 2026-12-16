//! The runtime end to end with scripted and slow models.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use norsty_lfn::backend::{Reply, Request, Usage};
use norsty_lfn::cache::{Cache, Mode};
use norsty_lfn::model::{Answer, Model, Scripted};
use norsty_lfn::{Budget, Capability, InputTrust, Lfn, Manifest, ModelClass, Prompt, Runner};
use norsty_runtime::quota::{Limits, Quotas};
use norsty_runtime::supervisor::{Child, Restart, Supervisor, supervise};
use norsty_runtime::world::Bare;
use norsty_runtime::{Event, Exit, Priority, ProcState, Runtime, Signal, Spawn, SysError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
struct Echo {
    said: String,
}

struct Say {
    capabilities: Vec<Capability>,
}

impl Lfn for Say {
    type Input = String;
    type Output = Echo;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "say",
            version: 1,
            class: ModelClass::Fast,
            capabilities: self.capabilities.clone(),
            input: InputTrust::Trusted,
            budget: Budget { output_tokens: 100, usd: 0.01, wall: Duration::from_secs(10) },
            retries: 0,
        }
    }

    fn prompt(&self, input: &String) -> Prompt {
        Prompt { system: String::new(), user: input.clone() }
    }
}

const SAY: Say = Say { capabilities: Vec::new() };

/// A model that takes its time.
#[derive(Debug, Default)]
struct Slow {
    calls: AtomicUsize,
}

impl Model for Slow {
    fn id(&self) -> &str {
        "slow"
    }

    fn complete(&self, request: Request) -> Answer<'_> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            Ok(Reply {
                text: format!("{{\"said\": \"{}\"}}", request.messages[0].content),
                model: "slow".into(),
                stop_reason: "end_turn".into(),
                usage: Usage { input_tokens: 10, output_tokens: 5, ..Usage::default() },
                usd: 0.0001,
                backend: "slow".into(),
                ms: 300,
            })
        })
    }
}

fn runtime(model: Arc<dyn Model>, quotas: Quotas) -> Runtime {
    let runner = Runner::new(Cache::memory(), Mode::Auto).with_model(ModelClass::Fast, model);
    Runtime::new(Arc::new(runner), Arc::new(Bare), quotas)
}

fn spec(name: &str) -> Spawn {
    Spawn::new(name, "test", Priority::Batch)
}

#[tokio::test]
async fn a_short_process_calls_a_function_and_the_second_call_is_cached() {
    let rt = runtime(Arc::new(Scripted::new([r#"{"said": "X7"}"#])), Quotas::default());
    let pid = rt.spawn(spec("reader"), None, |ctx| async move {
        let first = ctx.llm(&SAY, &"X7".to_owned()).await.map_err(|e| e.to_string())?;
        let again = ctx.llm(&SAY, &"X7".to_owned()).await.map_err(|e| e.to_string())?;
        if first.output.said == "X7" && again.cached { Ok(()) } else { Err("not cached".into()) }
    });
    assert_eq!(rt.wait(pid).await, Some(Exit::Normal));
    let info = rt.ps().into_iter().find(|p| p.pid == pid).unwrap();
    assert_eq!((info.calls, info.cached), (2, 1));
}

#[tokio::test]
async fn a_reserve_that_does_not_fit_is_refused_before_the_model() {
    let quotas = Quotas::default();
    quotas.set("test", Limits { usd_per_day: Some(0.001), ..Limits::default() });
    let model = Arc::new(Scripted::new([r#"{"said": "x"}"#]));
    let rt = runtime(model.clone(), quotas);
    let pid = rt.spawn(spec("poor"), None, |ctx| async move {
        match ctx.llm(&SAY, &"x".to_owned()).await {
            Err(SysError::Quota(_)) => Ok(()),
            other => Err(format!("{other:?}")),
        }
    });
    assert_eq!(rt.wait(pid).await, Some(Exit::Normal));
    assert!(model.asked().is_empty());
}

#[tokio::test]
async fn a_kill_waits_for_the_model_call_then_ends_the_process() {
    let slow = Arc::new(Slow::default());
    let rt = runtime(slow.clone(), Quotas::default());
    let pid = rt.spawn(spec("watcher"), None, |ctx| async move {
        ctx.llm(&SAY, &"a".to_owned()).await.map_err(|e| e.to_string())?;
        ctx.llm(&SAY, &"b".to_owned()).await.map_err(|e| e.to_string())?;
        Ok(())
    });
    while rt.ps()[0].state != ProcState::WaitingModel {
        tokio::task::yield_now().await;
    }
    assert!(rt.signal(pid, Signal::Kill));
    assert_eq!(rt.wait(pid).await, Some(Exit::Killed));
    assert_eq!(
        slow.calls.load(Ordering::SeqCst),
        1,
        "the first call finished, the second never started"
    );
    assert_eq!(rt.ps()[0].calls, 1);
}

#[tokio::test]
async fn a_kill_ends_a_sleeping_process_at_once() {
    let rt = runtime(Arc::new(Scripted::default()), Quotas::default());
    let pid = rt.spawn(spec("sleeper"), None, |ctx| async move {
        ctx.sleep(Duration::from_secs(3600)).await.map_err(|e| e.to_string())
    });
    while rt.ps()[0].state != ProcState::Sleeping {
        tokio::task::yield_now().await;
    }
    rt.signal(pid, Signal::Kill);
    assert_eq!(rt.wait(pid).await, Some(Exit::Killed));
}

#[tokio::test]
async fn stop_and_cont_at_a_syscall_point() {
    let rt = runtime(Arc::new(Scripted::default()), Quotas::default());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let pid = rt.spawn(spec("stepper"), None, move |ctx| async move {
        for i in 0..3 {
            ctx.sleep(Duration::from_millis(20)).await.map_err(|e| e.to_string())?;
            tx.send(i).map_err(|e| e.to_string())?;
        }
        Ok(())
    });
    assert_eq!(rx.recv().await, Some(0));
    rt.signal(pid, Signal::Stop);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(rt.ps()[0].state, ProcState::Stopped);
    assert!(rx.try_recv().is_err(), "stopped: no step");
    rt.signal(pid, Signal::Cont);
    assert_eq!(rt.wait(pid).await, Some(Exit::Normal));
    assert_eq!((rx.recv().await, rx.recv().await), (Some(1), Some(2)));
}

#[tokio::test]
async fn term_winds_a_watcher_down_gently() {
    let rt = runtime(Arc::new(Scripted::default()), Quotas::default());
    let pid = rt.spawn(spec("watcher"), None, |ctx| async move {
        while !ctx.terminating() {
            ctx.sleep(Duration::from_millis(10)).await.map_err(|e| e.to_string())?;
        }
        // Closing the position gently would go here; new model work is refused.
        match ctx.llm(&SAY, &"x".to_owned()).await {
            Err(SysError::Terminating) => Ok(()),
            other => Err(format!("{other:?}")),
        }
    });
    tokio::time::sleep(Duration::from_millis(30)).await;
    rt.signal(pid, Signal::Term);
    assert_eq!(rt.wait(pid).await, Some(Exit::Terminated));
}

#[tokio::test]
async fn processes_talk_through_mailboxes() {
    let rt = runtime(Arc::new(Scripted::default()), Quotas::default());
    let echo = rt.spawn(spec("echo"), None, |mut ctx| async move {
        let msg = ctx.recv().await.map_err(|e| e.to_string())?.ok_or("no message")?;
        let from = norsty_runtime::Pid(msg["from"].as_u64().ok_or("no from")?);
        ctx.send(from, serde_json::json!({"echo": msg["text"]})).await.map_err(|e| e.to_string())
    });
    let asker = rt.spawn(spec("asker"), None, move |mut ctx| async move {
        let me = ctx.pid().0;
        ctx.send(echo, serde_json::json!({"from": me, "text": "hi"}))
            .await
            .map_err(|e| e.to_string())?;
        let reply = ctx.recv().await.map_err(|e| e.to_string())?.ok_or("no reply")?;
        if reply["echo"] == "hi" { Ok(()) } else { Err(reply.to_string()) }
    });
    assert_eq!(rt.wait(asker).await, Some(Exit::Normal));
    assert_eq!(rt.wait(echo).await, Some(Exit::Normal));
}

#[tokio::test]
async fn capabilities_are_enforced() {
    let rt = runtime(Arc::new(Scripted::new([r#"{"said": "x"}"#])), Quotas::default());
    let pid = rt.spawn(spec("bare"), None, |ctx| async move {
        let bars =
            matches!(ctx.bars("AAPL", "1d").await, Err(SysError::NoCapability(Capability::Bars)));
        let searcher = Say { capabilities: vec![Capability::Search] };
        let search = matches!(
            ctx.llm(&searcher, &"x".to_owned()).await,
            Err(SysError::NoCapability(Capability::Search))
        );
        let order = matches!(
            ctx.propose_order(serde_json::json!({})).await,
            Err(SysError::NoCapability(Capability::ProposeOrder))
        );
        if bars && search && order { Ok(()) } else { Err(format!("{bars} {search} {order}")) }
    });
    assert_eq!(rt.wait(pid).await, Some(Exit::Normal));
}

#[tokio::test]
async fn children_end_with_their_parent() {
    let rt = runtime(Arc::new(Scripted::default()), Quotas::default());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let parent = rt.spawn(spec("parent"), None, move |ctx| async move {
        let child = ctx
            .spawn(spec("child"), |c| async move {
                c.sleep(Duration::from_secs(3600)).await.map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| e.to_string())?;
        tx.send(child).map_err(|e| e.to_string())?;
        Ok(())
    });
    let child = rx.recv().await.unwrap();
    assert_eq!(rt.wait(parent).await, Some(Exit::Normal));
    assert_eq!(rt.wait(child).await, Some(Exit::Killed));
}

#[tokio::test]
async fn a_crash_loop_stops_the_tree_with_an_alarm() {
    let rt = runtime(Arc::new(Scripted::default()), Quotas::default());
    let mut events = rt.subscribe();
    let starts = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&starts);
    let crashing = Child {
        spawn: spec("crasher"),
        restart: Restart::Permanent,
        body: Arc::new(move |_ctx| {
            counted.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Err::<(), String>("boom".into()) })
        }),
    };
    let steady = Child {
        spawn: spec("steady"),
        restart: Restart::Permanent,
        body: Arc::new(|ctx| {
            Box::pin(async move {
                ctx.sleep(Duration::from_secs(3600)).await.map_err(|e| e.to_string())
            })
        }),
    };
    let sup = supervise(
        &rt,
        None,
        Supervisor {
            spawn: spec("sup"),
            max_restarts: 3,
            period: Duration::from_secs(60),
            children: vec![crashing, steady],
        },
    );
    let exit = rt.wait(sup).await;
    assert!(matches!(exit, Some(Exit::Crashed(ref why)) if why.contains("restarts")), "{exit:?}");
    assert_eq!(starts.load(Ordering::SeqCst), 4, "the first start and three restarts");
    assert_eq!(rt.live(), 0, "the steady child went with the tree");
    let mut alarm = false;
    while let Ok(e) = events.try_recv() {
        alarm |= matches!(e, Event::Alarm { .. });
    }
    assert!(alarm);
}

#[tokio::test]
async fn a_transient_child_that_ends_well_is_not_restarted() {
    let rt = runtime(Arc::new(Scripted::default()), Quotas::default());
    let starts = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&starts);
    let once = Child {
        spawn: spec("once"),
        restart: Restart::Transient,
        body: Arc::new(move |_ctx| {
            counted.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok::<(), String>(()) })
        }),
    };
    let sup = supervise(
        &rt,
        None,
        Supervisor {
            spawn: spec("sup"),
            max_restarts: 3,
            period: Duration::from_secs(60),
            children: vec![once],
        },
    );
    assert_eq!(rt.wait(sup).await, Some(Exit::Normal));
    assert_eq!(starts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_run_replays_exactly_from_its_journal() {
    use norsty_runtime::journal::Journal;

    let journal = Arc::new(Journal::in_memory().unwrap());
    let live = runtime(
        Arc::new(Scripted::new([r#"{"said": "X7"}"#, r#"{"said": "O3"}"#])),
        Quotas::default(),
    );
    let run = journal.begin(&serde_json::json!({"what": "test"}), 1).unwrap();
    let writer = journal.attach(&live, &run);
    let pid = live.spawn(spec("reader"), None, |ctx| async move {
        for word in ["X7", "O3"] {
            ctx.llm(&SAY, &word.to_owned()).await.map_err(|e| e.to_string())?;
        }
        Ok(())
    });
    assert_eq!(live.wait(pid).await, Some(Exit::Normal));
    live.detach();
    writer.await.unwrap();
    let recorded = journal.calls(&run).unwrap();
    assert_eq!(recorded.len(), 2);

    // The replay asks no model: a scripted model with nothing to say would fail.
    let runner = Runner::new(journal.cache_of(&run).unwrap(), Mode::Replay)
        .with_model(ModelClass::Fast, Arc::new(Scripted::new([r#"{"said": "WRONG"}"#])));
    let replay = Runtime::new(Arc::new(runner), Arc::new(Bare), Quotas::default());
    let again = journal.begin(&serde_json::json!({"what": "test", "replay": run}), 2).unwrap();
    let writer = journal.attach(&replay, &again);
    let pid = replay.spawn(spec("reader"), None, |ctx| async move {
        for word in ["X7", "O3"] {
            ctx.llm(&SAY, &word.to_owned()).await.map_err(|e| e.to_string())?;
        }
        match ctx.llm(&SAY, &"X9".to_owned()).await {
            Err(SysError::Lfn(norsty_lfn::LfnError::NotCached { .. })) => Ok(()),
            other => Err(format!("a new input must miss: {other:?}")),
        }
    });
    assert_eq!(replay.wait(pid).await, Some(Exit::Normal));
    replay.detach();
    writer.await.unwrap();
    assert_eq!(
        journal.calls(&again).unwrap(),
        recorded,
        "the same calls, the same answers, in order"
    );
    assert_eq!(journal.runs().unwrap().len(), 2);
}

#[tokio::test]
async fn a_process_calls_an_allowed_mcp_tool_and_the_journal_keeps_it() {
    // A fake MCP server in sh: it answers initialize, then the tool call.
    let server = vec![
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        r#"read a; echo '{"jsonrpc":"2.0","id":1,"result":{}}'; read b; read c; echo '{"jsonrpc":"2.0","id":2,"result":{"content":[{"type":"text","text":"pong"}]}}'"#.to_owned(),
    ];
    let rt = runtime(Arc::new(Scripted::new(Vec::<String>::new())), Quotas::default())
        .with_mcp_server("fake", server);
    let mut events = rt.subscribe();
    let allowed = rt.spawn(spec("tooler").with(Capability::McpTool), None, |ctx| async move {
        let result =
            ctx.tool("fake", "ping", serde_json::json!({})).await.map_err(|e| e.to_string())?;
        if result["content"][0]["text"] != "pong" {
            return Err(format!("{result}"));
        }
        match ctx.tool("elsewhere", "ping", serde_json::json!({})).await {
            Err(SysError::NoServer(_)) => Ok(()),
            other => Err(format!("{other:?}")),
        }
    });
    let denied = rt.spawn(spec("plain"), None, |ctx| async move {
        match ctx.tool("fake", "ping", serde_json::json!({})).await {
            Err(SysError::NoCapability(Capability::McpTool)) => Ok(()),
            other => Err(format!("{other:?}")),
        }
    });
    assert_eq!(rt.wait(allowed).await, Some(Exit::Normal));
    assert_eq!(rt.wait(denied).await, Some(Exit::Normal));
    rt.detach();
    let mut tools = 0;
    while let Some(e) = events.recv().await {
        if let Event::Tool { result: Some(r), .. } = &e {
            tools += usize::from(r["content"][0]["text"] == "pong");
        }
    }
    assert_eq!(tools, 1);
}

#[tokio::test(start_paused = true)]
async fn at_the_fast_pace_a_live_model_is_refused_and_a_simulated_one_answers() {
    let slow = Arc::new(Slow::default());
    let rt = runtime(slow.clone(), Quotas::default())
        .with_clock(Arc::new(norsty_runtime::clock::RunClock::fast(1_000)));
    let pid = rt.spawn(spec("on history"), None, |ctx| async move {
        match ctx.llm(&SAY, &"x".to_owned()).await {
            Err(SysError::LiveInFastTime) => Ok(()),
            other => Err(format!("{other:?}")),
        }
    });
    assert_eq!(rt.wait(pid).await, Some(Exit::Normal));
    assert_eq!(slow.calls.load(Ordering::SeqCst), 0, "no network trip in virtual time");

    let rt = runtime(Arc::new(Scripted::new([r#"{"said": "X7"}"#])), Quotas::default())
        .with_clock(Arc::new(norsty_runtime::clock::RunClock::fast(1_000)));
    let pid = rt.spawn(spec("scripted"), None, |ctx| async move {
        ctx.llm(&SAY, &"X7".to_owned()).await.map(|_| ()).map_err(|e| e.to_string())
    });
    assert_eq!(rt.wait(pid).await, Some(Exit::Normal));
}

#[tokio::test(start_paused = true)]
async fn a_process_sleeps_until_a_moment_of_the_runtimes_clock() {
    let rt = runtime(Arc::new(Scripted::new(Vec::<String>::new())), Quotas::default())
        .with_clock(Arc::new(norsty_runtime::clock::RunClock::fast(1_000)));
    let woke = Arc::new(parking_lot::Mutex::new(None));
    let seen = woke.clone();
    let pid = rt.spawn(spec("sleeper"), None, move |ctx| async move {
        ctx.sleep_until(86_401_000).await.map_err(|e| e.to_string())?;
        *seen.lock() = Some(ctx.runtime().now());
        Ok(())
    });
    assert_eq!(rt.wait(pid).await, Some(Exit::Normal));
    assert_eq!(*woke.lock(), Some(86_401_000));
}

#[tokio::test]
async fn an_mcp_tool_is_refused_on_history() {
    let rt = runtime(Arc::new(Scripted::new(Vec::<String>::new())), Quotas::default())
        .with_clock(Arc::new(norsty_runtime::clock::RunClock::speed(1_000, 10.0)))
        .with_mcp_server("norsty", vec!["norsty".into(), "mcp".into()]);
    let pid = rt.spawn(spec("researcher").with(Capability::McpTool), None, |ctx| async move {
        match ctx.tool("norsty", "pnf_reading", serde_json::json!({})).await {
            Err(SysError::ToolOnHistory) => Ok(()),
            other => Err(format!("{other:?}")),
        }
    });
    assert_eq!(rt.wait(pid).await, Some(Exit::Normal));
}

#[tokio::test]
async fn a_spent_quota_hands_the_call_to_the_fallback_model() {
    let quotas = Quotas::default();
    quotas.set("test", Limits { usd_per_day: Some(0.001), ..Limits::default() });
    let primary = Arc::new(Scripted::new([r#"{"said": "claude"}"#]));
    let local = Arc::new(Scripted::new([r#"{"said": "local"}"#]));
    let fallback =
        Runner::new(Cache::memory(), Mode::Auto).with_model(ModelClass::Fast, local.clone());
    let rt = runtime(primary.clone(), quotas).with_fallback(Arc::new(fallback));
    let pid = rt.spawn(spec("writer"), None, |ctx| async move {
        let c = ctx.llm(&SAY, &"x".to_owned()).await.map_err(|e| e.to_string())?;
        if c.output.said == "local" { Ok(()) } else { Err(c.output.said) }
    });
    assert_eq!(rt.wait(pid).await, Some(Exit::Normal));
    assert!(primary.asked().is_empty(), "the spent quota kept the primary model out");
    assert_eq!(local.asked().len(), 1);
}

/// A world with two headlines: one known an hour ago, one a day from now.
#[derive(Debug, Default)]
struct News {
    asked: std::sync::Mutex<Vec<(i64, i64)>>,
}

impl norsty_runtime::world::World for News {
    fn bars(
        &self,
        symbol: &str,
        _tf: &str,
        _as_of_ms: i64,
    ) -> Result<norsty_core::bars::Bars, String> {
        Err(format!("no bars of {symbol}"))
    }

    fn headlines(
        &self,
        _symbol: &str,
        since_ms: i64,
        as_of_ms: i64,
    ) -> Result<Vec<String>, String> {
        self.asked.lock().map_err(|e| e.to_string())?.push((since_ms, as_of_ms));
        let hour = 3_600_000;
        let known = [(as_of_ms - hour, "known"), (as_of_ms + 24 * hour, "later")];
        Ok(known
            .iter()
            .filter(|(at, _)| (since_ms..=as_of_ms).contains(at))
            .map(|(_, text)| (*text).to_owned())
            .collect())
    }
}

#[tokio::test]
async fn headlines_are_read_as_of_the_runtime_now_and_need_search() {
    let world = Arc::new(News::default());
    let runner = Runner::new(Cache::memory(), Mode::Auto);
    let rt = Runtime::new(Arc::new(runner), world.clone(), Quotas::default());
    let bare = rt.spawn(spec("bare"), None, |ctx| async move {
        match ctx.headlines("AAPL", 14).await {
            Err(SysError::NoCapability(Capability::Search)) => Ok(()),
            other => Err(format!("{other:?}")),
        }
    });
    assert_eq!(rt.wait(bare).await, Some(Exit::Normal));
    let reader = rt.spawn(spec("reader").with(Capability::Search), None, |ctx| async move {
        let got = ctx.headlines("AAPL", 14).await.map_err(|e| e.to_string())?;
        if got == ["known"] { Ok(()) } else { Err(format!("{got:?}")) }
    });
    assert_eq!(rt.wait(reader).await, Some(Exit::Normal));
    let asked = world.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    let (since, as_of) = asked[0];
    assert_eq!(as_of - since, 14 * 86_400_000);
}
