//! The one table of `norsty serve`'s methods (plan A3): each name with its rights tier, a
//! summary, the schema of its arguments (from their `norsty_proto` type) and the call into
//! `norsty_api`. MCP (A4) lists the same table, filtered by tier.

use norsty_api::Api;
use norsty_api::data::{Kind, Refresh, check_symbol};
use norsty_proto::{Error, ErrorKind, params, tools};
use schemars::JsonSchema;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Who may call a method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Reads charts, the store, the journal and the agents' views.
    Read,
    /// Starts or stops agents, writes programs and downloads: work, no orders.
    Control,
    /// The Terminal only: the kill switch and the keys. Never over MCP.
    Never,
}

/// What a call runs against: the store's services and the server's feed.
#[derive(Debug)]
pub struct Context {
    pub api: Api,
    pub feed: super::feed::Feed,
}

/// One call in flight: its id, for its progress notifications, and whether the client
/// cancelled it (`serve.cancel`).
#[derive(Debug, Clone)]
pub struct Call {
    id: Value,
    out: super::Out,
    cancelled: Arc<AtomicBool>,
}

impl Call {
    #[must_use]
    pub fn new(id: Value, out: super::Out) -> Self {
        Self { id, out, cancelled: Arc::new(AtomicBool::new(false)) }
    }

    /// Asks the call to stop at its next piece; calls without pieces finish as they would.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl norsty_api::data::Progress for Call {
    fn step(&self, done: usize, total: usize, piece: &str) {
        self.out.send(&json!({
            "jsonrpc": "2.0", "method": "serve.progress",
            "params": { "id": self.id, "done": done, "total": total, "piece": piece },
        }));
    }

    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

/// Which clients see a method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Clients {
    /// The Terminal and MCP (within MCP's tier).
    Both,
    /// The Terminal only: streams into its windows, its own folders, the user's controls.
    Terminal,
}

type Handler = Box<dyn Fn(&Context, &Call, Value) -> Result<Value, Error> + Send + Sync>;

/// One method of the table.
pub struct Method {
    pub name: &'static str,
    pub tier: Tier,
    pub summary: &'static str,
    /// The JSON schema of its arguments.
    pub params: Value,
    pub clients: Clients,
    call: Handler,
}

impl std::fmt::Debug for Method {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Method")
            .field("name", &self.name)
            .field("tier", &self.tier)
            .finish_non_exhaustive()
    }
}

impl Method {
    /// Runs the method on its JSON arguments (`null` reads as no arguments).
    pub fn call(&self, context: &Context, call: &Call, arguments: Value) -> Result<Value, Error> {
        (self.call)(context, call, arguments)
    }

    #[must_use]
    const fn terminal_only(mut self) -> Self {
        self.clients = Clients::Terminal;
        self
    }

    /// Its name as an MCP tool (MCP names take no dots): `pnf.reading` is `pnf_reading`.
    #[must_use]
    pub fn tool_name(&self) -> String {
        self.name.replace('.', "_")
    }

    /// Whether MCP lists it when it allows calls up to `most`: never a `never` method nor
    /// one for the Terminal only.
    #[must_use]
    pub fn for_mcp(&self, most: Tier) -> bool {
        let tier_allowed = match (self.tier, most) {
            (Tier::Never, _) | (Tier::Control, Tier::Read | Tier::Never) => false,
            (Tier::Read, _) | (Tier::Control, Tier::Control) => true,
        };
        tier_allowed && self.clients == Clients::Both
    }
}

/// The error a client sees: the typed one an `Api` call raised, else an internal one with
/// the message.
pub fn typed(error: &anyhow::Error) -> Error {
    error
        .chain()
        .find_map(|cause| cause.downcast_ref::<Error>().cloned())
        .unwrap_or_else(|| Error::new(ErrorKind::Internal, format!("{error:#}")))
}

