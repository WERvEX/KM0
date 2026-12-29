//! End-to-end desktop commands with deterministic CLI stand-ins and a real Git project.
use super::*;
use km0::verify::Check;
use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn standalone() {
    // Isolate PATH changes from the parallel Rust test process.
    if env::var_os("KM0_WORKFLOW_CHILD").is_some() {
        tauri::async_runtime::block_on(exercise());
        return;
    }
    run_workflow(false)
}

#[test]
#[ignore = "requires companions-smoke.py with a disposable TerraceMem and KM0 Runner environment"]
fn companions() {
    run_workflow(true)
}

fn run_workflow(companions: bool) {
    let root = env::temp_dir().join(format!("km0 workflow {}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for tool in ["codex", "claude"] {
        let path = root.join(tool);
        fs::write(&path, include_str!("workflow.py")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut cmd = Command::new(env::current_exe().unwrap());
    cmd.args(["--exact", "workflow::standalone", "--nocapture"])
        .current_dir(&root)
        .env_clear()
        .env("HOME", &root)
        .env("PATH", format!("{}:/usr/bin:/bin", root.display()))
        .env("KM0_WORKFLOW_CHILD", "1");
    if companions {
        if let Some(dir) = env::var_os("KM0_TEST_RESTART") {
            cmd.env("KM0_TEST_RESTART", dir);
        }
        let port = env::var("KM0_TEST_PORT").unwrap().parse::<u16>().unwrap();
        let file = root.join("memory.json");
        fs::write(&file,json!({"project":root.join("样例 repo"),"port":port,"tenant_id":"studio","namespace":"smoke","user_id":"fixture","api_key":"fixture","allow_write":true}).to_string()).unwrap();
        cmd.env("KM0_TERRACEMEM", file)
            .env("KM0_TEST_START", env::var_os("KM0_TEST_START").unwrap())
            .env(
                "KM0_RUNNER",
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../optional/runner/studio.py"),
            )
            .env("KM0_RUNNER_PYTHON", env::var_os("KM0_TEST_PYTHON").unwrap());
    }
    let result = cmd.status().unwrap();
    fs::remove_dir_all(root).unwrap();
    assert!(result.success());
}

async fn exercise() {
    let root = env::current_dir().unwrap();
    let project = root.join("样例 repo");
    fs::create_dir(&project).unwrap();
    fs::create_dir(project.join("tests")).unwrap();
    let path = project.join("calc.py");
    fs::write(&path, "value = 0\n").unwrap();
    fs::write(project.join("tests/test_calc.py"),"import unittest, calc\nclass Test(unittest.TestCase):\n    def test_value(self): self.assertEqual(calc.value, 42)\n").unwrap();
    for args in [["init", "-q"], ["add", "."]] {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(&project)
                .status()
                .unwrap()
                .success()
        );
    }
    let file = root.join("profiles.json");
    fs::write(
        &file,
        json!({"primary":"lead","profiles":{
            "lead":{"agent":"codex","enabled":true,"model":"planner","strengths":"plan"},
            "dev":{"agent":"claude","enabled":true,"model":"worker","strengths":"edit"},
            "off":{"agent":"codex","enabled":false,"model":"excluded","strengths":"never"}
        }})
        .to_string(),
    )
    .unwrap();
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let gateway = fallback::Gateway::fixture(&project, listener.local_addr().unwrap().port());
    let app = tauri::test::mock_app();
    app.manage(Desktop {
        gateway: Some(Ok(gateway)),
        failed_question: Default::default(),
        undo: Default::default(),
        memory: memory::load(&project),
        checkpoint: Default::default(),
        runner: env::var_os("KM0_RUNNER").map(PathBuf::from),
        project,
        file,
        profiles: Default::default(),
        sessions: root.join("sessions"),
        proposal: Default::default(),
        external: true,
        active: Default::default(),
    });
    let state = || app.state::<Desktop>();
    assert!(settings(state()).unwrap().config.is_some());
    let companions = env::var_os("KM0_RUNNER").is_some();
    assert_eq!(settings(state()).unwrap().runner, companions);
    assert_eq!(settings(state()).unwrap().memory, companions);
    if companions {
        let query = "Studio testing".to_string();
        assert!(memory::recall(state(), query.clone()).await.is_err());
        assert_eq!(
            project_files(state()).await.unwrap(),
            ["calc.py", "tests/test_calc.py"]
        );
        fs::write(env::var_os("KM0_TEST_START").unwrap(), b"ready").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            match memory::recall(state(), query.clone()).await {
                Ok(entries) => {
                    assert!(entries.is_empty());
                    break;
                }
                Err(error) => {
                    assert!(std::time::Instant::now() < deadline, "{error}");
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
            }
        }
        let receipt =
            memory::commit_memory(state(), "Studio testing uses local Git projects.".into())
                .await
                .unwrap();
        assert!(receipt.contains("已归档"), "{receipt}");
        let entries = memory::recall(state(), query).await.unwrap();
        assert!(
            entries.iter().any(|v| v.contains("Studio testing")),
            "{entries:?}"
        );
        if let Some(dir) = env::var_os("KM0_TEST_RESTART") {
            let dir = std::path::PathBuf::from(dir);
            fs::write(dir.join("restart"), b"").unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(75);
            loop {
                assert!(
                    std::time::Instant::now() < deadline,
                    "memory recovery timed out"
                );
                if dir.join("online").exists()
                    && let Ok(entries) = memory::recall(state(), "Studio testing".into()).await
                {
                    assert!(
                        entries
                            .iter()
                            .any(|v| v.contains("Studio testing uses local Git projects"))
                    );
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
    }
    assert_eq!(
        project_files(state()).await.unwrap(),
        ["calc.py", "tests/test_calc.py"]
    );
    let request = |id: &str, question: &str| Request {
        operation: Operation::Edit,
        batch: false,
        local_batch: false,
        replan: false,
        auto_checkpoint: false,
        resume: false,
        native: true,
        votes: vec![],
        team: false,
        id: id.into(),
        conversation: "thread".into(),
        question: question.into(),
        plain: Some(question.into()),
        selected: None,
        edit_path: Some("calc.py".into()),
    };
    let channel = || Channel::new(|_| Ok(()));
    let mut q = request("q", "explain");
    q.native = false;
    q.edit_path = None;
    let answer = chat(state(), q, channel()).await.unwrap();
    assert_eq!(answer.answer, "reviewed answer");
    let retry = |text: &str| fallback::fallback_answer(state(), "retry".into(), text.into());
    assert!(retry("fixture fail").await.is_err());
    let mut broken = request("retry", "fixture fail");
    broken.edit_path = None;
    broken.native = false;
    broken.question =
        "Earlier conversation (context only): PRIVATE\nCurrent question: fixture fail".into();
    assert!(chat(state(), broken, channel()).await.is_err());
    assert!(retry("different").await.is_err());
    let server = std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Read, Write};
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(&stream);
        let mut len = 0;
        loop {
            let mut line = String::new();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" {
                break;
            }
            if let Some(v) = line.to_lowercase().strip_prefix("content-length: ") {
                len = v.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; len];
        reader.read_exact(&mut body).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            json!({"model":"backup","stream":false,"messages":[{"role":"user","content":"fixture fail"}]})
        );
        let response = r#"{"choices":[{"message":{"content":"backup reply"}}]}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{response}",
            response.len()
        )
        .unwrap();
    });
    assert_eq!(retry("fixture fail").await.unwrap(), "backup reply");
    server.join().unwrap();
    assert!(retry("fixture fail").await.is_err());
    let draft = chat(state(), request("101", "fix"), channel())
        .await
        .unwrap();
    assert_eq!(draft.author.as_deref(), Some("dev"));
    assert!(draft.verdict.unwrap().contains("reject"));
    assert!(chat(state(), request("b", "fix"), channel()).await.is_err());
    assert!(drafts::shelve(state(), "101".into(), 1).is_err());
    drafts::shelve(state(), "101".into(), 0).unwrap();
    assert!(state().proposal.lock().unwrap().is_none());
    let reopen = || {
        drafts::restore_draft(
            state(),
            "101".into(),
            "fix".into(),
            "calc.py".into(),
            Operation::Edit,
        )
    };
    fs::write(&path, "value = 3\n").unwrap();
    assert!(reopen().await.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "value = 3\n");
    fs::write(&path, "value = 0\n").unwrap();
    reopen().await.unwrap();
    assert!(reopen().await.is_err());
    let test = Check::Unittest;
    let failed = trial(state(), "101".into(), 0, test, true).await.unwrap();
    assert!(failed.report.failed());
    assert!(failed.revised.unwrap().verdict.unwrap().contains("accept"));
    assert!(
        decide(state(), "101".into(), true, Operation::Edit, 0, None)
            .await
            .is_err()
    );
    let passed = trial(state(), "101".into(), 1, test, false).await.unwrap();
    assert!(passed.report.status.contains("检测到通过"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "value = 0\n");
    let written = decide(state(), "101".into(), true, Operation::Edit, 1, Some(test))
        .await
        .unwrap();
    assert!(written.report.unwrap().status.contains("检测到通过"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "value = 42\n");
    assert!(undo_write(state(), "b".into()).await.is_err());
    undo_write(state(), "101".into()).await.unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "value = 0\n");
    let mut next = request("b", "again");
    next.votes =
        serde_json::from_value(json!([{"route":draft.route.unwrap(),"accepted":true}])).unwrap();
    let rerouted = chat(state(), next, channel()).await.unwrap();
    assert_eq!(serde_json::to_value(rerouted.route).unwrap()["samples"], 1);
    decide(state(), "b".into(), false, Operation::Edit, 0, None)
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "value = 0\n");
    let group = |resume| Request {
        batch: true,
        local_batch: !companions,
        replan: resume,
        auto_checkpoint: !resume,
        resume,
        edit_path: Some("calc.py\ntests/test_calc.py".into()),
        ..request("303", "batch")
    };
    assert!(chat(state(), group(false), channel()).await.is_err());
    let saved: serde_json::Value =
        serde_json::from_slice(&checkpoints::read(&root.join("sessions"), "303").unwrap()).unwrap();
    assert_eq!(saved["results"][0][0], "updated");
    assert!(saved["results"][1].is_null());
    fs::remove_file(root.join("completed-first")).unwrap();
    let another = Request {
        id: "304".into(),
        auto_checkpoint: false,
        ..group(false)
    };
    assert!(chat(state(), another, channel()).await.is_err());
    assert!(resumable(state(), "303".into()));
    assert!(resumable(state(), "304".into()));
    release_checkpoint(state(), "303".into()).unwrap();
    assert!(!resumable(state(), "303".into()));
    fs::write(root.join("resume-ok"), "").unwrap();
    let recovered = chat(state(), group(true), channel()).await.unwrap();
    assert_eq!(recovered.changes.len(), 2);
    assert!(resumable(state(), "304".into()));
    release_checkpoint(state(), "304".into()).unwrap();
    assert!(state().checkpoint.lock().unwrap().is_empty());
    decide(state(), "303".into(), false, Operation::Edit, 0, None)
        .await
        .unwrap();
    checkpoints::checkpoint_file(state(), "303".into(), false).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "value = 0\n");
    let mut new = request("201", "add helper");
    new.operation = Operation::Create;
    new.edit_path = Some("helper.py".into());
    let reply = chat(state(), new, channel()).await.unwrap();
    assert_eq!(reply.changes[0].operation, Operation::Create);
    let helper = path.with_file_name("helper.py");
    assert!(!helper.exists());
    decide(state(), "201".into(), true, Operation::Create, 0, None)
        .await
        .unwrap();
    assert!(helper.exists());
    undo_write(state(), "201".into()).await.unwrap();
    assert!(!helper.exists());
    let mut mixed = request("205", "add helper and update caller");
    mixed.operation = Operation::Mixed;
    mixed.edit_path = Some("+ helper.py\ncalc.py".into());
    let pair = chat(state(), mixed, channel()).await.unwrap();
    assert_eq!(pair.changes.len(), 2);
    assert_eq!(pair.changes[1].operation, Operation::Create);
    assert!(!helper.exists());
    assert!(
        decide(state(), "205".into(), true, Operation::Edit, 0, None)
            .await
            .is_err()
    );
    decide(state(), "205".into(), true, Operation::Mixed, 0, None)
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(&helper).unwrap(), "value = 2\n");
    assert_eq!(fs::read_to_string(&path).unwrap(), "value = 1\n");
    undo_write(state(), "205".into()).await.unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "value = 0\n");
    assert!(!helper.exists());
    assert!(
        Command::new("git")
            .args([
                "-c",
                "user.name=Tester",
                "-c",
                "user.email=test@example.org",
                "commit",
                "-qm",
                "test"
            ])
            .current_dir(path.parent().unwrap())
            .status()
            .unwrap()
            .success()
    );
    let mut delete = request("202", "remove");
    delete.operation = Operation::Delete;
    delete.native = false;
    let deletion = chat(state(), delete, channel()).await.unwrap();
    assert_eq!(deletion.changes[0].operation, Operation::Delete);
    assert!(
        decide(state(), "202".into(), true, Operation::Edit, 0, None)
            .await
            .is_err()
    );
    assert!(
        trial(state(), "202".into(), 0, test, false)
            .await
            .unwrap()
            .report
            .failed()
    );
    assert!(path.exists());
    decide(state(), "202".into(), true, Operation::Delete, 0, None)
        .await
        .unwrap();
    assert!(!path.exists());
    undo_write(state(), "202".into()).await.unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "value = 0\n");
}
