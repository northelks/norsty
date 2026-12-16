//! The agents' programs, their gates, the theses and the autonomous mode.

use std::collections::BTreeSet;

use norsty_proto::programs::{
    Autonomy, Check, Fired, LastGate, ProgramRow, ProgramView, Programs, Theses, VersionRow,
};

use crate::{Api, convert, paths};

impl Api {
    fn program_store(&self) -> anyhow::Result<norsty_programs::Store> {
        Ok(norsty_programs::Store::open(&paths::programs(self.data()))?)
    }

    /// Every program's latest version with the last gate it reached.
    pub fn programs(&self) -> anyhow::Result<Programs> {
        let store = self.program_store()?;
        let mut seen = BTreeSet::new();
        let mut programs = Vec::new();
        for program in store.list()? {
            if !seen.insert(program.name.clone()) {
                continue;
            }
            let gates = store.gates(&program.name, program.version)?;
            let last = gates
                .last()
                .map(|row| convert(&(row.gate, row.outcome)))
                .transpose()?
                .map(|(gate, outcome)| LastGate { gate, outcome });
            let passed = gates
                .iter()
                .filter(|row| row.outcome == norsty_programs::Outcome::Passed)
                .map(|row| convert(&row.gate))
                .collect::<anyhow::Result<_>>()?;
            programs.push(ProgramRow {
                name: program.name,
                version: program.version,
                author: program.author,
                thesis: program.thesis,
                created_ms: program.created_ms,
                last,
                passed,
            });
        }
        Ok(Programs { programs })
    }

    /// How far the programs got through the gates, and the tries each family spent (V3).
    pub fn gate_funnel(&self) -> anyhow::Result<norsty_proto::programs::GateFunnel> {
        use norsty_proto::programs::{FamilyTries, FunnelStage, GateFunnel};
        let store = self.program_store()?;
        let mut seen = BTreeSet::new();
        let mut stages: Vec<FunnelStage> = norsty_programs::Gate::ORDER
            .iter()
            .map(|gate| {
                Ok(FunnelStage {
                    gate: convert(gate)?,
                    reached: 0,
                    passed: 0,
                    failed: 0,
                    pending: 0,
                })
            })
            .collect::<anyhow::Result<_>>()?;
        for program in store.list()? {
            if !seen.insert(program.name.clone()) {
                continue;
            }
            let gates = store.gates(&program.name, program.version)?;
            for (stage, gate) in stages.iter_mut().zip(norsty_programs::Gate::ORDER) {
                // The last result at a gate is where the program stands there.
                let Some(row) = gates.iter().rev().find(|row| row.gate == gate) else { continue };
                stage.reached += 1;
                match row.outcome {
                    norsty_programs::Outcome::Passed => stage.passed += 1,
                    norsty_programs::Outcome::Failed => stage.failed += 1,
                    norsty_programs::Outcome::Pending => stage.pending += 1,
                }
            }
        }
        let trials = norsty_backtest::ledger::load(&paths::trials(self.data()))?;
        let mut by_family: std::collections::BTreeMap<&str, Vec<&norsty_backtest::ledger::Trial>> =
            std::collections::BTreeMap::new();
        for trial in &trials {
            by_family.entry(trial.family.as_str()).or_default().push(trial);
        }
        let families = by_family
            .into_iter()
            .map(|(family, tried)| FamilyTries {
                family: family.to_owned(),
                trials: tried.len() as u64,
                distinct: norsty_backtest::ledger::one_per_identity(tried.iter().copied()).len()
                    as u64,
            })
            .collect();
        Ok(GateFunnel { programs: seen.len() as u64, stages, families })
    }

    /// One program for the reader window (`NAME` or `NAME@V`): its text in classed pieces,
    /// the checker's state, its gates, its versions, the diff from its parent, and on a
    /// symbol where its rules fired (the decision journal).
    pub fn program(&self, target: &str, symbol: Option<&str>) -> anyhow::Result<ProgramView> {
        let store = self.program_store()?;
        let (name, version) = match target.split_once('@') {
            Some((name, version)) => (name.to_owned(), Some(version.parse::<u32>()?)),
            None => (target.to_owned(), None),
        };
        let program =
            store.get(&name, version)?.ok_or_else(|| anyhow::anyhow!("no program {name}"))?;
        let pieces = norsty_dsl::highlight::pieces(&program.source)
            .into_iter()
            .map(|(class, text)| (class.name().to_owned(), text.to_owned()))
            .collect();
        let check = match norsty_dsl::parse(&program.source) {
            Ok(parsed) => {
                Check { ok: true, blocks: Some(parsed.blocks()), errors: None, rendered: None }
            }
            Err(errors) => Check {
                ok: false,
                blocks: None,
                rendered: Some(norsty_dsl::render(&program.source, &errors)),
                errors: Some(serde_json::to_value(&errors)?),
            },
        };
        let versions = store
            .list()?
            .into_iter()
            .filter(|other| other.name == name)
            .map(|other| VersionRow {
                version: other.version,
                author: other.author,
                created_ms: other.created_ms,
            })
            .collect();
        let parent = match program.parent.as_deref().and_then(|id| id.split_once('@')) {
            Some((parent_name, parent_version)) => {
                store.get(parent_name, parent_version.parse().ok())?
            }
            None => None,
        };
        let diff = parent.as_ref().map(|parent| line_diff(&parent.source, &program.source));
        let changes = parent.as_ref().and_then(|parent| changes(&parent.source, &program.source));
        let fired = symbol.map(|symbol| self.fired(&program.source, symbol)).transpose()?;
        Ok(ProgramView {
            gates: convert(&store.gates(&program.name, program.version)?)?,
            program: convert(&program)?,
            pieces,
            check,
            versions,
            diff,
            changes,
            fired,
        })
    }

