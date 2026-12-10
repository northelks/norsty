//! The paper stage against the mocked Alpaca API: nothing here reaches a real account.

use norsty_alpaca::mock::MockAlpaca;
use norsty_alpaca::trading::{AlpacaTrading, Auth};
use norsty_backtest::{Input, paper};
use norsty_orders::{AccountConf, Broker, Limits, OrderPath, Placed, Venue};
use norsty_pnf::patterns::{Event, Pattern, Side};
use norsty_pnf::{Bar, Method, ScaleKind};
use norsty_strategy::{ChartSpec, Ctx, Strategy};

struct Follow;

impl Strategy for Follow {
    fn name(&self) -> &str {
        "follow"
    }

    fn chart(&self) -> ChartSpec {
        ChartSpec { box_size: 1.0, reversal: 3, method: Method::Close, scale: ScaleKind::Fixed }
    }

    fn on_signal(&mut self, ctx: &mut Ctx<'_>, event: &Event) {
        if matches!(event.pattern, Pattern::Double | Pattern::Triple | Pattern::Multiple { .. }) {
            ctx.target(if event.side == Side::Buy { 1.0 } else { 0.0 });
        }
    }
}

fn bars(closes: &[f64]) -> Vec<Bar> {
    closes.iter().map(|&c| Bar { open: c, high: c, low: c, close: c }).collect()
}

#[tokio::test]
async fn a_close_plans_and_the_path_sends_once() {
    let dir = tempfile::tempdir().unwrap();
    let mock = MockAlpaca::start().await.unwrap();
    mock.set_price("TEST", 16.0);
    let limits = Limits {
        max_order_value: 5_000.0,
        max_position_value: 5_000.0,
        max_daily_loss: 500.0,
        max_orders_per_minute: 10,
        allowed_symbols: vec!["TEST".into()],
    };
    let path = OrderPath::new(
        AccountConf::new(dir.path(), "paper", Venue::Paper, limits),
        AlpacaTrading::new(&mock.url, Auth::None),
    )
    .unwrap();

    // A buy known at the last close (16 breaks 15): hold 1000 / 16 = 62 shares.
    let b = bars(&[10.0, 15.0, 12.0, 16.0]);
    let times = vec![100, 200, 300, 400];
    let input = Input { bars: &b, times: &times, splits: &[] };
    let plan = paper::plan(Follow, "test", input, 1000.0).unwrap().unwrap();
    assert_eq!((plan.target, plan.shares), (1.0, 62.0));
    assert_eq!(plan.stop, Some(11.0), "a box under the last O column");
    let sent = paper::act(&path, "follow@1", &plan, 0.0).await.unwrap();
    assert!(matches!(sent, Some(Placed::Sent(_))), "{sent:?}");
    // The same close again (a restart): the mock filled it, so nothing is sent; an order
    // still open would come back as the one the broker has (idempotent client ids).
    let again = paper::act(&path, "follow@1", &plan, 0.0).await.unwrap();
    assert!(matches!(again, None | Some(Placed::Existing(_))), "{again:?}");
    let held = path.broker().positions().await.unwrap();
    assert_eq!(held.iter().map(|p| p.qty).sum::<f64>(), 62.0);

    // Later a sell (11 breaks 12): the plan is flat and the path sells all.
    let b = bars(&[10.0, 15.0, 12.0, 16.0, 18.0, 14.0, 11.0]);
    let times = vec![100, 200, 300, 400, 500, 600, 700];
    let input = Input { bars: &b, times: &times, splits: &[] };
    let plan = paper::plan(Follow, "test", input, 1000.0).unwrap().unwrap();
    assert_eq!(plan.shares, 0.0);
    mock.set_price("TEST", 11.0);
    let sold = paper::act(&path, "follow@1", &plan, 0.0).await.unwrap();
    let Some(Placed::Sent(order)) = sold else { panic!("{sold:?}") };
    assert_eq!((order.qty, order.side), (62.0, norsty_orders::Side::Sell));
}
