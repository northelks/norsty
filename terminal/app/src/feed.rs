//! The live link to Alpaca (2026-11-30): `norsty feed` as our child, commands to its stdin
//! and its events from stdout, one JSON object a line. The child ends when we do (its stdin
//! closes), so nothing keeps streaming after the Terminal quits. One-off reads and
//! downloads go through [`data`]: `norsty data …` on a worker thread.

use std::io::{BufRead, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{Receiver, channel};

use serde_json::Value;

use crate::hub::norsty_bin;

pub struct Feed {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Value>,
}

impl Feed {
    /// Starts `norsty feed`; `None` when the binary cannot start.
    pub fn start() -> Option<Self> {
        let mut child = crate::hub::norsty(crate::hub::Store::Market)
            .arg("feed")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| eprintln!("feed: cannot start norsty feed: {e}"))
            .ok()?;
        let stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Ok(v) = serde_json::from_str::<Value>(&line)
                    && tx.send(v).is_err()
                {
                    break;
                }
            }
        });
        Some(Self { child, stdin, rx })
    }

    pub fn send(&mut self, v: &Value) {
        if let Err(e) = writeln!(self.stdin, "{v}").and_then(|()| self.stdin.flush()) {
            eprintln!("feed: the feed is gone: {e}");
        }
    }

    pub fn drain(&self) -> Vec<Value> {
        self.rx.try_iter().collect()
    }

    /// Whether the child still runs.
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        if let Err(e) = self.child.kill() {
            eprintln!("feed: {e}");
        }
    }
}

/// `norsty data <args>` on a worker thread: its JSON answer, or the last line of its error.
pub fn data(args: Vec<String>) -> Receiver<Result<Value, String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let out = crate::hub::norsty(crate::hub::store_of(&args))
            .arg("data")
            .args(&args)
            .stdin(Stdio::null())
            .output();
        let r = match out {
            Ok(o) if o.status.success() => serde_json::from_slice::<Value>(&o.stdout)
                .map_err(|e| format!("norsty data {}: {e}", args.join(" "))),
            Ok(o) => Err(String::from_utf8_lossy(&o.stderr)
                .lines()
                .rfind(|l| !l.trim().is_empty())
                .unwrap_or("failed")
                .trim_start_matches("Error: ")
                .to_string()),
            Err(e) => Err(format!("{}: {e}", norsty_bin().display())),
        };
        if tx.send(r).is_err() {
            // The asker went away; nothing to do.
        }
    });
    rx
}

/// `norsty data` with string arguments.
pub fn data_of(args: &[&str]) -> Receiver<Result<Value, String>> {
    data(args.iter().map(|s| s.to_string()).collect())
}

/// Bars of a `{"t":[..],"o":[..],…}` answer.
pub fn bars_of(v: &Value) -> Vec<nt_data::Bar> {
    let col = |k: &str| -> Vec<f64> {
        v[k].as_array()
            .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect())
            .unwrap_or_default()
    };
    let (t, o, h, l, c, vol) = (col("t"), col("o"), col("h"), col("l"), col("c"), col("v"));
    (0..t.len().min(c.len()))
        .map(|i| nt_data::Bar {
            t: t[i] as i64,
            o: o.get(i).copied().unwrap_or(c[i]),
            h: h.get(i).copied().unwrap_or(c[i]),
            l: l.get(i).copied().unwrap_or(c[i]),
            c: c[i],
            v: vol.get(i).copied().unwrap_or(0.0),
        })
        .collect()
}

/// `norsty <args>` (not `data`) on a worker thread against the agents' store: its last line
/// of output, or of its error. The Agents section signals processes with it (`kill`).
pub fn agents_cli(args: Vec<String>) -> Receiver<Result<String, String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let out =
            crate::hub::norsty(crate::hub::Store::Demo).args(&args).stdin(Stdio::null()).output();
        let last = |b: &[u8]| {
            String::from_utf8_lossy(b)
                .lines()
                .rfind(|l| !l.trim().is_empty())
                .unwrap_or("")
                .trim_start_matches("Error: ")
                .to_string()
        };
        let r = match out {
            Ok(o) if o.status.success() => Ok(last(&o.stdout)),
            Ok(o) => Err(last(&o.stderr)),
            Err(e) => Err(format!("{}: {e}", norsty_bin().display())),
        };
        if tx.send(r).is_err() {
            // The asker went away; nothing to do.
        }
    });
    rx
}
