//! `norsty mcp`: `serve`'s methods as MCP tools for Claude, over stdio (plan A4).
//!
//! `tools/list` is the table of `serve` ([`crate::serve::methods::table`]) filtered by
//! rights: `read` methods always, `control` ones (spawning agents, testing strategies,
//! downloads) unless the server was started with `--tier read`, `never` ones (the kill
//! switch, the keys) and the Terminal's own (the feed, the demo folder) never. A tool's name
//! is its method's with `_` for `.` (`data.bars` is `data_bars`), its input schema the
//! method's, generated from its `norsty_proto` type. The LLM functions come as `lfn_<name>`
//! tools at the `control` tier: they spend the subscription.
//!
//! No tool trades or proposes an order: the table holds no such method, agents a tool
//! spawns hold no order capability, and orders come only from the strategy the user put on paper.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use crate::serve::feed::Feed;
use crate::serve::methods::{self, Call, Context, Method, Tier};
use crate::serve::{Out, methods::typed};

/// `norsty mcp`'s arguments.
#[derive(Debug, Clone, clap::Args)]
pub struct Args {
    /// The highest tier a tool may have: `control` (default) or `read`.
    #[arg(long, value_enum, default_value_t = Rights::Control)]
    tier: Rights,
}

/// The rights an MCP client gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Rights {
    Read,
    Control,
}

impl Rights {
    const fn most(self) -> Tier {
        match self {
            Self::Read => Tier::Read,
            Self::Control => Tier::Control,
        }
    }
}

/// The server: the table, what its calls run against, and the rights it gives.
struct Server {
    table: Vec<Method>,
    context: Context,
    rights: Rights,
}

impl Server {
    fn new(rights: Rights) -> Self {
        // The feed is the Terminal's: no tool starts it, so its events go nowhere.
        let nowhere = Out::new(Box::new(std::io::sink()));
        Self {
            table: methods::table(),
            context: Context { api: crate::api::Api::load(), feed: Feed::new(nowhere) },
            rights,
        }
    }

    fn listed(&self) -> impl Iterator<Item = &Method> {
        self.table.iter().filter(|m| m.for_mcp(self.rights.most()))
    }

    fn tools(&self) -> Vec<Value> {
        let mut tools: Vec<Value> = self
            .listed()
            .map(|m| json!({ "name": m.tool_name(), "description": m.summary, "inputSchema": m.params }))
            .collect();
        if self.rights == Rights::Control {
            tools.extend(norsty_agents::functions::tools());
        }
        tools
    }

    /// The reply to one message; notifications get none.
    fn answer(&self, message: &Value) -> Option<Value> {
        let id = message.get("id")?.clone();
        let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or("2025-06-18"),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "norsty", "version": env!("CARGO_PKG_VERSION") },
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": self.tools() })),
            "tools/call" => Ok(self.call(&id, &params)),
            other => Err(json!({ "code": -32601, "message": format!("no method {other}") })),
        };
        Some(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        })
    }

    /// A tool result: the JSON as text, or the error with `isError`. No `structuredContent`:
    /// no tool declares an output schema, and it would send every answer twice.
    fn call(&self, id: &Value, params: &Value) -> Value {
        let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
        let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
        let outcome = match name.strip_prefix("lfn_") {
            Some(_) if self.rights == Rights::Read => {
                Err(refused(&format!("{name} needs the control tier")))
            }
            Some(function) => lfn_tool(function, arguments).map_err(|e| typed(&e)),
            None => match self.listed().find(|m| m.tool_name() == name) {
                Some(method) => {
                    let call = Call::new(id.clone(), Out::new(Box::new(std::io::sink())));
                    method.call_brief(&self.context, &call, arguments)
                }
                None => Err(refused(&format!("no tool {name}"))),
            },
        };
        match outcome {
            Ok(value) => json!({ "content": [{ "type": "text", "text": value.to_string() }] }),
            Err(error) => json!({
                "content": [{ "type": "text", "text": format!("{} ({:?})", error.message, error.kind) }],
                "isError": true,
            }),
        }
    }
}

fn refused(message: &str) -> norsty_proto::Error {
    norsty_proto::Error::new(norsty_proto::ErrorKind::Refused, message)
}

/// Serves JSON-RPC requests, one per line, until stdin closes.
pub fn run(args: &Args) -> anyhow::Result<()> {
    let server = Server::new(args.tier);
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(message) => server.answer(&message),
            Err(error) => Some(json!({
                "jsonrpc": "2.0", "id": null,
                "error": { "code": -32700, "message": format!("parse error: {error}") },
            })),
        };
        if let Some(reply) = reply {
            writeln!(out, "{reply}")?;
            out.flush()?;
        }
    }
    Ok(())
}

fn lfn_tool(function: &str, input: Value) -> anyhow::Result<Value> {
    let runner = crate::agents::models::runner(norsty_agents::lfn::cache::Mode::Auto)?;
    let rt = tokio::runtime::Runtime::new()?;
    Ok(rt.block_on(norsty_agents::functions::call(&runner, function, input))?)
}
