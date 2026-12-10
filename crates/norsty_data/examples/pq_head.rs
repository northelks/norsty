//! Prints a Parquet file's columns, row groups and first rows (D1, no DuckDB CLI needed):
//! `cargo run -p norsty_data --example pq_head -- data/meta/splits.parquet [rows]`.

fn main() {
    let mut a = std::env::args().skip(1);
    let Some(p) = a.next() else {
        eprintln!("usage: pq_head FILE [rows]");
        std::process::exit(2);
    };
    let n: usize = a.next().and_then(|s| s.parse().ok()).unwrap_or(3);
    let p = std::path::Path::new(&p);
    let f = norsty_data::pq::read(p, None, &[]).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    println!("{} rows", f.len());
    for (name, c) in f.names.iter().zip(&f.cols) {
        let kind = match c {
            norsty_data::pq::Col::I64(_) => "i64",
            norsty_data::pq::Col::F64(_) => "f64",
            norsty_data::pq::Col::Str(_) => "str",
            norsty_data::pq::Col::Bool(_) => "bool",
            norsty_data::pq::Col::Ts(_) => "ts",
            norsty_data::pq::Col::Date(_) => "date",
            norsty_data::pq::Col::List(_) => "list",
        };
        println!("  {name}: {kind}");
    }
    for i in 0..n.min(f.len()) {
        println!("{}", f.row_json(i));
    }
}
