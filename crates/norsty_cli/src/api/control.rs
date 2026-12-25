//! What changes something: signals to the running host's agents, the kill switch over the
//! accounts, and the keys. No method here sends an order.

use norsty_agents::runtime::Signal;
use norsty_proto::control::{AccountHalt, Halted, Resumed, Signalled};
use secrecy::ExposeSecret as _;
use serde_json::json;

use crate::api::{Api, now_ms, wait};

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
        let state = norsty_agents::state::State::open(self.data()).map_err(anyhow::Error::msg)?;
        // Unique per call: the wall clock in ns, then the pid.
        let key = format!("{}-{pid}", now_ms().saturating_mul(1_000_000));
        state
            .put(SIGNALS, &key, &json!({ "pid": pid, "signal": parsed }))
            .map_err(anyhow::Error::msg)?;
        Ok(Signalled { pid, signal: signal.to_owned() })
    }

    /// The accounts `norsty.toml` names, under the store's folder.
    pub fn broker_accounts(&self) -> anyhow::Result<Vec<norsty_alpaca::orders::AccountConf>> {
        norsty_alpaca::orders::accounts::accounts(self.data(), &crate::api::conf::conf().accounts)
            .map_err(anyhow::Error::msg)
    }

    /// The accounts the kill switch reaches: the configured ones, and on a demo store the
    /// demo's (its session copies the halt at each look).
    pub fn accounts(&self) -> anyhow::Result<Vec<norsty_alpaca::orders::AccountConf>> {
        let mut accounts = self.broker_accounts()?;
        let data = self.data();
        if norsty_data::demo::is_demo(data) {
            accounts.push(norsty_alpaca::orders::AccountConf::new(
                data,
                "demo",
                norsty_alpaca::orders::Venue::Emu,
                norsty_alpaca::orders::Limits::emu(),
            ));
        }
        Ok(accounts)
    }

    /// The kill switch: halts the accounts with a reason and cancels their unfilled purchases
    /// at the broker; the trading agent repeats the cancelling while the broker does not
    /// answer. Nothing trades on a halted account until it is resumed by a typed phrase.
    pub fn halt(&self, which: &Accounts, reason: &str) -> anyhow::Result<Halted> {
        let accounts = self.accounts()?;
        let pick: Vec<&norsty_alpaca::orders::AccountConf> = match which {
            Accounts::Named(name) => {
                vec![
                    norsty_alpaca::orders::accounts::find(&accounts, name)
                        .map_err(anyhow::Error::msg)?,
                ]
            }
            Accounts::All => accounts.iter().collect(),
            Accounts::TheOnly if accounts.len() == 1 => vec![&accounts[0]],
            Accounts::TheOnly => anyhow::bail!(
                "several accounts ({}): name one or pass --all",
                accounts.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
            ),
        };
        let mut halted = Vec::new();
        // Every account is marked before the first is asked about its orders.
        for account in &pick {
            norsty_alpaca::orders::accounts::halt(account, reason, now_ms())?;
        }
        for account in pick {
            let (cancelled, problem) = match self.cancel_purchases(account) {
                Ok(cancelled) => (cancelled, None),
                Err(error) => (0, Some(error.to_string())),
            };
            halted.push(AccountHalt {
                account: account.name.clone(),
                reason: norsty_alpaca::orders::accounts::halted(account),
                cancelled,
                problem,
            });
        }
        Ok(Halted { accounts: halted })
    }

    /// Cancels the unfilled purchases of a halted paper account and says how many. Without the
    /// paper keys nothing was ever sent.
    fn cancel_purchases(
        &self,
        account: &norsty_alpaca::orders::AccountConf,
    ) -> anyhow::Result<usize> {
        let Some(broker) = self.paper_broker()? else { return Ok(0) };
        if account.venue != norsty_alpaca::orders::Venue::Paper {
            return Ok(0);
        }
        let path = norsty_alpaca::orders::OrderPath::new(account.clone(), broker)?;
        Ok(wait(path.cancel_purchases())??.len())
    }

    /// The paper account's orders at Alpaca, `None` without its keys.
    pub fn paper_broker(&self) -> anyhow::Result<Option<norsty_alpaca::Trading>> {
        let settings = self.settings();
        let (key, secret) = (
            settings.alpaca_paper_key_id.expose_secret(),
            settings.alpaca_paper_secret.expose_secret(),
        );
        if key.is_empty() || secret.is_empty() {
            return Ok(None);
        }
        Ok(Some(norsty_alpaca::Trading::new(&settings.alpaca_paper_url, key, secret)?))
    }

    /// Resumes every halted account; the user types `RESUME ALL`.
    pub fn resume_all(&self, typed: &str) -> anyhow::Result<Resumed> {
        anyhow::ensure!(typed.trim() == "RESUME ALL", "type RESUME ALL");
        let mut resumed = Vec::new();
        for account in
            self.accounts()?.iter().filter(|a| norsty_alpaca::orders::accounts::halted(a).is_some())
        {
            norsty_alpaca::orders::accounts::resume(
                account,
                &norsty_alpaca::orders::accounts::resume_text(account),
                now_ms(),
            )
            .map_err(|e| anyhow::anyhow!("{e}"))?;
            resumed.push(account.name.clone());
        }
        Ok(Resumed { accounts: resumed })
    }

    /// Resumes one account; `typed` must be the phrase it asks for. The answer names no
    /// account when it was not halted.
    pub fn resume(&self, name: &str, typed: &str) -> anyhow::Result<Resumed> {
        let accounts = self.accounts()?;
        let account =
            norsty_alpaca::orders::accounts::find(&accounts, name).map_err(anyhow::Error::msg)?;
        if norsty_alpaca::orders::accounts::halted(account).is_none() {
            return Ok(Resumed { accounts: Vec::new() });
        }
        norsty_alpaca::orders::accounts::resume(account, typed, now_ms())
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(Resumed { accounts: vec![account.name.clone()] })
    }
}
