//! Run through apps/studio/codex-smoke.py, not against a user's Codex home.
#![cfg(unix)]
use km0::codex::Request;
use std::{env, path::PathBuf, sync::atomic::AtomicBool};

#[test]
#[ignore = "requires real Codex App Server and loopback-only fixture configuration"]
fn real_session() {
    let root = PathBuf::from(env::var_os("KM0_CODEX_FIXTURE").unwrap());
    assert_eq!(env::var_os("CODEX_HOME").unwrap(), root);
    let config = std::fs::read_to_string(root.join("config.toml")).unwrap();
    assert!(config.contains("base_url = \"http://127.0.0.1:"));
    let project = root.join("repo");
    let cancel = AtomicBool::new(false);
    let run = |prompt, previous| {
        let streamed = std::cell::RefCell::new(String::new());
        let result = Request {
            project: &project,
            model: "session",
            previous,
            ephemeral: false,
            prompt,
            cancel: &cancel,
        }
        .run(|part| streamed.borrow_mut().push_str(part));
        if let Ok((_, answer)) = &result {
            assert_eq!(&streamed.into_inner(), answer);
        }
        result
    };
    let (id, first) = run("session one", None).unwrap();
    assert_eq!(first, "first response");
    let (next, second) = run("session two", Some(&id)).unwrap();
    assert_eq!(next, id);
    assert_eq!(second, "second response");
}
