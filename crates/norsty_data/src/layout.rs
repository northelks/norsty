//! Where every data set lives under the data root.
//!
//! - `bars/tf=1440/year=YYYY.parquet`: the daily bars of every stock;
//! - `bars/tf=M/year=YYYY/SYMBOL.parquet`: bars of `M` minutes with the extended sessions;
//! - `meta/*.parquet`: the calendar, the asset list, splits and dividends;
//! - `news.db`: the news of the stocks asked about.

use std::path::{Path, PathBuf};

use norsty_market::time::Ts;

/// Minutes of a daily bar.
pub const DAILY: u32 = 1440;

#[derive(Debug, Clone)]
pub struct Layout {
    root: PathBuf,
}

impl Layout {
    pub fn new(root: &Path) -> Self {
        Self { root: root.to_path_buf() }
    }

    pub fn meta(&self, name: &str) -> PathBuf {
        self.root.join("meta").join(format!("{name}.parquet"))
    }

    /// The folder of the bars of `minutes`.
    pub fn bars(&self, minutes: u32) -> PathBuf {
        self.root.join("bars").join(format!("tf={minutes}"))
    }

    pub fn daily(&self, year: i16) -> PathBuf {
        self.bars(DAILY).join(format!("year={year}.parquet"))
    }

    pub fn intraday(&self, minutes: u32, symbol: &str, year: i16) -> PathBuf {
        self.bars(minutes).join(format!("year={year}")).join(format!("{symbol}.parquet"))
    }

    /// The stored files of daily bars by year, oldest first.
    pub fn daily_files(&self) -> Vec<(i16, PathBuf)> {
        self.years(DAILY).into_iter().filter(|(_, path)| path.is_file()).collect()
    }

    /// The stored files of a symbol's bars of `minutes` by year, oldest first.
    pub fn intraday_files(&self, minutes: u32, symbol: &str) -> Vec<(i16, PathBuf)> {
        let years = self.years(minutes).into_iter();
        years
            .map(|(year, _)| (year, self.intraday(minutes, symbol, year)))
            .filter(|(_, path)| path.is_file())
            .collect()
    }

    /// `year=YYYY` files or folders of a width, oldest first.
    pub fn years(&self, minutes: u32) -> Vec<(i16, PathBuf)> {
        let entries = std::fs::read_dir(self.bars(minutes)).into_iter().flatten().flatten();
        let mut out: Vec<(i16, PathBuf)> = entries
            .filter_map(|e| {
                let year = e.path().file_stem()?.to_str()?.strip_prefix("year=")?.parse().ok()?;
                Some((year, e.path()))
            })
            .collect();
        out.sort();
        out
    }
}

/// The New York year of a moment.
pub fn year_of(t: Ts) -> i16 {
    norsty_market::time::ny_date(t).year()
}
