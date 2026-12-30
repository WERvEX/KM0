//! Real subprocesses and disposable files. A stalled sibling waits for the downstream job.
#![cfg(unix)]
use km0::{
    Config,
    edit::{Target, batch::Batch},
};
use std::{env, fs, os::unix::fs::PermissionsExt, process::Command, sync::atomic::AtomicBool};

#[test]
fn refill_before_sibling_finishes() {
    if env::var_os("KM0_DYNAMIC_CHILD").is_none() {
        let root = env::temp_dir().join(format!("km0 dynamic {}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let tool = root.join("codex");
        fs::write(&tool,r#"#!/bin/sh
set -eu
prompt=$(cat)
if test -f first && test -f slow; then
 echo '[{"profile":"a","focus":"slow","files":[0],"after":[]},{"profile":"a","focus":"first","files":[1],"after":[]},{"profile":"a","focus":"last","files":[2],"after":[1]}]'
elif test -f slow; then
 if test -f "$HOME/failure-test"; then
   for i in $(seq 1 100); do
     if test -f "$HOME/checkpointing"; then touch "$HOME/failed"; exit 2; fi
     sleep .03
   done
   exit 3
 fi
 for i in $(seq 1 100); do
   if test -f "$HOME/unblocked"; then echo done >slow; echo slow; exit 0; fi
   sleep .05
 done
 exit 1
elif test -f first; then
 echo done >first
 echo prerequisite
else
 echo "$prompt" | grep -q prerequisite
 echo done >last
 touch "$HOME/unblocked"
 echo finished
fi
"#).unwrap();
        fs::set_permissions(tool, fs::Permissions::from_mode(0o700)).unwrap();
        let result = Command::new(env::current_exe().unwrap())
            .current_dir(&root)
            .env_clear()
            .env("KM0_DYNAMIC_CHILD", "1")
            .env("HOME", &root)
            .env("PATH", format!("{}:/usr/bin:/bin", root.display()))
            .status()
            .unwrap();
        fs::remove_dir_all(root).unwrap();
        assert!(result.success());
        return;
    }
    let root = env::current_dir().unwrap();
    let names = ["slow", "first", "last"].map(String::from);
    for name in &names {
        fs::write(name, "old").unwrap();
    }
    for args in [vec!["init", "-q"], vec!["add", "slow", "first", "last"]] {
        assert!(Command::new("git").args(args).status().unwrap().success());
    }
    let cfg:Config=serde_json::from_str(r#"{"primary":"a","profiles":{"a":{"agent":"codex","enabled":true,"model":"fixture","strengths":""}}}"#).unwrap();
    let cancel = AtomicBool::new(false);
    let plan = || {
        Batch::plan(
            Target::open_many(&root, &names).unwrap(),
            "edit",
            &cfg,
            &[],
            &cancel,
        )
        .unwrap()
    };
    // A slow sibling must not block the dependency chain.
    plan()
        .execute(None, &cfg, &cancel, |_| {}, |_| Ok(()))
        .unwrap();
    fs::remove_file("unblocked").unwrap();
    let mut batch = plan();
    let no_launch = batch
        .execute(
            None,
            &cfg,
            &cancel,
            |_| panic!("unexpected worker"),
            |_| Err("storage unavailable".into()),
        )
        .err()
        .unwrap();
    assert_eq!(no_launch.to_string(), "storage unavailable");
    // While saving the prerequisite, the independent sibling fails.
    // A refill here would needlessly run the third agent.
    fs::write("failure-test", "").unwrap();
    let saves = std::cell::Cell::new(0);
    let error = batch
        .execute(
            None,
            &cfg,
            &cancel,
            |_| {},
            |_| {
                saves.set(saves.get() + 1);
                if saves.get() == 2 {
                    fs::write("checkpointing", "")?;
                    for _ in 0..100 {
                        if root.join("failed").exists() {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(30));
                    }
                    assert!(root.join("failed").exists());
                    std::thread::sleep(std::time::Duration::from_millis(350));
                }
                Ok(())
            },
        )
        .err()
        .unwrap();
    assert!(error.to_string().contains("任务 1"));
    assert!(!root.join("unblocked").exists());
    assert_eq!(saves.get(), 2);
    fs::remove_file("failure-test").unwrap();
    let reused = std::cell::Cell::new(false);
    let result = batch
        .execute(
            None,
            &cfg,
            &cancel,
            |event| {
                if matches!(
                    event,
                    km0::Stage::Batch {
                        credit: Some(_),
                        state: "reused",
                        task: 2,
                        ..
                    }
                ) {
                    reused.set(true)
                }
            },
            |_| Ok(()),
        )
        .unwrap();
    assert!(reused.get());
    for name in &names {
        assert_eq!(fs::read_to_string(name).unwrap(), "old");
    }
    result.apply().unwrap();
    for name in &names {
        assert_eq!(fs::read_to_string(name).unwrap(), "done\n");
    }
}
