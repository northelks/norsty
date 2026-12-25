//! The methods of `norsty serve`: each name with the type of its question and of its answer,
//! so the server and its clients cannot disagree about either. The rights, the summaries and
//! the work are in the server's table.

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{agents, control, data, paper, params, research, strategies, tools};

/// One method.
pub trait Method: 'static {
    const NAME: &'static str;
    type Params: Serialize + DeserializeOwned + schemars::JsonSchema;
    type Answer: Serialize + DeserializeOwned + Send + 'static;
}

macro_rules! methods {
    ($($method:ident = $name:literal: $params:ty => $answer:ty;)*) => {$(
        #[doc = concat!("`", $name, "`.")]
        #[derive(Debug, Clone, Copy)]
        pub struct $method;

        impl Method for $method {
            const NAME: &'static str = $name;
            type Params = $params;
            type Answer = $answer;
        }
    )*};
}

methods! {
    DataStatus = "data.status": params::Nothing => data::Status;
    DataAssets = "data.assets": params::Assets => data::Assets;
    DataBars = "data.bars": params::Stored => data::Bars;
    DataNews = "data.news": params::Stored => data::News;
    DataCompany = "data.company": params::Company => data::Company;
    DataList = "data.list": params::Listing => data::Listing;
    DataGet = "data.get": params::Span => data::Downloaded;
    DataRemove = "data.remove": params::Span => data::Removed;
    DataDemoEnsure = "data.demo_ensure": params::Folder => data::DemoEnsured;
    StrategiesList = "strategies.list": params::Nothing => Vec<strategies::StrategyRow>;
    StrategiesTest = "strategies.test": strategies::TestArgs => strategies::Tested;
    StrategiesDecision = "strategies.decision": strategies::DecisionArgs => strategies::Decision;
    StrategiesCode = "strategies.code": params::Named => strategies::StrategyCode;
    StrategiesNew = "strategies.new": strategies::NewArgs => strategies::Made;
    StrategiesWrite = "strategies.write": strategies::WriteArgs => params::Nothing;
    PaperStatus = "paper.status": params::Nothing => paper::PaperStatus;
    ResearchLedger = "research.ledger": params::Nothing => research::Ledger;
    AgentsRoster = "agents.roster": params::Nothing => agents::Roster;
    AgentsResults = "agents.results": params::Nothing => agents::Results;
    AgentsFunctions = "agents.functions": params::Nothing => Vec<agents::FunctionRow>;
    AgentsDetail = "agents.detail": params::Named => agents::Detail;
    AgentsSet = "agents.set": agents::SetArgs => params::Nothing;
    RuntimePs = "runtime.ps": params::Nothing => Option<agents::HostTable>;
    RuntimeSpawn = "runtime.spawn": tools::SpawnArgs => tools::Spawned;
    RuntimeKill = "runtime.kill": tools::KillArgs => control::Signalled;
    // The journal's lines are the runtime's own.
    JournalList = "journal.list": params::Nothing => Vec<Value>;
    JournalShow = "journal.show": tools::JournalShowArgs => Vec<Value>;
    MarketRealtime = "market.realtime": params::Symbols => params::Nothing;
    MarketSnapshots = "market.snapshots": params::Symbols => params::Nothing;
    MarketMovers = "market.movers": params::Nothing => params::Nothing;
    OrdersHalt = "orders.halt": params::Halt => control::Halted;
    OrdersResume = "orders.resume": params::Resume => control::Resumed;
    KeysSet = "keys.set": params::Key => params::Nothing;
}
