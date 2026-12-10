//! Parquet on pure Rust (D1): files read into typed columns with the `parquet` and `arrow`
//! crates, row groups skipped by their statistics, and written atomically with zstd.
//!
//! What the SQL over DuckDB did becomes plain Rust over these columns. Times are whole
//! seconds since the epoch (UTC), dates are days since the epoch; a timestamp column is
//! written back as microseconds with the UTC zone, as DuckDB's `TIMESTAMPTZ` was.

use std::{fs::File, path::Path, sync::Arc};

use arrow::{
    array::{
        Array, ArrayRef, BooleanArray, Date32Array, Float64Array, Int64Array, RecordBatch,
        StringArray, TimestampMicrosecondArray,
    },
    compute::cast,
    datatypes::{DataType, Field, Schema, TimeUnit},
};
use parquet::{
    arrow::{
        ArrowWriter, ProjectionMask,
        arrow_reader::{ArrowReaderMetadata, ParquetRecordBatchReaderBuilder},
    },
    basic::{Compression, ZstdLevel},
    file::{
        properties::{WriterProperties, WriterVersion},
        statistics::Statistics,
    },
};

/// What can go wrong with a Parquet file.
#[derive(Debug, thiserror::Error)]
pub enum PqError {
    #[error("parquet: {0}")]
    Parquet(#[from] parquet::errors::ParquetError),
    #[error("arrow: {0}")]
    Arrow(#[from] arrow::error::ArrowError),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, PqError>;

/// One column, nulls kept.
#[derive(Debug, Clone, PartialEq)]
pub enum Col {
    I64(Vec<Option<i64>>),
    F64(Vec<Option<f64>>),
    Str(Vec<Option<String>>),
    Bool(Vec<Option<bool>>),
    /// Seconds since the epoch, UTC.
    Ts(Vec<Option<i64>>),
    /// Days since the epoch.
    Date(Vec<Option<i32>>),
    /// A list of texts per row (DuckDB's `VARCHAR[]`).
    List(Vec<Option<Vec<String>>>),
}

impl Col {
    pub fn len(&self) -> usize {
        match self {
            Col::I64(v) | Col::Ts(v) => v.len(),
            Col::F64(v) => v.len(),
            Col::Str(v) => v.len(),
            Col::Bool(v) => v.len(),
            Col::Date(v) => v.len(),
            Col::List(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// An empty column of the same type.
    fn empty_like(&self) -> Col {
        match self {
            Col::I64(_) => Col::I64(Vec::new()),
            Col::F64(_) => Col::F64(Vec::new()),
            Col::Str(_) => Col::Str(Vec::new()),
            Col::Bool(_) => Col::Bool(Vec::new()),
            Col::Ts(_) => Col::Ts(Vec::new()),
            Col::Date(_) => Col::Date(Vec::new()),
            Col::List(_) => Col::List(Vec::new()),
        }
    }

    fn push_from(&mut self, other: &Col, i: usize) {
        match (self, other) {
            (Col::I64(a), Col::I64(b)) | (Col::Ts(a), Col::Ts(b)) => a.push(b[i]),
            (Col::F64(a), Col::F64(b)) => a.push(b[i]),
            (Col::Str(a), Col::Str(b)) => a.push(b[i].clone()),
            (Col::Bool(a), Col::Bool(b)) => a.push(b[i]),
            (Col::Date(a), Col::Date(b)) => a.push(b[i]),
            (Col::List(a), Col::List(b)) => a.push(b[i].clone()),
            (a, b) => {
                // Types differ (an old file with another column type): convert through JSON.
                let v = b.json(i);
                a.push_json(&v);
            }
        }
    }

    fn push_null(&mut self) {
        match self {
            Col::I64(a) | Col::Ts(a) => a.push(None),
            Col::F64(a) => a.push(None),
            Col::Str(a) => a.push(None),
            Col::Bool(a) => a.push(None),
            Col::Date(a) => a.push(None),
            Col::List(a) => a.push(None),
        }
    }

    fn push_json(&mut self, v: &serde_json::Value) {
        match self {
            Col::I64(a) | Col::Ts(a) => a.push(v.as_i64().or_else(|| v.as_f64().map(|x| x as i64))),
            Col::F64(a) => a.push(v.as_f64()),
            Col::Str(a) => a.push(match v {
                serde_json::Value::Null => None,
                serde_json::Value::String(s) => Some(s.clone()),
                o @ (serde_json::Value::Bool(_)
                | serde_json::Value::Number(_)
                | serde_json::Value::Array(_)
                | serde_json::Value::Object(_)) => Some(o.to_string()),
            }),
            Col::Bool(a) => a.push(v.as_bool()),
            Col::Date(a) => a.push(v.as_str().and_then(parse_date)),
            Col::List(a) => a.push(
                v.as_array()
                    .map(|x| x.iter().filter_map(|s| s.as_str().map(String::from)).collect()),
            ),
        }
    }

    /// Row `i` as JSON: times as seconds, dates as `YYYY-MM-DD`.
    pub fn json(&self, i: usize) -> serde_json::Value {
        use serde_json::Value as J;
        match self {
            Col::I64(v) | Col::Ts(v) => v[i].map_or(J::Null, J::from),
            Col::F64(v) => v[i].and_then(serde_json::Number::from_f64).map_or(J::Null, J::Number),
            Col::Str(v) => v[i].clone().map_or(J::Null, J::String),
            Col::Bool(v) => v[i].map_or(J::Null, J::Bool),
            Col::Date(v) => v[i].map_or(J::Null, |d| J::String(date_str(d))),
            Col::List(v) => v[i].as_ref().map_or(J::Null, |x| J::from(x.clone())),
        }
    }

    /// The column as numbers (integers widened, others null).
    pub fn f64s(&self) -> Vec<Option<f64>> {
        match self {
            Col::F64(v) => v.clone(),
            Col::I64(v) | Col::Ts(v) => v.iter().map(|x| x.map(|x| x as f64)).collect(),
            Col::Date(v) => v.iter().map(|x| x.map(f64::from)).collect(),
            Col::Bool(v) => v.iter().map(|x| x.map(|b| if b { 1.0 } else { 0.0 })).collect(),
            Col::Str(v) => v.iter().map(|x| x.as_deref().and_then(|s| s.parse().ok())).collect(),
            Col::List(v) => vec![None; v.len()],
        }
    }

    /// The column as integers (times in seconds, dates in days, floats truncated).
    pub fn i64s(&self) -> Vec<Option<i64>> {
        match self {
            Col::I64(v) | Col::Ts(v) => v.clone(),
            Col::F64(v) => v.iter().map(|x| x.map(|x| x as i64)).collect(),
            Col::Date(v) => v.iter().map(|x| x.map(i64::from)).collect(),
            Col::Bool(v) => v.iter().map(|x| x.map(i64::from)).collect(),
            Col::Str(v) => v.iter().map(|x| x.as_deref().and_then(|s| s.parse().ok())).collect(),
            Col::List(v) => vec![None; v.len()],
        }
    }

    /// The column as text (dates as `YYYY-MM-DD`, numbers printed).
    pub fn strs(&self) -> Vec<Option<String>> {
        match self {
            Col::Str(v) => v.clone(),
            Col::Date(v) => v.iter().map(|x| x.map(date_str)).collect(),
            Col::I64(_) | Col::F64(_) | Col::Bool(_) | Col::Ts(_) | Col::List(_) => (0..self.len())
                .map(|i| match self.json(i) {
                    serde_json::Value::Null => None,
                    j @ (serde_json::Value::Bool(_)
                    | serde_json::Value::Number(_)
                    | serde_json::Value::String(_)
                    | serde_json::Value::Array(_)
                    | serde_json::Value::Object(_)) => Some(j.to_string()),
                })
                .collect(),
        }
    }
}

/// Days since the epoch from `YYYY-MM-DD` (a longer string is cut).
pub fn parse_date(s: &str) -> Option<i32> {
    let d: jiff::civil::Date = s.get(..10)?.parse().ok()?;
    Some(days(d))
}

/// Days since the epoch of a civil date.
pub fn days(d: jiff::civil::Date) -> i32 {
    let e = jiff::civil::date(1970, 1, 1);
    e.until(d).map_or(0, |s| s.get_days())
}

/// The civil date of a day number.
pub fn civil(d: i32) -> jiff::civil::Date {
    jiff::civil::date(1970, 1, 1)
        .checked_add(jiff::Span::new().days(i64::from(d)))
        .unwrap_or(jiff::civil::date(1970, 1, 1))
}

/// `YYYY-MM-DD` of a day number.
pub fn date_str(d: i32) -> String {
    civil(d).to_string()
}

/// Rows of named columns.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub names: Vec<String>,
    pub cols: Vec<Col>,
}

impl Frame {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a column (builder style).
    pub fn with(mut self, name: &str, col: Col) -> Self {
        self.names.push(name.to_string());
        self.cols.push(col);
        self
    }

    pub fn len(&self) -> usize {
        self.cols.first().map_or(0, Col::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn has(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }

    pub fn col(&self, name: &str) -> Option<&Col> {
        self.names.iter().position(|n| n == name).map(|i| &self.cols[i])
    }

    /// An integer or time column without a copy.
    pub fn ints(&self, name: &str) -> std::borrow::Cow<'_, [Option<i64>]> {
        match self.col(name) {
            Some(Col::I64(v) | Col::Ts(v)) => std::borrow::Cow::Borrowed(v),
            _ => std::borrow::Cow::Owned(self.i64s(name)),
        }
    }

    /// A float column without a copy (others converted).
    pub fn floats(&self, name: &str) -> std::borrow::Cow<'_, [Option<f64>]> {
        match self.col(name) {
            Some(Col::F64(v)) => std::borrow::Cow::Borrowed(v),
            _ => std::borrow::Cow::Owned(self.f64s(name)),
        }
    }

    /// A column as numbers; all nulls when missing.
    pub fn f64s(&self, name: &str) -> Vec<Option<f64>> {
        self.col(name).map_or_else(|| vec![None; self.len()], Col::f64s)
    }

    /// A column as numbers with nulls as NaN.
    pub fn f64n(&self, name: &str) -> Vec<f64> {
        self.f64s(name).into_iter().map(|x| x.unwrap_or(f64::NAN)).collect()
    }

    pub fn i64s(&self, name: &str) -> Vec<Option<i64>> {
        self.col(name).map_or_else(|| vec![None; self.len()], Col::i64s)
    }

    pub fn strs(&self, name: &str) -> Vec<Option<String>> {
        self.col(name).map_or_else(|| vec![None; self.len()], Col::strs)
    }

    /// The rows whose index passes `keep`.
    pub fn filter(&self, keep: impl Fn(usize) -> bool) -> Frame {
        let idx: Vec<usize> = (0..self.len()).filter(|&i| keep(i)).collect();
        self.take(&idx)
    }

    /// The rows at `idx`, in that order.
    pub fn take(&self, idx: &[usize]) -> Frame {
        let cols = self
            .cols
            .iter()
            .map(|c| {
                let mut o = c.empty_like();
                for &i in idx {
                    o.push_from(c, i);
                }
                o
            })
            .collect();
        Frame { names: self.names.clone(), cols }
    }

    /// Row `i` as a JSON object.
    pub fn row_json(&self, i: usize) -> serde_json::Value {
        let mut m = serde_json::Map::new();
        for (n, c) in self.names.iter().zip(&self.cols) {
            m.insert(n.clone(), c.json(i));
        }
        serde_json::Value::Object(m)
    }

    /// Appends the rows of `other`; its columns are matched by name, missing ones are null
    /// and its extra columns are dropped.
    pub fn extend(&mut self, other: &Frame) {
        if self.names.is_empty() {
            *self = other.clone();
            return;
        }
        let n = other.len();
        for (name, col) in self.names.iter().zip(self.cols.iter_mut()) {
            match other.col(name) {
                Some(src) => (0..n).for_each(|i| col.push_from(src, i)),
                None => (0..n).for_each(|_| col.push_null()),
            }
        }
    }

    /// Keeps the last row of each key, then sorts by `order` (the keys when empty).
    pub fn dedup_last(&self, keys: &[&str], order: &[&str]) -> Frame {
        let mut idx: Vec<usize> = (0..self.len()).collect();
        // Stable: rows of one key stay in their order, the last of each run wins.
        idx.sort_by(|&a, &b| cmp_rows(self, a, self, b, keys));
        let mut keep: Vec<usize> = Vec::with_capacity(idx.len());
        for (n, &i) in idx.iter().enumerate() {
            let next_same = idx
                .get(n + 1)
                .is_some_and(|&j| cmp_rows(self, i, self, j, keys) == std::cmp::Ordering::Equal);
            if !next_same {
                keep.push(i);
            }
        }
        let order = if order.is_empty() { keys } else { order };
        if order == keys {
            self.take(&keep)
        } else {
            keep.sort_unstable();
            self.take(&keep).sorted(order)
        }
    }

    /// Sorted by the columns (nulls first), stable.
    pub fn sorted(&self, by: &[&str]) -> Frame {
        let cols: Vec<&Col> = by.iter().filter_map(|b| self.col(b)).collect();
        let mut idx: Vec<usize> = (0..self.len()).collect();
        idx.sort_by(|&a, &b| {
            for c in &cols {
                let o = cmp_at(c, a, b);
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            std::cmp::Ordering::Equal
        });
        self.take(&idx)
    }
}

fn cmp_at(c: &Col, a: usize, b: usize) -> std::cmp::Ordering {
    match c {
        Col::I64(v) | Col::Ts(v) => v[a].cmp(&v[b]),
        Col::F64(v) => v[a].partial_cmp(&v[b]).unwrap_or(std::cmp::Ordering::Equal),
        Col::Str(v) => v[a].cmp(&v[b]),
        Col::Bool(v) => v[a].cmp(&v[b]),
        Col::Date(v) => v[a].cmp(&v[b]),
        Col::List(v) => v[a].cmp(&v[b]),
    }
}

/// A row group is skipped when its statistics prove no row can match.
#[derive(Debug, Clone)]
pub enum Prune {
    /// A text column equal to one of the values.
    StrIn(String, Vec<String>),
    /// A time column (seconds) in `[lo, hi)`.
    TsRange(String, Option<i64>, Option<i64>),
    /// An integer column in `[lo, hi]`.
    IntRange(String, Option<i64>, Option<i64>),
}

fn unit_factor(u: &TimeUnit) -> i64 {
    match u {
        TimeUnit::Second => 1,
        TimeUnit::Millisecond => 1_000,
        TimeUnit::Microsecond => 1_000_000,
        TimeUnit::Nanosecond => 1_000_000_000,
    }
}

fn group_may_match(
    rg: &parquet::file::metadata::RowGroupMetaData,
    schema: &Schema,
    prunes: &[Prune],
) -> bool {
    let stat = |name: &str| -> Option<&Statistics> {
        let i = rg.columns().iter().position(|c| c.column_path().string() == name)?;
        rg.column(i).statistics()
    };
    for p in prunes {
        match p {
            Prune::StrIn(col, vals) => {
                let Some(Statistics::ByteArray(s)) = stat(col) else { continue };
                let (Some(lo), Some(hi)) = (s.min_opt(), s.max_opt()) else { continue };
                let (lo, hi) = (lo.data(), hi.data());
                if !vals.iter().any(|v| v.as_bytes() >= lo && v.as_bytes() <= hi) {
                    return false;
                }
            }
            Prune::TsRange(col, lo, hi) => {
                let Ok(f) = schema.field_with_name(col) else { continue };
                #[expect(
                    clippy::wildcard_enum_match_arm,
                    reason = "arrow's DataType has dozens of variants; only the stored kinds matter here"
                )]
                let k = match f.data_type() {
                    DataType::Timestamp(u, _) => unit_factor(u),
                    _ => 1,
                };
                let Some(Statistics::Int64(s)) = stat(col) else { continue };
                let (Some(&mn), Some(&mx)) = (s.min_opt(), s.max_opt()) else { continue };
                if lo.is_some_and(|lo| mx.div_euclid(k) < lo)
                    || hi.is_some_and(|hi| mn.div_euclid(k) >= hi)
                {
                    return false;
                }
            }
            Prune::IntRange(col, lo, hi) => {
                let (mn, mx) = match stat(col) {
                    Some(Statistics::Int64(s)) => match (s.min_opt(), s.max_opt()) {
                        (Some(&a), Some(&b)) => (a, b),
                        _ => continue,
                    },
                    Some(Statistics::Int32(s)) => match (s.min_opt(), s.max_opt()) {
                        (Some(&a), Some(&b)) => (i64::from(a), i64::from(b)),
                        _ => continue,
                    },
                    _ => continue,
                };
                if lo.is_some_and(|lo| mx < lo) || hi.is_some_and(|hi| mn > hi) {
                    return false;
                }
            }
        }
    }
    true
}

/// The column names of a file.
pub fn columns(path: &Path) -> Result<Vec<String>> {
    let meta = ArrowReaderMetadata::load(&File::open(path)?, Default::default())?;
    Ok(meta.schema().fields().iter().map(|f| f.name().clone()).collect())
}

/// Reads `cols` (all when `None`; missing ones are left out) of the row groups that may
/// match `prunes`. The rows themselves are not filtered: the caller does that.
pub fn read(path: &Path, cols: Option<&[&str]>, prunes: &[Prune]) -> Result<Frame> {
    let mut out: Option<Frame> = None;
    let names = scan(path, cols, prunes, |f| {
        match out.as_mut() {
            Some(o) => append_same(o, f),
            None => out = Some(f),
        }
        Ok(())
    })?;
    Ok(match out {
        Some(f) => f,
        None => empty_frame(&names.0, &names.1),
    })
}

/// Like [`read`], but hands the rows over batch by batch (up to 65,536 rows each), so a
/// scan over a large file never holds it whole. Returns the schema and the columns read.
pub fn scan(
    path: &Path,
    cols: Option<&[&str]>,
    prunes: &[Prune],
    mut each: impl FnMut(Frame) -> Result<()>,
) -> Result<(Arc<Schema>, Vec<String>)> {
    scan_batches(path, cols, prunes, |b| each(from_batch(b)?))
}

/// Like [`scan`] with the Arrow batches themselves, for hot paths that decode their own
/// columns (the 1m bars).
pub fn scan_batches(
    path: &Path,
    cols: Option<&[&str]>,
    prunes: &[Prune],
    each: impl FnMut(&RecordBatch) -> Result<()>,
) -> Result<(Arc<Schema>, Vec<String>)> {
    scan_batches_dict(path, cols, prunes, &[], each)
}

/// Like [`scan_batches`], with the text columns in `dict` read as dictionaries
/// (`Int32` keys), so a low-cardinality column like `session` is not copied row by row.
pub fn scan_batches_dict(
    path: &Path,
    cols: Option<&[&str]>,
    prunes: &[Prune],
    dict: &[&str],
    mut each: impl FnMut(&RecordBatch) -> Result<()>,
) -> Result<(Arc<Schema>, Vec<String>)> {
    let file = File::open(path)?;
    let b = if dict.is_empty() {
        ParquetRecordBatchReaderBuilder::try_new(file)?
    } else {
        let meta = ArrowReaderMetadata::load(&file, Default::default())?;
        let fields: Vec<Field> = meta
            .schema()
            .fields()
            .iter()
            .map(|f| {
                let utf8 = matches!(
                    f.data_type(),
                    DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View
                );
                if utf8 && dict.contains(&f.name().as_str()) {
                    Field::new(
                        f.name(),
                        DataType::Dictionary(Box::new(DataType::Int32), Box::new(DataType::Utf8)),
                        f.is_nullable(),
                    )
                } else {
                    f.as_ref().clone()
                }
            })
            .collect();
        let opts = parquet::arrow::arrow_reader::ArrowReaderOptions::new()
            .with_schema(Arc::new(Schema::new(fields)));
        let meta = ArrowReaderMetadata::try_new(meta.metadata().clone(), opts)?;
        ParquetRecordBatchReaderBuilder::new_with_metadata(file, meta)
    };
    let schema = b.schema().clone();
    let groups: Vec<usize> = (0..b.metadata().num_row_groups())
        .filter(|&i| group_may_match(b.metadata().row_group(i), &schema, prunes))
        .collect();
    let names: Vec<String> = match cols {
        Some(c) => c
            .iter()
            .filter(|n| schema.field_with_name(n).is_ok())
            .map(|s| (*s).to_string())
            .collect(),
        None => schema.fields().iter().map(|f| f.name().clone()).collect(),
    };
    let roots: Vec<usize> = names.iter().filter_map(|n| schema.index_of(n).ok()).collect();
    let mask = ProjectionMask::roots(b.parquet_schema(), roots);
    let reader = b.with_row_groups(groups).with_projection(mask).with_batch_size(65536).build()?;
    for batch in reader {
        each(&batch?)?;
    }
    Ok((schema, names))
}

/// Reads several files with the same columns (in parallel), their rows in file order.
pub fn read_many(
    paths: &[std::path::PathBuf],
    cols: Option<&[&str]>,
    prunes: &[Prune],
) -> Result<Frame> {
    use rayon::prelude::*;
    let parts: Vec<Frame> =
        paths.par_iter().map(|p| read(p, cols, prunes)).collect::<Result<_>>()?;
    let mut out = Frame::new();
    for f in parts {
        if out.names.is_empty() {
            out = f;
        } else if out.names == f.names {
            append_same(&mut out, f);
        } else {
            out.extend(&f);
        }
    }
    Ok(out)
}

/// Every `.parquet` file under `dir` (any depth), sorted by path; none when it is missing.
pub fn files_under(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "parquet")
                && !p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'))
            {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// The smallest and largest value of a time column (seconds), from the row groups'
/// statistics (no rows read); `None` when the file has none.
pub fn ts_range(path: &Path, col: &str) -> Result<Option<(i64, i64)>> {
    let meta = ArrowReaderMetadata::load(&File::open(path)?, Default::default())?;
    let k = match meta.schema().field_with_name(col).map(|f| f.data_type().clone()) {
        Ok(DataType::Timestamp(u, _)) => unit_factor(&u),
        _ => 1,
    };
    let mut out: Option<(i64, i64)> = None;
    for rg in meta.metadata().row_groups() {
        let Some(i) = rg.columns().iter().position(|c| c.column_path().string() == col) else {
            continue;
        };
        if let Some(Statistics::Int64(s)) = rg.column(i).statistics()
            && let (Some(&a), Some(&b)) = (s.min_opt(), s.max_opt())
        {
            let (a, b) = (a.div_euclid(k), b.div_euclid(k));
            out = Some(out.map_or((a, b), |(x, y)| (x.min(a), y.max(b))));
        }
    }
    Ok(out)
}

/// Reads a file, or an empty frame when it does not exist.
pub fn read_opt(path: &Path, cols: Option<&[&str]>, prunes: &[Prune]) -> Result<Frame> {
    if path.exists() { read(path, cols, prunes) } else { Ok(Frame::new()) }
}

fn append_same(o: &mut Frame, f: Frame) {
    for (a, b) in o.cols.iter_mut().zip(f.cols) {
        match (a, b) {
            (Col::I64(a), Col::I64(b)) | (Col::Ts(a), Col::Ts(b)) => a.extend(b),
            (Col::F64(a), Col::F64(b)) => a.extend(b),
            (Col::Str(a), Col::Str(b)) => a.extend(b),
            (Col::Bool(a), Col::Bool(b)) => a.extend(b),
            (Col::Date(a), Col::Date(b)) => a.extend(b),
            (Col::List(a), Col::List(b)) => a.extend(b),
            _ => {}
        }
    }
}

fn empty_frame(schema: &Schema, names: &[String]) -> Frame {
    let cols = names
        .iter()
        .map(|n| match schema.field_with_name(n).map(|f| f.data_type().clone()) {
            Ok(t) => empty_of(&t),
            Err(_) => Col::Str(Vec::new()),
        })
        .collect();
    Frame { names: names.to_vec(), cols }
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "arrow's DataType has dozens of variants; only the stored kinds matter here"
)]
fn empty_of(t: &DataType) -> Col {
    match t {
        DataType::Timestamp(..) => Col::Ts(Vec::new()),
        DataType::Date32 | DataType::Date64 => Col::Date(Vec::new()),
        DataType::List(_) | DataType::LargeList(_) => Col::List(Vec::new()),
        DataType::Boolean => Col::Bool(Vec::new()),
        DataType::Float16 | DataType::Float32 | DataType::Float64 | DataType::Decimal128(..) => {
            Col::F64(Vec::new())
        }
        t if t.is_integer() => Col::I64(Vec::new()),
        _ => Col::Str(Vec::new()),
    }
}

fn from_batch(b: &RecordBatch) -> Result<Frame> {
    let mut f = Frame::new();
    for (field, a) in b.schema().fields().iter().zip(b.columns()) {
        f.names.push(field.name().clone());
        f.cols.push(from_array(a)?);
    }
    Ok(f)
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "arrow's DataType has dozens of variants; only the stored kinds matter here"
)]
fn from_array(a: &ArrayRef) -> Result<Col> {
    let t = a.data_type().clone();
    Ok(match &t {
        DataType::Timestamp(u, _) => {
            let k = unit_factor(u);
            let c = cast(a, &DataType::Int64)?;
            let c = c
                .as_any()
                .downcast_ref::<Int64Array>()
                .ok_or_else(|| PqError::Other("ts".into()))?;
            Col::Ts(c.iter().map(|x| x.map(|x| x.div_euclid(k))).collect())
        }
        DataType::Date32 | DataType::Date64 => {
            let c = cast(a, &DataType::Date32)?;
            let c = c
                .as_any()
                .downcast_ref::<Date32Array>()
                .ok_or_else(|| PqError::Other("date".into()))?;
            Col::Date(c.iter().collect())
        }
        DataType::Boolean => {
            let c = a
                .as_any()
                .downcast_ref::<BooleanArray>()
                .ok_or_else(|| PqError::Other("bool".into()))?;
            Col::Bool(c.iter().collect())
        }
        DataType::Float16 | DataType::Float32 | DataType::Float64 | DataType::Decimal128(..) => {
            let c = cast(a, &DataType::Float64)?;
            let c = c
                .as_any()
                .downcast_ref::<Float64Array>()
                .ok_or_else(|| PqError::Other("f64".into()))?;
            Col::F64(c.iter().collect())
        }
        t if t.is_integer() => {
            let c = cast(a, &DataType::Int64)?;
            let c = c
                .as_any()
                .downcast_ref::<Int64Array>()
                .ok_or_else(|| PqError::Other("i64".into()))?;
            Col::I64(c.iter().collect())
        }
        DataType::Null => Col::Str(vec![None; a.len()]),
        DataType::List(_) | DataType::LargeList(_) => {
            let item = Arc::new(Field::new("element", DataType::Utf8, true));
            let c = cast(a, &DataType::List(item))?;
            let c = c
                .as_any()
                .downcast_ref::<arrow::array::ListArray>()
                .ok_or_else(|| PqError::Other("list".into()))?;
            Col::List(
                (0..c.len())
                    .map(|i| {
                        if c.is_null(i) {
                            return None;
                        }
                        let v = c.value(i);
                        let s = v.as_any().downcast_ref::<StringArray>()?;
                        Some(s.iter().flatten().map(str::to_string).collect())
                    })
                    .collect(),
            )
        }
        _ => {
            let c = cast(a, &DataType::Utf8)?;
            let c = c
                .as_any()
                .downcast_ref::<StringArray>()
                .ok_or_else(|| PqError::Other("str".into()))?;
            Col::Str(c.iter().map(|x| x.map(str::to_string)).collect())
        }
    })
}

fn to_array(c: &Col) -> (DataType, ArrayRef) {
    match c {
        Col::I64(v) => (DataType::Int64, Arc::new(Int64Array::from(v.clone()))),
        Col::F64(v) => (DataType::Float64, Arc::new(Float64Array::from(v.clone()))),
        Col::Str(v) => (DataType::Utf8, Arc::new(StringArray::from(v.clone()))),
        Col::Bool(v) => (DataType::Boolean, Arc::new(BooleanArray::from(v.clone()))),
        Col::Date(v) => (DataType::Date32, Arc::new(Date32Array::from(v.clone()))),
        Col::List(v) => {
            let mut b = arrow::array::ListBuilder::new(arrow::array::StringBuilder::new())
                .with_field(Arc::new(Field::new("element", DataType::Utf8, true)));
            for x in v {
                match x {
                    Some(items) => {
                        for s in items {
                            b.values().append_value(s);
                        }
                        b.append(true);
                    }
                    None => b.append(false),
                }
            }
            let a = b.finish();
            (a.data_type().clone(), Arc::new(a))
        }
        Col::Ts(v) => {
            let us: Vec<Option<i64>> = v.iter().map(|x| x.map(|s| s * 1_000_000)).collect();
            let a = TimestampMicrosecondArray::from(us).with_timezone("UTC");
            (DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into())), Arc::new(a))
        }
    }
}

/// How a file is written.
#[derive(Debug, Clone, Copy, Default)]
pub struct WriteOpts {
    /// Parquet v2 pages (the integer columns of compact bar files are delta encoded).
    pub v2: bool,
}

fn batch_of(schema: &Arc<Schema>, f: &Frame) -> Result<RecordBatch> {
    let arrays: Vec<ArrayRef> = f.cols.iter().map(|c| to_array(c).1).collect();
    Ok(RecordBatch::try_new_with_options(
        schema.clone(),
        arrays,
        &arrow::array::RecordBatchOptions::new().with_row_count(Some(f.len())),
    )?)
}

/// A file written in batches: a hidden temp file beside the target, renamed over it by
/// [`Writer::finish`] (a reader never sees half a file), zstd.
pub struct Writer {
    path: std::path::PathBuf,
    tmp: std::path::PathBuf,
    schema: Arc<Schema>,
    w: Option<ArrowWriter<File>>,
    rows: usize,
}

impl std::fmt::Debug for Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Writer").field("path", &self.path).field("rows", &self.rows).finish()
    }
}

