//! The runtime's tools: the process table, spawning and signalling agents, the journal.
//! Claude reaches them over MCP, the Terminal over `serve`; none trades or proposes an order.

use norsty_proto::control::Signalled;
use norsty_proto::tools::{JournalShowArgs, KillArgs, SpawnArgs, Spawnable, Spawned};
use serde_json::{Value, json};

use crate::api::{Api, now_ms, paths};

impl Api {
    /// The running host's process table, when a host runs.
    pub fn processes(&self) -> anyhow::Result<Option<norsty_proto::agents::HostTable>> {
        crate::api::agents::process_table(self.data())
    }

    /// Starts a host of agents in the background with the `norsty` binary at `binary`; one
    /// host at a time. Its output goes to a log under `runtime/`.
    pub fn spawn(&self, binary: &std::path::Path, args: &SpawnArgs) -> anyhow::Result<Spawned> {
        let data = self.data();
        if let Some(table) = crate::api::agents::process_table(data)? {
            anyhow::bail!("a host runs already (pid {}): kill its agents first", table.host);
        }
        let what = args.what.name();
        let symbols: Vec<String> = args
            .symbols
            .iter()
            .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
            .map(|s| s.to_uppercase())
            .collect();
        anyhow::ensure!(
            args.what == Spawnable::Study || !symbols.is_empty(),
            "{what} needs symbols"
        );
        let mut command = std::process::Command::new(binary);
        command.arg("run").arg(what).args(&symbols);
        if let Some(strategy) = &args.strategy {
            command.args(["--strategy", strategy]);
        }
        if let Some(group) = args.group {
            command.args(["--group", &group.to_string()]);
        }
        if let Some(every) = args.every {
            command.args(["--every", &every.to_string()]);
        }
        let log_path = data.join(format!("runtime/host-{}.log", now_ms() / 1000));
        let log = std::fs::File::create(&log_path)?;
        let child = command
            .stdin(std::process::Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()?;
        Ok(Spawned { host_pid: child.id(), log: log_path.display().to_string() })
    }

    /// A signal to a process of the running host (kill by default).
    pub fn kill(&self, args: &KillArgs) -> anyhow::Result<Signalled> {
        self.signal(args.pid, args.signal.as_deref().unwrap_or("kill"))
    }

    fn journal(&self) -> anyhow::Result<norsty_agents::runtime::journal::Journal> {
        Ok(norsty_agents::runtime::journal::Journal::open(&paths::journal(self.data()))?)
    }

    /// The runs in the journal.
    pub fn journal_runs(&self) -> anyhow::Result<Vec<Value>> {
        Ok(self.journal()?.runs()?.iter().map(|run| json!(run)).collect())
    }

    /// A run's events in order, of one kind when asked.
    pub fn journal_events(&self, args: &JournalShowArgs) -> anyhow::Result<Vec<Value>> {
        let limit = usize::try_from(args.limit.unwrap_or(200)).unwrap_or(200);
        Ok(self
            .journal()?
            .events(&args.run)?
            .into_iter()
            .filter(|e| args.kind.as_deref().is_none_or(|k| e["event"] == k))
            .take(limit)
            .collect())
    }
}
