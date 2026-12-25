//! The user's own strategies: a folder with a small cargo package, `~/.norsty/strategies`
//! unless `NORSTY_STRATEGIES` or `strategies` in `norsty.toml` names another. Each strategy is a
//! file in its `src`. [`build`] makes a `norsty` of them and of this version's core, and from
//! then on the shipped `norsty` hands every command over to that one ([`hand_over`]).
//!
//! The user writes `src/*.rs` and may add dependencies; `main.rs`, `reference/` and the
//! `norsty_*` lines of `Cargo.toml` are written here.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use norsty_backtest::reference;
use norsty_backtest::strategies::{Known, built_in, known};
use norsty_proto::strategies::{Made, NewArgs, Origin, StrategyRow};

use crate::api::{conf, config};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The versions this program was built with, so the user's build takes the same.
const LOCK: &str = include_str!("../../../../Cargo.lock");
/// The packages of Norsty a strategy may use, beside the program itself.
const PACKAGES: [&str; 4] = ["norsty_backtest", "norsty_cli", "norsty_market", "norsty_proto"];
/// What a file of a strategy holds, as opposed to a module of helpers.
const MARK: &str = "pub const KNOWN: Known";
/// Files are modules, so these cannot be names.
const TAKEN: [&str; 40] = [
    "main", "lib", "as", "async", "await", "break", "const", "continue", "crate", "do", "dyn",
    "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl", "in", "let",
    "loop", "macro", "match", "mod", "move", "mut", "pub", "ref", "return", "static", "struct",
    "super", "test", "trait", "true", "type", "use",
];

const PATTERN: &str = r#"//! NAME: say here in a sentence what the idea is.

use norsty_backtest::prelude::*;

pub const KNOWN: Known = Known {
    name: "NAME",
    what: "Each month the stocks that rose most over the lookback",
    timeframes: &ANY,
    params: &PARAMS,
    functions: &[],
    code: include_str!("NAME.rs"),
    make: |bars, settings, _| Box::new(TYPE::new(bars, settings)),
};

pub const PARAMS: [Param; 2] = [
    Param::new("lookback", 100, (20, 250, 10), "Trading days the rise is measured over"),
    Param::new("top", 10, (1, 50, 1), "How many stocks to hold"),
];

#[derive(Debug)]
pub struct TYPE {
    timeframe: Tf,
    lookback: usize,
    top: usize,
}

impl TYPE {
    pub fn new(timeframe: Tf, settings: &Settings) -> Self {
        Self { timeframe, lookback: settings.get("lookback"), top: settings.get("top") }
    }
}

impl Strategy for TYPE {
    fn name(&self) -> &str {
        KNOWN.name
    }

    fn settings(&self) -> String {
        on(self.timeframe, format!("lookback={} top={}", self.lookback, self.top))
    }

    fn timeframe(&self) -> Tf {
        self.timeframe
    }

    fn decide(&mut self, today: &View<'_>) -> Option<Vec<Choice>> {
        // Once a month; any other day leaves the account alone.
        if !new_month(today) {
            return None;
        }
        // Every stock of the group that is old enough gets a score.
        let stocks: Vec<usize> = today.members().collect();
        let scores: Vec<Option<f64>> = stocks
            .iter()
            .map(|&stock| total_return(&today.day_closes(stock, self.lookback + 1)?))
            .collect();
        // The best ones share the capital, the others are named with nothing.
        let ranked = weights::top(&scores, stocks.len());
        Some(
            ranked
                .iter()
                .enumerate()
                .map(|(place, &i)| Choice {
                    symbol: today.symbol(stocks[i]).to_owned(),
                    score: scores[i],
                    weight: if place < self.top { 1.0 / self.top as f64 } else { 0.0 },
                    why: format!("place {} of {}", place + 1, ranked.len()),
                })
                .collect(),
        )
    }
}
"#;

/// `NORSTY_STRATEGIES=none`: only the strategies that came with Norsty.
fn switched_off() -> bool {
    config::env("NORSTY_STRATEGIES").is_some_and(|named| named == "none")
}

