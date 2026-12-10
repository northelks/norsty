//! `cargo xtask <task>`: the Terminal repository's tools in Rust.

mod boundary;
mod desk;
mod icon;

use std::path::{Path, PathBuf};

use anyhow::Context;
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "xtask")]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

#[derive(Debug, Subcommand)]
enum Task {
    /// Fails when a crate of the Terminal depends on a broker from `../brokers` other
    /// than optionally, behind the broker's feature (plan 13.13; the twin of `norsty`'s own).
    Boundary,
    /// The macOS icon set `assets/icon/` from `assets/icon/app-icon.png`.
    Icon,
    /// Walks the running Terminal (`--control 8766`): chart gestures and every window, a
    /// screenshot per step; fails when a check fails.
    Walk {
        #[arg(long, default_value_t = 8766)]
        port: u16,
        #[arg(long, default_value = "/tmp/nt-walk")]
        out: PathBuf,
    },
    /// The site's Terminal screenshots into `../norsty-site/org/media/shots/` from the running
    /// Terminal (`--control 8766`); names after `--only` limit it.
    Shots {
        #[arg(long, default_value_t = 8766)]
        port: u16,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, num_args = 1..)]
        only: Vec<String>,
    },
}

/// The repository root (the parent of `xtask/`).
fn repo() -> anyhow::Result<PathBuf> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest
        .join("..")
        .canonicalize()
        .with_context(|| format!("no repository root above {}", manifest.display()))
}

fn main() -> anyhow::Result<()> {
    let repo = repo()?;
    match Cli::parse().task {
        Task::Boundary => boundary::run(&repo, &repo.join("..")),
        Task::Icon => icon::build(&repo),
        Task::Walk { port, out } => desk::walk(port, &out),
        Task::Shots { port, out, only } => {
            let out = out.unwrap_or_else(|| repo.join("../norsty-site/org/media/shots"));
            desk::shots(port, &out, &only)
        }
    }
}
