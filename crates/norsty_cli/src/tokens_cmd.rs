//! `norsty tokens SYMBOL` and `norsty grep PATTERN`: a chart as its token string,
//! and a regular expression over the token strings of many symbols. A match is known at the
//! last bar of its last column, which is the date printed with it. Read only.

use norsty_pnf::sequence::{Sequence, Token, record};
use norsty_pnf::{Method, ScaleKind};
use serde_json::json;

#[derive(Debug, clap::Args)]
pub struct TokensArgs {
    symbol: String,
    /// The box in percent (log scale).
    #[arg(long = "box", default_value_t = 1.0)]
    box_pct: f64,
    #[arg(long, default_value_t = 3)]
    reversal: i64,
    #[arg(long)]
    from: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct GrepArgs {
    /// A regular expression over the letters (`Xm> Os< Xl>`: kind, length s/m/l/h, mark),
    /// or over the full tokens with `--tokens` (`X7> O3< X8>`).
    pattern: String,
    /// The symbols; the download's universe when none are given.
    #[arg(long, value_delimiter = ',')]
    symbols: Vec<String>,
    #[arg(long = "box", default_value_t = 1.0)]
    box_pct: f64,
    #[arg(long, default_value_t = 3)]
    reversal: i64,
    /// Search the full tokens instead of the letters.
    #[arg(long)]
    tokens: bool,
    /// Only matches that end in one of the last N columns (setups standing now).
    #[arg(long)]
    last: Option<usize>,
}

/// The sequence of a symbol's daily chart and the dates of its bars.
fn sequence_of(
    store: &norsty_data::Store,
    symbol: &str,
    box_pct: f64,
    reversal: i64,
    from: Option<&str>,
) -> anyhow::Result<(Sequence, Vec<i64>)> {
    let bars = store.bars(
        symbol,
        "1d",
        from,
        None,
        None,
        norsty_data::SessionSel::Rth,
        norsty_data::Adjust::Split,
    )?;
    anyhow::ensure!(!bars.c.is_empty(), "no daily bars of {symbol} in the store");
    let series = norsty_pnf::Series { close: &bars.c, high: None, low: None, open: None };
    let chart = norsty_pnf::build(series, box_pct, reversal, Method::Close, ScaleKind::Pct)?;
    Ok((Sequence::of(&chart), bars.t))
}

fn date(times: &[i64], bar: usize) -> String {
    times
        .get(bar)
        .and_then(|t| jiff::Timestamp::from_second(*t).ok())
        .map(|ts| ts.to_zoned_datetime(jiff::tz::TimeZone::UTC).date().to_string())
        .unwrap_or_default()
}

fn store() -> anyhow::Result<norsty_data::Store> {
    Ok(norsty_data::Store::open(norsty_core::config::Settings::load().data)?)
}

pub fn tokens_cmd(args: &TokensArgs) -> anyhow::Result<()> {
    let symbol = args.symbol.to_uppercase();
    let (g, times) =
        sequence_of(&store()?, &symbol, args.box_pct, args.reversal, args.from.as_deref())?;
    let first = g.tokens.first().map_or_else(String::new, |t| date(&times, t.i0));
    let header = format!("{symbol} {}%x{} close from {first}", args.box_pct, args.reversal);
    print!("{}", record(&header, &g));
    Ok(())
}

pub fn grep_cmd(args: &GrepArgs) -> anyhow::Result<()> {
    let re = regex::Regex::new(&args.pattern)?;
    let store = store()?;
    let symbols: Vec<String> = if args.symbols.is_empty() {
        let layout =
            norsty_ingest::layout::Layout::new(&norsty_core::config::Settings::load().data);
        norsty_ingest::meta::universe(&layout)?
    } else {
        args.symbols.iter().map(|s| s.to_uppercase()).collect()
    };
    let mut found = 0usize;
    for symbol in &symbols {
        let Ok((g, times)) = sequence_of(&store, symbol, args.box_pct, args.reversal, None) else {
            continue;
        };
        let words: Vec<String> = g
            .tokens
            .iter()
            .map(|t: &Token| if args.tokens { t.text() } else { t.letter() })
            .collect();
        // Where each token starts in the joined text, to turn a match back into columns.
        let mut starts = Vec::with_capacity(words.len());
        let mut at = 0usize;
        for w in &words {
            starts.push(at);
            at += w.len() + 1;
        }
        let text = words.join(" ");
        for m in re.find_iter(&text) {
            let first = starts.partition_point(|s| *s <= m.start()).saturating_sub(1);
            let last = starts.partition_point(|s| *s < m.end()).saturating_sub(1);
            if args.last.is_some_and(|n| last + n < g.tokens.len()) {
                continue;
            }
            found += 1;
            println!(
                "{}",
                json!({
                    "symbol": symbol,
                    "columns": [first, last],
                    "match": m.as_str(),
                    "known_at": date(&times, g.tokens[last].i1),
                })
            );
        }
    }
    eprintln!("{found} matches in {} symbols", symbols.len());
    Ok(())
}
