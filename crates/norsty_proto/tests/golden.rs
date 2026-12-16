//! Today's answers (taken from the demo store, arrays cut to three items, the company
//! profile and the news made up) parse into the proto types and come back unchanged: the
//! types describe the wire exactly, so moving a producer onto them changes no shape (A1).

use norsty_proto::{agents, data, feed, gates, programs, research};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn golden(name: &str) -> String {
    let path = format!("{}/tests/golden/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Parses `text` as `T` and checks that writing it back gives the same JSON.
fn round_trip<T: Serialize + DeserializeOwned>(what: &str, text: &str) {
    let original: Value = serde_json::from_str(text).unwrap();
    let typed: T = serde_json::from_value(original.clone())
        .unwrap_or_else(|e| panic!("{what} does not parse: {e}"));
    let back = serde_json::to_value(&typed).unwrap();
    assert_eq!(back, original, "{what} changed on the way through its type");
}

macro_rules! answers {
    ($($test:ident: $file:literal => $type:ty;)*) => {$(
        #[test]
        fn $test() {
            round_trip::<$type>($file, &golden($file));
        }
    )*};
}

answers! {
    status: "status.json" => data::Status;
    assets: "assets.json" => data::Assets;
    news: "news.json" => data::News;
    news_in_the_demo: "news-demo.json" => data::News;
    bars: "bars.json" => data::Bars;
    company: "company.json" => data::Company;
    list: "list.json" => data::Listing;
    list_of_a_symbol: "list-symbol.json" => data::Listing;
    ladder: "ladder.json" => data::Ladder;
    agents_roster: "agents.json" => agents::Roster;
    agents_log: "log.json" => agents::Log;
    decisions: "decisions.json" => agents::Log;
    evals: "evals.json" => agents::Evals;
    memory: "memory.json" => agents::Memory;
    programs_list: "programs.json" => programs::Programs;
    program_show: "program.json" => programs::ProgramView;
    theses: "theses.json" => programs::Theses;
    autonomy: "autonomy.json" => programs::Autonomy;
    scenarios: "scenarios.json" => gates::Scenarios;
    simulation: "simulation.json" => gates::Simulation;
    shadow: "shadow.json" => gates::Shadow;
    atlas: "atlas.json" => research::Atlas;
    ledger: "ledger.json" => research::Ledger;
    search: "search.json" => research::Search;
}

#[test]
fn every_feed_event() {
    let text = golden("feed.jsonl");
    let mut kinds = Vec::new();
    for line in text.lines() {
        round_trip::<feed::Event>(line, line);
        let value: Value = serde_json::from_str(line).unwrap();
        kinds.push(value["k"].as_str().unwrap().to_owned());
    }
    kinds.sort();
    let all = [
        "account",
        "b",
        "error",
        "movers",
        "orders",
        "positions",
        "realtime",
        "session",
        "snap",
        "stream",
        "t",
    ];
    assert_eq!(kinds, all);
}

#[test]
fn feed_commands() {
    for line in
        [r#"{"realtime":["AAPL","MSFT"]}"#, r#"{"snapshots":["AAPL"]}"#, r#"{"movers":true}"#]
    {
        round_trip::<feed::Command>(line, line);
    }
}

#[test]
fn optional_fields_stay_apart_from_null() {
    // A refresh that failed and one that ran are told apart by their fields.
    let failed: data::Refresh = serde_json::from_str(r#"{"error":"no keys"}"#).unwrap();
    assert_eq!(failed, data::Refresh::Failed { error: "no keys".into() });
    let ran: data::Refresh =
        serde_json::from_str(r#"{"minutes":10,"daily":1,"from":"2026-12-01","at":5}"#).unwrap();
    assert!(matches!(ran, data::Refresh::Done { minutes: 10, .. }));
}

#[test]
fn schemas_come_from_the_types() {
    let schema = schemars::schema_for!(data::Bars);
    let text = serde_json::to_string(&schema).unwrap();
    assert!(text.contains("\"d\"") && text.contains("\"m\""), "{text}");
}
