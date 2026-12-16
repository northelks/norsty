//! `describe_column`: the current column in one sentence, and whether it is strong.

use norsty_lfn::golden::Case;
use norsty_lfn::{InputTrust, Lfn, Manifest, ModelClass, Prompt};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{BOOK, SMALL, said};
use crate::blind::BlindChart;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Strength {
    Strong,
    Normal,
    Weak,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Description {
    pub sentence: String,
    pub strength: Strength,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DescribeColumn;

impl Lfn for DescribeColumn {
    type Input = BlindChart;
    type Output = Description;

    fn manifest(&self) -> Manifest {
        Manifest {
            name: "describe_column",
            version: 1,
            class: ModelClass::Fast,
            capabilities: Vec::new(),
            input: InputTrust::Trusted,
            budget: SMALL,
            retries: 2,
        }
    }

    fn prompt(&self, input: &BlindChart) -> Prompt {
        Prompt {
            system: format!(
                "{BOOK} Describe the current (last) column in one sentence against the columns before it, and say whether it is strong, normal or weak for its direction."
            ),
            user: input.text(),
        }
    }

    fn check(&self, _input: &BlindChart, output: &Description) -> Result<(), String> {
        said("sentence", &output.sentence)
    }
}

#[must_use]
pub fn golden() -> Vec<Case<DescribeColumn>> {
    vec![Case {
        name: "a long X column breaking far above every top",
        input: BlindChart {
            box_bp: 100,
            reversal: 3,
            tokens: "X4. O3. X4= O3= X4= O3= X14>".split(' ').map(str::to_owned).collect(),
            events: vec![(0, "Multiple { tops: 3 }".into(), "buy".into())],
            trend: "bull".into(),
            analogues: Vec::new(),
        },
        expect: |d| match d.strength {
            Strength::Strong => Ok(()),
            Strength::Normal | Strength::Weak => Err(format!("{:?}", d.strength)),
        },
    }]
}
