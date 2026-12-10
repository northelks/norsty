//! Compares two Parquet files column by column (D1 checks; NaN equals NaN, numbers within
//! a relative 1e-9): `cargo run -p norsty_data --example pq_diff -- a.parquet b.parquet [sort,cols]`.

use norsty_data::pq::{Col, read};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (mut x, mut y) =
        (read(a[0].as_ref(), None, &[]).unwrap(), read(a[1].as_ref(), None, &[]).unwrap());
    // An optional third argument: columns to sort both by first (`id,symbol`).
    if let Some(keys) = a.get(2) {
        let k: Vec<&str> = keys.split(',').collect();
        x = x.sorted(&k);
        y = y.sorted(&k);
    }
    println!("rows {} vs {}", x.len(), y.len());
    let mut bad = 0;
    for name in &x.names {
        let Some(cy) = y.col(name) else {
            println!("  {name}: missing in the second");
            bad += 1;
            continue;
        };
        let cx = x.col(name).unwrap();
        let n = match (cx, cy) {
            (Col::Str(_), _) | (_, Col::Str(_)) | (Col::List(_), _) => {
                let (p, q) = (cx.strs(), cy.strs());
                p.iter().zip(&q).filter(|(a, b)| a != b).count()
            }
            _ => {
                let (p, q) = (cx.f64s(), cy.f64s());
                p.iter()
                    .zip(&q)
                    .filter(|(a, b)| match (a, b) {
                        (Some(a), Some(b)) if a.is_nan() && b.is_nan() => false,
                        (Some(a), Some(b)) => (a - b).abs() > 1e-9 * a.abs().max(1.0),
                        (None, None) => false,
                        _ => true,
                    })
                    .count()
            }
        };
        if n > 0 {
            println!("  {name}: {n} rows differ");
            bad += 1;
        }
    }
    println!("{}", if bad == 0 && x.len() == y.len() { "SAME" } else { "DIFFERENT" });
}
