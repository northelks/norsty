//! Times the store's reads (D1 checks): `cargo run --release -p norsty_data --example
//! bars_time -- data 5m AAPL,MSFT [par]`.

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let root = a.first().map_or("data", String::as_str);
    let tf = a.get(1).map_or("5m", String::as_str).to_string();
    let syms = a.get(2).map_or("AAPL,MSFT,NVDA,AMZN,META,TSLA,SPY,QQQ", String::as_str);
    let par = a.get(3).is_some_and(|x| x == "par");
    let s = norsty_data::Store::open(root).expect("store");
    let one = |sym: &str| {
        let t0 = std::time::Instant::now();
        let b = s.bars(
            sym,
            &tf,
            None,
            None,
            None,
            norsty_data::SessionSel::Rth,
            norsty_data::Adjust::Split,
        );
        println!(
            "{sym}: {} bars in {:.1} ms",
            b.map(|b| b.len()).unwrap_or(0),
            t0.elapsed().as_secs_f64() * 1e3
        );
    };
    let t0 = std::time::Instant::now();
    if par {
        std::thread::scope(|sc| {
            for sym in syms.split(',') {
                sc.spawn(move || one(sym));
            }
        });
    } else {
        syms.split(',').for_each(one);
    }
    println!("all in {:.1} ms", t0.elapsed().as_secs_f64() * 1e3);
}
