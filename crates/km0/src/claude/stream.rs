//! Only top-level text deltas are transiently displayed. Persist the validated
//! result envelope after process exit, never diagnostic or partial output.
use super::{parse, valid};
use crate::{Profile, Result, isolate, output, platform, terminate};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
const TEXT_LIMIT: usize = 2 * 1024 * 1024;
const WIRE_LIMIT: u64 = 16 * 1024 * 1024;

#[derive(Default)]
struct Stream {
    id: Option<String>,
    bytes: usize,
    result: Option<(String, String)>,
}
impl Stream {
    fn consume(&mut self, line: &str, delta: &impl Fn(&str)) -> Result<()> {
        let item: serde_json::Value =
            serde_json::from_str(line).map_err(|_| "Claude Code 流格式无效")?;
        let kind = item["type"].as_str().ok_or("Claude Code 事件缺少类型")?;
        if !matches!(kind, "result" | "stream_event") {
            return Ok(());
        }
        if self.result.is_some() {
            return Err("Claude Code 最终回复后出现重复事件".into());
        }
        if kind == "stream_event" && !item["parent_tool_use_id"].is_null() {
            return Ok(());
        }
        let id = item["session_id"]
            .as_str()
            .filter(|id| valid(id))
            .ok_or("Claude Code 会话编号无效")?;
        if self.id.as_deref().is_some_and(|expected| id != expected) {
            return Err("Claude Code 流中的会话发生变化".into());
        }
        if self.id.is_none() {
            self.id = Some(id.into())
        }
        if kind == "result" {
            let answer = parse(line, self.id.as_deref())?;
            if answer.1.len() > TEXT_LIMIT {
                return Err("Claude Code 回复超过 2 MiB".into());
            }
            self.result = Some(answer);
        } else if item["event"]["type"] == "content_block_delta"
            && item["event"]["delta"]["type"] == "text_delta"
        {
            let text = item["event"]["delta"]["text"]
                .as_str()
                .ok_or("Claude Code 增量文本无效")?;
            self.bytes += text.len();
            if self.bytes > TEXT_LIMIT {
                return Err("Claude Code 增量回复超过 2 MiB".into());
            }
            delta(text)
        }
        Ok(())
    }
}

pub fn session_stream(
    profile: &Profile,
    project: &Path,
    question: &str,
    previous: Option<&str>,
    cancel: &AtomicBool,
    delta: impl Fn(&str),
) -> Result<(String, String)> {
    super::validate(profile, question, previous)?;
    // Probe without a prompt. Never retry a submitted turn after a protocol error.
    let mut help = platform::tool("claude");
    help.arg("--help");
    if !output(help, "Claude Code", "", project, cancel, 10).is_ok_and(|s| {
        s.contains("--include-partial-messages")
            && s.contains("stream-json")
            && s.contains("--verbose")
    }) {
        return super::session(profile, project, question, previous, cancel);
    }
    if cancel.load(Ordering::Acquire) {
        return Err("任务已停止".into());
    }
    let mut cmd = platform::tool("claude");
    cmd.args([
        "-p",
        "--tools",
        "",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--model",
        profile.model(),
    ]);
    if let Some(id) = previous {
        cmd.args(["--resume", id]);
    }
    isolate(&mut cmd);
    let mut child = cmd
        .current_dir(project)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let question = question.to_owned();
    let writer = thread::spawn(move || input.write_all(question.as_bytes()));
    let mut reader = BufReader::new(child.stdout.take().unwrap().take(WIRE_LIMIT + 1));
    let (tx, rx) = mpsc::sync_channel(8);
    thread::spawn(move || {
        let mut total = 0;
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(n) if total + n <= WIRE_LIMIT as usize => {
                    total += n;
                    if tx.send(Ok(line)).is_err() {
                        break;
                    }
                }
                _ => {
                    let _ = tx.send(Err("Claude Code 流读取失败或超过 16 MiB"));
                    break;
                }
            }
        }
    });
    let mut stream = Stream {
        id: previous.map(str::to_owned),
        ..Default::default()
    };
    let mut exited = None;
    let start = Instant::now();
    let outcome = (|| -> Result<(String, String)> {
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err("任务已停止".into());
            }
            if start.elapsed() > Duration::from_secs(300) {
                return Err("Claude Code 执行超时".into());
            }
            if exited.is_none()
                && let Some(status) = child.try_wait()?
            {
                exited = Some(Instant::now());
                if !status.success() {
                    return Err(
                        format!("Claude Code 执行失败 ({status})，请检查登录与模型配置").into(),
                    );
                }
            }
            if exited.is_some_and(|when| when.elapsed() > Duration::from_secs(2)) {
                return Err("Claude Code 退出后管道未关闭".into());
            }
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(line) => stream.consume(&line?, &delta)?,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected)
                    if exited.is_some() && writer.is_finished() =>
                {
                    writer.join().map_err(|_| "写入 Claude Code 失败")??;
                    return stream
                        .result
                        .ok_or_else(|| "Claude Code 没有返回最终回复".into());
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    thread::sleep(Duration::from_millis(20))
                }
            }
        }
    })();
    if exited.is_none() {
        terminate(&mut child)
    }
    outcome
}

#[test]
fn only_display_text_from_the_expected_session() {
    let mut stream = Stream::default();
    let event=serde_json::json!({"type":"stream_event","session_id":"01234567-89ab-cdef-0123-456789abcdef","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"partial"}}}).to_string();
    stream
        .consume(&event, &|t| assert_eq!(t, "partial"))
        .unwrap();
    assert_eq!(stream.bytes, 7);
    stream
        .consume(
            &event.replace("text_delta", "thinking_delta"),
            &|_| panic!(),
        )
        .unwrap();
    assert!(
        stream
            .consume(&event.replace("01234567", "11234567"), &|_| panic!())
            .is_err()
    );
    assert!(stream.result.is_none());
    let final_line = r#"{"type":"result","session_id":"01234567-89ab-cdef-0123-456789abcdef","result":"final","is_error":false,"subtype":"success"}"#;
    stream.consume(final_line, &|_| panic!()).unwrap();
    assert_eq!(stream.result.as_ref().unwrap().1, "final");
    assert!(stream.consume(final_line, &|_| panic!()).is_err());
}