impl Writer {
    /// A writer with the column names and types of `like` (its rows are not written).
    pub fn create(path: &Path, like: &Frame, opts: WriteOpts) -> Result<Self> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        let fields: Vec<Field> = like
            .names
            .iter()
            .zip(&like.cols)
            .map(|(n, c)| Field::new(n, to_array(&c.empty_like()).0, true))
            .collect();
        let schema = Arc::new(Schema::new(fields));
        let props = WriterProperties::builder()
            .set_compression(Compression::ZSTD(ZstdLevel::default()))
            .set_writer_version(if opts.v2 {
                WriterVersion::PARQUET_2_0
            } else {
                WriterVersion::PARQUET_1_0
            })
            .set_max_row_group_row_count(Some(122_880))
            .build();
        let tmp = path.with_file_name(format!(
            ".{}.{:016x}.tmp",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("x"),
            rand_u64()
        ));
        let w = ArrowWriter::try_new(File::create(&tmp)?, schema.clone(), Some(props))?;
        Ok(Self { path: path.to_path_buf(), tmp, schema, w: Some(w), rows: 0 })
    }

    /// Appends rows (columns matched by position: the frame must have the writer's
    /// columns).
    pub fn write(&mut self, f: &Frame) -> Result<()> {
        if f.is_empty() || f.names.is_empty() {
            return Ok(());
        }
        let b = batch_of(&self.schema, f)?;
        if let Some(w) = self.w.as_mut() {
            w.write(&b)?;
        }
        self.rows += f.len();
        Ok(())
    }

    /// Closes the file and renames it over the target. Returns the row count.
    pub fn finish(mut self) -> Result<usize> {
        if let Some(w) = self.w.take() {
            w.close()?;
        }
        std::fs::rename(&self.tmp, &self.path)?;
        Ok(self.rows)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        if self.w.is_some() || self.tmp.exists() {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}

/// Writes a frame to `path` atomically, zstd. Returns the row count.
pub fn write(path: &Path, f: &Frame, opts: WriteOpts) -> Result<usize> {
    let mut w = Writer::create(path, f, opts)?;
    w.write(f)?;
    w.finish()
}

/// Files with more rows than this are merged as a stream (see [`merge_write`]).
const MERGE_IN_MEMORY: usize = 2_000_000;

/// Upserts `new` into the file at `path` by `keys` (new rows win), sorted by `order` (the
/// keys when empty). The file's columns become `new`'s; old rows get nulls for new
/// columns. Returns the file's row count.
///
/// A large file (the daily bars) is merged as a stream: it is
/// already sorted by `order`, `new` is sorted and merged in, a row with the same `order`
/// values as a new one is replaced. That needs `keys` to be among `order`.
pub fn merge_write(
    path: &Path,
    new: &Frame,
    keys: &[&str],
    order: &[&str],
    opts: WriteOpts,
) -> Result<usize> {
    merge_write_at(path, new, keys, order, opts, MERGE_IN_MEMORY)
}

fn merge_write_at(
    path: &Path,
    new: &Frame,
    keys: &[&str],
    order: &[&str],
    opts: WriteOpts,
    in_memory: usize,
) -> Result<usize> {
    if new.is_empty() && path.exists() {
        return row_count(path);
    }
    let order: Vec<&str> = if order.is_empty() { keys.to_vec() } else { order.to_vec() };
    let empty =
        || Frame { names: new.names.clone(), cols: new.cols.iter().map(Col::empty_like).collect() };
    let streaming =
        path.exists() && keys.iter().all(|k| order.contains(k)) && row_count(path)? > in_memory;
    if !streaming {
        let mut all = empty();
        if path.exists() {
            all.extend(&read(path, None, &[])?);
        }
        all.extend(new);
        return write(path, &all.dedup_last(keys, &order), opts);
    }
    let fresh = new.dedup_last(keys, &order);
    let mut w = Writer::create(path, &fresh, opts)?;
    let mut out = empty();
    let mut j = 0;
    let flush = |out: &mut Frame, w: &mut Writer, force: bool| -> Result<()> {
        if out.len() >= 65_536 || (force && !out.is_empty()) {
            w.write(out)?;
            *out = Frame {
                names: out.names.clone(),
                cols: out.cols.iter().map(Col::empty_like).collect(),
            };
        }
        Ok(())
    };
    scan(path, None, &[], |old| {
        let map: Vec<Option<usize>> =
            out.names.iter().map(|n| old.names.iter().position(|o| o == n)).collect();
        for i in 0..old.len() {
            loop {
                if j >= fresh.len() {
                    break;
                }
                match cmp_rows(&fresh, j, &old, i, &order) {
                    std::cmp::Ordering::Less => {
                        push_row(&mut out, &fresh, j, None);
                        j += 1;
                        flush(&mut out, &mut w, false)?;
                    }
                    std::cmp::Ordering::Equal | std::cmp::Ordering::Greater => break,
                }
            }
            if j < fresh.len() && cmp_rows(&fresh, j, &old, i, &order) == std::cmp::Ordering::Equal
            {
                continue;
            }
            push_row(&mut out, &old, i, Some(&map));
            flush(&mut out, &mut w, false)?;
        }
        Ok(())
    })?;
    while j < fresh.len() {
        push_row(&mut out, &fresh, j, None);
        j += 1;
        flush(&mut out, &mut w, false)?;
    }
    flush(&mut out, &mut w, true)?;
    w.finish()
}

/// Appends row `i` of `src` to `out`, its columns by `map` (out's column → src's) or by
/// position.
fn push_row(out: &mut Frame, src: &Frame, i: usize, map: Option<&[Option<usize>]>) {
    for (k, col) in out.cols.iter_mut().enumerate() {
        let from = match map {
            Some(m) => m[k],
            None => Some(k),
        };
        match from {
            Some(s) => col.push_from(&src.cols[s], i),
            None => col.push_null(),
        }
    }
}

/// Compares row `i` of `a` with row `j` of `b` by the named columns (nulls first).
fn cmp_rows(a: &Frame, i: usize, b: &Frame, j: usize, by: &[&str]) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    for name in by {
        let (Some(x), Some(y)) = (a.col(name), b.col(name)) else { continue };
        let o = match (x, y) {
            (Col::I64(p) | Col::Ts(p), Col::I64(q) | Col::Ts(q)) => p[i].cmp(&q[j]),
            (Col::F64(p), Col::F64(q)) => p[i].partial_cmp(&q[j]).unwrap_or(Ordering::Equal),
            (Col::Str(p), Col::Str(q)) => p[i].cmp(&q[j]),
            (Col::Bool(p), Col::Bool(q)) => p[i].cmp(&q[j]),
            (Col::Date(p), Col::Date(q)) => p[i].cmp(&q[j]),
            (Col::List(p), Col::List(q)) => p[i].cmp(&q[j]),
            (p, q) => p.json(i).to_string().cmp(&q.json(j).to_string()),
        };
        if o != Ordering::Equal {
            return o;
        }
    }
    Ordering::Equal
}