    /// The bars where a program's rules said something on a symbol, newest 40 first.
    fn fired(&self, source: &str, symbol: &str) -> anyhow::Result<Vec<Fired>> {
        let series = crate::bars::load(self.data(), &symbol.to_uppercase(), None)?;
        let mut config = norsty_backtest::Config::default();
        config.trace = norsty_strategy::Trace::On;
        let input = norsty_backtest::Input {
            bars: &series.bars,
            times: &series.times,
            splits: &series.splits,
        };
        let parsed = norsty_dsl::parse(source).map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let mut running = norsty_dsl::Running::new(parsed.clone());
        if let Some(benchmark) = &parsed.relative {
            // Without the benchmark's bars the RS conditions simply never hold.
            if let Ok(b) = crate::bars::load(self.data(), benchmark, None) {
                let closes: Vec<f64> = b.bars.iter().map(|bar| bar.close).collect();
                running = running.with_benchmark(norsty_programs::relative::aligned(
                    &series.times,
                    &b.times,
                    &closes,
                ));
            }
        }
        let report = norsty_backtest::run(running, input, &config)?;
        let date = |bar: usize| {
            series
                .times
                .get(bar)
                .and_then(|t| jiff::Timestamp::from_second(*t).ok())
                .map(|t| t.strftime("%Y-%m-%d").to_string())
        };
        Ok(report
            .trace
            .iter()
            .filter(|step| !step.notes.is_empty())
            .rev()
            .take(40)
            .map(|step| Fired {
                date: date(step.bar),
                notes: step.notes.clone(),
                target: step.target,
            })
            .collect())
    }

    /// The theses and their audits.
    pub fn theses(&self) -> anyhow::Result<Theses> {
        Ok(Theses { theses: convert(&self.program_store()?.theses()?)? })
    }

    /// The autonomous mode: the switch, the programs in it and which holds each ticker.
    pub fn autonomy(&self) -> anyhow::Result<Autonomy> {
        let data = self.data();
        let store = self.program_store()?;
        let programs = norsty_programs::autonomy::active(&store)
            .map_err(anyhow::Error::msg)?
            .iter()
            .map(|active| active.stored.id())
            .collect();
        let owners = std::fs::read(data.join("autonomy-owners.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Ok(Autonomy {
            switch: norsty_programs::autonomy::load_switch(data)
                .map(|s| convert(&s))
                .transpose()?,
            programs,
            owners,
        })
    }
}

/// A version against its parent by meaning, when both parse.
fn changes(old: &str, new: &str) -> Option<norsty_proto::programs::Changes> {
    let (old, new) = (norsty_dsl::parse(old).ok()?, norsty_dsl::parse(new).ok()?);
    let parts = norsty_dsl::identity::diff(&old, &new)
        .into_iter()
        .map(|change| norsty_proto::programs::PartChange {
            part: change.part.to_owned(),
            was: change.was,
            now: change.now,
        })
        .collect();
    Some(norsty_proto::programs::Changes {
        same_rules: norsty_dsl::identity::identity(&old) == norsty_dsl::identity::identity(&new),
        distance: norsty_dsl::identity::distance(&old, &new),
        parts,
    })
}

/// A line diff (longest common subsequence): `("=", line)`, `("-", line)`, `("+", line)`.
fn line_diff(old: &str, new: &str) -> Vec<(String, String)> {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let mut lcs = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i][j] =
                if a[i] == b[j] { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
        }
    }
    let line = |op: &str, text: &str| (op.to_owned(), text.to_owned());
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            out.push(line("=", a[i]));
            (i, j) = (i + 1, j + 1);
        } else if j < b.len() && (i == a.len() || lcs[i][j + 1] >= lcs[i + 1][j]) {
            out.push(line("+", b[j]));
            j += 1;
        } else {
            out.push(line("-", a[i]));
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::changes;

    const V1: &str = include_str!("../../norsty_dsl/tests/golden/pnf-trend.nrs");

    #[test]
    fn a_changed_stop_is_one_part_and_a_comment_none() {
        let v2 = V1.replace("(boxes 1))))", "(boxes 2))))");
        let changed = changes(V1, &v2).expect("both parse");
        assert!(!changed.same_rules);
        assert_eq!(changed.parts.len(), 1, "{:?}", changed.parts);
        assert_eq!(changed.parts[0].part, "stop");
        assert!(changed.distance > 0.0 && changed.distance < 1.0, "{}", changed.distance);
        let commented = format!("; a note\n{V1}");
        let same = changes(V1, &commented).expect("both parse");
        assert!(same.same_rules && same.parts.is_empty());
    }
}
