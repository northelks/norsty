//! `norsty serve` on the demo store: the table lists its methods with tiers, calls answer
//! by id with the same shapes as `norsty data`, and errors carry their kind.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn norsty(data: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_norsty"));
    command.env("NORSTY_DATA", data).env("NORSTY_NO_DOTENV", "1");
    command
}

/// Sends `requests` (id = position), closes stdin and gathers the replies by id.
fn serve(data: &std::path::Path, requests: &[Value]) -> BTreeMap<u64, Value> {
    let mut child =
        norsty(data).arg("serve").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        for (id, request) in requests.iter().enumerate() {
            let mut message = request.clone();
            message["jsonrpc"] = json!("2.0");
            message["id"] = json!(id);
            writeln!(stdin, "{message}").unwrap();
        }
        writeln!(stdin, "{}", json!({ "jsonrpc": "2.0", "method": "a.notification" })).unwrap();
        writeln!(stdin, "not json").unwrap();
    }
    let mut replies = BTreeMap::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let reply: Value = serde_json::from_str(&line.unwrap()).unwrap();
        assert_eq!(reply["jsonrpc"], "2.0");
        let id = reply["id"].as_u64().unwrap_or(u64::MAX);
        assert!(replies.insert(id, reply).is_none(), "two replies to one id");
    }
    assert!(child.wait().unwrap().success());
    replies
}

#[test]
fn serve_answers_the_table_on_the_demo() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("demo");
    let built = norsty(&store).args(["data", "demo"]).arg(&store).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let replies = serve(
        &store,
        &[
            json!({ "method": "serve.methods" }),
            json!({ "method": "data.list" }),
            json!({ "method": "programs.list", "params": {} }),
            json!({ "method": "data.bars", "params": { "symbol": "not a symbol!" } }),
            json!({ "method": "orders.send" }),
            json!({ "method": "agents.log", "params": { "limit": "many" } }),
            json!({ "method": "pnf.ladder", "params": { "symbol": "aapl" } }),
        ],
    );
    // Seven replies and the one to the line that was no JSON; none to the notification.
    assert_eq!(replies.len(), 8, "{replies:?}");
    assert_eq!(replies[&u64::MAX]["error"]["code"], -32_700);

    let listed = replies[&0]["result"].as_array().unwrap();
    let tier = |name: &str| {
        listed.iter().find(|m| m["name"] == name).map(|m| m["tier"].clone()).unwrap_or_default()
    };
    assert_eq!(tier("data.bars"), "read");
    assert_eq!(tier("runtime.spawn"), "control");
    assert_eq!(tier("orders.halt"), "never");
    assert!(listed.iter().all(|m| m["params"]["type"] == "object"), "{listed:?}");
    // No method sends an order or switches the autonomous mode.
    assert!(listed.iter().all(|m| {
        let name = m["name"].as_str().unwrap_or_default();
        !name.contains("submit_order")
            && !name.starts_with("orders.send")
            && !name.contains("autonomy.set")
    }));

    // The same shape as the one-shot command.
    let one_shot = norsty(&store).args(["data", "list"]).output().unwrap();
    let one_shot: Value = serde_json::from_slice(&one_shot.stdout).unwrap();
    assert_eq!(replies[&1]["result"], one_shot);
    assert!(replies[&2]["result"]["programs"].is_array(), "{}", replies[&2]);

    assert_eq!(replies[&3]["error"]["code"], -32_602);
    assert_eq!(replies[&3]["error"]["data"]["kind"], "bad_argument");
    assert_eq!(replies[&4]["error"]["code"], -32_601);
    assert_eq!(replies[&5]["error"]["data"]["kind"], "bad_argument");
    assert!(replies[&6]["result"].is_object(), "{}", replies[&6]);
}

#[test]
fn the_feed_comes_as_notifications() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("demo");
    let built = norsty(&store).args(["data", "demo"]).arg(&store).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));

    let mut child =
        norsty(&store).arg("serve").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "market.realtime",
        "params": { "symbols": ["AAPL"] } });
    writeln!(stdin, "{request}").unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    while !(seen.contains("reply")
        && seen.contains("market.stream")
        && seen.contains("market.realtime")
        && seen.contains("market.bar"))
    {
        let Some(Ok(line)) = lines.next() else { panic!("serve ended; saw {seen:?}") };
        let message: Value = serde_json::from_str(&line).unwrap();
        if message["id"] == 1 {
            assert_eq!(message["result"], json!({}), "{message}");
            seen.insert("reply".to_owned());
        } else if let Some(method) = message["method"].as_str() {
            assert!(message.get("id").is_none(), "a notification has no id: {message}");
            assert!(message["params"].get("k").is_none(), "{message}");
            if method == "market.bar" {
                assert_eq!(message["params"]["s"], "AAPL", "{message}");
            }
            seen.insert(method.to_owned());
        }
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
}
