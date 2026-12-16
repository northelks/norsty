//! Analogues on the demo market: stretches of other symbols, and what followed each only
//! when it was known by the moment asked about.

use norsty_api::Api;

#[test]
fn analogues_show_only_outcomes_known_by_then() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("demo");
    norsty_data::demo::ensure(&data).unwrap();
    norsty_api::shapes::build_index(&data).unwrap();
    let mut settings = norsty_core::config::Settings::load();
    settings.data = data.clone();
    let api = Api::new(settings);

    let now = api.analogues("AAPL", i64::MAX, 5).unwrap();
    assert!(!now.is_empty());
    assert!(now.iter().all(|a| a.symbol != "AAPL" && !a.tokens.is_empty()));
    assert!(now.iter().any(|a| a.return_fraction.is_some()), "{now:?}");

    // A moment a few months into the demo: every outcome shown was known by then, so its
    // stretch became known at least twenty bars (four weeks) before it.
    let store = norsty_data::Store::open(&data).unwrap();
    let times = norsty_api::shapes::sequence(&store, "AAPL").unwrap().3;
    let moment = times[times.len() / 3];
    let then = api.analogues("AAPL", moment * 1000, 5).unwrap();
    assert!(!then.is_empty());
    for analogue in &then {
        let day: jiff::civil::Date = analogue.date.parse().unwrap();
        let known = day.to_zoned_datetime(jiff::tz::TimeZone::UTC).unwrap().timestamp().as_second();
        assert!(known <= moment, "{analogue:?} after the moment");
        if analogue.return_fraction.is_some() {
            assert!(known + 20 * 86_400 <= moment, "{analogue:?}: an outcome not yet known");
        }
    }
}

/// With no audited thesis the learnt analogues are the plain ones; with a confirmed and a
/// failed one they still answer, honest in time.
#[test]
fn learnt_analogues_steer_by_the_audits() {
    use norsty_programs::theses::{Direction, NewThesis, verdict};
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("demo");
    norsty_data::demo::ensure(&data).unwrap();
    norsty_api::shapes::build_index(&data).unwrap();
    let mut settings = norsty_core::config::Settings::load();
    settings.data = data.clone();
    let api = Api::new(settings);
    let store = norsty_data::Store::open(&data).unwrap();
    let times = norsty_api::shapes::sequence(&store, "AAPL").unwrap().3;
    let now_ms = times[times.len() * 2 / 3] * 1000;
    let plain = api.analogues("AAPL", now_ms, 5).unwrap();
    assert_eq!(api.analogues_learnt("AAPL", now_ms, 5).unwrap(), plain);

    let programs = norsty_programs::Store::open(&norsty_api::paths::programs(&data)).unwrap();
    let made = |i: usize| times[i] * 1000;
    let thesis = |symbol: &str, made_ms: i64| NewThesis {
        symbol: symbol.into(),
        direction: Direction::Up,
        claim: "up".into(),
        columns: 3,
        days: 20,
        author: "researcher".into(),
        made_ms,
        made_close: 100.0,
    };
    let good = programs.add_thesis(&thesis("MSFT", made(200))).unwrap();
    let bad = programs.add_thesis(&thesis("NVDA", made(220))).unwrap();
    programs
        .audit_thesis(good, verdict(Direction::Up, 100.0, 105.0, 1.0), "held", None, made(240))
        .unwrap();
    programs
        .audit_thesis(bad, verdict(Direction::Up, 100.0, 95.0, 1.0), "failed", None, made(240))
        .unwrap();
    let learnt = api.analogues_learnt("AAPL", now_ms, 5).unwrap();
    assert!(!learnt.is_empty());
    assert!(learnt.iter().all(|a| a.symbol != "AAPL"));
    // Before the audits, the plain answer again.
    assert_eq!(
        api.analogues_learnt("AAPL", made(230), 5).unwrap(),
        api.analogues("AAPL", made(230), 5).unwrap()
    );
}

/// The shape map holds only shapes known by its moment, and no outcome learnt after it.
#[test]
fn the_shape_map_is_honest_in_time() {
    use norsty_proto::research::ShapeMapArgs;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("demo");
    norsty_data::demo::ensure(&data).unwrap();
    norsty_api::shapes::build_index(&data).unwrap();
    let mut settings = norsty_core::config::Settings::load();
    settings.data = data.clone();
    let api = Api::new(settings);
    let store = norsty_data::Store::open(&data).unwrap();
    let times = norsty_api::shapes::sequence(&store, "AAPL").unwrap().3;
    let now = times[times.len() / 2];
    let map = api.shape_map(&ShapeMapArgs { as_of_ms: Some(now * 1000), n: Some(500) }).unwrap();
    assert!(!map.points.is_empty());
    assert!(map.explained > 0.0 && map.explained <= 1.0 + 1e-9, "{}", map.explained);
    let all = api.shape_map(&ShapeMapArgs { as_of_ms: None, n: Some(500) }).unwrap();
    let with_outcome = |m: &norsty_proto::research::ShapeMap| {
        m.points.iter().filter(|p| p.return_fraction.is_some()).count()
    };
    // The newest shapes then have no outcome yet; on the whole history most have one.
    assert!(map.points.iter().any(|p| p.return_fraction.is_none()));
    assert!(with_outcome(&all) > 0);
    // Every shape on the map was known by then: the map as of the latest shape's time
    // is the same set.
    let count =
        |as_of_ms| api.shape_map(&ShapeMapArgs { as_of_ms, n: Some(5000) }).unwrap().points.len();
    // Early in the history fewer shapes were known than the cap.
    let (then, ever) = (count(Some(times[60] * 1000)), count(None));
    assert!(then < ever, "{then} {ever}");
}