fn method<P, R>(
    name: &'static str,
    tier: Tier,
    summary: &'static str,
    run: impl Fn(&Api, P) -> anyhow::Result<R> + Send + Sync + 'static,
) -> Method
where
    P: DeserializeOwned + JsonSchema,
    R: Serialize,
{
    with_context(name, tier, summary, move |context: &Context, _: &Call, arguments: P| {
        run(&context.api, arguments).map_err(|e| typed(&e))
    })
}

/// A method that needs more of the server than the store: the feed.
pub(super) fn with_context<P, R>(
    name: &'static str,
    tier: Tier,
    summary: &'static str,
    run: impl Fn(&Context, &Call, P) -> Result<R, Error> + Send + Sync + 'static,
) -> Method
where
    P: DeserializeOwned + JsonSchema,
    R: Serialize,
{
    let params = serde_json::to_value(schemars::schema_for!(P)).unwrap_or_else(|_| json!({}));
    Method {
        name,
        tier,
        summary,
        params,
        clients: match tier {
            Tier::Never => Clients::Terminal,
            Tier::Read | Tier::Control => Clients::Both,
        },
        call: Box::new(move |context, call, arguments| {
            let arguments = if arguments.is_null() { json!({}) } else { arguments };
            let arguments: P = serde_json::from_value(arguments)
                .map_err(|e| Error::new(ErrorKind::BadArgument, format!("{name}: {e}")))?;
            let answer = run(context, call, arguments)?;
            serde_json::to_value(answer).map_err(|e| Error::new(ErrorKind::Internal, e.to_string()))
        }),
    }
}

const fn refresh(now: bool) -> Refresh {
    if now { Refresh::Now } else { Refresh::IfStale }
}

