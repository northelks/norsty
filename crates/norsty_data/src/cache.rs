//! Bars as Arrow IPC files opened with `memmap2`: charts and backtests start at once,
//! and every reader shares the same pages of the file without copies.
//!
//! The file sits next to the store (`<root>/cache/bars/<tf>/<SYMBOL>.arrow`) and is
//! rebuilt when the source parquet is newer than it.

use std::{fs::File, path::PathBuf, sync::Arc};

use arrow::{
    array::{Array, Float64Array, Int64Array, RecordBatch},
    buffer::Buffer,
    datatypes::{DataType, Field, Schema},
    ipc::{
        Block,
        convert::try_fb_to_schema,
        reader::{FileDecoder, read_footer_length},
        root_as_footer,
        writer::FileWriter,
    },
};
use norsty_core::Bars;

use crate::store::{Adjust, SessionSel, Store, StoreError};

fn schema() -> Schema {
    Schema::new(vec![
        Field::new("t", DataType::Int64, false),
        Field::new("o", DataType::Float64, false),
        Field::new("h", DataType::Float64, false),
        Field::new("l", DataType::Float64, false),
        Field::new("c", DataType::Float64, false),
        Field::new("v", DataType::Float64, false),
    ])
}

/// Writes bars to an Arrow IPC file.
pub fn write_ipc(path: &std::path::Path, b: &Bars) -> std::io::Result<()> {
    let err = |e: arrow::error::ArrowError| std::io::Error::other(e.to_string());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("arrow.tmp");
    let sc = Arc::new(schema());
    let batch = RecordBatch::try_new(
        sc.clone(),
        vec![
            Arc::new(Int64Array::from(b.t.clone())),
            Arc::new(Float64Array::from(b.o.clone())),
            Arc::new(Float64Array::from(b.h.clone())),
            Arc::new(Float64Array::from(b.l.clone())),
            Arc::new(Float64Array::from(b.c.clone())),
            Arc::new(Float64Array::from(b.v.clone())),
        ],
    )
    .map_err(err)?;
    let mut w = FileWriter::try_new(File::create(&tmp)?, &sc).map_err(err)?;
    w.write(&batch).map_err(err)?;
    w.finish().map_err(err)?;
    std::fs::rename(tmp, path)
}

/// Bars as an Arrow IPC stream (the binary frame the app reads instead of JSON): the
/// schema message, one record batch, the end-of-stream marker.
pub fn ipc_stream(b: &Bars) -> Result<Vec<u8>, arrow::error::ArrowError> {
    let sc = Arc::new(schema());
    let batch = RecordBatch::try_new(
        sc.clone(),
        vec![
            Arc::new(Int64Array::from(b.t.clone())),
            Arc::new(Float64Array::from(b.o.clone())),
            Arc::new(Float64Array::from(b.h.clone())),
            Arc::new(Float64Array::from(b.l.clone())),
            Arc::new(Float64Array::from(b.c.clone())),
            Arc::new(Float64Array::from(b.v.clone())),
        ],
    )?;
    let mut out = Vec::new();
    {
        let mut w = arrow::ipc::writer::StreamWriter::try_new(&mut out, &sc)?;
        w.write(&batch)?;
        w.finish()?;
    }
    Ok(out)
}

/// A memory-mapped Arrow file of bars: the columns point into the mapped pages.
#[derive(Debug, Clone)]
pub struct MappedBars {
    batches: Vec<RecordBatch>,
}

