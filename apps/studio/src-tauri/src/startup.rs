//! Accept a project folder dropped on the executable or passed as --project PATH.
use std::{ffi::OsString, path::PathBuf};

pub fn project(
    args: impl IntoIterator<Item = OsString>,
    fallback: Option<OsString>,
) -> std::io::Result<PathBuf> {
    let args = args.into_iter().collect::<Vec<_>>();
    let selected = match args.as_slice() {
        [] => fallback,
        [path] if !path.to_string_lossy().starts_with('-') => Some(path.clone()),
        [flag, path] if flag == "--project" => Some(path.clone()),
        _ => {
            return Err(std::io::Error::other(
                "用法：km0-studio [--project] 项目目录",
            ));
        }
    };
    let path = match selected {
        Some(path) if path.is_empty() => return Err(std::io::Error::other("项目目录不能为空")),
        Some(path) => PathBuf::from(path),
        None => std::env::current_dir()?,
    }
    .canonicalize()?;
    if !path.is_dir() {
        return Err(std::io::Error::other("请选择项目目录"));
    }
    Ok(path)
}

pub fn paths(input: &str, windows: bool) -> Vec<String> {
    input
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            if windows {
                s.replace('\\', "/")
            } else {
                s.to_owned()
            }
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn choose() -> std::io::Result<Option<PathBuf>> {
    use gtk::prelude::*;
    gtk::init().map_err(|e| std::io::Error::other(e.to_string()))?;
    let dialog = gtk::FileChooserNative::new(
        Some("KM0 Studio · 选择项目目录"),
        None::<&gtk::Window>,
        gtk::FileChooserAction::SelectFolder,
        Some("打开项目"),
        Some("取消"),
    );
    if dialog.run() != gtk::ResponseType::Accept {
        return Ok(None);
    }
    dialog
        .filename()
        .map(Some)
        .ok_or_else(|| std::io::Error::other("请选择本机目录"))
}

#[cfg(windows)]
fn choose() -> std::io::Result<Option<PathBuf>> {
    Ok(rfd::FileDialog::new()
        .set_title("KM0 Studio · 选择项目目录")
        .pick_folder())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn choose() -> std::io::Result<Option<PathBuf>> {
    Err(std::io::Error::other("此平台请通过 --project 指定项目路径"))
}

pub fn resolve() -> std::io::Result<Option<PathBuf>> {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if matches!(args.as_slice(),[flag] if flag=="--choose") {
        let Some(path) = choose()? else {
            return Ok(None);
        };
        return project([path.into_os_string()], None).map(Some);
    }
    project(args, std::env::var_os("KM0_PROJECT_DIR")).map(Some)
}

#[tauri::command]
pub fn open_project() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new(exe)
        .arg("--choose")
        .spawn()
        .map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_project_wins() {
        let root = std::env::current_dir().unwrap().canonicalize().unwrap();
        for args in [vec![".".into()], vec!["--project".into(), ".".into()]] {
            assert_eq!(project(args, Some("missing".into())).unwrap(), root);
        }
        assert!(project(["--project".into()], None).is_err());
        assert!(project(["Cargo.toml".into()], None).is_err());
    }
    #[test]
    fn accept_explorer_paths_and_crlf() {
        assert_eq!(
            paths("源 文件\\main.rs\r\n src/test.rs\r\n", true),
            ["源 文件/main.rs", "src/test.rs"]
        );
        assert_eq!(paths("a\\b", false), ["a\\b"]);
        assert_eq!(paths("..\\outside", true), ["../outside"]);
    }
}
