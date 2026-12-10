//! Prints rows of a Parquet file where a column matches: `pq_rows FILE COL VALUE [COLS]`.
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let f = norsty_data::pq::read(a[0].as_ref(), None, &[]).unwrap();
    let s = f.strs(&a[1]);
    let cols: Vec<&str> = a.get(3).map(|c| c.split(',').collect()).unwrap_or_default();
    for i in 0..f.len() {
        if s[i].as_deref() == Some(a[2].as_str()) {
            let r = f.row_json(i);
            if cols.is_empty() {
                println!("{r}");
            } else {
                let v: Vec<String> = cols.iter().map(|c| r[*c].to_string()).collect();
                println!("{}", v.join(" "));
            }
        }
    }
}
