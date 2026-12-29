//! Shared, local-only orchestration for the CLI and desktop app.
pub mod claude;
pub mod codex;
pub mod edit;
mod platform;
pub use platform::{ToolInfo, doctor, harness_version};
pub mod routing;
pub mod verify;
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Harness {
    Codex,
    Claude,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prior: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prior_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    harness_version: Option<String>,
    agent: Harness,
    model: String,
    strengths: String,
    enabled: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub primary: String,
    profiles: std::collections::BTreeMap<String, Profile>,
}

impl Profile {
    pub fn model(&self) -> &str {
        &self.model
    }
    pub fn codex_model(&self) -> Option<&str> {
        matches!(self.agent, Harness::Codex).then_some(&self.model)
    }
}
impl Config {
    pub fn get(&self, id: &str) -> Result<&Profile> {
        self.profiles
            .get(id)
            .filter(|p| {
                !id.trim().is_empty()
                    && p.enabled
                    && p.prior.is_none_or(|x| x <= 100)
                    && p.prior_source.as_ref().is_none_or(|s| {
                        p.prior.is_some() && s.len() <= 512 && !s.chars().any(char::is_control)
                    })
                    && p.harness_version
                        .as_deref()
                        .is_none_or(platform::valid_version)
                    && !p.model.is_empty()
                    && !p.model.starts_with('-')
                    && !p.model.contains(char::is_whitespace)
            })
            .ok_or_else(|| format!("配置不可用或已停用：{id}").into())
    }

