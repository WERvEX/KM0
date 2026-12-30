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

#[cfg(any(windows, test))]
fn bundled_codex(root: &std::path::Path) -> Option<Command> {
    if !root.is_absolute() {
        return None;
    }
    let mut files = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join("codex.exe"))
        .filter(|path| path.is_file());
    let only = files.next()?;
    files.next().is_none().then(|| Command::new(only))
}

fn locate(name: &str) -> Option<Command> {
    let dirs = std::env::split_paths(&std::env::var_os("PATH")?).collect::<Vec<_>>();
    #[cfg(windows)]
    {
        resolve(name, &dirs).or_else(|| {
            if name != "codex" {
                return None;
            }
            let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
            bundled_codex(&local.join("OpenAI/Codex/bin"))
        })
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

/// Execute only a user-selected, resolved CLI with a fixed version argument.
pub fn harness_version(name: &str) -> crate::Result<String> {
    if !matches!(name, "codex" | "claude") {
        return Err("请选择 Codex 或 Claude Code".into());
    }
    let mut cmd = locate(name).ok_or("未找到本机 CLI")?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.arg("--version");
    let raw = crate::output(
        cmd,
        name,
        "",
        &std::env::temp_dir(),
        &Default::default(),
        10,
    )?;
    let value = match name {
        "codex" => raw.trim().strip_prefix("codex-cli "),
        "claude" => raw.trim().strip_suffix(" (Claude Code)"),
        _ => None,
    };
    Ok(value
        .filter(|v| valid_version(v))
        .ok_or("无法识别 CLI 版本，请检查安装和输出格式")?
        .to_string())
}

pub(crate) fn valid_version(s: &str) -> bool {
    let mut fields = s.split(['-', '+']).next().unwrap_or_default().split('.');
    s.len() <= 64
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".+-".contains(&c))
        && (0..3).all(|_| {
            fields
                .next()
                .is_some_and(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()))
        })
        && fields.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn accepts_only_cli_version_tokens() {
        for version in ["2.1.358", "0.172.0-alpha.2", "1.2.3+build.1"] {
            assert!(valid_version(version))
        }
        for bad in ["", "0.1", "1.2.3 with warning", "1.2.3\nextra", "--version"] {
            assert!(!valid_version(bad))
        }
        assert!(harness_version("git").is_err());
    }
    #[test]
    fn windows_node_and_python_launchers() {
        let root = std::env::temp_dir().join(format!("km0 tools 中文 {}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let dirs = [root.clone()];
        let bin = root.join("bundle");
        fs::create_dir_all(bin.join("a")).unwrap();
        assert!(bundled_codex(&bin).is_none());
        fs::write(bin.join("a/codex.exe"), "").unwrap();
        assert_eq!(
            bundled_codex(&bin).unwrap().get_program(),
            bin.join("a/codex.exe")
        );
        fs::create_dir(bin.join("b")).unwrap();
        fs::write(bin.join("b/codex.exe"), "").unwrap();
        assert!(bundled_codex(&bin).is_none());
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
