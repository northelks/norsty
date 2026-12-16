//! The research tools: the atlas of patterns and the trial ledger.

use std::collections::{BTreeMap, BTreeSet};

use norsty_backtest::ledger;
use norsty_proto::research::{Atlas, Best, Family, Ledger};
use serde_json::Value;

use crate::{Api, paths};

impl Api {
    /// The atlas report (`norsty atlas`), its rows sorted by the held-out mean.
    pub fn atlas(&self) -> anyhow::Result<Atlas> {
        let path = paths::lab(self.data()).join("atlas.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Ok(Atlas::Missing { missing: "run norsty atlas".into() });
        };
        let mut report: Value = serde_json::from_str(&text)?;
        if let Some(rows) = report["rows"].as_array_mut() {
            let mean = |row: &Value| row["held_out"]["mean"].as_f64().unwrap_or(0.0);
            rows.sort_by(|a, b| mean(b).total_cmp(&mean(a)));
        }
        Ok(Atlas::Report(report))
    }

    /// A family's best against luck as its tries add up, in the order they ran (V5). Tries
    /// of one rule set count once, at their first run.
    pub fn family_curve(
        &self,
        args: &norsty_proto::research::FamilyCurveArgs,
    ) -> anyhow::Result<norsty_proto::research::FamilyCurve> {
        use norsty_proto::research::FamilyCurve;
        let trials = ledger::load(&paths::trials(self.data()))?;
        let points = curve_of(&trials, &args.family);
        Ok(FamilyCurve { family: args.family.clone(), points })
    }

    /// The trial ledger by family: tries, the best, and when the last was.
    pub fn ledger(&self) -> anyhow::Result<Ledger> {
        let trials = ledger::load(&paths::trials(self.data()))?;
        let mut families: BTreeMap<String, Vec<&ledger::Trial>> = BTreeMap::new();
        for trial in &trials {
            families.entry(trial.family.clone()).or_default().push(trial);
        }
        let families = families
            .iter()
            .map(|(family, tried)| {
                let line = ledger::family(&trials, family);
                let best = tried.iter().max_by(|a, b| {
                    a.sharpe.total_cmp(&b.sharpe).then(a.total_return.total_cmp(&b.total_return))
                });
                Family {
                    family: family.clone(),
                    trials: tried.len() as u64,
                    line_of_versions: line.len() as u64,
                    worlds: tried
                        .iter()
                        .map(|trial| trial.world.clone())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect(),
                    best: best.map(|best| Best {
                        params: best.params.clone(),
                        symbol: best.symbol.clone(),
                        sharpe: best.sharpe,
                        total_return: best.total_return,
                        trades: best.trades as u64,
                    }),
                    last_at: tried.iter().map(|trial| trial.at).max(),
                    curve: curve_of(&trials, family),
                }
            })
            .collect();
        Ok(Ledger { trials: trials.len() as u64, families })
    }
}

/// A family's best against luck as its tries add up, in the order they ran; tries of one
/// rule set count once, at their first run.
fn curve_of(trials: &[ledger::Trial], family: &str) -> Vec<norsty_proto::research::CurvePoint> {
    use norsty_backtest::stats::{deflated, expected_max_sharpe};
    use norsty_proto::research::CurvePoint;
    let mut line: Vec<&ledger::Trial> = ledger::family(trials, family);
    line.sort_by_key(|trial| trial.at);
    let mut identities = BTreeSet::new();
    line.retain(|trial| trial.identity.as_ref().is_none_or(|id| identities.insert(id.clone())));
    let mut sharpes = Vec::new();
    let mut best: Option<&ledger::Trial> = None;
    let mut points = Vec::new();
    for trial in line {
        sharpes.push(trial.sharpe);
        if best.is_none_or(|b| trial.sharpe > b.sharpe) {
            best = Some(trial);
        }
        let Some(best) = best else { continue };
        let luck = expected_max_sharpe(&sharpes);
        points.push(CurvePoint {
            tries: sharpes.len() as u64,
            best_sharpe: best.sharpe,
            luck_sharpe: luck,
            // Normal returns: skew 0, kurtosis 3.
            deflated: (sharpes.len() >= 2)
                .then(|| deflated(best.sharpe, luck, best.bars, 0.0, 3.0))
                .flatten(),
        });
    }
    points
}
