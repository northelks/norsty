//! A strategy's Rust for reading, in steps ([`super::blocks`]), and the one edit the core makes:
//! a number of it, a setting's usual value or a constant. Only the user's own strategies
//! ([`super::own`]) are files that can be changed; the built-in ones are shown as built.

use norsty_backtest::strategies::{NoStrategy, known};
use norsty_proto::strategies::{CodeFile, Constant, Origin, StrategyCode, WriteArgs};

use super::own;

const STRATEGIES: &str = "crates/norsty_backtest/src/strategies";
const FUNCTIONS: &str = "crates/norsty_agents/src/functions";

/// What to try next with a strategy: the strategy, a title, the request.
const IDEAS: &[(&str, &str, &str)] = &[
    (
        "buy_and_hold",
        "Even out each quarter",
        "Even the parts out once a quarter instead of once a year, as a setting.",
    ),
    (
        "buy_and_hold",
        "Weigh by calm",
        "Give calm stocks more: weigh each by one over its volatility of the past quarter.",
    ),
    (
        "momentum",
        "Divide by risk",
        "Rank by the return divided by the stock's volatility over the same days.",
    ),
    (
        "momentum",
        "Keep a place longer",
        "Keep a held stock until it falls out of twice the top, to trade less.",
    ),
    (
        "momentum",
        "Cash in a falling market",
        "Hold nothing while the middle stock of the group is under its 200-day average.",
    ),
    (
        "first_half_hour",
        "Only on heavy volume",
        "Take a stock only when its first half hour trades more than usual.",
    ),
    (
        "first_half_hour",
        "Leave out the gap",
        "Measure the rise from today's open instead of yesterday's close.",
    ),
    (
        "steady_momentum",
        "Ask about each half",
        "Add the share of stocks at a new yearly low to the question.",
    ),
    (
        "steady_momentum",
        "Finer answers",
        "Let the function answer in quarters of the capital instead of full, half and cash.",
    ),
    (
        "judged_dips",
        "Sell the recovered",
        "Drop a stock in the month after it has made back its fall.",
    ),
    (
        "judged_dips",
        "Show the market too",
        "Give the function the state of the whole group beside the dips.",
    ),
];

/// A file of a strategy, cut into steps.
fn code_file(name: &str, path: String, text: String) -> CodeFile {
    CodeFile { blocks: super::blocks::blocks(name, &text), path, text }
}

/// `strategies.code`.
pub fn code(name: &str) -> anyhow::Result<StrategyCode> {
    let origin = own::origin(name);
    let folder = own::folder();
    let (own, ahead) = match origin {
        Origin::BuiltIn => {
            let text = known(name)?.code.to_owned();
            (code_file(name, format!("{STRATEGIES}/{name}.rs"), text), false)
        }
        Origin::Own | Origin::NotBuilt => {
            let path = own::file(name);
            let built = known(name).ok().map(|known| known.code);
            let text = match (std::fs::read_to_string(folder.join(&path)), built) {
                (Ok(now), _) => now,
                (Err(_), Some(built)) => built.to_owned(),
                (Err(_), None) => anyhow::bail!(NoStrategy::Unknown(name.to_owned())),
            };
            let ahead = built != Some(text.as_str());
            (code_file(name, path, text), ahead)
        }
    };
    let functions = known(name).map_or(&[][..], |known| known.functions);
    let asked = functions.iter().filter_map(|&name| {
        let card = norsty_agents::functions::card(name)?;
        Some(code_file(name, format!("{FUNCTIONS}/{name}.rs"), card.code.to_owned()))
    });
    let constants = constants(&own.text);
    let files: Vec<CodeFile> = std::iter::once(own).chain(asked).collect();
    let ideas = IDEAS.iter().filter(|idea| idea.0 == name);
    Ok(StrategyCode {
        name: name.to_owned(),
        constants,
        files,
        ideas: ideas.map(|(_, title, ask)| ((*title).to_owned(), (*ask).to_owned())).collect(),
        source: (origin != Origin::BuiltIn).then(|| folder.display().to_string()),
        ahead,
    })
}

/// The whole numbers `text` names at its top level.
fn constants(text: &str) -> Vec<Constant> {
    let mut before = "";
    let mut found = Vec::new();
    for line in text.lines() {
        let named = line.strip_prefix("const ").and_then(|rest| {
            let (name, value) = rest.strip_suffix(';')?.split_once(": usize = ")?;
            Some((name, value.parse().ok()?))
        });
        if let Some((name, value)) = named {
            let what = before.strip_prefix("/// ").unwrap_or_default().to_owned();
            found.push(Constant { name: name.to_owned(), value, what });
        }
        before = line;
    }
    found
}

/// The most a constant may be: no history is longer.
const MOST: usize = 5000;

/// `strategies.write`: the value after the setting's name in the strategy's `PARAMS`, or after
/// the constant's.
pub fn write(args: &WriteArgs) -> anyhow::Result<()> {
    let name = &args.strategy;
    anyhow::ensure!(
        own::origin(name) != Origin::BuiltIn,
        "{name} came with Norsty and stays as it is: norsty strategy new my_{name} --from {name}"
    );
    let params = known(name).map_or(&[][..], |known| known.params);
    let param = params.iter().find(|p| p.name == args.param);
    let (least, most, mark) = match param {
        Some(p) => (p.least, p.most, format!("Param::new(\"{}\", ", p.name)),
        None => (1, MOST, format!("\nconst {}: usize = ", args.param)),
    };
    anyhow::ensure!(
        (least..=most).contains(&args.value),
        "{} goes from {least} to {most}",
        args.param
    );
    let path = own::folder().join(own::file(name));
    let text = std::fs::read_to_string(&path)?;
    let start = text
        .find(&mark)
        .map(|at| at + mark.len())
        .ok_or_else(|| anyhow::anyhow!("{name} has no number {}", args.param))?;
    let digits = text[start..].bytes().take_while(u8::is_ascii_digit).count();
    anyhow::ensure!(digits > 0, "{} has no number in the source", args.param);
    let written = format!("{}{}{}", &text[..start], args.value, &text[start + digits..]);
    own::write_whole(&path, &written)?;
    Ok(())
}
