//! `cargo xtask boundary` (plan 13.13), the Terminal's twin of `norsty`'s own: the platform
//! knows no broker, and neither does its window. A crate of this workspace may depend on a
//! broker crate (`norsty_alpaca`) only optionally, behind a feature named after the
//! broker that turns it on (`alpaca = ["dep:norsty_alpaca"]`). Dev-dependencies are
//! free.
//! `norsty_ui` is held tighter: of this repository it knows only `norsty_market` (bars and
//! New York time).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

fn manifest(path: &Path) -> Result<toml::Table> {
    let text = std::fs::read_to_string(path).with_context(|| path.display().to_string())?;
    text.parse::<toml::Table>().with_context(|| path.display().to_string())
}

/// The manifests of the folders right under `dir` that have one.
fn manifests(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| dir.display().to_string())? {
        let path = entry?.path().join("Cargo.toml");
        if path.is_file() {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// The broker crates of the core, by name, and the feature named after each.
const BROKERS: &[(&str, &str, &str)] = &[("norsty_alpaca", "alpaca", "crates/norsty_alpaca")];

/// Broker crate names to their feature (`norsty_alpaca` to `alpaca`); each must exist.
fn brokers(norsty: &Path) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    for (name, feature, folder) in BROKERS {
        let path = norsty.join(folder).join("Cargo.toml");
        let table = manifest(&path)?;
        let found = table
            .get("package")
            .and_then(|package| package.get("name"))
            .and_then(toml::Value::as_str)
            .with_context(|| format!("{}: no package name", path.display()))?;
        if found != *name {
            bail!("{}: the package is {found}, not {name}", path.display());
        }
        out.insert((*name).to_string(), (*feature).to_string());
    }
    Ok(out)
}

fn check(path: &Path, table: &toml::Table, brokers: &BTreeMap<String, String>) -> Vec<String> {
    let mut out = Vec::new();
    let features = table.get("features").and_then(toml::Value::as_table);
    for section in ["dependencies", "build-dependencies"] {
        let Some(dependencies) = table.get(section).and_then(toml::Value::as_table) else {
            continue;
        };
        for (name, spec) in dependencies {
            let Some(folder) = brokers.get(name) else {
                continue;
            };
            let optional = spec.get("optional").and_then(toml::Value::as_bool) == Some(true);
            let wanted = format!("dep:{name}");
            let gated = features
                .and_then(|features| features.get(folder))
                .and_then(toml::Value::as_array)
                .is_some_and(|list| {
                    list.iter().any(|value| value.as_str() == Some(wanted.as_str()))
                });
            if !optional || !gated {
                out.push(format!(
                    "{}: [{section}] {name} must be optional and turned on only by the `{folder}` feature (`{folder} = [\"{wanted}\"]`)",
                    path.display()
                ));
            }
        }
    }
    out
}

/// The crates of this repository that the graphics crate depends on and may not.
fn own_crates(table: &toml::Table) -> Vec<String> {
    ["dependencies", "build-dependencies"]
        .iter()
        .filter_map(|section| table.get(*section).and_then(toml::Value::as_table))
        .flat_map(toml::Table::keys)
        .filter(|name| name.starts_with("norsty") || name.starts_with("nt_"))
        .filter(|name| *name != "norsty_market")
        .cloned()
        .collect()
}

pub fn run(repo: &Path, norsty: &Path) -> Result<()> {
    let brokers = brokers(norsty).context("the brokers of the sibling `norsty` checkout")?;
    let ui_path = norsty.join("crates/norsty_ui/Cargo.toml");
    let ui = own_crates(&manifest(&ui_path)?);
    if !ui.is_empty() {
        bail!(
            "norsty_ui may know only norsty_market of this repository, but depends on {}",
            ui.join(", ")
        );
    }
    let mut broken = Vec::new();
    let mut seen = 0;
    for path in manifests(repo)?.into_iter().chain([ui_path]) {
        seen += 1;
        broken.extend(check(&path, &manifest(&path)?, &brokers));
    }
    if !broken.is_empty() {
        bail!("the Terminal depends on a broker:\n{}", broken.join("\n"));
    }
    println!(
        "boundary ok: {seen} crates, none depends on a broker ({}) except behind its feature",
        brokers.keys().cloned().collect::<Vec<_>>().join(", ")
    );
    Ok(())
}
