//! The equity chart: a run's account over its days with the drawdown under it, beside the
//! account it is compared with.

use gpui::prelude::*;

/// Equity (top) and drawdown (bottom) from an equity series, through the chart core (K13).
pub fn equity(eq: Vec<f64>, bench: Option<(&str, Vec<f64>)>) -> impl IntoElement {
    let spec = crate::charts::plot::Chart::equity(
        &eq,
        bench.as_ref().map(|(name, ys)| (*name, ys.as_slice())),
        Vec::new(),
    );
    crate::charts::scene::chart(std::rc::Rc::new(spec), None)
}
