//! The same seed gives the same run to the bit, faults and all.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use norsty_lfn::{Budget, Capability, InputTrust, Lfn, Manifest, ModelClass, Prompt};
use norsty_runtime::memory::{AsOf, Memory, NewFact, Rules, Scope};
use norsty_runtime::quota::{Limits, Quotas};
use norsty_runtime::{Priority, Runtime, Spawn, SysError};
use norsty_sim::market;
use norsty_sim::model::Behaviour;
use norsty_sim::sim::Sim;
use norsty_sim::world::feed;
use rand::Rng;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
struct Strength {
    strong: bool,
}

struct Judge;

impl Lfn for Judge {
    type Input = Vec<i64>;
    type Output = Strength;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "judge",
            version: 1,
            class: ModelClass::Fast,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: Budget { output_tokens: 100, usd: 0.05, wall: Duration::from_secs(60) },
            retries: 1,
        }
    }

    fn prompt(&self, input: &Vec<i64>) -> Prompt {
        Prompt { system: "Is the last column strong?".into(), user: format!("{input:?}") }
    }
}

const DAY: i64 = 86_400_000;

fn sim(seed: u64) -> Sim {
    let columns = market::from_odds(seed, &BTreeMap::new(), 2, 40, 3);
    let bars = market::bars(&columns, 1.0, 1);
    let start = 1_700_000_000_000;
    let quotas = Quotas::default();
    quotas.set("watch", Limits { usd_per_day: Some(0.12), ..Limits::default() });
    Sim {
        seed,
        start_ms: start,
        feeds: BTreeMap::from([("SYN".to_owned(), feed(&bars, start, DAY))]),
        gaps: vec![(start + 20 * DAY, start + 26 * DAY)],
        quotas,
        model: Behaviour {
            latency_ms: (200, 9_000),
            fail_rate: 0.15,
            bad_rate: 0.15,
            usd: 0.01,
            answer: Arc::new(|_, rng| format!("{{\"strong\": {}}}", rng.random::<bool>())),
        },
        horizon_ms: 400 * DAY,
        memory: Some(Rules::default()),
    }
}

fn watcher(rt: &Runtime) {
    let spec = Spawn::new("watch SYN", "watch", Priority::Trading)
        .with(Capability::Bars)
        .with(Capability::Memory);
    rt.spawn(spec, None, |ctx| async move {
        let (mut seen, mut bars_seen, mut still) = (0, 0, 0);
        loop {
            match ctx.bars("SYN", "1d").await {
                Ok(bars) => {
                    // The feed has ended once no bar came for two days.
                    if bars.len() == bars_seen {
                        still += 1;
                    } else {
                        (bars_seen, still) = (bars.len(), 0);
                    }
                    let closes: Vec<norsty_pnf::Bar> = bars
                        .c
                        .iter()
                        .map(|c| norsty_pnf::Bar { open: *c, high: *c, low: *c, close: *c })
                        .collect();
                    let built = market::built(&closes, 1.0, 3);
                    if built.len() != seen {
                        seen = built.len();
                        let lengths: Vec<i64> = built.iter().rev().take(6).map(|c| c.1).collect();
                        let last = built.last().map(|c| format!("{:?}", c.0)).unwrap_or_default();
                        let fact = NewFact::new(
                            "SYN",
                            "last_column",
                            serde_json::json!(last),
                            &format!("SYN last column {last}"),
                        );
                        ctx.remember(&Scope::Own, &fact).await.map_err(|e| e.to_string())?;
                        match ctx.llm(&Judge, &lengths).await {
                            Ok(_) | Err(SysError::Quota(_) | SysError::Lfn(_)) => {}
                            Err(e) => return Err(e.to_string()),
                        }
                    }
                }
                Err(SysError::World(_)) => {}
                Err(e) => return Err(e.to_string()),
            }
            if still > 8 {
                return Ok(());
            }
            ctx.sleep(Duration::from_millis(6 * 3_600_000)).await.map_err(|e| e.to_string())?;
        }
    });
}

#[test]
fn the_same_seed_gives_the_same_run_to_the_bit() {
    let a = sim(11).run(watcher).unwrap();
    let b = sim(11).run(watcher).unwrap();
    assert_eq!(a, b);
    let calls: Vec<&serde_json::Value> = a.iter().filter(|e| e["event"] == "call").collect();
    assert!(calls.len() > 5, "{} calls", calls.len());
    assert!(calls.iter().any(|c| !c["error"].is_null()), "a fault shows");
    assert!(calls.iter().any(|c| c["error"].is_null()), "an answer comes through");
    assert!(a.iter().any(|e| e["state"]["exited"] == "normal"), "the watcher ends on its own");

    let c = sim(12).run(watcher).unwrap();
    assert_ne!(a, c, "another seed, another world");
}

#[test]
fn memory_rebuilds_from_the_journal_as_it_was_known() {
    let events = sim(11).run(watcher).unwrap();
    let memory = Memory::rebuild(&events, Rules::default()).unwrap();
    let writes: Vec<&serde_json::Value> = events
        .iter()
        .filter(|e| e["event"] == "memory" && e["change"]["change"] == "asserted")
        .collect();
    assert!(writes.len() > 5, "{} writes", writes.len());
    for w in writes {
        let at = w["at"].as_i64().unwrap();
        let seen =
            memory.facts("group:watch", Some("SYN"), Some("last_column"), AsOf::at(at)).unwrap();
        assert_eq!(seen.len(), 1, "one value known at {at}");
        if w["change"]["fact"]["valid_to"].is_null() {
            assert_eq!(seen[0].value, w["change"]["fact"]["value"], "the value written at {at}");
        }
    }
}
