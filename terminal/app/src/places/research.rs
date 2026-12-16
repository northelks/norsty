//! The research tools of the Agents section (the Lab's tabs until 2026-12-09), over what
//! the core writes (`norsty data ...`): a program's cases, its run read as of a bar and
//! against what ran live (their own modules), the trial ledger, search by shape, the atlas
//! of patterns by regime, the box ladder of the symbol, the evals and the agents' memory.

use gpui::{AnyElement, Context, div, prelude::*, px, relative};
use nt_data::proto::agents::{Evals, Memory};
use nt_data::proto::data::{Ladder, LadderColumn};
use nt_data::proto::research::{Family, Ledger};
use nt_kit::theme::{self as t, cap, num};
use serde_json::Value;

use super::page::Page;

/// One row: the box, the token string and the columns as `(x, first bar, last bar, boxes)`.
struct Row {
    box_pct: f64,
    text: String,
    cols: Vec<(bool, usize, usize, i64)>,
}

fn rows_of(ladder: &Ladder) -> Vec<Row> {
    ladder
        .rows
        .iter()
        .map(|r| Row {
            box_pct: r.box_size,
            text: r.text.clone(),
            cols: r
                .columns
                .iter()
                .filter_map(|LadderColumn(side, first, last, boxes, _)| {
                    Some((
                        side == "X",
                        usize::try_from(*first).ok()?,
                        usize::try_from(*last).ok()?,
                        i64::try_from(*boxes).ok()?,
                    ))
                })
                .collect(),
        })
        .collect()
}

fn band_row(row: &Row, n: usize) -> gpui::Div {
    let n = n.max(1) as f32;
    let longest = row.cols.iter().map(|c| c.3).max().unwrap_or(1).max(1) as f32;
    let track = div().relative().flex_1().h_full().bg(t::c(0.04)).overflow_hidden().children(
        row.cols.iter().map(|&(x, i0, i1, len)| {
            let k = 0.25 + 0.75 * (len as f32 / longest).sqrt();
            let colour = if x { t::alpha(t::up_c(), k) } else { t::alpha(t::down_c(), k * 0.8) };
            div()
                .absolute()
                .top_0()
                .h_full()
                .left(relative(i0 as f32 / n))
                .w(relative(((i1 - i0 + 1) as f32 / n).max(0.0008)))
                .bg(colour)
        }),
    );
    div()
        .flex_1()
        .min_h(px(22.))
        .max_h(px(92.))
        .flex()
        .items_center()
        .gap(px(10.))
        .child(div().w(px(64.)).flex().justify_end().child(num(
            format!("{:.2}%", row.box_pct),
            11.0,
            t::dim(),
        )))
        .child(track)
        .child(div().w(px(46.)).child(num(format!("{}", row.cols.len()), 10.0, t::faint())))
}

/// A row of cells with fixed widths (the last takes the rest).
fn row(cells: Vec<(String, f32)>, head: bool) -> gpui::Div {
    let colour = if head { t::dim() } else { t::text() };
    div().flex().gap(px(10.)).py(px(3.)).border_b_1().border_color(t::c(0.06)).children(
        cells.into_iter().map(move |(text, w)| {
            let cell = div().overflow_hidden();
            let cell = if w > 0.0 { cell.w(px(w)).flex_shrink_0() } else { cell.flex_1() };
            cell.child(if head {
                cap(text, 9.5, colour).into_any_element()
            } else {
                num(text, 11.0, colour).into_any_element()
            })
        }),
    )
}

/// A tool with nothing to show yet: what it would show and the command that fills it.
fn empty(title: &str, what: &str, command: &str) -> AnyElement {
    div()
        .pt(px(120.))
        .flex()
        .justify_center()
        .child(
            div()
                .w(px(560.))
                .p(px(24.))
                .border_1()
                .border_color(t::c(0.1))
                .bg(t::c(0.02))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(cap(title.to_owned(), 11.0, t::text()))
                .child(div().text_size(px(12.)).text_color(t::dim()).child(what.to_owned()))
                .child(div().mt(px(4.)).px(px(10.)).py(px(6.)).bg(t::c(0.05)).child(num(
                    format!("$ {command}"),
                    11.5,
                    t::acc_hi(),
                ))),
        )
        .into_any_element()
}

fn pct(v: &Value) -> String {
    v.as_f64().map_or_else(|| "-".to_owned(), |x| format!("{:+.2}%", x * 100.0))
}