fn strategy(name: Option<&String>) -> &str {
    name.map_or("pnf_trend", String::as_str)
}

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// Every method, in the order `serve.methods` lists them.
#[must_use]
#[expect(clippy::too_many_lines, reason = "one table, one entry per method")]
pub fn table() -> Vec<Method> {
    use Tier::{Control, Never, Read};
    vec![
        // The store.
        method(
            "data.status",
            Read,
            "Whether the Alpaca keys are set and the paper account answers.",
            |api, _: params::Nothing| Ok(api.status()),
        ),
        method(
            "data.assets",
            Read,
            "The assets whose symbol or name matches.",
            |api, p: params::Assets| api.assets(&p.query, p.limit.unwrap_or(30)),
        ),
        method(
            "data.bars",
            Read,
            "A symbol's stored daily and minute bars, brought up to now when stale.",
            |api, p: params::Stored| {
                api.bars(&check_symbol(&p.symbol)?, p.limit, refresh(p.refresh))
            },
        ),
        method(
            "data.news",
            Read,
            "A symbol's news, downloaded when missing or stale.",
            |api, p: params::Stored| {
                api.news(&check_symbol(&p.symbol)?, p.limit, refresh(p.refresh))
            },
        ),
        method(
            "data.company",
            Read,
            "A symbol's profile and SEC filings, downloaded when missing or stale.",
            |api, p: params::Company| api.company(&check_symbol(&p.symbol)?, refresh(p.refresh)),
        ),
        method(
            "data.list",
            Read,
            "Every stored set by kind, symbol and timeframe, or one symbol's months.",
            |api, p: params::Listing| {
                let only = p.symbol.as_deref().map(check_symbol).transpose()?;
                api.list(only.as_deref())
            },
        ),
        with_context(
            "data.get",
            Control,
            "One download into the store: bars of a timeframe, news or the company, over a span of months; serve.progress after each month (a year of daily bars), serve.cancel stops it before the next.",
            |context, call: &Call, p: params::Span| {
                let get = || -> anyhow::Result<Value> {
                    let api = &context.api;
                    let symbol = check_symbol(&p.symbol)?;
                    let timeframe = p.timeframe.as_deref().unwrap_or("1m");
                    let (from, to) = (p.from.as_deref(), p.to.as_deref());
                    Ok(match p.kind {
                        params::DataKind::Bars => json!(api.download_with(
                            Kind::Bars,
                            &symbol,
                            timeframe,
                            from,
                            to,
                            call
                        )?),
                        params::DataKind::News => json!(api.download_with(
                            Kind::News,
                            &symbol,
                            timeframe,
                            from,
                            to,
                            call
                        )?),
                        params::DataKind::Company => json!(api.company(&symbol, Refresh::Now)?),
                    })
                };
                get().map_err(|e| typed(&e))
            },
        ),
        method(
            "data.remove",
            Control,
            "Removes a stored set, or some months of it.",
            |api, p: params::Span| {
                api.remove(
                    p.kind.name(),
                    &check_symbol(&p.symbol)?,
                    p.timeframe.as_deref().unwrap_or("1m"),
                    p.from.as_deref(),
                    p.to.as_deref(),
                )
            },
        ),
        method(
            "data.demo_ensure",
            Control,
            "The synthetic demo market in a folder, built when missing or old.",
            |api, p: params::Folder| api.demo_ensure(std::path::Path::new(&p.dir)),
        )
        .terminal_only(),
        // P&F.
        method(
            "pnf.ladder",
            Read,
            "The box ladder of a symbol's daily closes.",
            |api, p: params::Ladder| api.ladder(&check_symbol(&p.symbol)?, p.from.as_deref()),
        ),
        method(
            "pnf.reading",
            Read,
            "A P&F chart read in the order of du Plessis' chapter 11: trend line, last signal, counts, entries and stops, the current column.",
            |api, p: tools::ReadingArgs| api.pnf_reading(&p),
        ),
        method(
            "pnf.scan",
            Read,
            "The chapter-12 scan over symbols: signals, stance and counts.",
            |api, p: tools::ScanArgs| api.pnf_scan(&p),
        ),
        method(
            "pnf.sequence",
            Read,
            "A symbol's chart as a token string.",
            |api, p: tools::SequenceArgs| api.pf_sequence(&p),
        ),
        // The agents.
        method(
            "agents.roster",
            Read,
            "The agents: what each is, did and remembers.",
            |api, _: params::Nothing| api.roster(),
        ),
        method(
            "agents.log",
            Read,
            "The agents' log, newest first, for one symbol or all.",
            |api, p: params::Log| api.log(p.symbol.as_deref(), p.limit.unwrap_or(200)),
        ),
        method(
            "agents.evals",
            Read,
            "The evals of the LLM functions.",
            |api, _: params::Nothing| api.evals(),
        ),
        method("agents.memory", Read, "The agents' facts known now.", |api, _: params::Nothing| {
            api.memory()
        }),
        method(
            "theses.list",
            Read,
            "The researchers' theses, verdicts and lessons.",
            |api, _: params::Nothing| api.theses(),
        ),
        // Programs and gates.
        method(
            "programs.list",
            Read,
            "The agents' programs and where each stands in the gates.",
            |api, _: params::Nothing| api.programs(),
        ),
        method(
            "programs.show",
            Read,
            "A program: its versions, the diff, its gates and decisions on a symbol.",
            |api, p: params::Program| api.program(&p.target, p.symbol.as_deref()),
        ),
        method(
            "programs.store_list",
            Read,
            "The program store's names and versions, as the writing agent sees them.",
            |api, _: params::Nothing| api.program_list(),
        ),
        method(
            "programs.store_show",
            Read,
            "One stored program's text and gates.",
            |api, p: tools::ProgramArgs| api.program_show(&p),
        ),
        method(
            "programs.submit",
            Control,
            "Keeps a new version of a program after the checker.",
            |api, p: tools::SubmitArgs| api.program_submit(&p),
        ),
        method(
            "programs.gate",
            Control,
            "Runs a stored program through its next gate.",
            |api, p: tools::ProgramArgs| api.program_gate(&p),
        ),
        method(
            "autonomy.status",
            Read,
            "The autonomous paper mode: the switch, its programs and their tickers.",
            |api, _: params::Nothing| api.autonomy(),
        ),
        method(
            "gates.scenarios",
            Read,
            "A strategy through the scenarios.",
            |api, p: params::Strategy| api.scenarios(strategy(p.strategy.as_ref())),
        ),
        method(
            "gates.simulation",
            Read,
            "A strategy's simulation on a symbol: trades and equity.",
            |api, p: params::StrategyOn| {
                api.simulation(
                    strategy(p.strategy.as_ref()),
                    &check_symbol(&p.symbol)?,
                    p.from.as_deref(),
                )
            },
        ),
        method(
            "gates.shadow",
            Read,
            "A strategy's shadow decisions on a symbol.",
            |api, p: params::StrategyOn| {
                api.shadow(strategy(p.strategy.as_ref()), &check_symbol(&p.symbol)?)
            },
        ),
        // The language.
        method(
            "dsl.validate",
            Read,
            "Checks a Norsty Lisp text: parse, types, risk.",
            |api, p: tools::SourceArgs| Ok(api.validate_dsl(&p)),
        ),
        method(
            "dsl.compile",
            Read,
            "Compiles a Norsty Lisp text and explains it.",
            |api, p: tools::SourceArgs| api.compile_dsl(&p),
        ),
        method(
            "dsl.simulate",
            Read,
            "Runs a Norsty Lisp text over a symbol's history; no orders.",
            |api, p: tools::SimulateArgs| api.simulate_dsl(&p),
        ),
        // Search and research.
        method(
            "search.shapes",
            Read,
            "The stretches most like a symbol's newest one, with their bars and what followed each as known then.",
            |api, p: params::Shapes| api.search(&check_symbol(&p.symbol)?, p.k.unwrap_or(12)),
        ),
        method(
            "search.analogues",
            Read,
            "Stretches of other symbols like a symbol's newest finished one by a moment, with what followed each only when known by then.",
            |api, p: params::Analogues| {
                api.analogues(
                    &check_symbol(&p.symbol)?,
                    p.as_of_ms.unwrap_or_else(now_ms),
                    p.k.unwrap_or(5),
                )
            },
        ),
        method(
            "programs.funnel",
            Read,
            "How far the programs got through the gates, and the tries each family of variants spent.",
            |api, _: params::Nothing| api.gate_funnel(),
        ),
        method(
            "research.breadth",
            Read,
            "Market breadth over the store's universe (Bullish Percent, Bullish Trend Percent, X-Column Percent), survivorship-biased: today's universe.",
            |api, p: norsty_proto::research::BreadthArgs| api.breadth(&p),
        ),
        method(
            "research.family_curve",
            Read,
            "A family's best Sharpe against what luck gives the best of as many tries, as its tries add up: why every variant counts.",
            |api, p: norsty_proto::research::FamilyCurveArgs| api.family_curve(&p),
        ),
        method(
            "programs.similar",
            Read,
            "The stored programs nearest in meaning to a text, one per rule set, each in English with its identity: what was tried already.",
            |api, p: norsty_proto::research::SimilarProgramsArgs| api.similar_programs(&p),
        ),
        method(
            "search.shape_map",
            Read,
            "The shapes known at a moment on their two principal axes, each with what followed it when known by then: the data of the shape map.",
            |api, p: norsty_proto::research::ShapeMapArgs| api.shape_map(&p),
        ),
        method(
            "search.events",
            Read,
            "An event study over every basic P&F signal of the store's universe: filter by pattern, side, stance against the 45° line, reward:risk and minor signals, as of a moment; how many, by symbol, and their outcome twenty bars on where known by then.",
            |api, p: norsty_proto::research::EventStudy| api.event_study(&p),
        ),
        method(
            "research.atlas",
            Read,
            "The atlas of P&F events and their outcomes.",
            |api, _: params::Nothing| api.atlas(),
        ),
        method(
            "research.ledger",
            Read,
            "The trial ledger: families, trials and the deflated Sharpe.",
            |api, _: params::Nothing| api.ledger(),
        ),
        // The runtime.
        method("runtime.ps", Read, "The running host's process table, null when no host runs.", |api, _: params::Nothing| {
            api.processes()
        }),
        method(
            "runtime.spawn",
            Control,
            "Starts a host of agents in the background (one host at a time); no order capability.",
            |api, p: tools::SpawnArgs| api.spawn(&std::env::current_exe()?, &p),
        ),
        method(
            "runtime.kill",
            Control,
            "Sends a signal to a process of the running host.",
            |api, p: tools::KillArgs| api.kill(&p),
        ),
        method(
            "runtime.trace",
            Read,
            "A strategy's decisions on a symbol, step by step.",
            |api, p: tools::TraceArgs| api.run_trace(&p),
        ),
        method(
            "runtime.explain",
            Read,
            "Why a strategy decided what it did at a bar.",
            |api, p: tools::ExplainArgs| api.explain_decision(&p),
        ),
        method(
            "journal.list",
            Read,
            "The runs in the runtime's journal.",
            |api, _: params::Nothing| api.journal_runs(),
        ),
        method(
            "journal.show",
            Read,
            "A run's events in order.",
            |api, p: tools::JournalShowArgs| api.journal_events(&p),
        ),
        method(
            "memory.facts",
            Read,
            "The agents' facts known and true at a moment.",
            |api, p: tools::MemoryFactsArgs| api.memory_facts(&p),
        ),
        method(
            "memory.recall",
            Read,
            "The agents' facts nearest in meaning to a text, as of now.",
            |api, p: tools::MemoryRecallArgs| api.memory_recall(&p),
        ),
        // The feed: answers come as notifications (market.*, paper.*, log.error).
        with_context(
            "market.realtime",
            Read,
            "The symbols on the market data stream (at most 30): their trades and minute bars come as market.trade and market.bar.",
            |context, _: &Call, p: params::Symbols| {
                context.feed.command(json!({ "realtime": p.symbols })).map(|()| json!({}))
            },
        )
        .terminal_only(),
        with_context(
            "market.snapshots",
            Read,
            "One snapshot of each symbol, as market.snapshot.",
            |context, _: &Call, p: params::Symbols| {
                context.feed.command(json!({ "snapshots": p.symbols })).map(|()| json!({}))
            },
        )
        .terminal_only(),
        with_context(
            "market.movers",
            Read,
            "The day's movers, as market.movers.",
            |context, _: &Call, _: params::Nothing| {
                context.feed.command(json!({ "movers": true })).map(|()| json!({}))
            },
        )
        .terminal_only(),
        // The user's controls.
        method(
            "orders.halt",
            Never,
            "The kill switch: halts accounts with a reason.",
            |api, p: params::Halt| {
                let which = match p.accounts {
                    params::Accounts::TheOnly => norsty_api::control::Accounts::TheOnly,
                    params::Accounts::Named(name) => norsty_api::control::Accounts::Named(name),
                    params::Accounts::All => norsty_api::control::Accounts::All,
                };
                api.halt(&which, &p.reason)
            },
        ),
        method(
            "orders.resume",
            Never,
            "Resumes halted accounts by the phrase the user typed.",
            |api, p: params::Resume| match p.account {
                Some(name) => Ok(json!(api.resume(&name, &p.typed)?)),
                None => Ok(json!(api.resume_all(&p.typed)?)),
            },
        ),
        method(
            "keys.list",
            Never,
            "Where each key comes from (no values).",
            |api, _: params::Nothing| Ok(api.keys()),
        ),
        method("keys.set", Never, "Stores a key in the macOS Keychain.", |api, p: params::Key| {
            api.set_key(&p.name, &p.value)
        }),
    ]
}

/// What `serve.methods` answers: each method's name, tier, summary and argument schema.
#[must_use]
pub fn listing(methods: &[Method]) -> Value {
    json!(
        methods
            .iter()
            .map(|m| json!({ "name": m.name, "tier": m.tier, "clients": m.clients, "summary": m.summary, "params": m.params }))
            .collect::<Vec<_>>()
    )
}
