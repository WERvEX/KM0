//! Native Claude Code sessions are only used when the user explicitly picks Claude.
mod stream;
use crate::{Harness, Profile, Result, collect};
use serde::Deserialize;
use std::{path::Path, sync::atomic::AtomicBool};
pub use stream::session_stream;

#[derive(Deserialize)]
struct Response {
    session_id: String,
    result: String,
    is_error: bool,
    subtype: String,
}
fn valid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
fn validate(profile: &Profile, question: &str, previous: Option<&str>) -> Result<()> {
    if !matches!(profile.agent, Harness::Claude)
        || !profile.enabled
        || question.trim().is_empty()
        || question.len() > 96 * 1024
    {
        return Err("Claude Code 配置或问题无效".into());
    }
    if previous.is_some_and(|id| !valid(id)) {
        return Err("Claude Code 会话编号无效".into());
    }
    Ok(())
}
pub fn session(
    profile: &Profile,
    project: &Path,
    question: &str,
    previous: Option<&str>,
    cancel: &AtomicBool,
) -> Result<(String, String)> {
    validate(profile, question, previous)?;
    let mut command = crate::platform::tool("claude");
    command.args([
        "-p",
        "--tools",
        "",
        "--output-format",
        "json",
        "--model",
        &profile.model,
    ]);
    if let Some(id) = previous {
        command.args(["--resume", id]);
    }
    let raw = collect(command, profile, question, project, cancel)?;
    parse(&raw, previous)
}
fn parse(raw: &str, previous: Option<&str>) -> Result<(String, String)> {
    let response: Response =
        serde_json::from_str(raw).map_err(|_| "Claude Code 没有返回有效的会话结果，请检查版本")?;
    if response.is_error || response.subtype != "success" || response.result.trim().is_empty() {
        return Err("Claude Code 未成功完成任务".into());
    }
    if !valid(&response.session_id) || previous.is_some_and(|id| id != response.session_id) {
        return Err("Claude Code 返回了不匹配的会话编号".into());
    }
    Ok((response.session_id, response.result))
}
#[test]
fn reject_errors_and_replaced_threads() {
    let raw = r#"{"session_id":"01234567-89ab-cdef-0123-456789abcdef","result":"OK","is_error":false,"subtype":"success"}"#;
    let (id, text) = parse(raw, None).unwrap();
    assert_eq!(text, "OK");
    assert!(parse(raw, Some(&id)).is_ok());
    assert!(parse(raw, Some("11234567-89ab-cdef-0123-456789abcdef")).is_err());
    assert!(parse(&raw.replace("false", "true"), None).is_err());
    assert!(parse(&raw.replace(&id, "--help"), None).is_err());
}