fn atlas(v: &Value) -> AnyElement {
    if let Some(m) = v["missing"].as_str() {
        return empty(
            "NO ATLAS YET",
            "The atlas groups every P&F pattern by market regime and compares how it did before the held-out period with how it did inside it.",
            m.trim_start_matches("run "),
        );
    }
    let head = format!(
        "{} trials in the family · best before 2023: {} · deflated Sharpe {} (0.95 is evidence) · held out from {}",
        v["trials_in_family"],
        v["best_before"]["group"].as_str().unwrap_or("-"),
        v["best_deflated_sharpe"].as_f64().map_or("-".to_owned(), |d| format!("{d:.2}")),
        v["held_out_from"].as_str().unwrap_or(""),
    );
    let rows = v["rows"].as_array().cloned().unwrap_or_default();
    div()
        .flex()
        .flex_col()
        .child(cap(head, 10.0, t::dim()))
        .child(row(
            vec![
                ("variant".into(), 120.0),
                ("group".into(), 220.0),
                ("n before".into(), 70.0),
                ("mean".into(), 70.0),
                ("hit".into(), 50.0),
                ("n held out".into(), 80.0),
                ("mean".into(), 70.0),
                ("hit".into(), 50.0),
                ("holds".into(), 0.0),
            ],
            true,
        ))
        .children(rows.iter().take(80).map(|r| {
            row(
                vec![
                    (r["variant"].as_str().unwrap_or("").to_owned(), 120.0),
                    (r["group"].as_str().unwrap_or("").to_owned(), 220.0),
                    (r["before"]["n"].to_string(), 70.0),
                    (pct(&r["before"]["mean"]), 70.0),
                    (format!("{:.2}", r["before"]["hit_rate"].as_f64().unwrap_or(0.0)), 50.0),
                    (r["held_out"]["n"].to_string(), 80.0),
                    (pct(&r["held_out"]["mean"]), 70.0),
                    (format!("{:.2}", r["held_out"]["hit_rate"].as_f64().unwrap_or(0.0)), 50.0),
                    (
                        if r["holds"].as_bool() == Some(true) { "yes".into() } else { "no".into() },
                        0.0,
                    ),
                ],
                false,
            )
        }))
        .into_any_element()
}

fn ledger(v: &Ledger) -> AnyElement {
    let families = &v.families;
    div()
        .flex()
        .flex_col()
        .child(cap(
            format!("{} trials, kept or not: the count behind a result cannot shrink", v.trials),
            10.0,
            t::dim(),
        ))
        .child(row(
            vec![
                ("family".into(), 280.0),
                ("trials".into(), 60.0),
                ("worlds".into(), 120.0),
                ("best".into(), 0.0),
            ],
            true,
        ))
        .children(families.iter().map(|f| {
            let best = f.best.as_ref().map_or_else(String::new, |best| {
                format!(
                    "{} {} · sharpe {:.3} · return {:.3} · {} trades",
                    best.symbol, best.params, best.sharpe, best.total_return, best.trades
                )
            });
            row(
                vec![
                    (f.family.clone(), 280.0),
                    (f.trials.to_string(), 60.0),
                    (f.worlds.join(" "), 120.0),
                    (best, 0.0),
                ],
                false,
            )
        }))
        .children(families.iter().filter(|f| f.curve.len() >= 2).map(curve))
        .into_any_element()
}

