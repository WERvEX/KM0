//! Opt-in project checks. Only the desktop user chooses a fixed command.
use crate::{isolate, terminate};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::Path,
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Check {
    Cargo,
    Npm,
    Pnpm,
    Unittest,
}
impl Check {
    fn args(self) -> &'static [&'static str] {
        match self {
            Self::Cargo => &["cargo", "test", "--locked"],
            Self::Npm => &["npm", "test"],
            Self::Pnpm => &["pnpm", "test"],
            Self::Unittest => &["python3", "-m", "unittest", "discover", "-s", "tests"],
        }
    }
}
#[derive(Serialize)]
pub struct OptionItem {
    pub id: Check,
    pub label: String,
}
pub fn available(project: &Path) -> Vec<OptionItem> {
    let mut checks = vec![];
    if project.join("Cargo.toml").is_file() && project.join("Cargo.lock").is_file() {
        checks.push(Check::Cargo)
    }
    if let Ok(data) = fs::read(project.join("package.json"))
        && let Ok(pkg) = serde_json::from_slice::<serde_json::Value>(&data)
        && pkg["scripts"]["test"]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
    {
        checks.push(if project.join("pnpm-lock.yaml").is_file() {
            Check::Pnpm
        } else {
            Check::Npm
        });
    }
    if project.join("tests").is_dir()
        && (project.join("pyproject.toml").is_file()
            || fs::read_dir(project.join("tests")).is_ok_and(|mut entries| {
                entries.any(|e| e.is_ok_and(|f| f.path().extension().is_some_and(|x| x == "py")))
            }))
    {
        checks.push(Check::Unittest)
    }
    checks
        .into_iter()
        .map(|id| OptionItem {
            id,
            label: id.args().join(" "),
        })
        .collect()
}
#[derive(Serialize)]
pub struct Report {
    pub command: String,
    pub status: String,
    pub elapsed_ms: u128,
    pub exit_code: Option<i32>,
    pub tail: String,
}
impl Report {
    pub fn failed(&self) -> bool {
        self.exit_code.is_some_and(|code| code != 0) && self.status != "未发现测试"
    }
}
const LIMIT: usize = 8192;
fn drain(
    mut pipe: impl Read + Send + 'static,
    tail: Arc<Mutex<Vec<u8>>>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = [0; 4096];
        while let Ok(n) = pipe.read(&mut buf) {
            if n == 0 {
                break;
            }
            let mut bytes = tail.lock().unwrap();
            bytes.extend_from_slice(&buf[..n]);
            let drop_len = bytes.len().saturating_sub(LIMIT);
            bytes.drain(..drop_len);
        }
    })
}
fn summary(check: Check, tail: &str) -> &'static str {
    let positive = |s: &str| s.parse::<usize>().is_ok_and(|n| n > 0);
    // A wrapper can exit zero after a failing sub-suite. Treat conflicting
    // summaries conservatively, even if another suite reported passed tests.
    if tail.lines().any(|line| {
        let words = line.split_whitespace().collect::<Vec<_>>();
        match check {
            Check::Cargo => matches!(&words[..], ["test", "result:", "FAILED.", ..]),
            Check::Unittest => line.trim() == "FAILED" || line.trim().starts_with("FAILED ("),
            _ => matches!(
                &words[..],
                ["#", "fail", n] | ["Tests", n, "failed", ..] | ["Tests:", n, "failed,", ..]
                if positive(n)
            ),
        }
    }) {
        return "命令退出成功，但日志含失败摘要，请核对输出";
    }
    for line in tail.lines() {
        let words = line.split_whitespace().collect::<Vec<_>>();
        let found = match check {
            Check::Cargo => {
                matches!(&words[..],["test","result:","ok.",n,"passed;",..] if positive(n))
            }
            Check::Unittest => {
                matches!(&words[..],["Ran",n,"test"|"tests","in",..] if positive(n))
                    && tail.lines().any(|l| l == "OK")
            }
            _ => matches!(&words[..],["#","pass",n] | ["Tests",n,"passed",..] if positive(n)),
        };
        if found {
            return "命令成功，检测到通过的测试";
        }
    }
    "命令成功，未确认有测试通过"
}
pub fn run(project: &Path, check: Check, cancel: &AtomicBool) -> Report {
    let start = Instant::now();
    let args = check.args();
    let mut report = Report {
        command: args.join(" "),
        status: String::new(),
        elapsed_ms: 0,
        exit_code: None,
        tail: String::new(),
    };
    if !available(project).iter().any(|c| c.id == check) {
        report.status = "项目配置已变化，未启动测试".into();
        return report;
    }
    if cancel.load(Ordering::Acquire) {
        report.status = "已取消，未启动测试".into();
        return report;
    }
    let mut cmd = crate::platform::tool(args[0]);
    cmd.args(&args[1..])
        .current_dir(project)
        .env("CI", "true")
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    isolate(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            report.status = format!("启动失败：{e}");
            return report;
        }
    };
    let tail = Arc::new(Mutex::new(Vec::new()));
    let stdout = drain(child.stdout.take().unwrap(), tail.clone());
    let stderr = drain(child.stderr.take().unwrap(), tail.clone());
    loop {
        let stopped = cancel.load(Ordering::Acquire);
        if stopped || start.elapsed() >= Duration::from_secs(300) {
            terminate(&mut child);
            report.status = if stopped {
                "测试已停止"
            } else {
                "测试超时"
            }
            .into();
            break;
        }
        match child.try_wait() {
            Ok(None) => thread::sleep(Duration::from_millis(40)),
            Ok(Some(status)) => {
                report.exit_code = status.code();
                if !status.success() {
                    report.status = format!("命令失败（{status}）")
                }
                break;
            }
            Err(e) => {
                terminate(&mut child);
                report.status = format!("无法获取测试结果：{e}");
                break;
            }
        }
    }
    // A detached subprocess may retain the pipe. Don't block the UI on EOF.
    for _ in 0..25 {
        if stdout.is_finished() && stderr.is_finished() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    report.tail = String::from_utf8_lossy(&tail.lock().unwrap()).into_owned();
    if check == Check::Unittest
        && matches!(report.exit_code, Some(0 | 5))
        && report
            .tail
            .lines()
            .any(|l| l.starts_with("Ran 0 tests in "))
    {
        report.status = "未发现测试".into();
    } else if report.status.is_empty() {
        report.status = summary(check, &report.tail).into()
    }
    report.elapsed_ms = start.elapsed().as_millis();
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_infer_pass_from_exit_code_alone() {
        assert!(summary(Check::Cargo, "test result: ok. 0 passed;").contains("未确认"));
        assert!(summary(Check::Cargo, "test result: ok. 1 passed;").contains("检测到"));
        assert!(summary(Check::Npm, "# pass 2").contains("检测到"));
        for (check, log) in [
            (Check::Npm, "# pass 2\n# fail 1"),
            (Check::Pnpm, "Tests 5 passed\nTests 3 failed"),
            (
                Check::Cargo,
                "test result: ok. 1 passed;\ntest result: FAILED. 0 passed;",
            ),
            (Check::Unittest, "Ran 1 test in 0.2s\nOK\nFAILED (errors=1)"),
        ] {
            assert!(summary(check, log).contains("失败摘要"));
        }
        assert!(summary(Check::Npm, "# pass 2\n# fail 0").contains("检测到"));
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn exercise_unittest() {
        let dir = std::env::temp_dir().join(format!("km0-check-{}", std::process::id()));
        fs::create_dir_all(dir.join("tests")).unwrap();
        let cancel = AtomicBool::new(false);
        let execute = || run(&dir, Check::Unittest, &cancel);
        assert!(execute().status.contains("未启动"));
        let file = dir.join("tests/test_change.py");
        fs::write(&file, "").unwrap();
        assert_eq!(execute().status, "未发现测试");
        fs::write(&file,"import unittest\nclass Case(unittest.TestCase):\n def test_sum(self): self.assertEqual(1+2,3)").unwrap();
        assert!(execute().status.contains("检测到"));
        fs::write(&file, "raise Exception('broken')").unwrap();
        assert_eq!(execute().exit_code, Some(1));
        fs::write(&file, "import time; time.sleep(10)").unwrap();
        thread::scope(|s| {
            s.spawn(|| {
                thread::sleep(Duration::from_millis(100));
                cancel.store(true, Ordering::Release)
            });
            assert!(execute().status.contains("停止"))
        });
        fs::remove_dir_all(dir).unwrap()
    }
}
