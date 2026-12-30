//! One stdio App Server per turn. Only thread IDs issued by this backend are resumed.
use crate::{Result, isolate, terminate};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

struct Server {
    child: Child,
    messages: Receiver<Value>,
    outbound: Option<mpsc::SyncSender<Value>>,
    deadline: Instant,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.outbound.take();
        for _ in 0..12 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        terminate(&mut self.child);
    }
}

// Refuse even if a server unexpectedly requests approval in read-only mode.
// Never forward command arguments, tool input or credential prompts.
fn refusal(request: &Value) -> Value {
    let id = &request["id"];
    let result = match request["method"].as_str().unwrap_or_default() {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
            json!({"decision":"decline"})
        }
        "item/permissions/requestApproval" => json!({"permissions":{},"scope":"turn"}),
        "execCommandApproval" | "applyPatchApproval" => json!({"decision":"denied"}),
        _ => {
            return json!({"id":id,"error":{"code":-32601,"message":"Unsupported in KM0 read-only mode"}});
        }
    };
    json!({"id":id,"result":result})
}

impl Server {
    fn spawn(command: &mut Command, project: &Path) -> Result<Self> {
        isolate(command);
        let mut child = command
            .args(["app-server", "--listen", "stdio://"])
            .current_dir(project)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Codex App Server 启动失败：{e}"))?;
        // A stalled App Server can stop draining stdin in the middle of a long
        // turn. Keep cancellation and timeout checks independent of that pipe.
        let mut stdin = child.stdin.take().unwrap();
        let (outbound, requests) = mpsc::sync_channel::<Value>(8);
        thread::spawn(move || {
            for value in requests {
                if writeln!(stdin, "{value}")
                    .and_then(|()| stdin.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let (tx, messages) = mpsc::sync_channel(16);
        thread::spawn(move || {
            loop {
                let mut line = String::new();
                if reader
                    .by_ref()
                    .take(8 * 1024 * 1024)
                    .read_line(&mut line)
                    .is_err()
                    || !line.ends_with('\n')
                {
                    break;
                }
                let Ok(value) = serde_json::from_str(&line) else {
                    break;
                };
                if tx.send(value).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            messages,
            outbound: Some(outbound),
            deadline: Instant::now() + Duration::from_secs(300),
        })
    }
    fn send(&mut self, value: Value) -> Result<()> {
        self.outbound
            .as_ref()
            .ok_or("Codex 已关闭")?
            .try_send(value)
            .map_err(|_| "Codex 输入队列已满或关闭".into())
    }
    fn next(&mut self, cancel: &AtomicBool) -> Result<Value> {
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err("任务已停止".into());
            }
            if Instant::now() >= self.deadline {
                return Err("Codex 执行超时".into());
            }
            match self.messages.recv_timeout(Duration::from_millis(40)) {
                Ok(msg) if msg.get("method").is_some() && msg.get("id").is_some() => {
                    // No approval, elicitation, dynamic tools or credential exchange in this client.
                    self.send(refusal(&msg))?;
                }
                Ok(msg) => return Ok(msg),
                Err(RecvTimeoutError::Disconnected) => {
                    return Err("Codex 进程退出或消息无效，请检查版本和登录状态".into());
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
    fn call(&mut self, id: u32, method: &str, params: Value, cancel: &AtomicBool) -> Result<Value> {
        if cancel.load(Ordering::Acquire) {
            return Err("任务已停止".into());
        }
        self.send(json!({"id":id,"method":method,"params":params}))?;
        loop {
            let message = self.next(cancel)?;
            if message["id"] == id {
                return message.get("result").cloned().ok_or_else(|| {
                    format!("Codex {method} 失败，请检查模型配置、会话与登录状态").into()
                });
            }
        }
    }
}

pub struct Request<'a> {
    pub project: &'a Path,
    pub model: &'a str,
    pub previous: Option<&'a str>,
    pub ephemeral: bool,
    pub prompt: &'a str,
    pub cancel: &'a AtomicBool,
}
impl Request<'_> {
    pub fn run(&self, delta: impl Fn(&str)) -> Result<(String, String)> {
        self.execute(&mut crate::platform::tool("codex"), delta)
    }
    fn execute(&self, command: &mut Command, delta: impl Fn(&str)) -> Result<(String, String)> {
        if self.prompt.trim().is_empty() || self.prompt.len() > 512 * 1024 {
            return Err("问题为空或过长".into());
        }
        let mut server = Server::spawn(command, self.project)?;
        server.call(
            1,
            "initialize",
            json!({"clientInfo":{"name":"km0_studio","version":env!("CARGO_PKG_VERSION")}}),
            self.cancel,
        )?;
        server.send(json!({"method":"initialized"}))?;
        let mut params = json!({"model":self.model,"cwd":self.project,"sandbox":"read-only","approvalPolicy":"never"});
        let method = if let Some(previous) = self.previous {
            params["threadId"] = json!(previous);
            params["excludeTurns"] = json!(true);
            "thread/resume"
        } else {
            params["ephemeral"] = json!(self.ephemeral);
            "thread/start"
        };
        let ready = server.call(2, method, params, self.cancel)?;
        let thread = ready["thread"]["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Codex 缺少会话编号")?;
        if self.previous.is_some_and(|id| id != thread)
            || ready["sandbox"]["type"] != "readOnly"
            || ready["approvalPolicy"] != "never"
            || ready["model"] != self.model
            || ready["cwd"]
                .as_str()
                .and_then(|p| Path::new(p).canonicalize().ok())
                != Some(self.project.canonicalize()?)
        {
            return Err("Codex 返回的会话、目录、模型或只读策略不符，未发送问题".into());
        }
        let started = server.call(
            3,
            "turn/start",
            json!({"threadId":thread,"input":[{"type":"text","text":self.prompt}]}),
            self.cancel,
        )?;
        let turn = started["turn"]["id"].as_str().ok_or("Codex 缺少轮次编号")?;
        let mut answer = String::new();
        let mut streamed = 0;
        loop {
            let msg = match server.next(self.cancel) {
                Ok(msg) => msg,
                Err(e) => {
                    let _=server.send(json!({"id":4,"method":"turn/interrupt","params":{"threadId":thread,"turnId":turn}}));
                    return Err(e);
                }
            };
            let p = &msg["params"];
            if p["threadId"] != thread {
                continue;
            }
            match msg["method"].as_str() {
                Some("item/agentMessage/delta") if p["turnId"] == turn => {
                    let text = p["delta"].as_str().ok_or("Codex 增量消息无效")?;
                    streamed += text.len();
                    if streamed > 2 * 1024 * 1024 {
                        return Err("Codex 输出过长".into());
                    }
                    delta(text);
                }
                Some("item/completed")
                    if p["turnId"] == turn
                        && p["item"]["type"] == "agentMessage"
                        && p["item"]["phase"] != "commentary" =>
                {
                    answer = p["item"]["text"].as_str().unwrap_or_default().to_owned();
                }
                Some("turn/completed") if p["turn"]["id"] == turn => {
                    if p["turn"]["status"] != "completed" {
                        return Err("Codex 未完成此轮，未采用部分输出".into());
                    }
                    if answer.trim().is_empty() || answer.len() > 2 * 1024 * 1024 {
                        return Err("Codex 缺少有效最终回复".into());
                    }
                    return Ok((thread.to_owned(), answer));
                }
                _ => {}
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::cell::RefCell;
    const SCRIPT: &str = r#"
set -eu
read -r hello
echo '{"id":1,"result":{}}'
read -r initialized
read -r start
case "$start" in
  *thread/resume*) case "$start" in *abc*) ;; *) exit 12;; esac ;;
  *thread/start*) ;;
  *) exit 13 ;;
esac
printf '{"id":2,"result":{"model":"test","approvalPolicy":"never","sandbox":{"type":"readOnly"},"cwd":"%s","thread":{"id":"abc"}}}\n' "$PWD"
read -r turn
echo '{"id":3,"result":{"turn":{"id":"turn"}}}'
echo '{"method":"item/agentMessage/delta","params":{"threadId":"other","turnId":"turn","delta":"wrong"}}'
echo '{"method":"item/agentMessage/delta","params":{"threadId":"abc","turnId":"turn","delta":"partial"}}'
"#;
    fn request(cancel: &AtomicBool) -> Request<'_> {
        Request {
            project: Path::new("/"),
            model: "test",
            previous: Some("abc"),
            ephemeral: false,
            prompt: "question",
            cancel,
        }
    }
    fn server(rest: &str) -> Command {
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c").arg(format!("{SCRIPT}\n{rest}"));
        cmd
    }
    #[test]
    fn only_final_message_of_matching_turn_is_returned() {
        let streamed = RefCell::new(String::new());
        let mut cmd = server(
            r#"
echo '{"method":"item/commandExecution/requestApproval","id":21,"params":{}}'
read -r reply
case "$reply" in *21*decline*) ;; *) exit 4;; esac
echo '{"method":"item/permissions/requestApproval","id":"perm","params":{"permissions":{"network":{"enabled":true}}}}'
read -r reply
case "$reply" in *perm*'"permissions":{}'*'"scope":"turn"'*) ;; *) exit 5;; esac
echo '{"method":"account/chatgptAuthTokens/refresh","id":22,"params":{}}'
read -r reply
case "$reply" in *-32601*) ;; *) exit 4;; esac
echo '{"method":"item/completed","params":{"threadId":"abc","turnId":"other","item":{"type":"agentMessage","text":"wrong"}}}'
echo '{"method":"item/completed","params":{"threadId":"abc","turnId":"turn","item":{"type":"agentMessage","text":"final"}}}'
echo '{"method":"turn/completed","params":{"threadId":"abc","turn":{"id":"turn","status":"completed"}}}'
"#,
        );
        let result = request(&AtomicBool::new(false))
            .execute(&mut cmd, |s| streamed.borrow_mut().push_str(s))
            .unwrap();
        assert_eq!(result, ("abc".into(), "final".into()));
        assert_eq!(streamed.into_inner(), "partial");
    }
    #[test]
    fn incomplete_output_is_never_returned_as_success() {
        let mut cmd = server(
            r#"echo '{"method":"turn/completed","params":{"threadId":"abc","turn":{"id":"turn","status":"failed"}}}'"#,
        );
        assert!(
            request(&AtomicBool::new(false))
                .execute(&mut cmd, |_| {})
                .is_err()
        );
    }
    #[test]
    fn cancellation_sends_interrupt() {
        let cancel = AtomicBool::new(false);
        let dir = std::env::temp_dir().join(format!("km0-interrupt-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut cmd = server(r#"read -r reply; printf '%s' "$reply" > "$MARKER""#);
        let marker = dir.join("request");
        cmd.env("MARKER", &marker);
        assert!(
            request(&cancel)
                .execute(&mut cmd, |_| cancel.store(true, Ordering::Release))
                .is_err()
        );
        let msg: Value = serde_json::from_slice(&std::fs::read(&marker).unwrap()).unwrap();
        assert_eq!(msg["method"], "turn/interrupt");
        assert_eq!(msg["params"]["turnId"], "turn");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn stalled_prompt_pipe_remains_cancellable() {
        let cancel = AtomicBool::new(false);
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c").arg(format!(
            "{}\nsleep 5",
            SCRIPT.split("read -r turn").next().unwrap()
        ));
        let long = "x".repeat(500 * 1024);
        let mut req = request(&cancel);
        req.prompt = &long;
        let start = Instant::now();
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(250));
                cancel.store(true, Ordering::Release);
            });
            let err = req.execute(&mut cmd, |_| panic!()).unwrap_err();
            assert!(err.to_string().contains("停止"), "{err}");
        });
        assert!(start.elapsed() < Duration::from_secs(3));
    }
    #[test]
    fn mismatched_session_is_rejected_before_question() {
        let flag = AtomicBool::new(false);
        let mut req = request(&flag);
        req.previous = Some("abc-different");
        let err = req
            .execute(&mut server("exit 0"), |_| panic!())
            .unwrap_err();
        assert!(err.to_string().contains("未发送问题"));
    }
}

