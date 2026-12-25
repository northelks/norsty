//! `norsty run study`: a strategy's test as a process: a finding, its critic, its weak places,
//! the test in plain words. Analysis only: it holds no order capability.

use std::path::Path;

use crate::api::Api;
use crate::api::backtests::{Asking, HeldOut, Question};
use crate::api::study;
use norsty_agents::functions::critique_study::{CritiqueStudy, Draft};
use norsty_agents::functions::draft_finding::DraftFinding;
use norsty_agents::functions::explain_test::ExplainTest;
use norsty_agents::functions::find_weakness::FindWeakness;
use norsty_agents::lfn::Capability;
use norsty_agents::runtime::memory::{NewFact, Scope};
use norsty_agents::runtime::{Priority, Runtime, Spawn};
use norsty_backtest::portfolio::Dealing;
use norsty_backtest::strategies::{Wanted, known};
use serde_json::json;

/// The service layer over the store at `data`.
pub fn api_over(data: &Path) -> Api {
    let mut settings = crate::api::config::Settings::load();
    settings.data = data.to_path_buf();
    Api::new(settings)
}

/// Tests the strategy on the history before the held-out period (a try in the ledger), then
/// four functions read the result; the judged finding is remembered.
pub fn study(rt: &Runtime, strategy: &str, group: usize, data: &Path) -> anyhow::Result<()> {
    known(strategy)?;
    let (api, name) = (api_over(data), strategy.to_owned());
    let spec = Spawn::new(&format!("study {strategy}"), "research", Priority::Batch)
        .with(Capability::Memory);
    rt.spawn(spec, None, move |ctx| async move {
        let (tested_api, tested_name) = (api, name.clone());
        let study = tokio::task::spawn_blocking(move || -> anyhow::Result<study::Study> {
            let question =
                Question { group, from: "2018-01-01".to_owned(), held_out: HeldOut::Closed };
            // What its function agents have not answered yet is not asked here: the study's
            // own quota does not count those calls.
            let tested = tested_api.test(
                &tested_name,
                Wanted::default(),
                &question,
                &Dealing::default(),
                Asking::KeptOnly,
            )?;
            Ok(study::of(&tested, group))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))?;
        println!("{}", json!({ "test": study.summary }));
        let finding = ctx.llm(&DraftFinding, &study.summary).await.map_err(|e| e.to_string())?;
        println!("{}", json!({ "researcher": finding.output }));
        let draft = Draft { study: study.summary.clone(), finding: finding.output };
        let critique = ctx.llm(&CritiqueStudy, &draft).await.map_err(|e| e.to_string())?;
        println!("{}", json!({ "critic": critique.output }));
        let weak = ctx.llm(&FindWeakness, &study.trades).await.map_err(|e| e.to_string())?;
        println!("{}", json!({ "analyst": weak.output }));
        let told = ctx.llm(&ExplainTest, &study.summary).await.map_err(|e| e.to_string())?;
        println!("{}", json!({ "tutor": told.output }));
        let text =
            format!("{name}: {} (critic: {:?})", draft.finding.claim, critique.output.judgement);
        let value = json!({
            "finding": draft.finding, "critique": critique.output,
            "weaknesses": weak.output, "explained": told.output,
        });
        let fact = NewFact::new(&name, "study", value, &text);
        ctx.remember(&Scope::Own, &fact).await.map_err(|e| e.to_string())?;
        Ok(())
    });
    Ok(())
}
