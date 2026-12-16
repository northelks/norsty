//! The trial ledger keeps every trial: none lost, a family's whole line counted.

use norsty_backtest::ledger::{Trial, append, family, load};

fn trial(family: &str, n: usize, lineage: Option<&str>) -> Trial {
    Trial {
        family: family.to_owned(),
        symbol: "SPY".to_owned(),
        params: format!("box={n}"),
        at: 1_700_000_000 + n as i64,
        bars: 250,
        sharpe: 0.01 * n as f64,
        total_return: 0.0,
        trades: n,
        world: "history".to_owned(),
        lineage: lineage.map(str::to_owned),
        identity: None,
        near: None,
    }
}

/// Eight writers at once, two hundred trials each: every one is read back whole.
#[test]
fn concurrent_appends_lose_no_trial() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("trials.jsonl");
    let writers: Vec<_> = (0..8)
        .map(|w| {
            let path = path.clone();
            std::thread::spawn(move || {
                for n in 0..200 {
                    append(&path, &[trial(&format!("family{w}"), n, None)]).unwrap();
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let all = load(&path).unwrap();
    assert_eq!(all.len(), 1600);
    for w in 0..8 {
        let mine: Vec<&Trial> = all.iter().filter(|t| t.family == format!("family{w}")).collect();
        assert_eq!(mine.len(), 200, "family{w}");
    }
}

/// A line of versions is one family, read from either end; an unrelated family stays out.
#[test]
fn a_line_of_versions_is_one_family() {
    let trials = vec![
        trial("trend@1", 1, None),
        trial("trend@2", 2, Some("trend@1")),
        trial("trend@3", 3, Some("trend@2")),
        trial("other@1", 4, None),
    ];
    let names = |from: &str| {
        let mut names: Vec<String> =
            family(&trials, from).iter().map(|t| t.family.clone()).collect();
        names.sort();
        names
    };
    assert_eq!(names("trend@1"), ["trend@1", "trend@2", "trend@3"]);
    assert_eq!(names("trend@3"), ["trend@1", "trend@2", "trend@3"]);
    assert_eq!(names("other@1"), ["other@1"]);
}

#[test]
fn a_missing_ledger_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    assert!(load(&dir.path().join("none.jsonl")).unwrap().is_empty());
}

#[test]
fn one_trial_per_identity_the_latest() {
    use norsty_backtest::ledger::one_per_identity;
    let mut a = trial("f", 1, None);
    a.identity = Some("x".into());
    let mut b = trial("f", 2, None);
    b.identity = Some("x".into());
    let c = trial("f", 3, None);
    let all = [a, b.clone(), c.clone()];
    let kept: Vec<&Trial> = one_per_identity(all.iter());
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0], &b);
    assert_eq!(kept[1], &c);
}
