//! Paper trading, expected against got: every order the strategy's newest decision led to,
//! the price the plan counted with beside the price it was filled at, and what the
//! difference cost. A test on history cannot show this; it is what paper is for.

use crate::data::{Order, OrderStatus};
use gpui::{AnyElement, Context, div, prelude::*, px};
use norsty_proto::paper::{OrderState, Plan, PlannedOrder};
use norsty_proto::strategies::StrategyRow;
use norsty_ui::format::fmt_px;
use norsty_ui::list::{Row, cell, col, list, rest, row};
use norsty_ui::theme::{self as t, num};

use super::super::page::Page;

/// How a planned order ended.
#[derive(Debug, Clone, PartialEq)]
enum Got {
    /// Filled whole, at this average price.
    Filled(f64),
    /// With the broker, not whole yet, or ended there without a whole fill.
    Broker(&'static str),
    /// Sent, but not in the broker's report, which holds only the newest orders.
    Unreported,
    /// Never sent, and why.
    Unsent(String),
}

fn got(planned: &PlannedOrder, orders: &[Order]) -> Got {
    match &planned.state {
        OrderState::Waiting { tries: 0 } => Got::Unsent("not sent yet".to_owned()),
        OrderState::Waiting { tries } => Got::Unsent(format!("failed {tries} times, waiting")),
        OrderState::Refused { why } => Got::Unsent(why.clone()),
        OrderState::Sent { id } => match orders.iter().find(|o| o.id == *id) {
            None => Got::Unreported,
            Some(Order { status: OrderStatus::Filled, fill_px: Some(price), .. }) => {
                Got::Filled(*price)
            }
            Some(order) => Got::Broker(order.status.label()),
        },
    }
}

/// What the fill cost against the plan's price, in dollars: above zero when a purchase was
/// dearer or a sale cheaper than counted.
fn cost(planned: &PlannedOrder, filled: f64) -> f64 {
    (filled - planned.price) * planned.qty
}

/// The whole plan's cost in dollars and in basis points of what was dealt; `None` while
/// nothing is filled.
fn total(plan: &Plan, orders: &[Order]) -> Option<(f64, f64)> {
    let (mut dollars, mut dealt) = (0.0, 0.0);
    for planned in &plan.orders {
        if let Got::Filled(price) = got(planned, orders) {
            dollars += cost(planned, price);
            dealt += (planned.price * planned.qty).abs();
        }
    }
    (dealt > 0.0).then(|| (dollars, dollars / dealt * 1e4))
}

fn cost_colour(dollars: f64) -> gpui::Hsla {
    if dollars > 0.0 { t::down_c() } else { t::up_c() }
}

fn order_row(planned: &PlannedOrder, orders: &[Order]) -> Row {
    let (word, colour) = if planned.qty > 0.0 {
        ("buy", t::up_c())
    } else if planned.qty < 0.0 {
        ("sell", t::down_c())
    } else {
        ("nothing", t::faint())
    };
    let none = || "—".to_owned();
    let (filled, difference, note) = match got(planned, orders) {
        Got::Filled(price) => {
            let dollars = cost(planned, price);
            let points = dollars / (planned.price * planned.qty).abs() * 1e4;
            (
                fmt_px(price),
                (format!("{} · {points:+.0} bp", t::money(dollars, true)), cost_colour(dollars)),
                "filled".to_owned(),
            )
        }
        Got::Broker(status) => (none(), (none(), t::faint()), status.to_lowercase()),
        Got::Unreported => {
            (none(), (none(), t::faint()), "older than the broker's report".to_owned())
        }
        Got::Unsent(why) => (none(), (none(), t::faint()), why),
    };
    row([
        cell(planned.symbol.clone(), t::text()),
        cell(format!("{word} {}", t::qty(planned.qty.abs())), colour),
        cell(fmt_px(planned.price), t::dim()),
        cell(filled, t::text()),
        cell(difference.0, difference.1),
        cell(planned.stop.map_or_else(none, fmt_px), t::dim()),
        cell(note, t::dim()),
    ])
}

/// What paper trading made of the strategy `name`.
pub(super) fn paper(p: &Page, open: &StrategyRow, cx: &Context<Page>) -> AnyElement {
    let hub = p.h(cx);
    let Some(status) = &hub.views.paper else {
        return norsty_ui::waiting("reading…").into_any_element();
    };
    let Some(plan) = status.plan.as_ref().filter(|plan| plan.strategy == open.name) else {
        return t::body(
            if open.functions.is_empty() {
                format!("It is not on paper. After a run on history: norsty paper on {} --capital N, then norsty run trade", open.name)
            } else {
                "It asks function agents: such a strategy runs on history only so far.".to_owned()
            },
            11.0,
            t::text_a(0.6),
        )
        .into_any_element();
    };
    let orders = &hub.world.orders;
    let capital =
        status.switch.as_ref().map(|s| format!(" · {} at work", t::money(s.capital, false)));
    let head = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(num(
            format!(
                "{} · {} · decided at the close of {}{}",
                plan.strategy,
                plan.settings,
                t::date(plan.decided),
                capital.unwrap_or_default()
            ),
            12.0,
            t::acc_hi(),
        ))
        .child(match total(plan, orders) {
            Some((dollars, points)) => num(
                format!(
                    "the fills came {} {} than the plan, {:.1} bp, the move since that close included",
                    t::money(dollars.abs(), false),
                    if dollars > 0.0 { "worse" } else { "better" },
                    points.abs()
                ),
                11.0,
                cost_colour(dollars),
            ),
            None => num("nothing is filled yet", 11.0, t::dim()),
        });
    let cols = [
        col("stock", 60.),
        col("order", 80.),
        col("expected", 74.),
        col("got", 70.),
        col("cost", 118.),
        col("stop", 70.),
        rest("what became of it"),
    ];
    let rows = plan.orders.iter().map(|planned| order_row(planned, orders));
    div().flex().flex_col().gap(px(12.)).child(head).child(list(&cols, rows)).into_any_element()
}
