use std::path::PathBuf;

#[tauri::command]
pub(crate) fn cached_codex_models() -> Result<Vec<String>, String> {
    use std::io::Read;
    let home = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|p| p.join(".codex")))
        .filter(|p| p.is_absolute())
        .ok_or("未找到 Codex 用户目录")?;
    let file = std::fs::File::open(home.join("models_cache.json"))
        .map_err(|_| "未找到可读的 Codex 模型缓存")?;
    let data: serde_json::Value = serde_json::from_reader(file.take(16 * 1024 * 1024))
        .map_err(|_| "模型缓存格式异常或过大")?;
    let models = data["models"].as_array().ok_or("缺少模型列表")?;
    Ok(models
        .iter()
        .filter(|m| m["visibility"] == "list")
        .filter_map(|m| m["slug"].as_str())
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .take(200)
        .map(String::from)
        .collect())
}

#[derive(serde::Serialize)]
pub(crate) struct Client {
    name: &'static str,
    path: Option<PathBuf>,
}

#[tauri::command]
pub(crate) fn desktop_clients() -> Vec<Client> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let programs = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("Programs"));
    [
        ("Codex", "CODEX", "Codex/Codex.exe"),
        ("Antigravity", "AGY", "antigravity/Antigravity.exe"),
        (
            "DeepSeek Harness",
            "DSH",
            "DeepSeek Harness/DeepSeek Harness.exe",
        ),
        (
            "OpenCode",
            "OPENCODE",
            "ai.opencode.desktop/opencode-desktop.exe",
        ),
        ("WorkBuddy", "WORKBUDDY", "WorkBuddy/WorkBuddy.exe"),
    ]
    .into_iter()
    .map(|(name, key, relative)| {
        let path = std::env::var_os(format!("KM0_DESKTOP_{key}"))
            .map(PathBuf::from)
            .or_else(|| programs.as_ref().map(|base| base.join(relative)))
            .filter(|p| {
                p.is_absolute()
                    && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                    && p.is_file()
            })
            .or_else(|| {
                if key != "WORKBUDDY" {
                    return None;
                }
                let link = PathBuf::from(std::env::var_os("APPDATA")?)
                    .join("Microsoft/Windows/Start Menu/Programs/WorkBuddy.lnk");
                (link.is_absolute() && link.is_file()).then_some(link)
            });
        Client { name, path }
    })
    .collect()
}

#[tauri::command]
pub(crate) fn open_client(name: String, expected: PathBuf) -> Result<(), String> {
    let path = desktop_clients()
        .into_iter()
        .find(|c| c.name == name)
        .and_then(|c| c.path)
        .filter(|p| p == &expected)
        .ok_or("客户端路径已变更，请重新检查")?;
    let mut command = if path.extension().is_some_and(|e| e == "lnk") {
        let windows = PathBuf::from(std::env::var_os("SystemRoot").ok_or("缺少系统目录")?);
        let mut explorer = std::process::Command::new(windows.join("explorer.exe"));
        explorer.arg(&path);
        explorer
    } else {
        std::process::Command::new(&path)
    };
    command
        .current_dir(path.parent().ok_or("启动目录无效")?)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}
