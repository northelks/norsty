//! `norsty ingest`: the market's prices into the local store.

use clap::Subcommand;

use crate::api::{Api, data::check_symbol};

#[derive(Debug, Subcommand)]
pub enum Ingest {
    /// Daily bars of the whole market up to the last closed day.
    Daily,
    /// 5-minute bars of some stocks up to the last closed day.
    Minutes {
        #[arg(long, value_delimiter = ',', conflicts_with = "top")]
        symbols: Vec<String>,
        /// The stocks that were among the N most traded of any month since `--from`.
        #[arg(long, required_unless_present = "symbols")]
        top: Option<usize>,
        /// The first year wanted, by any day of it.
        #[arg(long, default_value_t = norsty_data::ingest::HISTORY_START)]
        from: jiff::civil::Date,
    },
}

pub fn run(what: &Ingest) -> anyhow::Result<()> {
    let api = Api::load();
    let client = api.alpaca()?;
    let layout = norsty_data::Layout::new(api.data());
    let say = |line: &str| println!("{line}");
    match what {
        Ingest::Daily => norsty_data::ingest::daily(&client, &layout, &say)?,
        Ingest::Minutes { symbols, top, from } => {
            let symbols = match top {
                Some(n) => api.most_traded(*n, *from)?,
                None => symbols.iter().map(|s| check_symbol(s)).collect::<anyhow::Result<_>>()?,
            };
            norsty_data::ingest::minutes(&client, &layout, &symbols, *from, &say)?;
        }
    }
    Ok(())
}
