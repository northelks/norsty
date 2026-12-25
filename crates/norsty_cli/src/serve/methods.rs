//! The one table of `norsty serve`'s methods: each with its rights tier, a summary and the
//! call into `api`; its name, question and answer come from `norsty_proto::methods`.
//! MCP lists the same table, filtered by tier.

use crate::api::Api;
use crate::api::{
    data::{Refresh, check_symbol},
    download::Progress,
};
use norsty_proto::methods::{self as wire, Method as Wire};
use norsty_proto::{Error, ErrorKind, params};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::feed::Command;

/// Who may call a method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Reads the store, the journal and the agents' views.
    Read,
    /// Starts or stops agents, tests strategies and downloads: work, no orders.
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

impl Progress for Call {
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

type Brief = Box<dyn Fn(Value) -> Result<Value, Error> + Send + Sync>;

/// One method of the table.
pub struct Method {
    pub name: &'static str,
    pub tier: Tier,
    pub summary: &'static str,
    /// The JSON schema of its arguments.
    pub params: Value,
    pub clients: Clients,
    call: Handler,
    /// The answer as MCP gives it, when the whole one is too large for a model.
    brief: Option<Brief>,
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

    /// [`Method::call`] with the answer in the size a model can read.
    pub fn call_brief(
        &self,
        context: &Context,
        call: &Call,
        arguments: Value,
    ) -> Result<Value, Error> {
        let answer = self.call(context, call, arguments)?;
        match &self.brief {
            Some(brief) => brief(answer),
            None => Ok(answer),
        }
    }

    /// MCP gives `shorten` of the answer in place of the whole.
    #[must_use]
    fn in_brief<Whole: DeserializeOwned, Short: Serialize>(
        mut self,
        shorten: impl Fn(Whole) -> Short + Send + Sync + 'static,
    ) -> Self {
        self.brief = Some(Box::new(move |answer| {
            serde_json::from_value(answer)
                .and_then(|whole| serde_json::to_value(shorten(whole)))
                .map_err(|e| Error::new(ErrorKind::Internal, e.to_string()))
        }));
        self
    }

    #[must_use]
    const fn terminal_only(mut self) -> Self {
        self.clients = Clients::Terminal;
        self
    }

