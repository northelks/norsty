//! A strategy's tries in the ledger: every run of it, and what the best is worth against luck
//! as they add up.

use gpui::{AnyElement, div, prelude::*, px, relative};
use norsty_proto::research::{Family, Ledger};
use norsty_ui::kv;
use norsty_ui::theme::{self as t, cap};

use super::super::page::Page;

/// A family's best against luck as its tries add up: a bar a try, as high as the chance the
/// best beats what luck gives the best of that many; green where it is 95% or more. The same
/// best falls as tries pile up: every variant counts.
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

/// The tries of the strategy `name`.
pub(super) fn family<'a>(ledger: &'a Ledger, name: &str) -> Option<&'a Family> {
    ledger.families.iter().find(|f| f.family.strip_prefix("daily/") == Some(name))
}

/// The tries of `name`, read anew after each run.
pub(super) fn tries(p: &Page, name: &str) -> AnyElement {
    let Some(ledger) = p.read::<Ledger>("ledger") else {
        let word = p.failed("ledger").unwrap_or("reading…").to_owned();
        return norsty_ui::waiting(word).into_any_element();
    };
    let of_all = format!("{} tries of every strategy; a try cannot be taken back", ledger.trials);
    let Some(f) = family(&ledger, name) else {
        return t::body(format!("Not tried yet · {of_all}"), 11.0, t::text_a(0.6))
            .into_any_element();
    };
    div()
        .flex()
        .flex_col()
        .child(
            div().flex().gap(px(28.)).child(kv("tries", f.trials.to_string(), t::text())).children(
                f.best.as_ref().map(|best| {
                    div()
                        .flex()
                        .gap(px(28.))
                        .child(kv("best settings", best.params.clone(), t::text()))
                        .child(kv("on", best.symbol.clone(), t::text()))
                        .child(kv(
                            "its return",
                            t::pct(best.total_return, 1),
                            t::updown(best.total_return),
                        ))
                        .child(kv("trades", best.trades.to_string(), t::text()))
                }),
            ),
        )
        .when(f.curve.len() >= 2, |d| d.child(curve(f)))
        .child(div().pt(px(8.)).child(cap(of_all, 9.5, t::faint())))
        .into_any_element()
}
