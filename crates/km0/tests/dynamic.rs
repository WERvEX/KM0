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
    let mut batch = Batch::plan(
        Target::open_many(&root, &names).unwrap(),
        "edit",
        &cfg,
        &[],
        &cancel,
    )
    .unwrap();
    let result = batch
        .execute(None, &cfg, &cancel, |_| {}, |_| Ok(()))
        .unwrap();
    for name in &names {
        assert_eq!(fs::read_to_string(name).unwrap(), "old");
    }
    result.apply().unwrap();
    for name in &names {
        assert_eq!(fs::read_to_string(name).unwrap(), "done\n");
    }
}
