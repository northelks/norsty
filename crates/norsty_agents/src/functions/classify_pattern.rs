//! `classify_pattern`: the book's pattern completed by the last column of a token string.
//! The rules of `norsty_pnf::patterns` answer the same question exactly; this function is
//! measured against them (plan L7, the retrieval gate and the evals of L9).

use norsty_lfn::golden::Case;
use norsty_lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{BOOK, SMALL};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Tokens {
    pub reversal: i64,
    /// Oldest first; the last column is the one to classify.
    pub tokens: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Label {
    DoubleTop,
    DoubleBottom,
    TripleTop,
    TripleBottom,
    MultipleTop,
    MultipleBottom,
    BullishCatapult,
    BearishCatapult,
    BullTrap,
    BearTrap,
    /// The last column completes no pattern.
    None,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Classified {
    pub label: Label,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ClassifyPattern;

impl Lfn for ClassifyPattern {
    type Input = Tokens;
    type Output = Classified;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "classify_pattern",
            version: 1,
            class: ModelClass::Fast,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: SMALL,
            retries: 2,
        }
    }

    fn prompt(&self, input: &Tokens) -> Prompt {
        Prompt {
            system: format!(
                "{BOOK} A token is a column: X or O, its length in boxes, and how its end compares with the end of the last column of the same kind (> higher, = level, < lower, . the first). Name the pattern the LAST column completes, or none. A double top: an X column rising above the previous X column; a triple top: above two earlier X tops at the same level; a trap: a signal reversed by the opposite signal right after."
            ),
            user: format!("{}-box reversal: {}", input.reversal, input.tokens.join(" ")),
        }
    }
}

fn tokens(s: &str) -> Tokens {
    Tokens { reversal: 3, tokens: s.split(' ').map(str::to_owned).collect() }
}

fn is(label: Label) -> impl Fn(&Classified) -> Result<(), String> {
    move |c| if c.label == label { Ok(()) } else { Err(format!("{:?}", c.label)) }
}

#[must_use]
pub fn golden() -> Vec<Case<ClassifyPattern>> {
    vec![
        Case {
            name: "double top",
            input: tokens("X5. O3. X6>"),
            expect: |c| is(Label::DoubleTop)(c),
        },
        Case {
            name: "double bottom",
            input: tokens("O5. X3. O6<"),
            expect: |c| is(Label::DoubleBottom)(c),
        },
        Case {
            name: "triple top",
            input: tokens("X5. O3. X5= O3= X6>"),
            expect: |c| is(Label::TripleTop)(c),
        },
        Case { name: "nothing", input: tokens("X5. O3. X4<"), expect: |c| is(Label::None)(c) },
    ]
}
