//! End-to-end desktop commands with deterministic CLI stand-ins and a real Git project.
use super::*;
use km0::verify::Check;
use serde_json::json;
use std::{os::unix::fs::PermissionsExt, process::Command};

#[test]
fn standalone() {
    // Isolate PATH changes from the parallel Rust test process.
    if env::var_os("KM0_WORKFLOW_CHILD").is_some() {
        tauri::async_runtime::block_on(exercise());
        return;
    }
    let root = env::temp_dir().join(format!("km0 workflow {}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for tool in ["codex", "claude"] {
        let path = root.join(tool);
        fs::write(&path, include_str!("workflow.py")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let result = Command::new(env::current_exe().unwrap())
        .args(["--exact", "workflow::standalone", "--nocapture"])
        .current_dir(&root)
        .env_clear()
        .env("HOME", &root)
        .env("PATH", format!("{}:/usr/bin:/bin", root.display()))
        .env("KM0_WORKFLOW_CHILD", "1")
        .status()
        .unwrap();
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
    let app = tauri::test::mock_app();
    app.manage(Desktop {
        undo: Default::default(),
        memory: None,
        checkpoint: Default::default(),
        runner: None,
        project,
        file,
        sessions: root.join("sessions"),
        proposal: Default::default(),
        external: true,
        active: Default::default(),
    });
    let state = || app.state::<Desktop>();
    let request = |id: &str, question: &str| Request {
        batch: false,
        resume: false,
        native: true,
        votes: vec![],
        team: false,
        id: id.into(),
        conversation: "thread".into(),
        question: question.into(),
        selected: None,
        edit_path: Some("calc.py".into()),
    };
    let channel = || Channel::new(|_| Ok(()));
    let mut q = request("q", "explain");
    q.native = false;
    q.edit_path = None;
    let answer = chat(state(), q, channel()).await.unwrap();
    assert_eq!(answer.answer, "reviewed answer");
    let draft = chat(state(), request("a", "fix"), channel()).await.unwrap();
    assert_eq!(draft.author.as_deref(), Some("dev"));
    assert!(draft.verdict.unwrap().contains("reject"));
    assert!(chat(state(), request("b", "fix"), channel()).await.is_err());
    let test = Check::Unittest;
    let failed = trial(state(), "a".into(), 0, test, true).await.unwrap();
    assert!(failed.report.failed());
    assert!(failed.revised.unwrap().verdict.unwrap().contains("accept"));
    assert!(decide(state(), "a".into(), true, 0, None).await.is_err());
    let passed = trial(state(), "a".into(), 1, test, false).await.unwrap();
    assert!(passed.report.status.contains("检测到通过"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "value = 0\n");
    let written = decide(state(), "a".into(), true, 1, Some(test))
        .await
        .unwrap();
    assert!(written.report.unwrap().status.contains("检测到通过"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "value = 42\n");
    assert!(undo_write(state(), "b".into()).await.is_err());
    undo_write(state(), "a".into()).await.unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "value = 0\n");
    let mut next = request("b", "again");
    next.votes =
        serde_json::from_value(json!([{"route":draft.route.unwrap(),"accepted":true}])).unwrap();
    let rerouted = chat(state(), next, channel()).await.unwrap();
    assert_eq!(serde_json::to_value(rerouted.route).unwrap()["samples"], 1);
    decide(state(), "b".into(), false, 0, None).await.unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "value = 0\n");
}