/// Read only final assistant text, never tool payloads or reasoning.
pub fn latest_reply(project: &Path, thread: &str) -> Result<String> {
    let cancel = AtomicBool::new(false);
    let mut server = Server::spawn(&mut crate::platform::tool("codex"), project)?;
    server.call(
        1,
        "initialize",
        json!({"clientInfo":{"name":"km0_studio","version":env!("CARGO_PKG_VERSION")}}),
        &cancel,
    )?;
    server.send(json!({"method":"initialized"}))?;
    let data = server.call(
        2,
        "thread/read",
        json!({"threadId":thread,"includeTurns":true}),
        &cancel,
    )?;
    let t = &data["thread"];
    if t["id"] != thread
        || t["cwd"]
            .as_str()
            .and_then(|s| Path::new(s).canonicalize().ok())
            != Some(project.canonicalize()?)
    {
        return Err("会话或项目不匹配".into());
    }
    let turn = t["turns"]
        .as_array()
        .and_then(|a| a.last())
        .ok_or("没有轮次")?;
    if turn["status"] != "completed" {
        return Err("最新一轮尚未成功完成".into());
    }
    let item = turn["items"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .rev()
                .find(|i| i["type"] == "agentMessage" && i["phase"] != "commentary")
        })
        .ok_or("没有最终答复")?;
    Ok(item["text"].as_str().ok_or("答复格式错误")?.to_owned())
}

#[test]
#[ignore = "real Codex account, two requests in an empty test project"]
fn live_codex_bridge() {
    let path = std::env::temp_dir().join("km0-bridge-probe-38");
    let model = std::env::var("KM0_TEST_MODEL").unwrap();
    let send = |previous: Option<&str>, prompt: &str| {
        Request {
            project: &path,
            model: &model,
            previous,
            ephemeral: false,
            prompt,
            cancel: &AtomicBool::new(false),
        }
        .run(|_| {})
        .unwrap()
    };
    let (id, answer) = send(None, "Reply only KM0-R83. No tools.");
    println!("thread {id}: {answer}");
    assert_eq!(answer.trim(), "KM0-R83");
    let (same, reply) = send(
        Some(&id),
        "Repeat your previous response exactly. No tools.",
    );
    assert_eq!(same, id);
    assert_eq!(reply.trim(), answer.trim());
    assert_eq!(latest_reply(&path, &id).unwrap().trim(), reply.trim());
}
