//! `norsty dsl check|fmt|show|grammar|run FILE` (plan R2): Norsty Lisp on the command line.
//! `run FILE SYMBOL...` backtests a program on the local store as `norsty backtest` does
//! (splits as they became known, Alpaca's fees), one JSON line a symbol.
//! `check` answers JSON (the program, or every error with its place, what was expected and a
//! hint: what an agent reads); `fmt` prints the canonical text (`--write` puts it back);
//! `show` prints it highlighted; `grammar` prints the grammar.

use std::io::IsTerminal;
use std::path::PathBuf;

use serde_json::json;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// check | fmt | show | grammar
    what: String,
    /// A `.nrs` program.
    file: Option<PathBuf>,
    /// `fmt`: write the canonical text back to the file.
    #[arg(long)]
    write: bool,
    /// `run`: the symbols.
    symbols: Vec<String>,
    /// `run`: bars from this day (YYYY-MM-DD) on.
    #[arg(long)]
    from: Option<String>,
    /// `run`: the decisions too.
    #[arg(long)]
    decisions: bool,
}

/// A program's backtest on one symbol of the local store.
pub fn backtest(
    text: &str,
    symbol: &str,
    from: Option<&str>,
) -> anyhow::Result<norsty_backtest::Report> {
    let program = norsty_dsl::compile(text)
        .map_err(|e| anyhow::anyhow!("{}", norsty_dsl::render(text, &e)))?;
    let (data, _) = crate::backtest_cmd::load(&symbol.to_uppercase(), from)?;
    let input =
        norsty_backtest::Input { bars: &data.bars, times: &data.times, splits: &data.splits };
    Ok(norsty_backtest::run(program, input, &norsty_backtest::Config::default())?)
}

fn read(args: &Args) -> anyhow::Result<(PathBuf, String)> {
    let path = args.file.clone().ok_or_else(|| anyhow::anyhow!("name a .nrs file"))?;
    let text = std::fs::read_to_string(&path)?;
    Ok((path, text))
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    match args.what.as_str() {
        "grammar" => print!("{}", norsty_dsl::GRAMMAR),
        "check" => {
            let (_, text) = read(args)?;
            match norsty_dsl::parse(&text) {
                Ok(program) => println!("{}", json!({ "ok": true, "program": program })),
                Err(errors) => {
                    println!("{}", json!({ "ok": false, "errors": errors }));
                    eprint!("{}", norsty_dsl::render(&text, &errors));
                    std::process::exit(1);
                }
            }
        }
        "fmt" => {
            let (path, text) = read(args)?;
            let tidy = norsty_dsl::canonical(&text).map_err(|e| anyhow::anyhow!("{e}"))?;
            if args.write {
                if tidy != text {
                    std::fs::write(&path, &tidy)?;
                }
            } else {
                print!("{tidy}");
            }
        }
        "show" => {
            let (_, text) = read(args)?;
            let tidy = norsty_dsl::canonical(&text).map_err(|e| anyhow::anyhow!("{e}"))?;
            if std::io::stdout().is_terminal() {
                print!("{}", norsty_dsl::highlight::ansi(&tidy));
            } else {
                print!("{tidy}");
            }
            if let Err(errors) = norsty_dsl::parse(&text) {
                eprint!("{}", norsty_dsl::render(&text, &errors));
            }
        }
        "run" => {
            let (_, text) = read(args)?;
            for symbol in &args.symbols {
                match backtest(&text, symbol, args.from.as_deref()) {
                    Ok(report) => {
                        let mut line = json!({ "symbol": symbol, "metrics": report.metrics, "trades": report.trades.len() });
                        if args.decisions {
                            line["decisions"] = json!(report.decisions);
                        }
                        println!("{line}");
                    }
                    Err(e) => println!("{}", json!({ "symbol": symbol, "error": e.to_string() })),
                }
            }
        }
        other => anyhow::bail!("norsty dsl check|fmt|show|grammar|run, not {other}"),
    }
    Ok(())
}
