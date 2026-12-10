//! A small MCP client over stdio (plan L8): a process with the `McpTool` capability calls a
//! tool of a server the host allows by name. Each call starts the server, initialises it,
//! calls the tool and stops it: slow but simple, and nothing stays running behind a
//! process. The call and its result go to the journal, so a replay sees the same result.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// A server the host allows: its name and the command that starts it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub name: String,
    pub command: Vec<String>,
}

/// Calls `tool` with `arguments` on a fresh `server`; the tool's result (`content`, and
/// `isError` when the tool failed).
pub fn call(server: &Server, tool: &str, arguments: &Value) -> Result<Value, String> {
    let (program, rest) = server.command.split_first().ok_or("a server without a command")?;
    let mut child = Command::new(program)
        .args(rest)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("starting {}: {e}", server.name))?;
    let result = talk(&mut child, tool, arguments);
    if let Err(e) = child.kill() {
        tracing::debug!(error = %e, server = %server.name, "the server had already exited");
    }
    if let Err(e) = child.wait() {
        tracing::warn!(error = %e, server = %server.name, "the server was not reaped");
    }
    result
}

fn talk(child: &mut std::process::Child, tool: &str, arguments: &Value) -> Result<Value, String> {
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let mut lines = BufReader::new(stdout).lines();
    let mut send = |message: &Value| {
        writeln!(stdin, "{message}").and_then(|()| stdin.flush()).map_err(|e| e.to_string())
    };
    send(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "norsty-runtime", "version": "0" } } }))?;
    reply(&mut lines, 1)?;
    send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
    send(
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": tool, "arguments": arguments } }),
    )?;
    reply(&mut lines, 2)
}

fn reply(
    lines: &mut impl Iterator<Item = std::io::Result<String>>,
    id: u64,
) -> Result<Value, String> {
    for line in lines {
        let line = line.map_err(|e| e.to_string())?;
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        if message["id"] != id {
            continue;
        }
        if !message["error"].is_null() {
            return Err(message["error"]["message"].as_str().unwrap_or("an error").to_owned());
        }
        return Ok(message["result"].clone());
    }
    Err("the server closed before answering".into())
}
