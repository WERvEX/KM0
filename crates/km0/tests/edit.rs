use km0::edit::Target;
use serde_json::json;
use std::{fs, process::Command};

#[test]
fn edit_requires_approval_and_an_unchanged_tracked_file() {
    let project = std::env::temp_dir().join(format!("km0-edit-{}", std::process::id()));
    fs::create_dir(&project).unwrap();
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .current_dir(&project)
                .args(args)
                .status()
                .unwrap()
                .success()
        )
    };
    git(&["init", "--quiet"]);
    let path = project.join("source.txt");
    fs::write(&path, "original\n").unwrap();
    assert!(Target::open(&project, "source.txt").is_err());
    git(&["add", "source.txt"]);
    let open = || Target::open(&project, "source.txt").unwrap();
    for invalid in [
        ".git/config",
        "../source.txt",
        "src/../source.txt",
        "/etc/hosts",
    ] {
        assert!(Target::open(&project, invalid).is_err());
    }
    let data = json!({"summary":"change","content":"changed\n"}).to_string();
    let proposal = open().propose(&data).unwrap();
    assert!(proposal.changes[0].diff.contains("-original\n+changed"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "original\n");
    fs::write(&path, "external edit\n").unwrap();
    assert!(proposal.apply().is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "external edit\n");
    assert!(
        open()
            .propose(r#"{"summary":"x","content":"test","path":"other.txt"}"#)
            .is_err()
    );
    assert!(open().propose(r#"{"summary":"x","content":""}"#).is_err());
    let checks = open().propose(&data).unwrap().apply().unwrap();
    assert!(checks.contains("空白检查通过"));
    assert_eq!(fs::read_to_string(path).unwrap(), "changed\n");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("source.txt", project.join("link")).unwrap();
        git(&["add", "link"]);
        assert!(Target::open(&project, "link").is_err());
    }
    fs::remove_dir_all(project).unwrap();
}