/// The folder of the user's own strategies, made or not.
#[must_use]
pub fn folder() -> PathBuf {
    if let Some(named) = config::env("NORSTY_STRATEGIES").filter(|named| named != "none") {
        return conf::expand(&named);
    }
    conf::conf().strategies().unwrap_or_else(|| {
        config::env("NORSTY_HOME")
            .map_or_else(|| conf::home().join(".norsty"), PathBuf::from)
            .join("strategies")
    })
}

/// The file of the user's strategy `name`, from the folder.
#[must_use]
pub fn file(name: &str) -> String {
    format!("src/{name}.rs")
}

/// Whole or not at all: this is the user's folder.
pub fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|now| now == text) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let part = path.with_extension("part");
    std::fs::write(&part, text)?;
    std::fs::rename(part, path)
}

/// The modules in the folder and whether each is a strategy, by name.
fn modules(folder: &Path) -> anyhow::Result<Vec<(String, bool)>> {
    let entries = match std::fs::read_dir(folder.join("src")) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut found = Vec::new();
    for entry in entries {
        let path = entry?.path();
        let name = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        if path.extension().is_some_and(|e| e == "rs") && name != "main" {
            let strategy = std::fs::read_to_string(&path)?.contains(MARK);
            found.push((name.to_owned(), strategy));
        }
    }
    found.sort();
    Ok(found)
}

/// Where `name` comes from, when there is such a strategy.
#[must_use]
pub fn origin(name: &str) -> Origin {
    if built_in(name) {
        Origin::BuiltIn
    } else if known(name).is_ok() {
        Origin::Own
    } else {
        Origin::NotBuilt
    }
}

/// The strategies in the folder that this program was not built with.
#[must_use]
pub fn not_built() -> Vec<StrategyRow> {
    if switched_off() {
        return Vec::new();
    }
    let modules = modules(&folder()).unwrap_or_else(|e| {
        eprintln!("{}: {e}", folder().display());
        Vec::new()
    });
    modules
        .into_iter()
        .filter(|(name, strategy)| *strategy && known(name).is_err())
        .map(|(name, _)| StrategyRow {
            name,
            what: "Not built yet".to_owned(),
            timeframes: Vec::new(),
            params: Vec::new(),
            functions: Vec::new(),
            origin: Origin::NotBuilt,
        })
        .collect()
}

fn check_name(name: &str) -> anyhow::Result<()> {
    let small = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    anyhow::ensure!(small, "{name}: a name is small letters, digits and _, such as calm_risers");
    anyhow::ensure!(!TAKEN.contains(&name), "{name} is a word of Rust: take another name");
    anyhow::ensure!(!built_in(name), "{name} came with Norsty: take another name");
    Ok(())
}

/// `calm_risers` as a type: `CalmRisers`.
fn type_name(name: &str) -> String {
    name.split('_')
        .map(|word| {
            let mut letters = word.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + letters.as_str()
            })
        })
        .collect()
}

