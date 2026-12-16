//! Norsty Lisp (plan R2), the language in which Norsty's agents write strategies: a small
//! Lisp of S-expressions on P&F facts and token patterns, checked for types and risk and run
//! by an interpreter with no model call inside (files `.nrs`); the grammar is [`GRAMMAR`].
//!
//! ```text
//! (strategy "pnf-trend"
//!   (version 1)
//!   (chart (box-pct 1.0) (reversal 3) (method close))
//!   (entry long
//!     (on-signal buy (pattern double triple multiple))
//!     (when (above-trend-line)))
//!   (exit (on-signal sell (pattern double triple multiple)))
//!   (stop (initial (- (low (col O -1)) (boxes 1))))
//!   (risk (max-risk-pct 0.5) (max-positions 3)))
//! ```
//!
//! The path: [`syntax::read`] (S-expressions with places and comments) → [`check::check`]
//! (types, ranges, the risk rules; every error with its place, what was expected and a
//! hint, for an agent to fix) → [`interp::Running`] (a `norsty_strategy::Strategy` on the
//! driver's events, no model call inside). [`format::format`] gives the one canonical text
//! of a program; [`highlight`] colours it.
//!
//! What v0 leaves out on purpose: orders (a program states intents: enter, exit, the stop;
//! orders are `norsty_orders`' job), shorts, definitions, loops, modules, outside data,
//! boxes that change over time, several timeframes. A built-in comes in only when a written
//! thesis needs it, rests on `norsty_pnf` and the book, and brings a golden case and a
//! property test.

pub mod ast;
pub mod check;
pub mod explain;
pub mod format;
pub mod highlight;
pub mod identity;
pub mod interp;
pub mod lint;
pub mod syntax;

pub use ast::Program;
pub use check::Diagnostic;
pub use interp::Running;

/// The grammar (Lark), the source of the docs, the writing agent's prompt and constrained
/// decoding.
pub const GRAMMAR: &str = include_str!("../grammar.lark");

/// A program that checks, for a writing agent's prompt.
pub const EXAMPLE: &str = include_str!("../tests/golden/pnf-trend.nrs");

/// A program with the exits and filters of v1 (plan N2), for the prompt as well.
pub const EXAMPLE_V1: &str = include_str!("../tests/golden/count-exits.nrs");

fn syntax_error(e: syntax::SyntaxError) -> Diagnostic {
    Diagnostic { span: e.span, message: e.message, expected: None, hint: None }
}

/// Reads and checks a program.
pub fn parse(text: &str) -> Result<Program, Vec<Diagnostic>> {
    let tree = syntax::read(text).map_err(|e| vec![syntax_error(e)])?;
    check::check(&tree)
}

/// A program ready to run on the driver.
pub fn compile(text: &str) -> Result<Running, Vec<Diagnostic>> {
    parse(text).map(Running::new)
}

/// The canonical text of a program that reads (it need not check).
pub fn canonical(text: &str) -> Result<String, Diagnostic> {
    syntax::read(text).map(|tree| format::format(&tree)).map_err(syntax_error)
}

/// Diagnostics with the lines they point at, for a person or an agent.
#[must_use]
pub fn render(text: &str, diagnostics: &[Diagnostic]) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::new();
    for d in diagnostics {
        out.push_str(&format!("error: {d}\n"));
        let line = d.span.line as usize;
        if let Some(source) = line.checked_sub(1).and_then(|i| lines.get(i)) {
            let column = (d.span.column as usize).saturating_sub(1);
            out.push_str(&format!("{line:>4} | {source}\n     | {}^\n", " ".repeat(column)));
        }
    }
    out
}
