//! Event studies on the demo market (plan Q1): honest in time.

use norsty_api::Api;
use norsty_proto::research::EventStudy;

#[test]
fn an_event_study_knows_only_what_was_known_then() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("demo");
    norsty_data::demo::ensure(&data).unwrap();
    let mut settings = norsty_core::config::Settings::load();
    settings.data = data.clone();
    let api = Api::new(settings);

    let all = api.event_study(&EventStudy::default()).unwrap();
    assert!(all.events > 0 && all.with_outcome > 0, "{all:?}");
    assert!(all.with_outcome <= all.events);
    let buys =
        api.event_study(&EventStudy { side: Some("buy".into()), ..EventStudy::default() }).unwrap();
    assert!(buys.events < all.events && buys.events > 0);

    // A moment a third into the demo: fewer events, and no outcome not yet known.
    let store = norsty_data::Store::open(&data).unwrap();
    let times = norsty_api::shapes::sequence(&store, "AAPL").unwrap().3;
    let moment_ms = times[times.len() / 3] * 1000;
    let then = api
        .event_study(&EventStudy { as_of_ms: Some(moment_ms), ..EventStudy::default() })
        .unwrap();
    assert!(then.events < all.events, "{then:?} {all:?}");
    assert!(then.with_outcome < then.events, "every outcome already known: {then:?}");
    let strong = api
        .event_study(&EventStudy {
            min_reward_risk: Some(2.0),
            major_only: true,
            ..EventStudy::default()
        })
        .unwrap();
    assert!(strong.events <= all.events);
    // Edge's facets count by symbol what the study read, its time window and conditions
    // included; a range condition counts from the events read.
    let summed = |found: &norsty_proto::research::EventStudyFound| {
        found.by_symbol.iter().map(|(_, n)| n).sum::<usize>()
    };
    for found in [&all, &buys, &then, &strong] {
        assert_eq!(summed(found), found.events, "{found:?}");
    }
}
