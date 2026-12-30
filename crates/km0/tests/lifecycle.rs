use km0::edit::{
    Operation::{Create, Delete, Edit},
    Target,
};
use std::{fs, path::PathBuf, process::Command};

struct Repo(PathBuf);
impl Repo {
    fn new(key: &str) -> Self {
        let path = std::env::temp_dir().join(format!("km0-files-{}-{key}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let repo = Self(path);
        repo.git(&["init", "-q"]);
        repo.git(&["config", "core.autocrlf", "false"]);
        fs::create_dir(repo.0.join("src")).unwrap();
        fs::write(repo.0.join("src/old.py"), "value = 7\n").unwrap();
        fs::write(repo.0.join(".gitignore"), "*.log\n").unwrap();
        repo.git(&["add", "."]);
        repo.git(&[
            "-c",
            "user.name=Tester",
            "-c",
            "user.email=example@example.org",
            "commit",
            "-qm",
            "fixture",
        ]);
        repo
    }
    fn git(&self, args: &[&str]) {
        assert!(
            Command::new("git")
                .current_dir(&self.0)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
}
impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const NEW: &str = r#"{"summary":"new","content":"value = 1\n"}"#;

#[test]
fn new_file_requires_a_safe_unoccupied_explicit_destination() {
    let r = Repo::new("scope");
    let open = |name: &str| Target::for_operation(&r.0, &[name.into()], Create);
    for name in [
        ".git/config",
        "../escape",
        "src//a",
        "src/./test",
        "src/x.log",
        "missing/new",
        "src/old.py",
        "NUL.txt",
        "a:stream",
        "src/bad.",
        "/root",
    ] {
        assert!(open(name).is_err(), "{name}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("src", r.0.join("alias")).unwrap();
        assert!(open("alias/new").is_err());
        std::os::unix::fs::symlink("missing", r.0.join("dangling")).unwrap();
        assert!(open("dangling").is_err());
    }
    assert!(Target::for_operation(&r.0, &["a".into(), "b".into()], Create).is_err());
    assert!(open("a").unwrap().deletion().is_err());
    let next = open("src/new.py").unwrap().propose(NEW).unwrap();
    assert!(next.changes[0].diff.contains("--- /dev/null"));
    let saved = next.save();
    let path = r.0.join("src/new.py");
    fs::write(&path, "external").unwrap();
    assert!(next.apply().is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "external");
    fs::remove_file(&path).unwrap();
    let restored = saved.restore(open("src/new.py").unwrap()).unwrap();
    let (_, undo) = restored.apply_with_undo().unwrap();
    fs::write(&path, "revised").unwrap();
    assert!(undo.restore().is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "revised");
    fs::remove_file(&path).unwrap();
    let (_, undo) = open("src/new.py")
        .unwrap()
        .propose(NEW)
        .unwrap()
        .apply_with_undo()
        .unwrap();
    r.git(&["add", "src/new.py"]);
    assert!(undo.restore().is_err());
    assert!(path.is_file());
}

#[test]
fn delete_refuses_dirty_inputs_and_never_overwrites_new_work() {
    let r = Repo::new("delete");
    let path = r.0.join("src/old.py");
    let open = |op| Target::for_operation(&r.0, &["src/old.py".into()], op);
    let proposal = open(Delete).unwrap().deletion().unwrap();
    assert!(proposal.changes[0].diff.contains("+++ /dev/null"));
    assert!(proposal.save().restore(open(Edit).unwrap()).is_err());
    assert!(open(Delete).unwrap().propose(NEW).is_err());
    fs::write(&path, "dirty").unwrap();
    assert!(proposal.apply().is_err());
    assert!(open(Delete).is_err());
    r.git(&["add", "src/old.py"]);
    assert!(open(Delete).is_err());
    fs::write(&path, "value = 7\n").unwrap();
    r.git(&["add", "src/old.py"]);
    let (_, undo) = open(Delete)
        .unwrap()
        .deletion()
        .unwrap()
        .apply_with_undo()
        .unwrap();
    assert!(!path.exists());
    assert!(Target::for_operation(&r.0, &["src/old.py".into()], Create).is_err());
    fs::write(&path, "new work").unwrap();
    assert!(undo.restore().is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "new work");
}

#[cfg(target_os = "linux")]
#[test]
fn trial_adds_only_to_the_copy() {
    let r = Repo::new("trial");
    fs::create_dir(r.0.join("tests")).unwrap();
    fs::write(r.0.join("tests/test_new.py"),"import unittest, new\nclass Test(unittest.TestCase):\n    def test_value(self): self.assertEqual(new.value, 1)\n").unwrap();
    r.git(&["add", "tests/test_new.py"]);
    let p = Target::for_operation(&r.0, &["new.py".into()], Create)
        .unwrap()
        .propose(NEW)
        .unwrap();
    let report = p
        .trial(km0::verify::Check::Unittest, &Default::default())
        .unwrap();
    assert_eq!(report.exit_code, Some(0), "{}", report.tail);
    assert!(!r.0.join("new.py").exists());
    let (_, undo) = p.apply_with_undo().unwrap();
    assert_eq!(
        fs::read_to_string(r.0.join("new.py")).unwrap(),
        "value = 1\n"
    );
    undo.restore().unwrap();
    assert!(!r.0.join("new.py").exists());
}

#[test]
fn deletion_undo_detects_index_changes() {
    let repo = Repo::new("index");
    let path = repo.0.join("src/old.py");
    let (_, undo) = Target::for_operation(&repo.0, &["src/old.py".into()], Delete)
        .unwrap()
        .deletion()
        .unwrap()
        .apply_with_undo()
        .unwrap();
    fs::write(&path, "other version").unwrap();
    repo.git(&["add", "src/old.py"]);
    fs::remove_file(&path).unwrap();
    assert!(undo.restore().is_err());
    assert!(!path.exists());
}

#[test]
fn mixed_proposals_require_both_changes_and_preserve_external_work() {
    use km0::edit::Operation::Mixed;
    let repo = Repo::new("mixed");
    let old = repo.0.join("src/old.py");
    let new = repo.0.join("src/new.py");
    let open = || {
        Target::for_operation(
            &repo.0,
            &["+ src/new.py".into(), "src/old.py".into()],
            Mixed,
        )
        .unwrap()
    };
    let both = r#"{"summary":"pair","changes":[{"index":0,"content":"from .new import value\n"},{"index":1,"content":"value = 9\n"}]}"#;
    for paths in [
        vec!["src/old.py"],
        vec!["+ src/new.py"],
        vec!["src/old.py", "+ src/new.py", "+ another"],
        vec!["src/old.py", "+ src/old.py"],
        vec!["src/old.py", "+ test.log"],
    ] {
        assert!(
            Target::for_operation(
                &repo.0,
                &paths.into_iter().map(String::from).collect::<Vec<_>>(),
                Mixed
            )
            .is_err()
        );
    }
    for index in [0, 1, 2] {
        let partial =
            serde_json::json!({"summary":"partial","changes":[{"index":index,"content":"pass"}]});
        assert!(open().propose(&partial.to_string()).is_err());
    }
    let proposal = open().propose(both).unwrap();
    assert_eq!(proposal.changes[0].operation, Edit);
    assert_eq!(proposal.changes[1].operation, Create);
    let saved = proposal.save();
    fs::write(&new, "external").unwrap();
    assert!(proposal.apply().is_err());
    assert_eq!(fs::read_to_string(&old).unwrap(), "value = 7\n");
    assert_eq!(fs::read_to_string(&new).unwrap(), "external");
    fs::remove_file(&new).unwrap();
    let restored = saved.restore(open()).unwrap();
    let (_, undo) = restored.apply_with_undo().unwrap();
    assert_eq!(fs::read_to_string(&new).unwrap(), "value = 9\n");
    undo.restore().unwrap();
    assert!(!new.exists());
    assert_eq!(fs::read_to_string(&old).unwrap(), "value = 7\n");
    let proposal = open().propose(both).unwrap();
    fs::write(&old, "my changes").unwrap();
    assert!(proposal.apply().is_err());
    assert!(!new.exists());
    let (_, undo) = open().propose(both).unwrap().apply_with_undo().unwrap();
    fs::write(&new, "later work").unwrap();
    assert!(undo.restore().is_err());
    assert_eq!(fs::read_to_string(&new).unwrap(), "later work");
    assert_eq!(
        fs::read_to_string(&old).unwrap(),
        "from .new import value\n"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn mixed_trial_uses_both_changes_in_the_copy() {
    let repo = Repo::new("mixedtrial");
    fs::create_dir(repo.0.join("tests")).unwrap();
    fs::write(repo.0.join("tests/test_pair.py"),"import unittest, src.old\nclass Test(unittest.TestCase):\n    def test_pair(self): self.assertEqual(src.old.value, 9)\n").unwrap();
    repo.git(&["add", "tests/test_pair.py"]);
    let proposal=Target::for_operation(&repo.0,&["src/old.py".into(),"+ src/new.py".into()],km0::edit::Operation::Mixed).unwrap()
      .propose(r#"{"summary":"pair","changes":[{"index":0,"content":"from .new import value\n"},{"index":1,"content":"value = 9\n"}]}"#).unwrap();
    let report = proposal
        .trial(km0::verify::Check::Unittest, &Default::default())
        .unwrap();
    assert_eq!(report.exit_code, Some(0), "{}", report.tail);
    assert!(report.status.contains("检测到"));
    assert_eq!(
        fs::read_to_string(repo.0.join("src/old.py")).unwrap(),
        "value = 7\n"
    );
    assert!(!repo.0.join("src/new.py").exists());
}
