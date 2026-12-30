//! Run through apps/studio/claude-smoke.py with an isolated HOME and loopback fixture.
#![cfg(unix)]
use km0::{Profile, claude};
use std::{env, sync::atomic::AtomicBool};

#[test]
#[ignore = "requires Claude Code and a disposable loopback server"]
fn real_session() {
    assert!(
        env::var("ANTHROPIC_BASE_URL")
            .unwrap()
            .starts_with("http://127.0.0.1:")
    );
    let project = env::var("KM0_TEST_PROJECT").unwrap();
    let profile: Profile = serde_json::from_str(
        r#"{"agent":"claude","enabled":true,"model":"claude-sonnet-4-6","strengths":""}"#,
    )
    .unwrap();
    let cancel = AtomicBool::new(false);
    let (id, text) =
        claude::session(&profile, project.as_ref(), "fixture one", None, &cancel).unwrap();
    assert_eq!(text, "first response");
    let streamed = std::cell::RefCell::new(String::new());
    let (next, text) = claude::session_stream(
        &profile,
        project.as_ref(),
        "fixture two",
        Some(&id),
        &cancel,
        |part| streamed.borrow_mut().push_str(part),
    )
    .unwrap();
    assert_eq!(streamed.into_inner(), "second response");
    assert_eq!(id, next);
    assert_eq!(text, "second response");
}
