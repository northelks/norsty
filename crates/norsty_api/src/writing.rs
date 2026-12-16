//! The tools a writing agent works with (plan R4): check, compile and simulate a program in
//! Norsty Lisp, a symbol's token string, and the program store with its gates.
//!
//! They stop at the held-out period: simulating and the token string refuse any moment
//! from 2024-01-01 on, and showing or gating a program gives the held-out check as passed
//! or failed only.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use norsty_pnf::adjust::as_known_at;
use norsty_pnf::sequence::Sequence;
use norsty_pnf::{Method, ScaleKind};
use norsty_programs::gates::{self, AGENTS_FROM, HELD_OUT_FROM, day};
use norsty_programs::{Gate, Gates, Market, Series, Store, for_agents};
use norsty_proto::tools::{ProgramArgs, SequenceArgs, SimulateArgs, SourceArgs, SubmitArgs};
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::{Api, now_ms, paths};

/// The local store as the gates' market, each symbol read once.
#[derive(Debug)]
pub struct StoreMarket {
    root: PathBuf,
    cache: Mutex<HashMap<String, Series>>,
    universe: OnceLock<Vec<String>>,
}

impl StoreMarket {
    #[must_use]
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            cache: Mutex::new(HashMap::new()),
            universe: OnceLock::new(),
        }
    }
}

impl Market for StoreMarket {
    fn universe(&self) -> Result<Vec<String>, String> {
        if let Some(u) = self.universe.get() {
            return Ok(u.clone());
        }
        let list = norsty_ingest::meta::universe(&norsty_ingest::layout::Layout::new(&self.root))
            .map_err(|e| e.to_string())?;
        Ok(self.universe.get_or_init(|| list).clone())
    }

    fn daily(&self, symbol: &str) -> Result<Series, String> {
        if let Some(s) = self.cache.lock().get(symbol) {
            return Ok(s.clone());
        }
        let loaded = crate::bars::load(&self.root, symbol, None).map_err(|e| e.to_string())?;
        let series = Series { bars: loaded.bars, times: loaded.times, splits: loaded.splits };
        self.cache.lock().insert(symbol.to_owned(), series.clone());
        Ok(series)
    }
}

/// A version's gates, with the outcome of the last gate reached.
pub fn summary(store: &Store, stored: &norsty_programs::Stored) -> anyhow::Result<Value> {
    let rows = store.gates(&stored.name, stored.version)?;
    let at = rows.last().map(|r| json!({ "gate": r.gate, "outcome": r.outcome }));
    Ok(json!({
        "program": stored.id(), "author": stored.author, "thesis": stored.thesis,
        "parent": stored.parent, "created_ms": stored.created_ms, "at": at,
    }))
}

fn errors(text: &str, diagnostics: &[norsty_dsl::Diagnostic]) -> Value {
    json!({ "ok": false, "errors": diagnostics, "rendered": norsty_dsl::render(text, diagnostics) })
}

/// A day before the held-out period, epoch seconds.
fn agents_day(text: &str) -> anyhow::Result<i64> {
    let date: jiff::civil::Date = text.parse()?;
    let t = norsty_core::time::ny_midnight(date);
    anyhow::ensure!(
        t < day(HELD_OUT_FROM),
        "{text} is in the held-out period (from 2024-01-01): agents never see it"
    );
    Ok(t)
}

/// Lessons a writer reads before writing for a thesis.
const LESSONS: usize = 5;
/// The audited lessons ranked: enough to find the near ones in a long history.
const LESSON_POOL: usize = 400;
/// The cosine at which a lesson says the same as an earlier one: near copies, not
/// neighbours on one topic.
const REPEATS: f32 = 0.9;

impl Api {
    /// The lessons nearest in meaning to `thesis` among those a writing agent may read
    /// (audited by `now_ms`, from theses made before the held-out period).
    pub fn lessons_for(&self, thesis: &str, now_ms: i64) -> anyhow::Result<Vec<String>> {
        let pool = self.programs_store()?.lessons_for_writers(now_ms, LESSON_POOL)?;
        let embed = crate::memory::embedder(self.data())?;
        let mut near = crate::memory::by_meaning(embed.as_ref(), thesis, pool)?;
        near.truncate(LESSONS);
        Ok(near)
    }

