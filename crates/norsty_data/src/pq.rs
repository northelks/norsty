//! Tables in Parquet files on pure Rust, over the `parquet` and `arrow` crates: read with
//! the row groups that cannot match skipped, written whole and atomically with zstd.
//!
//! Every column is kept as one of six kinds ([`Col`]). Times are whole seconds since the
//! epoch (UTC), dates are days since the epoch; in the file a time is a microsecond
//! timestamp in UTC.

use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use arrow::{
    array::{
        Array, ArrayRef, AsArray, BooleanArray, Date32Array, Float64Array, Int64Array, RecordBatch,
        RecordBatchOptions, RecordBatchReader as _, StringArray, TimestampMicrosecondArray,
        UInt32Array, new_null_array,
    },
    compute::{
        SortColumn, cast, concat_batches, filter_record_batch, lexsort_to_indices,
        take_record_batch,
    },
    datatypes::{DataType, Date32Type, Field, Float64Type, Int64Type, Schema, TimeUnit},
};
use norsty_market::time::Ts;
use parquet::{
    arrow::{
        ArrowWriter, ProjectionMask,
        arrow_reader::{ArrowReaderMetadata, ParquetRecordBatchReaderBuilder},
    },
    basic::{Compression, ZstdLevel},
    file::{
        metadata::RowGroupMetaData,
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
}

pub type Result<T> = std::result::Result<T, PqError>;

const MICROS: i64 = 1_000_000;

fn utc_micros() -> DataType {
    DataType::Timestamp(TimeUnit::Microsecond, Some("UTC".into()))
}

/// The values of a new column, nulls kept.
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
}

impl Col {
    fn array(self) -> ArrayRef {
        match self {
            Self::I64(v) => Arc::new(Int64Array::from(v)),
            Self::F64(v) => Arc::new(Float64Array::from(v)),
            Self::Str(v) => Arc::new(StringArray::from(v)),
            Self::Bool(v) => Arc::new(BooleanArray::from(v)),
            Self::Date(v) => Arc::new(Date32Array::from(v)),
            Self::Ts(v) => {
                let micros: TimestampMicrosecondArray =
                    v.into_iter().map(|t| t.map(|t| t * MICROS)).collect();
                Arc::new(micros.with_timezone("UTC"))
            }
        }
    }
}

/// Days since the epoch from `YYYY-MM-DD` (a longer string is cut).
pub fn parse_date(s: &str) -> Option<i32> {
    Some(days(s.get(..10)?.parse().ok()?))
}

/// Days since the epoch of a civil date.
pub fn days(d: jiff::civil::Date) -> i32 {
    jiff::civil::date(1970, 1, 1).until(d).map_or(0, |s| s.get_days())
}

/// Rows of named columns.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    fields: Vec<Field>,
    cols: Vec<ArrayRef>,
}

impl Default for Frame {
    fn default() -> Self {
        Self::new()
    }
}

/// The kind a column of a file is kept as.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "arrow's DataType has dozens of variants; only the stored kinds matter here"
)]
fn kind(t: &DataType) -> DataType {
    match t {
        DataType::Timestamp(..) => utc_micros(),
        DataType::Date32 | DataType::Date64 => DataType::Date32,
        DataType::Boolean => DataType::Boolean,
        t if t.is_integer() => DataType::Int64,
        t if t.is_numeric() => DataType::Float64,
        _ => DataType::Utf8,
    }
}

impl Frame {
    pub const fn new() -> Self {
        Self { fields: Vec::new(), cols: Vec::new() }
    }

    fn of(batch: &RecordBatch) -> Result<Self> {
        let mut out = Self::new();
        for (field, col) in batch.schema().fields().iter().zip(batch.columns()) {
            out.push(field.name(), cast(col, &kind(field.data_type()))?);
        }
        Ok(out)
    }

    fn push(&mut self, name: &str, col: ArrayRef) {
        self.fields.push(Field::new(name, col.data_type().clone(), true));
        self.cols.push(col);
    }

    /// The table with one more column.
    #[must_use]
    pub fn with(mut self, name: &str, col: Col) -> Self {
        self.push(name, col.array());
        self
    }

    fn schema(&self) -> Arc<Schema> {
        Arc::new(Schema::new(self.fields.clone()))
    }

    fn batch(&self) -> Result<RecordBatch> {
        let rows = RecordBatchOptions::new().with_row_count(Some(self.len()));
        Ok(RecordBatch::try_new_with_options(self.schema(), self.cols.clone(), &rows)?)
    }