/// The rows of a file, from its footer.
pub fn row_count(path: &Path) -> Result<usize> {
    let meta = ArrowReaderMetadata::load(&File::open(path)?, Default::default())?;
    Ok(usize::try_from(meta.metadata().file_metadata().num_rows()).unwrap_or(0))
}

#[expect(
    clippy::disallowed_methods,
    reason = "the clock's nanoseconds are entropy here, not a moment"
)]
fn rand_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.finish()
}

/// The median of the values (the mean of the middle two for an even count), as DuckDB's
/// `median` on doubles.
pub fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_merge() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.parquet");
        let f = Frame::new()
            .with("symbol", Col::Str(vec![Some("B".into()), Some("A".into())]))
            .with("ts", Col::Ts(vec![Some(100), Some(200)]))
            .with("d", Col::Date(vec![parse_date("2025-11-27"), None]))
            .with("v", Col::F64(vec![Some(1.5), None]));
        write(&p, &f, WriteOpts::default()).unwrap();
        let g = read(&p, None, &[]).unwrap();
        assert_eq!(f, g);
        assert_eq!(g.strs("d")[0].as_deref(), Some("2025-11-27"));
        let n = Frame::new()
            .with("symbol", Col::Str(vec![Some("A".into())]))
            .with("ts", Col::Ts(vec![Some(200)]))
            .with("d", Col::Date(vec![None]))
            .with("v", Col::F64(vec![Some(9.0)]));
        assert_eq!(merge_write(&p, &n, &["symbol", "ts"], &[], WriteOpts::default()).unwrap(), 2);
        let g = read(&p, Some(&["symbol", "v"]), &[]).unwrap();
        assert_eq!(g.strs("symbol"), vec![Some("A".into()), Some("B".into())]);
        assert_eq!(g.f64s("v"), vec![Some(9.0), Some(1.5)]);
        let pruned = read(&p, None, &[Prune::StrIn("symbol".into(), vec!["Z".into()])]).unwrap();
        assert!(pruned.is_empty());
    }

    #[test]
    fn streaming_merge_matches_in_memory() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.parquet"), dir.path().join("b.parquet"));
        let old = Frame::new()
            .with(
                "symbol",
                Col::Str(["A", "A", "B", "C"].iter().map(|s| Some((*s).to_string())).collect()),
            )
            .with("ts", Col::Ts(vec![Some(1), Some(2), Some(1), Some(5)]))
            .with("c", Col::F64(vec![Some(1.0), Some(2.0), Some(3.0), Some(4.0)]));
        write(&a, &old, WriteOpts::default()).unwrap();
        write(&b, &old, WriteOpts::default()).unwrap();
        let new = Frame::new()
            .with(
                "symbol",
                Col::Str(["C", "A", "B", "D"].iter().map(|s| Some((*s).to_string())).collect()),
            )
            .with("ts", Col::Ts(vec![Some(6), Some(2), Some(0), Some(1)]))
            .with("c", Col::F64(vec![Some(9.0), Some(8.0), Some(7.0), Some(6.0)]))
            .with("n", Col::I64(vec![Some(1), Some(2), Some(3), Some(4)]));
        let k = ["symbol", "ts"];
        merge_write_at(&a, &new, &k, &[], WriteOpts::default(), 0).unwrap();
        merge_write_at(&b, &new, &k, &[], WriteOpts::default(), usize::MAX).unwrap();
        let (x, y) = (read(&a, None, &[]).unwrap(), read(&b, None, &[]).unwrap());
        assert_eq!(x, y);
        assert_eq!(x.len(), 7);
        assert_eq!(x.f64s("c")[1], Some(8.0));
        assert_eq!(x.i64s("n")[0], None);
    }
}
