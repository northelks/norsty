//! The numbers of a strategy that may be turned. Each strategy lists its own beside its
//! code, once: the command line, the ledger, the Terminal's sliders and the default all read
//! that list.

use std::collections::BTreeMap;

use super::NoStrategy;

/// One number of a strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
    /// Its value when nobody asks for another.
    pub usual: usize,
    pub least: usize,
    pub most: usize,
    pub step: usize,
    pub what: &'static str,
}

impl Param {
    /// `usual`, then the least, the most and the step it is turned by.
    #[must_use]
    pub const fn new(
        name: &'static str,
        usual: usize,
        (least, most, step): (usize, usize, usize),
        what: &'static str,
    ) -> Self {
        Self { name, usual, least, most, step, what }
    }
}

/// The numbers a strategy runs with: its own, with some asked for otherwise.
#[derive(Debug, Clone, Default)]
pub struct Settings(BTreeMap<&'static str, usize>);

impl Settings {
    /// The usual values of `params`, `asked` over them.
    pub fn of(
        strategy: &'static str,
        params: &'static [Param],
        asked: &BTreeMap<String, usize>,
    ) -> Result<Self, NoStrategy> {
        let mut values: BTreeMap<&'static str, usize> =
            params.iter().map(|p| (p.name, p.usual)).collect();
        for (name, value) in asked {
            let param = params
                .iter()
                .find(|p| p.name == name)
                .ok_or_else(|| NoStrategy::Setting { strategy, name: name.clone() })?;
            if !(param.least..=param.most).contains(value) {
                return Err(NoStrategy::Range {
                    name: param.name,
                    least: param.least,
                    most: param.most,
                    asked: *value,
                });
            }
            values.insert(param.name, *value);
        }
        Ok(Self(values))
    }

    /// The value of `name`; 0 for a name the strategy does not list.
    #[must_use]
    pub fn get(&self, name: &str) -> usize {
        self.0.get(name).copied().unwrap_or_default()
    }
}