    pub fn len(&self) -> usize {
        self.cols.first().map_or(0, |c| c.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn col(&self, name: &str) -> Option<&ArrayRef> {
        self.fields.iter().position(|f| f.name() == name).map(|i| &self.cols[i])
    }

    /// A column cast to `t`; all nulls when it is missing.
    fn cast(&self, name: &str, t: &DataType) -> ArrayRef {
        self.col(name)
            .and_then(|c| cast(c, t).ok())
            .unwrap_or_else(|| new_null_array(t, self.len()))
    }

    /// A text column (dates as `YYYY-MM-DD`), its values borrowed.
    pub fn texts(&self, name: &str) -> StringArray {
        self.cast(name, &DataType::Utf8).as_string::<i32>().clone()
    }

    pub fn strs(&self, name: &str) -> Vec<Option<String>> {
        self.texts(name).iter().map(|x| x.map(str::to_owned)).collect()
    }

    /// A column as numbers.
    pub fn f64s(&self, name: &str) -> Vec<Option<f64>> {
        self.cast(name, &DataType::Float64).as_primitive::<Float64Type>().iter().collect()
    }

    /// A column as numbers with nulls as NaN.
    pub fn f64n(&self, name: &str) -> Vec<f64> {
        self.f64s(name).into_iter().map(|x| x.unwrap_or(f64::NAN)).collect()
    }

    /// A column as integers: times in seconds, dates in days.
    pub fn i64s(&self, name: &str) -> Vec<Option<i64>> {
        let time = self.col(name).is_some_and(|c| *c.data_type() == utc_micros());
        let unit = if time { MICROS } else { 1 };
        let ints = self.cast(name, &DataType::Int64);
        ints.as_primitive::<Int64Type>().iter().map(|x| x.map(|x| x.div_euclid(unit))).collect()
    }

    /// A column of dates.
    pub fn dates(&self, name: &str) -> Vec<Option<jiff::civil::Date>> {
        let epoch = jiff::civil::date(1970, 1, 1);
        let days = self.cast(name, &DataType::Date32);
        days.as_primitive::<Date32Type>()
            .iter()
            .map(|d| epoch.checked_add(jiff::Span::new().try_days(d?).ok()?).ok())
            .collect()
    }

    /// A column of flags, nulls as `false`.
    pub fn flags(&self, name: &str) -> Vec<bool> {
        let flags = self.cast(name, &DataType::Boolean);
        flags.as_boolean().iter().map(|x| x == Some(true)).collect()
    }

    /// The rows whose index passes `keep`.
    pub fn filter(&self, keep: impl Fn(usize) -> bool) -> Result<Self> {
        let mask: BooleanArray = (0..self.len()).map(|i| Some(keep(i))).collect();
        Self::of(&filter_record_batch(&self.batch()?, &mask)?)
    }

    /// The rows of `before` in these columns (matched by name; a missing one is null, an
    /// extra one is dropped), then these rows.
    fn after(&self, before: &Self) -> Result<Self> {
        let cols = self.fields.iter().map(|f| before.cast(f.name(), f.data_type())).collect();
        let before = RecordBatch::try_new(self.schema(), cols)?;
        Self::of(&concat_batches(&self.schema(), [&before, &self.batch()?])?)
    }

    /// Sorted by `keys`, the last row of each key kept.
    fn last_by(&self, keys: &[&str]) -> Result<Self> {
        if self.is_empty() {
            return Ok(self.clone());
        }
        let order: ArrayRef = Arc::new(Int64Array::from_iter_values(0..self.len() as i64));
        let cols: Vec<&ArrayRef> = keys.iter().filter_map(|k| self.col(k)).collect();
        let by: Vec<SortColumn> = cols
            .iter()
            .copied()
            .chain([&order])
            .map(|c| SortColumn { values: c.clone(), options: None })
            .collect();
        let sorted =
            Self::of(&take_record_batch(&self.batch()?, &lexsort_to_indices(&by, None)?)?)?;
        let keys: Vec<ArrayRef> = keys.iter().filter_map(|k| sorted.col(k)).cloned().collect();
        let runs = arrow::compute::partition(&keys)?.ranges();
        let last: UInt32Array = runs.iter().map(|r| r.end as u32 - 1).collect();
        Self::of(&take_record_batch(&sorted.batch()?, &last)?)
    }
}

/// What the rows asked for have in common: a row group is skipped when its statistics prove
/// it has none of them.
#[derive(Debug, Clone)]
pub enum Prune {
    /// A text column equal to one of the values.
    StrIn(&'static str, Vec<String>),
    /// A time column in `[from, to)`.
    TsRange(&'static str, Option<Ts>, Option<Ts>),
}

fn statistics<'a>(group: &'a RowGroupMetaData, name: &str) -> Option<&'a Statistics> {
    group.columns().iter().find(|c| c.column_path().string() == name)?.statistics()
}

/// The first and last second of a time column in a row group.
fn seconds(group: &RowGroupMetaData, schema: &Schema, name: &str) -> Option<(Ts, Ts)> {
    let DataType::Timestamp(unit, _) = schema.field_with_name(name).ok()?.data_type() else {
        return None;
    };
    let unit = match unit {
        TimeUnit::Second => 1,
        TimeUnit::Millisecond => 1_000,
        TimeUnit::Microsecond => MICROS,
        TimeUnit::Nanosecond => 1_000_000_000,
    };
    let Statistics::Int64(s) = statistics(group, name)? else { return None };
    Some((s.min_opt()?.div_euclid(unit), s.max_opt()?.div_euclid(unit)))
}

fn may_match(group: &RowGroupMetaData, schema: &Schema, prune: &Prune) -> bool {
    match prune {
        Prune::StrIn(name, values) => {
            let Some(Statistics::ByteArray(s)) = statistics(group, name) else { return true };
            let (Some(lo), Some(hi)) = (s.min_opt(), s.max_opt()) else { return true };
            values.iter().any(|v| v.as_bytes() >= lo.data() && v.as_bytes() <= hi.data())
        }
        Prune::TsRange(name, from, to) => seconds(group, schema, name).is_none_or(|(lo, hi)| {
            from.is_none_or(|from| hi >= from) && to.is_none_or(|to| lo < to)
        }),
    }
}

/// Reads `cols` (all when `None`; missing ones are left out) of the row groups that may
/// match `prunes`, batch by batch, and gives their schema. The rows themselves are not
/// filtered.
pub fn scan(
    path: &Path,
    cols: Option<&[&str]>,
    prunes: &[Prune],
    mut each: impl FnMut(Frame) -> Result<()>,
) -> Result<Arc<Schema>> {
    let builder = ParquetRecordBatchReaderBuilder::try_new(File::open(path)?)?;
    let schema = builder.schema().clone();
    let groups = builder
        .metadata()
        .row_groups()
        .iter()
        .enumerate()
        .filter(|(_, group)| prunes.iter().all(|p| may_match(group, &schema, p)))
        .map(|(i, _)| i)
        .collect();
    let wanted = schema.fields().iter().enumerate();
    let wanted = wanted.filter(|(_, f)| cols.is_none_or(|c| c.contains(&f.name().as_str())));
    let mask = ProjectionMask::roots(builder.parquet_schema(), wanted.map(|(i, _)| i));
    let reader =
        builder.with_row_groups(groups).with_projection(mask).with_batch_size(65_536).build()?;
    let schema = reader.schema();
    for batch in reader {
        each(Frame::of(&batch?)?)?;
    }
    Ok(schema)
}

/// [`scan`] into one table.
pub fn read(path: &Path, cols: Option<&[&str]>, prunes: &[Prune]) -> Result<Frame> {
    let mut parts = Vec::new();
    let schema = scan(path, cols, prunes, |f| {
        parts.push(f.batch()?);
        Ok(())
    })?;
    match parts.first() {
        Some(first) => Frame::of(&concat_batches(&first.schema(), &parts)?),
        None => Frame::of(&RecordBatch::new_empty(schema)),
    }
}

/// The first and last second of a file's time column, from its statistics.
pub fn ts_range(path: &Path, col: &str) -> Result<Option<(Ts, Ts)>> {
    let meta = ArrowReaderMetadata::load(&File::open(path)?, Default::default())?;
    let groups = meta.metadata().row_groups().iter();
    Ok(groups
        .filter_map(|g| seconds(g, meta.schema(), col))
        .reduce(|(a, b), (lo, hi)| (a.min(lo), b.max(hi))))
}

/// The rows of a file, from its footer.
pub fn row_count(path: &Path) -> Result<usize> {
    let meta = ArrowReaderMetadata::load(&File::open(path)?, Default::default())?;
    Ok(usize::try_from(meta.metadata().file_metadata().num_rows()).unwrap_or(0))
}

/// Tells the unfinished files of one process apart.
static WRITTEN: AtomicUsize = AtomicUsize::new(0);

/// Writes `frame` to `path`: a hidden file beside it, renamed over it when it is whole, so a
/// reader never sees half a file.
pub fn write(path: &Path, frame: &Frame) -> Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    let properties = WriterProperties::builder()
        .set_compression(Compression::ZSTD(ZstdLevel::default()))
        .set_writer_version(WriterVersion::PARQUET_2_0)
        .set_max_row_group_row_count(Some(122_880))
        .build();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let nth = WRITTEN.fetch_add(1, Ordering::Relaxed);
    let part = Part(folder.join(format!(".{name}.{}-{nth}.tmp", std::process::id())));
    let mut writer =
        ArrowWriter::try_new(File::create(&part.0)?, frame.schema(), Some(properties))?;
    writer.write(&frame.batch()?)?;
    writer.close()?;
    std::fs::rename(&part.0, path)?;
    Ok(())
}

/// A file being written; removed unless it was renamed into place.
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        // Gone already when the write succeeded.
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Puts the rows of `new` into the file at `path`, over the rows with the same `keys`, and
/// keeps it sorted by them. A file that already holds them all is left as it is.
pub fn upsert(path: &Path, new: &Frame, keys: &[&str]) -> Result<()> {
    if new.is_empty() {
        return Ok(());
    }
    let old = if path.exists() { read(path, None, &[])? } else { Frame::new() };
    let merged = new.after(&old)?.last_by(keys)?;
    if merged == old { Ok(()) } else { write(path, &merged) }
}

/// The median of the values (the mean of the middle two for an even count).
pub fn median(v: &mut [f64]) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    match n {
        0 => None,
        n if n % 2 == 1 => Some(v[n / 2]),
        n => Some(f64::midpoint(v[n / 2 - 1], v[n / 2])),
    }
}
