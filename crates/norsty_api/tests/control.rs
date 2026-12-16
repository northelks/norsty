//! The control methods that touch no account and no Keychain: a queued signal and the
//! refusals. The kill switch is not exercised here: it reaches the configured accounts.

use norsty_api::Api;

fn api(dir: &std::path::Path) -> Api {
    let mut settings = norsty_core::config::Settings::load();
    settings.data = dir.to_path_buf();
    Api::new(settings)
}

#[test]
fn a_signal_is_queued_for_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let api = api(dir.path());
    let sent = api.signal(7, "stop").unwrap();
    assert_eq!((sent.pid, sent.signal.as_str()), (7, "stop"));
    let state = norsty_core::state::State::open(dir.path()).unwrap();
    let queued = state.all(norsty_api::control::SIGNALS);
    assert_eq!(queued.len(), 1, "{queued:?}");
}

#[test]
fn refusals() {
    let dir = tempfile::tempdir().unwrap();
    let api = api(dir.path());
    assert!(api.signal(7, "pause").is_err());
    assert!(api.set_key("NOT_A_KEY", "x").is_err());
    assert!(api.resume_all("resume").is_err());
}