    /// The stored programs nearest in meaning to `text` (plan Q2), one per identity, the
    /// newest of each: what a writer reads before writing, so it does not try the same rules
    /// again under another name. Programs stored after `as_of_ms` are left out.
    pub fn similar_programs(
        &self,
        args: &norsty_proto::research::SimilarProgramsArgs,
    ) -> anyhow::Result<Vec<norsty_proto::research::SimilarProgram>> {
        let draft = match &args.source {
            Some(source) => Some(
                norsty_dsl::parse(source)
                    .map_err(|e| anyhow::anyhow!(norsty_dsl::render(source, &e)))?,
            ),
            None => None,
        };
        let mut seen = std::collections::HashSet::new();
        let mut candidates = Vec::new();
        for stored in self.programs_store()?.list()? {
            if args.as_of_ms.is_some_and(|t| stored.created_ms > t) {
                continue;
            }
            let Ok(program) = norsty_dsl::parse(&stored.source) else { continue };
            let identity = norsty_dsl::identity::identity(&program);
            // `list` is newest first: the first of an identity is its newest.
            if seen.insert(identity.clone()) {
                candidates.push(norsty_proto::research::SimilarProgram {
                    program: stored.id(),
                    explain: norsty_dsl::explain::explain(&program),
                    identity,
                    thesis: stored.thesis,
                    distance: draft.as_ref().map(|d| norsty_dsl::identity::distance(d, &program)),
                });
            }
        }
        let texts: Vec<String> =
            candidates.iter().map(|c| format!("{} {}", c.thesis, c.explain)).collect();
        let embed = crate::memory::embedder(self.data())?;
        let ranked = crate::memory::by_meaning(embed.as_ref(), &args.text, texts.clone())?;
        let mut out = Vec::new();
        for text in ranked {
            if let Some(i) = texts.iter().position(|t| *t == text) {
                out.push(candidates[i].clone());
            }
        }
        // With a draft, the rules first; the stable sort keeps the meaning's order in ties.
        if draft.is_some() {
            out.sort_by(|a, b| a.distance.unwrap_or(1.0).total_cmp(&b.distance.unwrap_or(1.0)));
        }
        out.truncate(args.k.unwrap_or(5));
        Ok(out)
    }

    /// The earlier thesis whose lesson `lesson` (of thesis `id`) repeats in meaning, if
    /// any: then it strengthens that one (plan A2r.5).
    pub fn lesson_repeats(
        &self,
        id: i64,
        lesson: &str,
        now_ms: i64,
    ) -> anyhow::Result<Option<i64>> {
        let earlier = self.programs_store()?.lessons_to_repeat(id, now_ms)?;
        let texts: Vec<String> = earlier.iter().map(|(_, text)| text.clone()).collect();
        let embed = crate::memory::embedder(self.data())?;
        let near = crate::memory::nearest(embed.as_ref(), lesson, &texts, REPEATS)?;
        Ok(near.map(|i| earlier[i].0))
    }

    fn programs_store(&self) -> anyhow::Result<Store> {
        Ok(Store::open(&paths::programs(self.data()))?)
    }

    fn gates_run(
        &self,
        name: &str,
        version: Option<u32>,
        through: Gate,
    ) -> anyhow::Result<(norsty_programs::Stored, Vec<norsty_programs::GateRow>)> {
        let data = self.data();
        let store = self.programs_store()?;
        let market = StoreMarket::new(data);
        let gates =
            Gates { store: &store, market: &market, ledger: paths::trials(data), now_ms: now_ms() };
        Ok(gates.run(name, version, through)?)
    }

    /// Checks a program: ok with its lints, or every error with its line and column, what was
    /// expected and a hint.
    #[must_use]
    pub fn validate_dsl(&self, args: &SourceArgs) -> Value {
        match norsty_dsl::parse(&args.source) {
            // A program that checks may still hold parts that never fire: the lints say so.
            Ok(program) => json!({ "ok": true, "lints": norsty_dsl::lint::lints(&program) }),
            Err(e) => errors(&args.source, &e),
        }
    }

    /// A program's canonical text, its checked form, the blocks a knockout may switch off, its
    /// lints, its English and its identity.
    pub fn compile_dsl(&self, args: &SourceArgs) -> anyhow::Result<Value> {
        let text = &args.source;
        Ok(match norsty_dsl::parse(text) {
            Ok(program) => json!({
                "ok": true,
                "canonical": norsty_dsl::canonical(text).map_err(|e| anyhow::anyhow!("{e}"))?,
                "blocks": program.blocks(),
                "lints": norsty_dsl::lint::lints(&program),
                "explain": norsty_dsl::explain::explain(&program),
                "identity": norsty_dsl::identity::identity(&program),
                "program": program,
            }),
            Err(e) => errors(text, &e),
        })
    }