    pub fn validate(&self) -> Result<()> {
        if self.profiles.values().all(|p| !p.enabled) && self.primary.is_empty() {
            return Ok(());
        }
        self.get(&self.primary)?;
        for (id, profile) in &self.profiles {
            if profile.enabled {
                self.get(id)?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "phase", rename_all = "lowercase")]
pub enum Stage {
    Checkpoint,
    AttemptFailed {
        route: Box<routing::Route>,
    },
    Delta {
        text: String,
    },
    Session {
        profile: String,
        resumed: bool,
    },
    Proposal {
        profile: String,
    },
    Batch {
        credit: Option<Box<routing::Route>>,
        profile: String,
        reason: String,
        task: usize,
        state: &'static str,
    },
    Preparing {
        profile: String,
    },
    Editing {
        profile: String,
    },
    Inspecting {
        profile: String,
    },
    Direct {
        profile: String,
    },
    Planning {
        profile: String,
    },
    Delegated {
        profile: String,
        reason: String,
    },
    Reviewing {
        profile: String,
    },
}

fn isolate(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
}
fn terminate(child: &mut std::process::Child) {
    #[cfg(unix)]
    // SAFETY: process_group(0) puts this unreaped child in its own group.
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    #[cfg(windows)]
    let _ = crate::platform::tool("taskkill")
        .args(["/PID", &child.id().to_string(), "/T", "/F"])
        .status();
    let _ = child.kill();
    let _ = child.wait();
}
pub fn invoke(p: &Profile, prompt: &str, project: &Path, cancel: &AtomicBool) -> Result<String> {
    if cancel.load(Ordering::Acquire) {
        return Err("任务已停止".into());
    }
    let cmd = match p.agent {
        Harness::Codex => {
            let mut c = crate::platform::tool("codex");
            c.args([
                "exec",
                "--ephemeral",
                "--sandbox",
                "read-only",
                "--model",
                &p.model,
                "-",
            ]);
            c
        }
        Harness::Claude => {
            let mut c = crate::platform::tool("claude");
            c.args([
                "-p",
                "--tools",
                "",
                "--no-session-persistence",
                "--model",
                &p.model,
            ]);
            c
        }
    };

    collect(cmd, p, prompt, project, cancel)
}

fn collect(
    cmd: Command,
    p: &Profile,
    prompt: &str,
    project: &Path,
    cancel: &AtomicBool,
) -> Result<String> {
    output(cmd, &format!("{:?}", p.agent), prompt, project, cancel, 300)
}
fn output(
    mut cmd: Command,
    label: &str,
    prompt: &str,
    project: &Path,
    cancel: &AtomicBool,
    timeout: u64,
) -> Result<String> {
    if cancel.load(Ordering::Acquire) {
        return Err("任务已停止".into());
    }
    isolate(&mut cmd);
    let mut child = cmd
        .current_dir(project)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("无法启动 {label}，请检查安装路径和项目目录 ({e})"))?;
    // Drain both pipes concurrently so a verbose CLI cannot block on a full pipe.
    let mut input = child.stdin.take().unwrap();
    let out = child.stdout.take().unwrap();
    let prompt = prompt.to_owned();
    let writer = thread::spawn(move || input.write_all(prompt.as_bytes()));
    const LIMIT: u64 = 2 * 1024 * 1024;
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        out.take(LIMIT + 1).read_to_end(&mut bytes)?;
        Ok::<_, std::io::Error>(bytes)
    });
    let start = Instant::now();
    let status = loop {
        if cancel.load(Ordering::Acquire) || start.elapsed() > Duration::from_secs(timeout) {
            terminate(&mut child);
            return Err(if cancel.load(Ordering::Acquire) {
                "任务已停止"
            } else {
                "本地进程执行超时"
            }
            .into());
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        thread::sleep(Duration::from_millis(50));
    };
    if !status.success() {
        return Err(format!("{label} 执行失败 ({status})，请检查本地配置与任务输入").into());
    }
    // A CLI can exit before a helper closes its inherited copy of the output pipe.
    let drain = Instant::now();
    while !writer.is_finished() || !reader.is_finished() {
        if cancel.load(Ordering::Acquire) || drain.elapsed() > Duration::from_secs(2) {
            return Err("智能体退出后管道未关闭".into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    writer.join().map_err(|_| "写入智能体失败")??;
    let bytes = reader.join().map_err(|_| "读取智能体失败")??;
    if bytes.len() as u64 > LIMIT {
        return Err("智能体回复超过 2 MiB".into());
    }
    let text = String::from_utf8(bytes)?;
    if text.trim().is_empty() {
        return Err("智能体没有返回内容".into());
    }
    Ok(text.trim_end_matches(['\r', '\n']).to_owned())
}

pub fn ask(
    config: &Config,
    question: &str,
    selected: Option<&str>,
    run: impl Fn(&Profile, &str) -> Result<String>,
    progress: impl Fn(Stage),
) -> Result<String> {
    if question.trim().is_empty() || question.len() > 96 * 1024 {
        return Err("问题为空或超过 96 KiB".into());
    }
    if let Some(id) = selected {
        let p = config.get(id)?;
        progress(Stage::Direct {
            profile: id.to_owned(),
        });
        return run(
            p,
            &format!("Read-only question. Do not make changes.\n{question}"),
        );
    }
    routing::route(config, question, &[], false, run, progress).map(|(answer, _)| answer)
}

fn git(project: &Path, args: &[&str]) -> Result<String> {
    let out = crate::platform::tool("git")
        .current_dir(project)
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
        .args(args)
        .output()?;
    if !out.status.success() {
        return Err("无法读取 Git 状态，请确认当前目录为可访问的 Git 仓库。".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn status(project: &Path) -> Result<String> {
    let branch = git(project, &["status", "--short", "--branch"])?;
    let diff = git(project, &["diff", "--stat", "--no-ext-diff"])?;
    Ok(format!("{branch}{diff}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    fn ask(c: &Config, q: &str, run: impl Fn(&Profile, &str) -> Result<String>) -> Result<String> {
        super::ask(c, q, None, run, |_| {})
    }
    fn config() -> Config {
        serde_json::from_str(
            r#"{"primary":"a","profiles":{
            "a":{"agent":"codex","enabled":true,"model":"A","strengths":"planning"},
            "b":{"agent":"claude","enabled":true,"model":"B","strengths":"analysis"},
            "c":{"agent":"claude","enabled":false,"model":"C","strengths":"excluded"}}}"#,
        )
        .unwrap()
    }
    #[test]
    fn manual_uses_one_enabled_profile_without_planning() {
        let stages = std::cell::RefCell::new(vec![]);
        let result = super::ask(
            &config(),
            "测试",
            Some("b"),
            |p, q| {
                assert_eq!(p.model, "B");
                assert!(q.contains("测试"));
                Ok("plain response".into())
            },
            |e| stages.borrow_mut().push(e),
        )
        .unwrap();
        assert_eq!(result, "plain response");
        assert!(matches!(stages.borrow().as_slice(),[Stage::Direct{profile}] if profile=="b"));
        assert!(super::ask(&config(), "测试", Some("c"), |_, _| panic!(), |_| panic!()).is_err());
    }
    #[test]
    fn bad_decision_never_runs_worker() {
        for raw in [
            "yes",
            r#"{"action":"delegate","profile":"b","reason":"ok","command":"bad"}"#,
        ] {
            let called = Cell::new(false);
            assert!(
                ask(&config(), "q", |_, _| {
                    assert!(!called.replace(true));
                    Ok(raw.to_owned())
                })
                .is_err()
            );
        }
    }
    #[test]
    fn disabled_primary_never_starts() {
        let mut c = config();
        c.primary = "c".to_owned();
        assert!(c.validate().is_err());
        assert!(ask(&c, "q", |_, _| panic!()).is_err());
        assert!(ask(&config(), "   ", |_, _| panic!()).is_err());
    }
    #[test]
    fn may_disable_every_model() {
        let c:Config=serde_json::from_str(r#"{"primary":"","profiles":{"x":{"agent":"claude","model":"test","strengths":"","enabled":false}}}"#).unwrap();
        assert!(c.validate().is_ok());
        assert!(ask(&c, "q", |_, _| panic!()).is_err());
    }
    #[test]
    fn stage_order_and_draft() {
        let index = Cell::new(0);
        let stages = std::cell::RefCell::new(vec![]);
        let result = super::ask(
            &config(),
            "q",
            None,
            |_, prompt| {
                let i = index.get();
                index.set(i + 1);
                if i == 2 {
                    assert!(prompt.contains("DRAFT TEXT"));
                }
                Ok([
                    r#"```json
{"action":"delegate","profile":"b","reason":"specialist"}
```"#,
                    "DRAFT TEXT",
                    "OK",
                ][i]
                    .into())
            },
            |s| stages.borrow_mut().push(s),
        )
        .unwrap();
        assert_eq!(result, "OK");
        assert!(matches!(
            stages.borrow().as_slice(),
            [
                Stage::Planning { .. },
                Stage::Delegated { .. },
                Stage::Reviewing { .. }
            ]
        ));
    }
    #[test]
    fn direct() {
        assert_eq!(
            ask(&config(), "q", |_, _| Ok(
                r#"{"action":"answer","text":"ok"}"#.into()
            ))
            .unwrap(),
            "ok"
        );
    }
    #[test]
    fn delegate_then_review() {
        let step = Cell::new(0);
        let out = ask(&config(), "q", |p, prompt| {
            let i = step.get();
            step.set(i + 1);
            assert_eq!(p.model, ["A", "B", "A"][i]);
            assert!(!prompt.contains("excluded"));
            Ok([
                r#"{"action":"delegate","profile":"b","reason":"complex"}"#,
                "draft",
                "reviewed",
            ][i]
                .into())
        })
        .unwrap();
        assert_eq!(out, "reviewed");
    }
    #[test]
    fn refuses_unknown_and_disabled() {
        for id in ["c", "new"] {
            let count = Cell::new(0);
            assert!(
                ask(&config(), "q", |_, _| {
                    count.set(count.get() + 1);
                    Ok(format!(
                        r#"{{"action":"delegate","profile":"{id}","reason":"x"}}"#
                    ))
                })
                .is_err()
            );
            assert_eq!(count.get(), 1);
        }
    }
}