/// The text of a built-in strategy as a file of its own under `name`.
fn copy_of(from: &Known, name: &str) -> anyhow::Result<String> {
    let made = from
        .code
        .lines()
        .find_map(|line| line.strip_prefix("pub struct ")?.split([' ', ';', '(']).next())
        .ok_or_else(|| anyhow::anyhow!("{} has no type to copy", from.name))?;
    let (given, params) = match (from.params, from.functions) {
        ([], _) => ("bars", "&[]"),
        (_, []) => ("bars, settings", "&PARAMS"),
        _ => ("bars, settings, functions", "&PARAMS"),
    };
    let taken = match (from.params, from.functions) {
        ([], _) => "bars, _, _",
        (_, []) => "bars, settings, _",
        _ => "bars, settings, functions",
    };
    let bars: Vec<String> = from.timeframes.iter().map(|t| format!("Tf::{t:?}")).collect();
    let text = from
        .code
        .replace("super::", "norsty_backtest::strategies::")
        .replace("crate::", "norsty_backtest::")
        .replace(&format!("\"{}\"", from.name), &format!("\"{name}\""));
    Ok(format!(
        "{text}
/// How Norsty finds this strategy.
pub const KNOWN: norsty_backtest::strategies::Known = norsty_backtest::strategies::Known {{
    name: \"{name}\",
    what: {what:?},
    timeframes: &[{bars}],
    params: {params},
    functions: &{functions:?},
    code: include_str!(\"{name}.rs\"),
    make: |{taken}| Box::new({made}::new({given})),
}};
",
        what = format!("{}, changed", from.what),
        bars = bars.join(", "),
        functions = from.functions,
    )
    .replace(
        "pub const KNOWN: norsty_backtest::strategies::Known = norsty_backtest::strategies::Known {",
        "pub const KNOWN: Known = Known {",
    )
    .replacen(
        "use norsty_backtest::portfolio::Strategy;",
        "use norsty_backtest::portfolio::Strategy;\nuse norsty_backtest::strategies::Known;",
        1,
    ))
}

/// `strategies.new`: the file of a new strategy, in a folder made ready for it.
pub fn new(args: &NewArgs) -> anyhow::Result<Made> {
    check_name(&args.name)?;
    let text = match args.from.as_deref() {
        Some(from) => {
            anyhow::ensure!(
                built_in(from),
                "{from} did not come with Norsty: copy its file in {} yourself",
                folder().join("src").display()
            );
            copy_of(known(from)?, &args.name)?
        }
        None => PATTERN.replace("NAME", &args.name).replace("TYPE", &type_name(&args.name)),
    };
    let folder = folder();
    let path = folder.join(file(&args.name));
    anyhow::ensure!(!path.exists(), "{} is there already", path.display());
    write_whole(&path, &text)?;
    prepare(&folder)?;
    Ok(Made { name: args.name.clone(), path: path.display().to_string() })
}

/// Where the user's build takes the packages of Norsty from: the released source of this
/// version, or a checkout on this machine named by `NORSTY_SOURCE`.
fn dependency(package: &str) -> String {
    config::env("NORSTY_SOURCE").map_or_else(
        || {
            let repository = env!("CARGO_PKG_REPOSITORY");
            format!("{package} = {{ git = \"{repository}\", tag = \"v{VERSION}\" }}")
        },
        |source| {
            let path = conf::expand(&source).join("crates").join(package);
            format!("{package} = {{ path = {:?} }}", path.display().to_string())
        },
    )
}

/// The manifest with the lines of Norsty's packages as they should be now; the rest is the
/// user's.
fn manifest(now: Option<String>) -> String {
    let Some(now) = now else {
        let packages: Vec<String> = PACKAGES.iter().map(|p| dependency(p)).collect();
        return format!(
            "# Your strategies. Add what they need under [dependencies]; the norsty_ lines are kept\n\
             # current by `norsty strategy build`.\n\
             [package]\nname = \"norsty\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n\
             [dependencies]\n{}\n\n[profile.release]\ncodegen-units = 16\n\n[workspace]\n",
            packages.join("\n")
        );
    };
    let line = |line: &str| {
        let name = line.split_once('=').map(|(name, _)| name.trim());
        name.filter(|name| PACKAGES.contains(name)).map_or_else(|| line.to_owned(), dependency)
    };
    now.lines().map(|l| line(l) + "\n").collect()
}

/// Writes what the folder needs beside the strategies.
fn prepare(folder: &Path) -> anyhow::Result<()> {
    let modules = modules(folder)?;
    let cargo = folder.join("Cargo.toml");
    let now = match std::fs::read_to_string(&cargo) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    write_whole(&cargo, &manifest(now))?;
    let lock = folder.join("Cargo.lock");
    if !lock.exists() {
        write_whole(&lock, LOCK)?;
    }
    let ignore = folder.join(".gitignore");
    if !ignore.exists() {
        write_whole(&ignore, "/target\n/bin\n/reference\n")?;
    }
    let mut main = String::from(
        "//! Written by `norsty strategy build` from the files beside it; changes here are lost.\n\n",
    );
    for (name, _) in &modules {
        writeln!(main, "mod {name};")?;
    }
    main += "\nstatic OWN: &[norsty_backtest::strategies::Known] = &[\n";
    for (name, _) in modules.iter().filter(|(_, strategy)| *strategy) {
        writeln!(main, "    {name}::KNOWN,")?;
    }
    main +=
        "];\n\nfn main() -> impl std::process::Termination {\n    norsty_cli::run_with(OWN)\n}\n";
    write_whole(&folder.join("src/main.rs"), &main)?;
    for (name, text) in reference::FILES {
        write_whole(&folder.join("reference").join(name), text)?;
    }
    Ok(())
}

/// The user's program and the version of Norsty it was built with.
fn built(folder: &Path) -> (PathBuf, PathBuf) {
    (folder.join("bin/norsty"), folder.join("bin/version"))
}

/// `cargo`, from the PATH or where rustup puts it.
fn cargo() -> PathBuf {
    let on_path = std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("cargo").is_file()));
    let own = conf::home().join(".cargo/bin/cargo");
    if !on_path && own.is_file() { own } else { "cargo".into() }
}