/// A family's best against luck as its tries add up (plan V5): a bar a try, as high as the
/// chance the best beats what luck gives the best of that many; green where it is 95% or
/// more. The same best falls as tries pile up: every variant counts.
fn curve(f: &Family) -> gpui::Div {
    let points = &f.curve;
    let last = points.last().and_then(|p| p.deflated);
    div()
        .pt(px(10.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(cap(
            format!(
                "{} · the best against luck over {} tries · now {}",
                f.family,
                points.len(),
                last.map_or("—".to_owned(), |d| format!("{:.0}%", d * 100.0))
            ),
            9.0,
            t::dim(),
        ))
        .child(div().h(px(48.)).flex().items_end().gap(px(1.)).children(points.iter().map(|p| {
            let d = p.deflated;
            let colour = match d {
                Some(d) if d >= 0.95 => t::up_c(),
                Some(_) => t::acc_hi(),
                None => t::c(0.15),
            };
            div().w(px(6.)).h(relative(d.unwrap_or(0.04).clamp(0.04, 1.0) as f32)).bg(colour)
        })))
}

fn evals(v: &Evals) -> AnyElement {
    let all = &v.evals;
    if all.is_empty() {
        return empty(
            "NO EVALS YET",
            "Each LLM function has golden cases; an eval runs them on a model and records what passed, the cost and the time.",
            "norsty eval golden --on 4b",
        );
    }
    // Each report: model → its golden cases passed, cost, time and the functions that failed;
    // the report's shape is the eval's own.
    let models: Vec<(String, Value)> = all
        .iter()
        .filter_map(|e| e.report.as_object())
        .flat_map(|r| r.iter().map(|(m, v)| (m.clone(), v.clone())))
        .collect();
    div()
        .flex()
        .flex_col()
        .child(cap("golden cases of every LLM function, by model", 10.0, t::dim()))
        .child(row(
            vec![
                ("model".into(), 120.0),
                ("passed".into(), 90.0),
                ("cost".into(), 90.0),
                ("seconds".into(), 90.0),
                ("failed".into(), 0.0),
            ],
            true,
        ))
        .children(models.iter().map(|(model, r)| {
            let failed: Vec<String> = r["functions"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, f)| f["failed"].as_array().is_some_and(|a| !a.is_empty()))
                .map(|(name, f)| format!("{name} ({})", f["failed"].as_array().map_or(0, Vec::len)))
                .collect();
            row(
                vec![
                    (model.clone(), 120.0),
                    (format!("{} / {}", r["passed"], r["cases"]), 90.0),
                    (format!("${:.2}", r["usd"].as_f64().unwrap_or(0.0)), 90.0),
                    (format!("{:.0}", r["seconds"].as_f64().unwrap_or(0.0)), 90.0),
                    (failed.join(", "), 0.0),
                ],
                false,
            )
        }))
        .into_any_element()
}

fn memory(v: &Memory) -> AnyElement {
    let facts = &v.facts;
    if facts.is_empty() {
        return empty(
            "MEMORY IS EMPTY",
            "The agents' memory keeps facts with when each became true and when it became known; the auditor writes its lessons here.",
            "norsty run think SYMBOL",
        );
    }
    div()
        .flex()
        .flex_col()
        .child(cap(
            "facts known now; each keeps when it became true and when it became known",
            10.0,
            t::dim(),
        ))
        .child(row(
            vec![
                ("scope".into(), 120.0),
                ("subject".into(), 140.0),
                ("key".into(), 140.0),
                ("source".into(), 140.0),
                ("text".into(), 0.0),
            ],
            true,
        ))
        .children(facts.iter().map(|f| {
            row(
                vec![
                    (f.scope.clone(), 120.0),
                    (f.subject.clone(), 140.0),
                    (f.key.clone(), 140.0),
                    (f.source.clone(), 140.0),
                    (f.text.chars().take(160).collect(), 0.0),
                ],
                false,
            )
        }))
        .into_any_element()
}

fn ladder(p: &mut Page) -> AnyElement {
    let answer = p.read::<Ladder>("ladder");
    let body: AnyElement = if let Some(e) = p.failed("ladder") {
        cap(e.to_string(), 11.0, t::down_c()).into_any_element()
    } else if let Some(v) = answer {
        let rows = rows_of(&v);
        let n = v.time.len();
        let one = rows.iter().find(|r| (r.box_pct - 1.0).abs() < 1e-9).map(|r| r.text.clone());
        let tail = one.map(|t| {
            let words: Vec<&str> = t.split(' ').collect();
            words[words.len().saturating_sub(24)..].join(" ")
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(tail.map(|t| {
                div().flex().gap(px(10.)).child(cap("1% · SEQUENCE", 9.0, t::dim())).child(num(
                    format!("… {t}"),
                    12.0,
                    t::text(),
                ))
            }))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(6.))
                    .children(rows.iter().map(|r| band_row(r, n))),
            )
            .child(cap(
                "every column a band over the bars it took: X light, O dark, brighter the longer",
                9.5,
                t::faint(),
            ))
            .into_any_element()
    } else {
        cap("reading the chart at nine boxes…", 11.0, t::dim()).into_any_element()
    };
    body
}

/// One research tool of the Agents section's Tools tab, by its `norsty data` view: the
/// tools that run something on the open symbol keep their own state; the others are read
/// once a visit (the ladder follows the symbol).
pub(super) fn tool(p: &mut Page, ask: &'static str, cx: &mut Context<Page>) -> AnyElement {
    let sym = p.h(cx).symbol.clone();
    match ask {
        "search" => return super::search::search(p, cx),
        "scenarios" => return super::scenarios::scenarios(p, cx),
        "sim" => return super::sim::simulation(p, cx),
        "shadow" => return super::shadow::shadow(p, cx),
        _ => {}
    }
    let key = if ask == "ladder" { format!("ladder:{sym}") } else { ask.to_owned() };
    if p.strs.get("tool_for").map(String::as_str) != Some(key.as_str()) && !p.busy(ask) {
        p.strs.insert("tool_for", key);
        p.data.remove(ask);
        let args = if ask == "ladder" { vec!["ladder".into(), sym] } else { vec![ask.to_owned()] };
        p.fetch(ask, args, cx);
    }
    if ask == "ladder" {
        return ladder(p);
    }
    let shown = match ask {
        // The atlas report's shape is the atlas run's own (norsty_proto keeps it JSON).
        "atlas" => p.got(ask).map(atlas),
        "ledger" => p.read::<Ledger>(ask).map(|v| ledger(&v)),
        "evals" => p.read::<Evals>(ask).map(|v| evals(&v)),
        _ => p.read::<Memory>(ask).map(|v| memory(&v)),
    };
    if let Some(e) = p.failed(ask) {
        return cap(e.to_string(), 11.0, t::down_c()).into_any_element();
    }
    shown.unwrap_or_else(|| cap("reading…", 11.0, t::dim()).into_any_element())
}
