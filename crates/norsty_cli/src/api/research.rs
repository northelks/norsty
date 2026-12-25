//! The trial ledger as the Terminal and Claude read it.

use std::collections::{BTreeMap, BTreeSet};

use norsty_backtest::ledger;
use norsty_proto::research::{Best, Family, Ledger};

use crate::api::{Api, paths};

impl Api {
    /// The trial ledger by family: tries, the best, and when the last was.
    pub fn ledger(&self) -> anyhow::Result<Ledger> {
        let trials = ledger::load(&paths::trials(self.data()))?;
        // The same run again is no new try.
        let tried = ledger::one_per_identity(&trials);
        let mut families: BTreeMap<String, Vec<&ledger::Trial>> = BTreeMap::new();
        for trial in &tried {
            families.entry(trial.family.clone()).or_default().push(trial);
        }
        let families = families
            .iter()
            .map(|(family, tried)| {
                let best = tried.iter().max_by(|a, b| {
                    a.sharpe.total_cmp(&b.sharpe).then(a.total_return.total_cmp(&b.total_return))
                });
                Family {
                    family: family.clone(),
                    trials: tried.len() as u64,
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
        Ok(Ledger { trials: tried.len() as u64, families })
    }
}

/// A family's best against luck as its tries add up, in the order they ran; tries of one
/// rule set count once, at their first run.
fn curve_of(trials: &[ledger::Trial], family: &str) -> Vec<norsty_proto::research::CurvePoint> {
    use norsty_backtest::stats::{deflated, expected_max_sharpe};
    use norsty_proto::research::CurvePoint;
    let mut line: Vec<&ledger::Trial> = trials.iter().filter(|t| t.family == family).collect();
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