/// `norsty strategy build`: the program with the strategies of the folder. The one built
/// before stays in use until the new one has started and knows them all.
pub fn build() -> anyhow::Result<Vec<String>> {
    let folder = folder();
    let modules = modules(&folder)?;
    let strategies: Vec<String> =
        modules.into_iter().filter(|(_, strategy)| *strategy).map(|(name, _)| name).collect();
    let (program, version) = built(&folder);
    if strategies.is_empty() {
        anyhow::ensure!(
            program.exists(),
            "no strategies in {}: norsty strategy new NAME makes the first",
            folder.join("src").display()
        );
        // The last one is gone: the shipped program goes on alone.
        std::fs::remove_file(program)?;
        return Ok(strategies);
    }
    for name in &strategies {
        check_name(name)?;
    }
    prepare(&folder)?;
    let target = folder.join("target");
    let status = Command::new(cargo())
        .current_dir(&folder)
        .args(["build", "--release", "--target-dir"])
        .arg(&target)
        .status()
        .map_err(|e| anyhow::anyhow!("cargo did not start ({e}): install Rust from rustup.rs"))?;
    anyhow::ensure!(status.success(), "it does not build: the program in use stays as it was");

    let made = target.join("release/norsty");
    let listed = Command::new(&made).args(["call", "strategies.list"]).output()?;
    anyhow::ensure!(
        listed.status.success(),
        "the new program does not start: {}",
        String::from_utf8_lossy(&listed.stderr).trim()
    );
    let rows: Vec<StrategyRow> = serde_json::from_slice(&listed.stdout)?;
    if let Some(row) = rows.iter().find(|row| row.origin == Origin::NotBuilt) {
        anyhow::bail!("{}: the name in its KNOWN is not the file's", file(&row.name));
    }
    std::fs::create_dir_all(folder.join("bin"))?;
    // A new file in the old one's place: a program that runs keeps its own.
    let part = program.with_extension("part");
    std::fs::copy(&made, &part)?;
    std::fs::rename(part, program)?;
    write_whole(&version, VERSION)?;
    Ok(strategies)
}

/// Goes on as the user's program, when there is one built with this version. Comes back
/// when there is none.
pub fn hand_over() {
    use std::os::unix::process::CommandExt;

    if switched_off() {
        return;
    }
    let (program, version) = built(&folder());
    if !program.is_file() {
        return;
    }
    if std::fs::read_to_string(version).is_ok_and(|with| with == VERSION) {
        // It returns only when it could not start the program.
        let error = Command::new(&program).args(std::env::args_os().skip(1)).exec();
        eprintln!("{}: {error}; going on without your strategies", program.display());
    } else {
        eprintln!(
            "your strategies were built with another version of Norsty and are left out: \
             norsty strategy build"
        );
    }
}
