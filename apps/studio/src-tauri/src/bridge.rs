use serde_json::Value;
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex, atomic::AtomicBool},
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct Bridge(pub Arc<Mutex<[Option<String>; 2]>>);

fn opencode(
    project: &Path,
    previous: Option<&str>,
    prompt: Option<&str>,
) -> Result<(String, String), String> {
    let exe = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("缺少用户目录")?)
        .join("Programs/ai.opencode.desktop/opencode-cli.exe");
    if !exe.is_absolute() || !exe.is_file() {
        return Err("未找到 OpenCode Desktop CLI".into());
    }
    let mut cmd = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    if prompt.is_some() {
        cmd.args(["run", "--format", "json"]);
        if let Some(id) = previous {
            cmd.args(["--session", id]);
        } else {
            cmd.args(["--title", "KM0 Studio"]);
        }
    } else {
        cmd.args(["session", "export", previous.ok_or("尚未创建会话")?]);
    }
    let mut child = cmd
        .current_dir(project)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap().take(8 * 1024 * 1024 + 1);
    let text = prompt.unwrap_or_default().to_owned();
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let _ = input.write_all(text.as_bytes());
    });
    thread::spawn(move || {
        let mut s = String::new();
        let _ = tx.send(output.read_to_string(&mut s).map(|_| s));
    });
    let start = Instant::now();
    let raw = loop {
        if start.elapsed() > Duration::from_secs(180) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("OpenCode 等待超时，后台任务可能仍在运行，请先核对客户端".into());
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                return Err(format!("OpenCode 退出 {status}，请检查登录及模型配置"));
            }
            break rx
                .recv_timeout(Duration::from_secs(3))
                .map_err(|_| "读取超时")?
                .map_err(|e| e.to_string())?;
        }
        thread::sleep(Duration::from_millis(50));
    };
    if raw.len() > 8 * 1024 * 1024 {
        return Err("OpenCode 输出过长".into());
    }
    parse(&raw, previous, prompt.is_none())
}

fn parse(raw: &str, previous: Option<&str>, refresh: bool) -> Result<(String, String), String> {
    let mut id = previous.unwrap_or_default().to_owned();
    let mut answer = String::new();
    if refresh {
        let data: Value = serde_json::from_str(raw).map_err(|_| "无法读取会话")?;
        if data["info"]["id"] != id {
            return Err("会话不匹配".into());
        }
        let msg = data["messages"]
            .as_array()
            .and_then(|a| a.iter().rev().find(|m| m["type"] != "idle"))
            .ok_or("没有消息")?;
        if msg["type"] != "assistant" || !msg["time"]["completed"].is_number() {
            return Err("尚无已完成的答复".into());
        }
        for item in msg["content"].as_array().ok_or("缺少正文")? {
            if item["type"] == "text" {
                answer.push_str(item["text"].as_str().unwrap_or_default());
            }
        }
    } else {
        let mut stopped = false;
        for line in raw.lines().filter(|l| !l.trim().is_empty()) {
            let event: Value = serde_json::from_str(line).map_err(|_| "OpenCode 消息格式异常")?;
            if event["type"] == "error" {
                return Err("OpenCode 执行失败，请检查客户端".into());
            }
            let sid = event["sessionID"].as_str().ok_or("缺少会话 ID")?;
            if id.is_empty() && sid.starts_with("ses_") {
                id = sid.to_owned();
            }
            if sid != id || id.is_empty() {
                return Err("会话不匹配".into());
            }
            let part = &event["part"];
            match event["type"].as_str() {
                Some("step_start") => {
                    answer.clear();
                    stopped = false;
                }
                Some("text") => answer.push_str(part["text"].as_str().unwrap_or_default()),
                Some("step_finish") => stopped = part["reason"] == "stop",
                _ => {}
            }
        }
        if !stopped {
            return Err("未收到正常结束事件".into());
        }
    }
    if answer.trim().is_empty() || answer.len() > 2 * 1024 * 1024 {
        return Err("答复为空或过长".into());
    }
    Ok((id, answer))
}

#[tauri::command]
pub(crate) async fn bridge_turn(
    desktop: tauri::State<'_, super::Desktop>,
    bridge: tauri::State<'_, Bridge>,
    client: String,
    action: String,
    prompt: String,
    model: String,
    session: Option<String>,
) -> Result<(String, String), String> {
    let project = desktop.project.clone();
    let sessions = bridge.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let index = match client.as_str() {
            "Codex" => 0,
            "OpenCode" => 1,
            _ => return Err("不支持该客户端".into()),
        };
        let mut guard = sessions.try_lock().map_err(|_| "另一个桌面请求正在执行")?;
        let previous = match action.as_str() {
            "new" => None,
            "send" | "refresh" if session.is_some() && session == guard[index] => {
                session.as_deref()
            }
            _ => return Err("当前窗口没有此会话，请新建".into()),
        };
        let refresh = action == "refresh";
        if !refresh && (prompt.trim().is_empty() || prompt.len() > 65536) {
            return Err("请输入 64 KiB 以内的任务".into());
        }
        let result = if index == 1 {
            opencode(&project, previous, (!refresh).then_some(prompt.as_str()))?
        } else if refresh {
            let id = previous.ok_or("尚无会话")?;
            (
                id.to_string(),
                km0::codex::latest_reply(&project, id).map_err(|e| e.to_string())?,
            )
        } else {
            if model.trim().is_empty() {
                return Err("请填写 Codex 模型 ID".into());
            }
            km0::codex::Request {
                project: &project,
                model: &model,
                previous,
                ephemeral: false,
                prompt: &prompt,
                cancel: &AtomicBool::new(false),
            }
            .run(|_| {})
            .map_err(|e| e.to_string())?
        };
        guard[index] = Some(result.0.clone());
        Ok(result)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[test]
#[ignore = "two real OpenCode requests"]
fn live_opencode_bridge() {
    let dir = std::env::temp_dir().join("km0-bridge-probe-38");
    let (id, a) = opencode(&dir, None, Some("Reply only KM0-P79. No tools.")).unwrap();
    println!("{id}: {a}");
    assert_eq!(a.trim(), "KM0-P79");
    let (same, b) = opencode(
        &dir,
        Some(&id),
        Some("Repeat the previous answer exactly. No tools."),
    )
    .unwrap();
    assert_eq!(same, id);
    assert_eq!(a.trim(), b.trim());
    assert_eq!(opencode(&dir, Some(&id), None).unwrap().1.trim(), a.trim());
}

#[test]
fn refresh_skips_idle_but_not_pending_user() {
    let data = r#"{"info":{"id":"ses_test"},"messages":[{"type":"assistant","time":{"completed":1},"content":[{"type":"reasoning","text":"private"},{"type":"text","text":"OK"}]},{"type":"idle"}]}"#;
    assert_eq!(parse(data, Some("ses_test"), true).unwrap().1, "OK");
    assert!(parse(data, Some("ses_other"), true).is_err());
    assert!(parse(&data.replace("idle", "user"), Some("ses_test"), true).is_err());
}
