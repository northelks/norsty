//! The Search tab on a fresh store: the demo the Terminal unpacks has bars but no index of
//! shapes, and the view must build it rather than find nothing like anything.

use std::process::Command;

fn norsty(data: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_norsty"));
    command.env("NORSTY_DATA", data).env("NORSTY_NO_DOTENV", "1");
    command
}

#[test]
fn search_on_a_fresh_demo_finds_stretches() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("demo");
    let built = norsty(&store).args(["data", "demo"]).arg(&store).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let out = norsty(&store).args(["data", "search", "AAPL"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let view: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let hits = view["hits"].as_array().map_or(0, Vec::len);
    assert!(hits > 0, "no stretch found on a fresh store: {view}");
    // The query and one window per hit.
    assert_eq!(view["windows"].as_array().map_or(0, Vec::len), hits + 1);
}