    /// Runs a program on the agents' period: trades, Sharpe, drawdown against SPY's. No
    /// ledger trial.
    pub fn simulate_dsl(&self, args: &SimulateArgs) -> anyhow::Result<Value> {
        let text = &args.source;
        let program = match norsty_dsl::parse(text) {
            Ok(p) => p,
            Err(e) => return Ok(errors(text, &e)),
        };
        let from = args.from.as_deref().map(agents_day).transpose()?.unwrap_or(day(AGENTS_FROM));
        let to = match args.to.as_deref() {
            Some(t) => {
                let date: jiff::civil::Date = t.parse()?;
                norsty_core::time::ny_midnight(date).min(day(HELD_OUT_FROM))
            }
            None => day(HELD_OUT_FROM),
        };
        anyhow::ensure!(from < to, "from must be before to");
        let market = StoreMarket::new(self.data());
        let measure = gates::measure(&program, &market, from, to).map_err(anyhow::Error::msg)?;
        Ok(json!({ "ok": true, "measure": measure }))
    }

    /// A symbol's daily P&F chart as of a day before the held-out period, as tokens.
    pub fn pf_sequence(&self, args: &SequenceArgs) -> anyhow::Result<Value> {
        let symbol = args.symbol.to_uppercase();
        let as_of = agents_day(&args.as_of)?;
        let series = StoreMarket::new(self.data()).daily(&symbol).map_err(anyhow::Error::msg)?;
        // Bars that closed before the day, priced with the splits known by then.
        let end = series.times.partition_point(|t| *t < as_of);
        anyhow::ensure!(end > 0, "no bars of {symbol} before then");
        let closes: Vec<f64> = series.bars[..end].iter().map(|b| b.close).collect();
        let known = as_known_at(&closes, &series.splits, end - 1);
        let chart = norsty_pnf::build(
            norsty_pnf::Series { close: &known, high: None, low: None, open: None },
            args.box_pct.unwrap_or(1.0),
            args.reversal.unwrap_or(3),
            Method::Close,
            ScaleKind::Pct,
        )?;
        let tokens = Sequence::of(&chart).tokens;
        let last = args.last.map_or(tokens.len(), |n| usize::try_from(n).unwrap_or(usize::MAX));
        let shown: Vec<String> =
            tokens[tokens.len().saturating_sub(last)..].iter().map(|t| t.text()).collect();
        Ok(json!({ "symbol": symbol, "columns": tokens.len(), "tokens": shown.join(" ") }))
    }

    /// Every program version with its author, thesis, parent and the last gate it reached.
    pub fn program_list(&self) -> anyhow::Result<Value> {
        let store = self.programs_store()?;
        let all = store.list()?;
        Ok(json!(all.iter().map(|s| summary(&store, s)).collect::<anyhow::Result<Vec<_>>>()?))
    }

    /// A version's text and its gates as an agent may see them.
    pub fn program_show(&self, args: &ProgramArgs) -> anyhow::Result<Value> {
        let store = self.programs_store()?;
        let stored = store
            .get(&args.name, args.version)?
            .ok_or_else(|| anyhow::anyhow!("no program {}", args.name))?;
        let rows = store.gates(&stored.name, stored.version)?;
        Ok(json!({ "program": stored, "gates": for_agents(&rows) }))
    }

    /// Keeps a new version, then runs the checker and the scenarios gates.
    pub fn program_submit(&self, args: &SubmitArgs) -> anyhow::Result<Value> {
        let text = &args.source;
        if let Err(e) = norsty_dsl::parse(text) {
            return Ok(errors(text, &e));
        }
        let author = args.author.as_deref().unwrap_or("agent");
        let thesis = args.thesis.as_deref().unwrap_or("");
        let stored = self.programs_store()?.submit(text, author, thesis, now_ms())?;
        let (stored, rows) = self.gates_run(&stored.name, Some(stored.version), Gate::Scenarios)?;
        Ok(json!({
            "ok": true, "program": stored.id(), "parent": stored.parent, "gates": for_agents(&rows)
        }))
    }

    /// Runs a version through the gates up to the emulator.
    pub fn program_gate(&self, args: &ProgramArgs) -> anyhow::Result<Value> {
        let (stored, rows) = self.gates_run(&args.name, args.version, Gate::Emulator)?;
        Ok(json!({ "program": stored.id(), "gates": for_agents(&rows) }))
    }

    /// Runs a version through the gates up to `through`, every row shown (the user's view).
    pub fn program_gate_through(
        &self,
        name: &str,
        version: Option<u32>,
        through: Gate,
    ) -> anyhow::Result<Value> {
        let (stored, rows) = self.gates_run(name, version, through)?;
        Ok(json!({ "program": stored.id(), "gates": rows }))
    }
}
