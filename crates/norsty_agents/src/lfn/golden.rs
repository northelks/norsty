//! Golden cases: a function's own small exam. A function that fails one cannot be pinned,
//! and a strategy holds only a [`Pinned`] function, so an unexamined prompt never trades.

use serde::Serialize;

use crate::lfn::runner::{Called, Runner};
use crate::lfn::{Lfn, LfnError};

/// One case: an input and what the answer must satisfy.
pub struct Case<F: Lfn> {
    pub name: &'static str,
    pub input: F::Input,
    pub expect: fn(&F::Output) -> Result<(), String>,
}

impl<F: Lfn> std::fmt::Debug for Case<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Case").field("name", &self.name).finish_non_exhaustive()
    }
}

/// The result of a golden run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    /// `name@version`.
    pub function: String,
    pub passed: Vec<&'static str>,
    pub failed: Vec<(&'static str, String)>,
    pub usd: f64,
}

impl Report {
    #[must_use]
    pub fn ok(&self) -> bool {
        self.failed.is_empty() && !self.passed.is_empty()
    }
}

/// Runs every case through `runner`.
pub async fn run<F: Lfn>(runner: &Runner, function: &F, cases: &[Case<F>]) -> Report {
    let mut report = Report {
        function: function.manifest().id(),
        passed: Vec::new(),
        failed: Vec::new(),
        usd: 0.0,
    };
    for case in cases {
        match runner.call(function, &case.input).await {
            Ok(called) => {
                report.usd += called.usd;
                match (case.expect)(&called.output) {
                    Ok(()) => report.passed.push(case.name),
                    Err(why) => report.failed.push((case.name, why)),
                }
            }
            Err(e) => report.failed.push((case.name, e.to_string())),
        }
    }
    report
}

/// A function that passed its golden cases at this version.
#[derive(Debug)]
pub struct Pinned<F> {
    function: F,
    id: String,
}

impl<F: Lfn> Pinned<F> {
    /// Pins `function` with a report of its own version in which every case passed.
    pub fn pin(function: F, report: &Report) -> Result<Self, LfnError> {
        let id = function.manifest().id();
        if report.function != id {
            return Err(LfnError::NotPinned(format!("{id}: the report is of {}", report.function)));
        }
        if !report.ok() {
            let failed: Vec<&str> = report.failed.iter().map(|f| f.0).collect();
            return Err(LfnError::NotPinned(format!("{id}: failed {failed:?}")));
        }
        Ok(Self { function, id })
    }

    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    #[must_use]
    pub const fn function(&self) -> &F {
        &self.function
    }

    pub async fn call(
        &self,
        runner: &Runner,
        input: &F::Input,
    ) -> Result<Called<F::Output>, LfnError> {
        runner.call(&self.function, input).await
    }
}
