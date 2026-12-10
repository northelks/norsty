//! The `claude -p` model kills its process when its call is dropped (a wall-time timeout).

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt as _;
use std::time::Duration;

use norsty_lfn::backend::Request;
use norsty_lfn::model::{ClaudeCli, Model as _};

#[tokio::test]
async fn a_call_dropped_on_its_timeout_kills_the_cli() {
    let dir = tempfile::tempdir().expect("temp dir");
    let pid_file = dir.path().join("pid");
    let exe = dir.path().join("claude");
    std::fs::write(&exe, format!("#!/bin/sh\necho $$ > {}\nexec sleep 30\n", pid_file.display()))
        .expect("script");
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let model = ClaudeCli::with_exe("claude-opus-5-5", &exe.to_string_lossy());
    let timed_out =
        tokio::time::timeout(Duration::from_secs(1), model.complete(Request::new("t", "hi")))
            .await
            .is_err();
    assert!(timed_out);
    let pid = std::fs::read_to_string(&pid_file).expect("the script ran").trim().to_owned();
    let mut alive = true;
    for _ in 0..50 {
        let probe = std::process::Command::new("kill").args(["-0", &pid]).output().expect("kill");
        alive = probe.status.success();
        if !alive {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!alive, "the CLI process {pid} outlived its call");
}
