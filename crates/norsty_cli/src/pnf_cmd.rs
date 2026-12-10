//! `norsty pnf SYMBOL`: a Point & Figure chart from the local store, its last columns as
//! text or JSON. The chart is built only from bars the store holds, so nothing here reads
//! past the newest stored bar.

use norsty_pnf::{Method, ScaleKind};

#[derive(Debug, clap::Args)]
pub struct Args {
    symbol: String,
    /// The bars: 1d (default) or an intraday timeframe the store holds (1m, 5m, 15m, 1h).
    #[arg(long, default_value = "1d")]
    tf: String,
    /// The box: a percentage (`1` = 1 %, log scale) unless `--points` is given.
    #[arg(long = "box", default_value_t = 1.0)]
    box_size: f64,
    /// The box is in price points (arithmetic scale), not a percentage.
    #[arg(long)]
    points: bool,
    #[arg(long, default_value_t = 3)]
    reversal: i64,
    /// close, hl, lh or ohlc (book ch. 2).
    #[arg(long, default_value = "hl")]
    method: String,
    /// Bars from this day (YYYY-MM-DD) on.
    #[arg(long)]
    from: Option<String>,
    #[arg(long, default_value_t = 20)]
    last: usize,
    /// Also list the signals and patterns of chapter 3, with the bar each became known.
    #[arg(long)]
    signals: bool,
    /// Also list the main 45° trend lines of chapter 4, when each was drawn and broken.
    #[arg(long)]
    lines: bool,
    /// Also list the price targets of chapter 5 with their stages and risk:reward.
    #[arg(long)]
    counts: bool,
    #[arg(long)]
    json: bool,
}

pub fn run(args: &Args) -> anyhow::Result<()> {
    let settings = norsty_core::config::Settings::load();
    let store = norsty_data::Store::open(&settings.data)?;
    let symbol = args.symbol.to_uppercase();
    let bars = store.bars(
        &symbol,
        &args.tf,
        args.from.as_deref(),
        None,
        None,
        norsty_data::SessionSel::Rth,
        norsty_data::Adjust::Split,
    )?;
    anyhow::ensure!(
        !bars.c.is_empty(),
        "no {} bars of {symbol} in {}",
        args.tf,
        settings.data.display()
    );
    let method = Method::parse(&args.method)
        .ok_or_else(|| anyhow::anyhow!("--method close|hl|lh|ohlc, not {}", args.method))?;
    let (scale, box_size) = if args.points {
        (ScaleKind::Fixed, args.box_size)
    } else {
        (ScaleKind::Pct, args.box_size)
    };
    let series = norsty_pnf::construction::Series {
        close: &bars.c,
        high: Some(&bars.h),
        low: Some(&bars.l),
        open: Some(&bars.o),
    };
    let chart = norsty_pnf::build(series, box_size, args.reversal, method, scale)?;
    let events = if args.signals || args.lines || args.counts {
        norsty_pnf::patterns::find(&chart, &norsty_pnf::patterns::Rules::default())
    } else {
        Vec::new()
    };
    let lines =
        if args.lines { norsty_pnf::trendlines::main_lines(&chart, &events) } else { Vec::new() };
    let when = |bar: usize| bars.t.get(bar).map(ToString::to_string).unwrap_or_default();
    let targets = if args.counts { norsty_pnf::counts::find(&chart, &events) } else { Vec::new() };
    let skip = chart.columns.len().saturating_sub(args.last);
    let columns: Vec<serde_json::Value> = chart
        .columns
        .iter()
        .skip(skip)
        .map(|column| {
            serde_json::json!({
                "kind": column.kind.as_str(),
                "boxes": column.size(),
                "low": chart.scale.price(column.lo),
                "high": chart.scale.price(column.hi),
                "from": bars.t.get(column.i0).map(ToString::to_string),
                "to": bars.t.get(column.i1).map(ToString::to_string),
            })
        })
        .collect();
    if args.json {
        let out = serde_json::json!({
            "symbol": symbol, "tf": args.tf, "box": args.box_size, "points": args.points,
            "reversal": args.reversal, "method": method.as_str(),
            "bars": bars.c.len(), "columns_total": chart.columns.len(), "columns": columns,
            "counts": targets.iter().map(|k| serde_json::json!({
                "measure": k.measure, "side": k.side, "column": k.column,
                "target": chart.scale.price(k.target), "entry": chart.scale.price(k.entry),
                "stops": k.stops.map(|s| chart.scale.price(s)),
                "reward_to_risk": k.reward_to_risk(&chart.scale), "impossible": k.impossible(&chart.scale),
                "established_at": when(k.established), "activated_at": k.activated.map(when),
                "achieved_at": k.achieved.map(when), "negated_at": k.negated.map(when),
            })).collect::<Vec<_>>(),
            "lines": lines.iter().map(|l| serde_json::json!({
                "trend": l.trend, "column": l.column, "price": chart.scale.price(l.level),
                "drawn_at": when(l.drawn), "touches": l.touches,
                "broken_at": l.broken.map(|b| when(b.bar)),
            })).collect::<Vec<_>>(),
            "signals": events.iter().map(|e| serde_json::json!({
                "pattern": e.pattern, "side": e.side, "column": e.column,
                "price": chart.scale.price(e.level),
                "known_at": bars.t.get(e.bar).map(ToString::to_string),
                "context": e.context, "triangle": e.triangle, "resistance_left": e.resistance_left,
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    let unit = if args.points { "" } else { "%" };
    println!(
        "{symbol} {} {}{unit} x {} {}: {} bars, {} columns",
        args.tf,
        args.box_size,
        args.reversal,
        method.as_str(),
        bars.c.len(),
        chart.columns.len()
    );
    for column in &columns {
        println!(
            "  {} {:>3}  {:>10.2} .. {:<10.2}  {} .. {}",
            column["kind"].as_str().unwrap_or(""),
            column["boxes"],
            column["low"].as_f64().unwrap_or(0.0),
            column["high"].as_f64().unwrap_or(0.0),
            column["from"].as_str().unwrap_or(""),
            column["to"].as_str().unwrap_or("")
        );
    }
    for k in &targets {
        let stage = match (k.achieved, k.negated, k.activated) {
            (Some(b), _, _) => format!("achieved {}", when(b)),
            (None, Some(b), _) => format!("negated {}", when(b)),
            (None, None, Some(b)) => format!("active since {}", when(b)),
            (None, None, None) => "not active".to_owned(),
        };
        let [first, second] = k.reward_to_risk(&chart.scale);
        println!(
            "  {:?} count {:?} to {:.2} from column {}, established {}, {stage}, reward:risk {first:.1} / {second:.1}",
            k.side,
            k.measure,
            chart.scale.price(k.target),
            k.column,
            when(k.established),
        );
    }
    for line in &lines {
        println!(
            "  {:?} line from {:.2} (column {}), drawn {}, {} touches, {}",
            line.trend,
            chart.scale.price(line.level),
            line.column,
            when(line.drawn),
            line.touches,
            line.broken
                .map_or_else(|| "standing".to_owned(), |b| format!("broken {}", when(b.bar)))
        );
    }
    for event in events.iter().filter(|_| args.signals) {
        println!(
            "  {:?} {:?} at {:.2} in column {}, known {}",
            event.side,
            event.pattern,
            chart.scale.price(event.level),
            event.column,
            bars.t.get(event.bar).map(ToString::to_string).unwrap_or_default()
        );
    }
    Ok(())
}
