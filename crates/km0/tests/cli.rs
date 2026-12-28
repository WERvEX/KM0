//! Exercise the actual CLI boundary without reading user profiles or calling a provider.
#![cfg(unix)]
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    process::{Command, Stdio},
};

#[test]
fn native_cli_dispatches_only_to_configured_programs() {
    let dir = std::env::temp_dir().join(format!("km0-cli-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let fixture = |name: &str, script: &str| {
        let file = dir.join(name);
        fs::write(&file, format!("#!/bin/sh\nset -eu\n{script}")).unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
    };
    fixture(
        "codex",
        r#"
test "$*" = "exec --ephemeral --sandbox read-only --model primary -"
prompt=$(/bin/cat)
case "$prompt" in
  *'"draft":"reviewed-draft"'*) echo final-result ;;
  *'"question":"first request"'*) echo '{"action":"delegate","profile":"reviewer","reason":"expert"}' ;;
  *) exit 1 ;;
esac
"#,
    );
    fixture(
        "claude",
        r#"
test "$*" = "-p --tools  --no-session-persistence --model secondary"
test "$3" = ""
case "$(/bin/cat)" in
  *"first request"*) echo reviewed-draft ;;
  *) exit 1 ;;
esac
"#,
    );
    fs::write(
        dir.join("profiles.json"),
        r#"{"primary":"lead","profiles":{
        "lead":{"agent":"codex","model":"primary","strengths":"planning","enabled":true},
        "reviewer":{"agent":"claude","model":"secondary","strengths":"analysis","enabled":true}
    }}"#,
    )
    .unwrap();
    let mut cli = Command::new(env!("CARGO_BIN_EXE_km0"))
        .env_clear()
        .env("PATH", &dir)
        .current_dir(&dir)
        .args(["ask", "profiles.json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    cli.stdin
        .take()
        .unwrap()
        .write_all(b"first request")
        .unwrap();
    let output = cli.wait_with_output().unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert!(output.status.success(), "{:?}", output);
    assert_eq!(output.stdout, b"final-result\n");
}