impl MappedBars {
    /// Maps the file and decodes its record batches without copying the data.
    pub fn open(path: &std::path::Path) -> std::io::Result<Self> {
        let err = |e: arrow::error::ArrowError| std::io::Error::other(e.to_string());
        let file = File::open(path)?;
        // SAFETY: the cache files are written whole to a temporary name and renamed into
        // place, never changed in place, so the mapped bytes do not change under us.
        #[expect(unsafe_code, reason = "a read-only map of a file that is never changed in place")]
        let mmap = unsafe { memmap2::Mmap::map(&file)? };
        let len = mmap.len();
        let ptr = std::ptr::NonNull::new(mmap.as_ptr().cast_mut())
            .ok_or_else(|| std::io::Error::other("empty map"))?;
        // SAFETY: the buffer keeps the `Mmap` alive (the owner) for as long as any array
        // points into it, and `len` is the mapping's length.
        #[expect(unsafe_code, reason = "a buffer over the map, which it keeps alive")]
        let buf = unsafe { Buffer::from_custom_allocation(ptr, len, Arc::new(mmap)) };
        if len < 10 {
            return Err(std::io::Error::other("short arrow file"));
        }
        let trailer: [u8; 10] =
            buf[len - 10..].try_into().map_err(|_| std::io::Error::other("trailer"))?;
        let footer_len = read_footer_length(trailer).map_err(err)?;
        let footer_start = (len - 10)
            .checked_sub(footer_len)
            .ok_or_else(|| std::io::Error::other("the footer is longer than the file"))?;
        let footer = root_as_footer(&buf[footer_start..len - 10])
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        let sc = try_fb_to_schema(footer.schema().ok_or_else(|| std::io::Error::other("schema"))?)
            .map_err(err)?;
        let decoder = FileDecoder::new(Arc::new(sc), footer.version());
        let mut batches = Vec::new();
        for block in footer.recordBatches().into_iter().flatten() {
            let block: &Block = block;
            let start = usize::try_from(block.offset()).unwrap_or(usize::MAX);
            let n = usize::try_from(block.metaDataLength())
                .unwrap_or(usize::MAX)
                .saturating_add(usize::try_from(block.bodyLength()).unwrap_or(usize::MAX));
            if start.checked_add(n).is_none_or(|end| end > len) {
                return Err(std::io::Error::other("a record batch past the end of the file"));
            }
            let data = buf.slice_with_length(start, n);
            if let Some(b) = decoder.read_record_batch(block, &data).map_err(err)? {
                batches.push(b);
            }
        }
        Ok(Self { batches })
    }

    pub fn len(&self) -> usize {
        self.batches.iter().map(RecordBatch::num_rows).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The bar times without copying (one slice per record batch).
    pub fn times(&self) -> Vec<&[i64]> {
        self.batches
            .iter()
            .filter_map(|b| b.column(0).as_any().downcast_ref::<Int64Array>())
            .map(|a| a.values().as_ref())
            .collect()
    }

    /// The closes without copying.
    pub fn closes(&self) -> Vec<&[f64]> {
        self.col(4)
    }

    fn col(&self, i: usize) -> Vec<&[f64]> {
        self.batches
            .iter()
            .filter_map(|b| b.column(i).as_any().downcast_ref::<Float64Array>())
            .map(|a| a.values().as_ref())
            .collect()
    }

    /// Copies into owned bars (for code that wants `Bars`).
    pub fn to_bars(&self) -> Bars {
        let mut out = Bars::with_capacity(self.len());
        for b in &self.batches {
            let i64c = |i: usize| b.column(i).as_any().downcast_ref::<Int64Array>().cloned();
            let f = |i: usize| b.column(i).as_any().downcast_ref::<Float64Array>().cloned();
            let (Some(t), Some(o), Some(h), Some(l), Some(c), Some(v)) =
                (i64c(0), f(1), f(2), f(3), f(4), f(5))
            else {
                continue;
            };
            for k in 0..t.len() {
                out.push(t.value(k), o.value(k), h.value(k), l.value(k), c.value(k), v.value(k));
            }
        }
        out
    }
}

/// The cache of split-adjusted daily bars next to a store.
#[derive(Debug)]
pub struct BarCache<'a> {
    store: &'a Store,
}

impl<'a> BarCache<'a> {
    pub fn new(store: &'a Store) -> Self {
        Self { store }
    }

    fn path(&self, tf: &str, symbol: &str) -> PathBuf {
        let dir = self.store.root().join("cache").join("bars");
        let dir = match self.store.feed() {
            Some(f) => dir.join(format!("feed={f}")),
            None => dir,
        };
        dir.join(tf).join(format!("{symbol}.arrow"))
    }

    /// Daily (split-adjusted) bars of `symbol`, from the mapped cache, rebuilt when the
    /// daily parquet or the splits changed after it was written.
    pub fn daily(&self, symbol: &str) -> Result<MappedBars, StoreError> {
        let symbol = crate::store::check_symbol(symbol)?;
        let path = self.path("1d", &symbol);
        let splits = std::fs::metadata(self.store.meta_path("splits")).and_then(|m| m.modified());
        let newest_src = crate::daily::stamp(&self.store.daily_path()).max(splits.ok());
        let fresh = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .is_ok_and(|t| newest_src.is_none_or(|s| t >= s));
        if !fresh {
            let b =
                self.store.bars(&symbol, "1d", None, None, None, SessionSel::Rth, Adjust::Split)?;
            write_ipc(&path, &b).map_err(|e| StoreError::BadRequest(e.to_string()))?;
        }
        MappedBars::open(&path).map_err(|e| StoreError::BadRequest(e.to_string()))
    }
}
