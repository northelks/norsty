//! What changes something: signals to the running host's agents, the kill switch over the
//! accounts, and the keys in the Keychain. No method here sends an order.

use norsty_proto::control::{AccountHalt, Halted, Keys, Resumed, Signalled};
use norsty_proto::data::KeySource;
use norsty_runtime::Signal;
use serde_json::json;

use crate::{Api, now_ms};

/// Where the running host picks up queued signals.
pub const SIGNALS: &str = "runtime.signals";

/// Which accounts the kill switch acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accounts {
    /// The only one configured; an error when there are several.
    TheOnly,
    Named(String),
    All,
}

impl Api {
    /// Queues a signal (`kill`, `term`, `stop`, `cont`) for a process of the running host.
    pub fn signal(&self, pid: u64, signal: &str) -> anyhow::Result<Signalled> {
        let parsed = Signal::parse(signal)
            .ok_or_else(|| anyhow::anyhow!("kill|term|stop|cont, not {signal}"))?;
        let state = norsty_core::state::State::open(self.data()).map_err(anyhow::Error::msg)?;
        // Unique per call: the wall clock in ns, then the pid.
        let key = format!("{}-{pid}", now_ms().saturating_mul(1_000_000));
        state
            .put(SIGNALS, &key, &json!({ "pid": pid, "signal": parsed }))
            .map_err(anyhow::Error::msg)?;
        Ok(Signalled { pid, signal: signal.to_owned() })
    }

    /// The accounts the kill switch reaches: the configured ones, and on a demo store the
    /// demo's (its session copies the halt at each look).
    pub fn accounts(&self) -> anyhow::Result<Vec<norsty_orders::AccountConf>> {
        let mut accounts = norsty_orders::accounts::configured().map_err(anyhow::Error::msg)?;
        let data = self.data();
        if norsty_data::demo::is_demo(data) {
            accounts.push(norsty_orders::AccountConf::new(
                data,
                "demo",
                norsty_orders::Venue::Emu,
                norsty_orders::Limits::emu(),
            ));
        }
        Ok(accounts)
    }

    /// The kill switch: halts the accounts with a reason. Nothing trades on a halted account
    /// until it is resumed by a typed phrase.
    pub fn halt(&self, which: &Accounts, reason: &str) -> anyhow::Result<Halted> {
        let accounts = self.accounts()?;
        let pick: Vec<&norsty_orders::AccountConf> = match which {
            Accounts::Named(name) => {
                vec![norsty_orders::accounts::find(&accounts, name).map_err(anyhow::Error::msg)?]
            }
            Accounts::All => accounts.iter().collect(),
            Accounts::TheOnly if accounts.len() == 1 => vec![&accounts[0]],
            Accounts::TheOnly => anyhow::bail!(
                "several accounts ({}): name one or pass --all",
                accounts.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
            ),
        };
        let mut halted = Vec::new();
        for account in pick {
            norsty_orders::accounts::halt(account, reason, now_ms())?;
            halted.push(AccountHalt {
                account: account.name.clone(),
                reason: norsty_orders::accounts::halted(account),
            });
        }
        Ok(Halted { accounts: halted })
    }

    /// Resumes every halted account; the user types `RESUME ALL`.
    pub fn resume_all(&self, typed: &str) -> anyhow::Result<Resumed> {
        anyhow::ensure!(typed.trim() == "RESUME ALL", "type RESUME ALL");
        let mut resumed = Vec::new();
        for account in
            self.accounts()?.iter().filter(|a| norsty_orders::accounts::halted(a).is_some())
        {
            norsty_orders::accounts::resume(
                account,
                &norsty_orders::accounts::resume_text(account),
                now_ms(),
            )
            .map_err(|e| anyhow::anyhow!("{e}"))?;
            resumed.push(account.name.clone());
        }
        Ok(Resumed { accounts: resumed })
    }

    /// Resumes one account; `typed` must be the phrase it asks for. `Ok(None)` when it was
    /// not halted.
    pub fn resume(&self, name: &str, typed: &str) -> anyhow::Result<Option<Resumed>> {
        let accounts = self.accounts()?;
        let account = norsty_orders::accounts::find(&accounts, name).map_err(anyhow::Error::msg)?;
        if norsty_orders::accounts::halted(account).is_none() {
            return Ok(None);
        }
        norsty_orders::accounts::resume(account, typed, now_ms())
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(Some(Resumed { accounts: vec![account.name.clone()] }))
    }

    /// Where each key comes from: the Keychain, `.env` or the environment (no values).
    #[must_use]
    pub fn keys(&self) -> Keys {
        let keys = norsty_core::config::Settings::key_sources()
            .into_iter()
            .map(|(name, from)| KeySource { name: name.to_owned(), from: from.to_owned() })
            .collect();
        Keys { keys }
    }

    /// Stores a key in the macOS Keychain; only the names Norsty knows.
    pub fn set_key(&self, name: &str, value: &str) -> anyhow::Result<()> {
        use norsty_core::keys;
        anyhow::ensure!(
            keys::NAMES.contains(&name),
            "unknown key {name}; known: {}",
            keys::NAMES.join(", ")
        );
        anyhow::ensure!(!value.trim().is_empty(), "an empty value");
        keys::set(name, value.trim()).map_err(anyhow::Error::msg)
    }
}
