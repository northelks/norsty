//! `norsty serve`: the core's one interface for the Terminal and for MCP, JSON-RPC 2.0 over
//! stdio, one message a line. The methods come from one table
//! ([`methods::table`]); `serve.methods` lists them with their tiers and argument schemas.
//! Each request runs on its own thread, so a long call (a download) does not hold the
//! others; replies come in the order calls finish, matched by `id`. An error carries its
//! kind in `data` (`norsty_proto::Error`). The store is the server's, fixed at its start.
//! Nothing here sends an order: the table holds no such method.

pub mod feed;
pub mod live;
pub mod mcp;
pub mod methods;

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::Arc;

use crate::api::Api;
use norsty_proto::{Error, ErrorKind};
use parking_lot::Mutex;
use serde_json::{Value, json};

use methods::Method;

/// JSON-RPC's codes for a message that is no JSON, no request, names no method, or whose
/// arguments do not fit; the server's own for every other failure.
const PARSE_ERROR: i64 = -32_700;
const INVALID_REQUEST: i64 = -32_600;
const NO_METHOD: i64 = -32_601;
const INVALID_PARAMS: i64 = -32_602;
const SERVER_ERROR: i64 = -32_000;
/// The code LSP gave a cancelled request; JSON-RPC itself names none.
const CANCELLED: i64 = -32_800;

/// Where messages go: one line each, whole, whichever thread sends.
#[derive(Clone)]
pub struct Out(Arc<Mutex<Box<dyn Write + Send>>>);

impl std::fmt::Debug for Out {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Out")
    }
}

impl Out {
    #[must_use]
    pub fn new(writer: Box<dyn Write + Send>) -> Self {
        Self(Arc::new(Mutex::new(writer)))
    }

    /// Writes one message; a closed pipe means the client left, which ends nothing here.
    pub fn send(&self, message: &Value) {
        let mut writer = self.0.lock();
        let written = writeln!(writer, "{message}").and_then(|()| writer.flush());
        if let Err(error) = written {
            eprintln!("serve: the client did not take a message: {error}");
        }
    }
}

fn reply(id: &Value, result: Result<Value, (i64, Error)>) -> Value {
    match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, error)) => json!({
            "jsonrpc": "2.0", "id": id,
            "error": { "code": code, "message": error.message, "data": error },
        }),
    }
}

const fn code(kind: ErrorKind) -> i64 {
    match kind {
        ErrorKind::BadArgument => INVALID_PARAMS,
        ErrorKind::Cancelled => CANCELLED,
        ErrorKind::NotFound
        | ErrorKind::NoKeys
        | ErrorKind::Network
        | ErrorKind::Refused
        | ErrorKind::Internal => SERVER_ERROR,
    }
}

/// Serves the store of this process's settings on stdin and stdout until stdin closes.
pub fn run() -> anyhow::Result<()> {
    let out = Out::new(Box::new(std::io::stdout()));
    serve(std::io::stdin().lock(), &out, Api::load(), methods::table())
}

/// `norsty call`: one method on this process's store, its answer on stdout. Only methods that
/// read, so whoever types it (a coding agent too) changes nothing.
pub fn call(name: Option<&str>, arguments: &str) -> anyhow::Result<()> {
    let table = methods::table();
    let mut reads = table.iter().filter(|m| m.for_mcp(methods::Tier::Read));
    let Some(name) = name else {
        for method in reads {
            println!(
                "{} {}",
                crate::paint::accent(&format!("{:<18}", method.name)),
                method.summary
            );
        }
        return Ok(());
    };
    let method = reads
        .find(|m| m.name == name)
        .ok_or_else(|| anyhow::anyhow!("no reading method {name}: norsty call lists them"))?;
    let nowhere = Out::new(Box::new(std::io::sink()));
    let context = methods::Context { api: Api::load(), feed: feed::Feed::new(nowhere.clone()) };
    let call = methods::Call::new(Value::Null, nowhere);
    println!("{}", method.call(&context, &call, serde_json::from_str(arguments)?)?);
    Ok(())
}

/// Serves `input` until it ends, then waits for the calls still running.
pub fn serve(input: impl BufRead, out: &Out, api: Api, table: Vec<Method>) -> anyhow::Result<()> {
    let context = Arc::new(methods::Context { api, feed: feed::Feed::new(out.clone()) });
    let table = Arc::new(table);
    // The calls in flight by id, for `serve.cancel`.
    let calls: Arc<Mutex<HashMap<String, methods::Call>>> = Arc::default();
    let mut running = Vec::new();
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(error) => {
                let error = Error::new(ErrorKind::BadArgument, format!("not JSON: {error}"));
                out.send(&reply(&Value::Null, Err((PARSE_ERROR, error))));
                continue;
            }
        };
        let Some(name) = message.get("method").and_then(Value::as_str).map(str::to_owned) else {
            let error = Error::new(ErrorKind::BadArgument, "a request names a method");
            out.send(&reply(
                message.get("id").unwrap_or(&Value::Null),
                Err((INVALID_REQUEST, error)),
            ));
            continue;
        };
        // A notification from the client asks for no reply: `serve.cancel` names a call
        // to stop; others are ignored.
        let Some(id) = message.get("id").cloned() else {
            if name == "serve.cancel"
                && let Some(id) = message.get("params").and_then(|p| p.get("id"))
                && let Some(call) = calls.lock().get(&id.to_string())
            {
                call.cancel();
            }
            continue;
        };
        let arguments = message.get("params").cloned().unwrap_or(Value::Null);
        if name == "serve.methods" {
            out.send(&reply(&id, Ok(methods::listing(&table))));
            continue;
        }
        if !table.iter().any(|m| m.name == name) {
            let error = Error::new(ErrorKind::NotFound, format!("no method {name}"));
            out.send(&reply(&id, Err((NO_METHOD, error))));
            continue;
        }
        let call = methods::Call::new(id.clone(), out.clone());
        calls.lock().insert(id.to_string(), call.clone());
        let (context, table, out, calls) =
            (Arc::clone(&context), Arc::clone(&table), out.clone(), Arc::clone(&calls));
        running.push(std::thread::spawn(move || {
            let Some(method) = table.iter().find(|m| m.name == name) else { return };
            // A defect in one call answers that call, not the whole server.
            let called = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                method.call(&context, &call, arguments)
            }));
            calls.lock().remove(&id.to_string());
            let result = called
                .unwrap_or_else(|_| {
                    Err(Error::new(ErrorKind::Internal, format!("{name} panicked")))
                })
                .map_err(|e| (code(e.kind), e));
            out.send(&reply(&id, result));
        }));
        running.retain(|call| !call.is_finished());
    }
    context.feed.stop();
    for call in running {
        if call.join().is_err() {
            eprintln!("serve: a call panicked");
        }
    }
    Ok(())
}