    /// Its name as an MCP tool (MCP names take no dots): `data.bars` is `data_bars`.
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

/// `M` answered by the services over the store.
fn method<M: Wire>(
    tier: Tier,
    summary: &'static str,
    run: impl Fn(&Api, M::Params) -> anyhow::Result<M::Answer> + Send + Sync + 'static,
) -> Method {
    with_context::<M>(tier, summary, move |context, _, arguments| run(&context.api, arguments))
}

/// `M` where it needs more of the server than the store: the feed, or the call itself.
fn with_context<M: Wire>(
    tier: Tier,
    summary: &'static str,
    run: impl Fn(&Context, &Call, M::Params) -> anyhow::Result<M::Answer> + Send + Sync + 'static,
) -> Method {
    let params =
        serde_json::to_value(schemars::schema_for!(M::Params)).unwrap_or_else(|_| json!({}));
    Method {
        name: M::NAME,
        tier,
        summary,
        params,
        clients: match tier {
            Tier::Never => Clients::Terminal,
            Tier::Read | Tier::Control => Clients::Both,
        },
        call: Box::new(move |context, call, arguments| {
            let arguments = if arguments.is_null() { json!({}) } else { arguments };
            let arguments: M::Params = serde_json::from_value(arguments)
                .map_err(|e| Error::new(ErrorKind::BadArgument, format!("{}: {e}", M::NAME)))?;
            let answer = run(context, call, arguments).map_err(|e| typed(&e))?;
            serde_json::to_value(answer).map_err(|e| Error::new(ErrorKind::Internal, e.to_string()))
        }),
        brief: None,
    }
}

/// A command to the feed; its answers come as notifications.
fn feed<M: Wire<Answer = params::Nothing>>(
    summary: &'static str,
    command: impl Fn(M::Params) -> Command + Send + Sync + 'static,
) -> Method {
    with_context::<M>(Tier::Read, summary, move |context, _, arguments| {
        context.feed.command(command(arguments))?;
        Ok(params::Nothing {})
    })
    .terminal_only()
}

const fn refresh(now: bool) -> Refresh {
    if now { Refresh::Now } else { Refresh::IfStale }
}

/// Every method, in the order `serve.methods` lists them.
#[must_use]
#[expect(clippy::too_many_lines, reason = "one table, one entry per method")]
pub fn table() -> Vec<Method> {
    use Tier::{Control, Never, Read};
    vec![
        // The store.
        method::<wire::DataStatus>(
            Read,
            "Whether the Alpaca keys are set and the paper account answers.",
            |api, _| Ok(api.status()),
        ),
        method::<wire::DataAssets>(Read, "The assets whose symbol or name matches.", |api, p| {
            api.assets(&p.query, p.limit.unwrap_or(30))
        }),
        method::<wire::DataBars>(
            Read,
            "A symbol's stored daily and minute bars, brought up to now when stale.",
            |api, p| Ok(api.bars(&check_symbol(&p.symbol)?, p.limit, refresh(p.refresh))),
        ),
        method::<wire::DataNews>(
            Read,
            "A symbol's news, downloaded when missing or stale.",
            |api, p| api.news(&check_symbol(&p.symbol)?, p.limit, refresh(p.refresh)),
        ),
        method::<wire::DataCompany>(
            Read,
            "A symbol's profile and SEC filings, downloaded when missing or stale.",
            |api, p| api.company(&check_symbol(&p.symbol)?, refresh(p.refresh)),
        ),
        method::<wire::DataList>(
            Read,
            "Every stored set by kind, symbol and timeframe, or one symbol's months.",
            |api, p| {
                let only = p.symbol.as_deref().map(check_symbol).transpose()?;
                api.list(only.as_deref())
            },
        ),
        with_context::<wire::DataGet>(
            Control,
            "One download into the store: bars of a timeframe, news or the company, over a span of months; serve.progress after each month (a year of daily bars), serve.cancel stops it before the next.",
            |context, call, p| context.api.download(&p, call),
        ),
        method::<wire::DataRemove>(
            Control,
            "Removes a stored set, or some months of it.",
            |api, p| api.remove(&p),
        ),
        method::<wire::DataDemoEnsure>(
            Control,
            "The synthetic demo market in a folder, built when missing or old.",
            |_, p| crate::api::data::demo_ensure(std::path::Path::new(&p.dir)),
        )
        .terminal_only(),
        // The strategies in Rust.
        method::<wire::StrategiesList>(
            Read,
            "The strategies there are and what each does.",
            |_, _| Ok(crate::api::backtests::strategies()),
        ),
        method::<wire::StrategiesTest>(
            Control,
            "Runs a strategy on the history up to the held-out period, beside its group in equal parts: the figures of both, their returns by year and month, the tries so far, the newest decision. Each run is a try in the ledger; strategies_decision gives any decision by its day.",
            |api, p| api.strategy_test(&p),
        )
        .in_brief(crate::api::brief::summary),
        method::<wire::StrategiesDecision>(
            Control,
            "One decision of a test by its day: every stock looked at with its reason, and the fills up to the next decision. Takes the test's own arguments and runs it again; the same test is not a new try.",
            |api, p| api.strategy_decision(&p),
        ),
        method::<wire::StrategiesCode>(
            Read,
            "A strategy's Rust, its own file and its function agents', with notes on what each part does.",
            |_, p| crate::api::code::code(&p.name),
        ),
        method::<wire::StrategiesNew>(
            Never,
            "Makes a file for a strategy of the user's own, from a pattern or a built-in one.",
            |_, p| crate::api::own::new(&p),
        ),
        method::<wire::StrategiesWrite>(
            Never,
            "Writes a setting's new usual value, or a constant's, into the strategy's source.",
            |_, p| crate::api::code::write(&p).map(|()| params::Nothing {}),
        ),
        // The agents.
        method::<wire::AgentsRoster>(
            Read,
            "The agents: what each is, did, spent today and its live processes.",
            |api, _| api.roster(),
        ),
        method::<wire::AgentsResults>(
            Read,
            "What the agents found, newest first: a strategy's study, the news behind a move.",
            |api, _| api.results(),
        ),
        method::<wire::AgentsFunctions>(
            Read,
            "The function agents: each with its signature, what it does and what its answers cost.",
            |api, _| api.functions(),
        ),
        method::<wire::AgentsDetail>(
            Read,
            "Everything about one agent or function agent: steps, limits, strategies, prompt, types, its last calls and runs.",
            |api, p| api.agent_detail(&p.name),
        ),
        method::<wire::AgentsSet>(
            Never,
            "Keeps the user's settings of an agent: the instructions and the limits.",
            |api, p| api.set_agent(&p).map(|()| params::Nothing {}),
        ),
        method::<wire::PaperStatus>(
            Read,
            "Paper trading: the user's switch, the strategy's last plan and what became of its orders.",
            |api, _| api.paper_status(),
        ),
        // The ledger.
        method::<wire::ResearchLedger>(
            Read,
            "The trial ledger: families, trials and the deflated Sharpe.",
            |api, _| api.ledger(),
        ),
        // The runtime.
        method::<wire::RuntimePs>(
            Read,
            "The running host's process table, null when no host runs.",
            |api, _| api.processes(),
        ),
        method::<wire::RuntimeSpawn>(
            Control,
            "Starts a host of agents in the background (one host at a time); no order capability.",
            |api, p| api.spawn(&std::env::current_exe()?, &p),
        ),
        method::<wire::RuntimeKill>(
            Control,
            "Sends a signal to a process of the running host.",
            |api, p| api.kill(&p),
        ),
        method::<wire::JournalList>(Read, "The runs in the runtime's journal.", |api, _| {
            api.journal_runs()
        }),
        method::<wire::JournalShow>(Read, "A run's events in order.", |api, p| {
            api.journal_events(&p)
        }),
        // The feed: answers come as notifications (market.*, paper.*, log.error).
        feed::<wire::MarketRealtime>(
            "The symbols on the market data stream (at most 30): their trades and minute bars come as market.trade and market.bar.",
            |p| Command::Realtime(p.symbols),
        ),
        feed::<wire::MarketSnapshots>("One snapshot of each symbol, as market.snapshot.", |p| {
            Command::Snapshots(p.symbols)
        }),
        feed::<wire::MarketMovers>("The day's movers, as market.movers.", |_| Command::Movers),
        // The user's controls.
        method::<wire::OrdersHalt>(
            Never,
            "The kill switch: halts accounts with a reason.",
            |api, p| {
                let which = match p.accounts {
                    params::Accounts::TheOnly => crate::api::control::Accounts::TheOnly,
                    params::Accounts::Named(name) => crate::api::control::Accounts::Named(name),
                    params::Accounts::All => crate::api::control::Accounts::All,
                };
                api.halt(&which, &p.reason)
            },
        ),
        method::<wire::OrdersResume>(
            Never,
            "Resumes halted accounts by the phrase the user typed.",
            |api, p| match p.account {
                Some(name) => api.resume(&name, &p.typed),
                None => api.resume_all(&p.typed),
            },
        ),
        method::<wire::KeysSet>(Never, "Keeps a key in ~/.norsty/keys.env.", |_, p| {
            crate::api::keys::set(&p.name, &p.value)?;
            Ok(params::Nothing {})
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
