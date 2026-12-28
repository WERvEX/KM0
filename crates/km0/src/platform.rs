//! Resolve Windows tools without sending prompts or model names through cmd.exe.
use std::process::Command;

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

fn locate(name: &str) -> Option<Command> {
    let dirs = std::env::split_paths(&std::env::var_os("PATH")?).collect::<Vec<_>>();
    #[cfg(windows)]
    {
        resolve(name, &dirs)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        dirs.into_iter()
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(name))
            .find(|p| {
                p.metadata()
                    .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            })
            .map(Command::new)
    }
}

pub(crate) fn tool(name: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = locate(name).unwrap_or_else(|| Command::new(name));
        cmd.creation_flags(0x08000000);
        cmd
    }
    #[cfg(not(windows))]
    Command::new(name)
}

#[derive(serde::Serialize)]
pub struct ToolInfo {
    name: &'static str,
    executable: Option<PathBuf>,
    entry: Option<PathBuf>,
    hint: &'static str,
}

/// Look only at the fixed tool names. Never start a program or read login files.
pub fn doctor() -> Vec<ToolInfo> {
    [
        (
            "git",
            if cfg!(windows) {
                "安装 Git for Windows 并启用命令行支持"
            } else {
                "请通过系统包管理器安装 git"
            },
        ),
        ("codex", "检查 Codex CLI 安装目录，npm 安装还需 Node.js"),
        (
            "claude",
            "检查 Claude Code 的安装目录，确认终端可找到 claude",
        ),
    ]
    .into_iter()
    .map(|(name, hint)| {
        let command = locate(name);
        let executable = command.as_ref().map(|c| PathBuf::from(c.get_program()));
        let entry = command
            .as_ref()
            .and_then(|c| c.get_args().next())
            .map(PathBuf::from);
        ToolInfo {
            name,
            executable,
            entry,
            hint,
        }
    })
    .collect()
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
        assert_eq!(codex.get_args().next().map(PathBuf::from), Some(entry));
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
