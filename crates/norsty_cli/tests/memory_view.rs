//! The memory views on a store whose agents ran at a replay pace (the demo): their facts
//! are only in the journal, and the views showed none (plan C13).

use std::process::Command;

use norsty_runtime::journal::Journal;
use norsty_runtime::memory::{Change, Fact};
use norsty_runtime::{Event, Pid};
use serde_json::json;

fn norsty(data: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_norsty"));
    command.env("NORSTY_DATA", data).env("NORSTY_NO_DOTENV", "1");
    command
}

fn view(data: &std::path::Path, what: &str) -> serde_json::Value {
    let out = norsty(data).args(["data", what]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn facts_of_a_replayed_run_show_in_the_memory_views() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    std::fs::create_dir_all(data.join("runtime")).unwrap();
    let journal = Journal::open(&data.join("runtime/journal.db")).unwrap();
    let started = 1_785_729_600_000;
    let run =
        journal.begin(&json!({ "what": "write", "pace": { "speed": 10.0 } }), started).unwrap();
    let fact = Fact {
        id: 1,
        scope: "group:write".into(),
        subject: "bear-trap".into(),
        key: "lesson".into(),
        value: json!("a trap below a bear line failed twice"),
        text: "a trap below a bear line failed twice".into(),
        valid_from: started,
        valid_to: None,
        known_from: started + 1000,
        known_to: None,
        source: "1 auditor".into(),
    };
    let event =
        Event::Memory { pid: Pid(1), change: Change::Asserted { fact }, at: started + 1000 };
    journal.record(&run, &event).unwrap();
    journal.end(&run, started + 2000).unwrap();
    drop(journal);

    let memory = view(data, "memory");
    let facts = memory["facts"].as_array().unwrap();
    assert_eq!(facts.len(), 1, "{memory}");
    assert_eq!(facts[0]["subject"], "bear-trap");
    let agents = view(data, "agents");
    assert_eq!(agents["memory"]["group:write"], 1, "{}", agents["memory"]);
}
