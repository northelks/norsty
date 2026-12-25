//! What a strategy of one's own usually needs: `use norsty_backtest::prelude::*;`.

pub use std::sync::Arc;

pub use norsty_market::bars::Tf;
pub use norsty_market::signals::{mean_and_deviation, momentum, total_return, volatility};
pub use norsty_proto::functions::{Breadth, Dip, Dips, Picks, Posture};
pub use norsty_proto::strategies::Choice;

pub use crate::asked::Functions;
pub use crate::market::View;
pub use crate::portfolio::Strategy;
pub use crate::strategies::{ANY, Known, Param, Settings, new_month, new_year, on};
pub use crate::weights;
