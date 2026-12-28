//! Resolve Windows tools without sending prompts or model names through cmd.exe.
use std::process::Command;

#[cfg(any(windows, test))]
use std::path::PathBuf;

#[cfg(any(windows, test))]
fn resolve(name: &str, dirs: &[PathBuf]) -> Option<Command> {
    let find = |exe: &str| {
        dirs.iter()
            .filter(|p| p.is_absolute())
            .map(|p| p.join(format!("{exe}.exe")))
            .find(|p| p.is_file())
    };
    if name == "python3" {
        if let Some(py) = find("py") {
            let mut cmd = Command::new(py);
            cmd.arg("-3");
            return Some(cmd);
        }
        return find("python").or_else(|| find("python3")).map(Command::new);
    }
    let script = match name {
        "codex" => Some("@openai/codex/bin/codex.js"),
        "claude" => Some("@anthropic-ai/claude-code/cli.js"),
        "npm" => Some("npm/bin/npm-cli.js"),
        "pnpm" => Some("pnpm/bin/pnpm.cjs"),
        _ => None,
    };
    for dir in dirs.iter().filter(|p| p.is_absolute()) {
        let exe = dir.join(format!("{name}.exe"));
        if exe.is_file() {
            return Some(Command::new(exe));
        }
        if let Some(script) = script {
            let entry = dir.join("node_modules").join(script);
            if dir.join(format!("{name}.cmd")).is_file()
                && entry.is_file()
                && let Some(node) = find("node")
            {
                let mut cmd = Command::new(node);
                cmd.arg(entry);
                return Some(cmd);
            }
        }
    }
    None
}

pub(crate) fn tool(name: &str) -> Command {
    #[cfg(windows)]
    {
        use std::{env, os::windows::process::CommandExt};
        let dirs = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>();
        let mut cmd = resolve(name, &dirs).unwrap_or_else(|| Command::new(name));
        cmd.creation_flags(0x08000000);
        cmd
    }
    #[cfg(not(windows))]
    Command::new(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn windows_node_and_python_launchers() {
        let root = std::env::temp_dir().join(format!("km0 tools 中文 {}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let dirs = [root.clone()];
        let entry = root.join("node_modules/@openai/codex/bin/codex.js");
        fs::create_dir_all(entry.parent().unwrap()).unwrap();
        for name in ["node.exe", "codex.cmd", "py.exe"] {
            fs::write(root.join(name), "").unwrap();
        }
        assert!(resolve("codex", &dirs).is_none());
        fs::write(&entry, "").unwrap();
        let codex = resolve("codex", &dirs).unwrap();
        assert_eq!(codex.get_program(), root.join("node.exe"));
        assert_eq!(codex.get_args().next(), Some(entry.as_os_str()));
        fs::write(root.join("codex.exe"), "").unwrap();
        assert_eq!(
            resolve("codex", &dirs).unwrap().get_program(),
            root.join("codex.exe")
        );
        assert_eq!(
            resolve("python3", &dirs)
                .unwrap()
                .get_args()
                .next()
                .unwrap(),
            "-3"
        );
        fs::remove_dir_all(root).unwrap();
    }
}
