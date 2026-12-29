//! Studio-only distribution. Both public inputs are pinned when building the package.
use super::Desktop;
use reqwest::Url;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, State,
    utils::{config::BundleType, platform::bundle_type},
};
use tauri_plugin_updater::{Update, UpdaterExt};

const FEED: Option<&str> = option_env!("KM0_STUDIO_UPDATE_URL");
const KEY: Option<&str> = option_env!("KM0_STUDIO_UPDATE_PUBKEY");

#[derive(Default)]
pub struct Cache {
    slot: tokio::sync::Mutex<Option<(Update, Option<Vec<u8>>)>>,
    generation: AtomicU64,
}
#[tauri::command]
pub fn cancel_download(cache: State<'_, Cache>) {
    cache.generation.fetch_add(1, Ordering::AcqRel);
}

async fn cancellable<T>(
    generation: &AtomicU64,
    download: impl std::future::Future<Output = Result<T, String>>,
) -> Result<T, String> {
    let expected = generation.load(Ordering::Acquire);
    let mut request = std::pin::pin!(download);
    loop {
        let next = tokio::time::timeout(Duration::from_millis(100), &mut request).await;
        if expected != generation.load(Ordering::Acquire) {
            return Err("已取消下载".into());
        }
        if let Ok(result) = next {
            return result;
        }
    }
}

fn allowed(bundle: Option<BundleType>, os: &str) -> bool {
    matches!(
        (bundle, os),
        (Some(BundleType::Deb), "linux") | (Some(BundleType::Nsis), "windows")
    )
}
fn trusted(url: &Url) -> bool {
    url.scheme() == "https"
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.query().is_none()
}
fn channel() -> Result<(Url, &'static str), String> {
    if !allowed(bundle_type(), std::env::consts::OS) {
        return Err("便携版和开发构建不自动安装更新".into());
    }
    let key = KEY
        .filter(|s| !s.trim().is_empty())
        .ok_or("此构建未配置 Studio 更新公钥")?;
    let url = FEED
        .and_then(|s| Url::parse(s).ok())
        .filter(trusted)
        .ok_or("未配置有效的 Studio 更新源")?;
    Ok((url, key))
}

#[tauri::command]
pub fn update_info() -> (String, Option<String>, Option<String>) {
    let version = env!("CARGO_PKG_VERSION").to_string();
    match channel() {
        Ok((url, _)) => (version, Some(url.to_string()), None),
        Err(reason) => (version, None, Some(reason)),
    }
}

async fn fetch(
    url: Url,
    limit: usize,
    mut progress: impl FnMut(usize, Option<u64>) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let client = super::http_client()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(if limit > 1024 * 1024 {
            180
        } else {
            15
        }))
        .build()
        .map_err(|_| "无法创建更新连接")?;
    let mut response = client.get(url).send().await.map_err(|_| "更新连接失败")?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!("更新服务器返回 {}", response.status()));
    }
    let total = response.content_length();
    if total.is_some_and(|n| n > limit as u64) {
        return Err("更新内容超过大小限制".into());
    }
    progress(0, total)?;
    let mut last = Instant::now();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "更新下载中断")? {
        if body.len() + chunk.len() > limit {
            return Err("更新内容超过大小限制".into());
        }
        body.extend_from_slice(&chunk);
        if last.elapsed() >= Duration::from_millis(150) {
            progress(body.len(), total)?;
            last = Instant::now();
        }
    }
    progress(body.len(), total)?;
    Ok(body)
}

#[tauri::command]
pub async fn check_update(
    app: AppHandle,
    cache: State<'_, Cache>,
) -> Result<Option<(String, String)>, String> {
    let (url, key) = channel()?;
    let mut slot = cache.slot.try_lock().map_err(|_| "更新操作进行中")?;
    *slot = None;
    let raw = fetch(url.clone(), 128 * 1024, |_, _| Ok(())).await?;
    let Some(update) = parse_release(&app, &url, key, &raw)? else {
        return Ok(None);
    };
    let info = (
        update.version.clone(),
        update
            .body
            .as_deref()
            .unwrap_or_default()
            .chars()
            .take(1500)
            .collect(),
    );
    *slot = Some((update, None));
    Ok(Some(info))
}
fn parse_release<R: tauri::Runtime>(
    app: &AppHandle<R>,
    url: &Url,
    key: &str,
    raw: &[u8],
) -> Result<Option<Update>, String> {
    let updater = app
        .updater_builder()
        .restart_after_install(false)
        .pubkey(key)
        .endpoints(vec![url.clone()])
        .and_then(|b| b.build())
        .map_err(|_| "无法初始化更新器")?;
    let Some(update) = updater
        .restore_update(serde_json::from_slice(raw).map_err(|_| "更新清单格式错误")?)
        .map_err(|_| "更新清单与本机不兼容")?
    else {
        return Ok(None);
    };
    if !trusted(&update.download_url) || update.download_url.origin() != url.origin() {
        return Err("安装包必须来自同一 HTTPS 更新源".into());
    }
    Ok(Some(update))
}

#[tauri::command]
pub async fn download_update(
    cache: State<'_, Cache>,
    version: String,
    progress: tauri::ipc::Channel<(usize, Option<u64>)>,
) -> Result<(), String> {
    let mut slot = cache.slot.try_lock().map_err(|_| "更新操作进行中")?;
    let (update, package) = slot
        .as_mut()
        .filter(|(u, _)| u.version == version)
        .ok_or("请重新检查更新")?;
    *package = None;
    let bytes = cancellable(
        &cache.generation,
        fetch(
            update.download_url.clone(),
            128 * 1024 * 1024,
            |size, total| {
                progress
                    .send((size, total))
                    .map_err(|_| "更新窗口已关闭".to_owned())
            },
        ),
    )
    .await?;
    update
        .verify(&bytes)
        .map_err(|_| "安装包签名或版本不匹配")?;
    *package = Some(bytes);
    Ok(())
}

#[tauri::command]
pub async fn install_update(
    cache: State<'_, Cache>,
    desktop: State<'_, Desktop>,
    version: String,
) -> Result<(), String> {
    let mut slot = cache.slot.try_lock().map_err(|_| "更新操作进行中")?;
    let active = desktop.active.lock().unwrap();
    if active.is_some()
        || desktop.proposal.lock().unwrap().is_some()
        || !desktop.checkpoint.lock().unwrap().is_empty()
    {
        return Err("请先完成任务、处理提案并保存恢复点，然后重新启动再安装".into());
    }
    let (update, Some(bytes)) = slot
        .as_ref()
        .filter(|(u, _)| u.version == version)
        .ok_or("请重新检查更新")?
    else {
        return Err("请先下载安装包".into());
    };
    update
        .install(bytes)
        .map_err(|_| "安装失败，请检查权限和安装包")?;
    *slot = None;
    Ok(())
}

#[test]
fn only_installed_studio_packages_and_clean_https_urls() {
    assert!(allowed(Some(BundleType::Deb), "linux"));
    assert!(allowed(Some(BundleType::Nsis), "windows"));
    assert!(!allowed(None, "windows"));
    assert!(!allowed(Some(BundleType::Deb), "windows"));
    assert!(trusted(
        &Url::parse("https://example.org/studio/latest.json").unwrap()
    ));
    for s in [
        "http://example.org",
        "https://user@example.org",
        "https://example.org/?key=a",
        "file:///a",
    ] {
        assert!(!trusted(&Url::parse(s).unwrap()));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn require_matching_signed_version_and_bytes() {
    let app = test_app();
    // Disposable test key. Only the public half and signature are retained.
    let updater=app.updater_builder().pubkey("dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXkgOUVDMTc3MkE2N0ZGNDk2NwpSV1JuU2Y5bktuZkJuZ0FwU1JVUGwwUnlDQS8zRlhjM0NaTU1vTXlMUE5udEdMNWw5dXhpT3RLRQo=").endpoints(vec!["https://example.org/manifest".parse().unwrap()]).unwrap().build().unwrap();
    let release = |version: &str| {
        updater.restore_update(serde_json::json!({
        "version":version,"url":"https://example.org/studio.deb","signature":"dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIG1pbmlzaWduIHNlY3JldCBrZXkKUlVSblNmOW5LbmZCbnFFa1dJVHZFZzJxMVRIdE0yaDkrTmY3ZFNXSlN2YTlBWXFhYklSNE5aRXI3Sk5QR2lUczQ2WThsUnpQbjJ4MmprRmhPUUl6bGd4SzluNDdRMk13NGd3PQp0cnVzdGVkIGNvbW1lbnQ6IHZlcnNpb246OS4wLjAKNDZ0VVZ6K1dwZnhIVW5qQzV4bVdiSUFhMWpKbGN3WmhXMFVaVTNhbXJwcWZpa1JnS1VDRDV4MzgyMFBZQ3kvQm9LcjhObk9UU3ExYVF6eTVlN0hDRGc9PQo="
    })).unwrap()
    };
    let update = release("9.0.0").unwrap();
    update.verify(b"studio-fixture").unwrap();
    assert!(update.verify(b"changed").is_err());
    assert!(release("9.0.1").unwrap().verify(b"studio-fixture").is_err());
    assert!(release("0.0.0").is_none());
}

#[test]
fn cancellation_drops_stalled_download_and_allows_retry() {
    tauri::async_runtime::block_on(async {
        let flag = AtomicU64::new(0);
        let err = cancellable::<()>(&flag, async {
            flag.fetch_add(1, Ordering::Release);
            std::future::pending().await
        })
        .await
        .unwrap_err();
        assert_eq!(err, "已取消下载");
        assert_eq!(cancellable(&flag, async { Ok(1) }).await.unwrap(), 1);
    });
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "packaging/verify-update.py provides the staged Debian package and a disposable signature"]
fn verify_debian_preview() {
    let app = test_app();
    let key = std::env::var("KM0_FIXTURE_PUBLIC").unwrap();
    let signature = std::env::var("KM0_FIXTURE_SIGNATURE").unwrap();
    let package = std::fs::read(std::env::var("KM0_FIXTURE_DEB").unwrap()).unwrap();
    assert!(package.starts_with(b"!<arch>\n"));
    let source = Url::parse("https://studio.example.invalid/updates.json").unwrap();
    let check = |version: &str, host: &str| {
        let data = serde_json::json!({"version":version,"platforms":{"linux-x86_64":{"url":format!("https://{host}/studio.deb"),"signature":signature}}});
        parse_release(
            app.handle(),
            &source,
            &key,
            &serde_json::to_vec(&data).unwrap(),
        )
    };
    let host = source.host_str().unwrap();
    let version = env!("CARGO_PKG_VERSION");
    assert!(check(version, "another.example.invalid").is_err());
    let update = check(version, host).unwrap().unwrap();
    update.verify(&package).unwrap();
    assert!(
        check("9.9.9", host)
            .unwrap()
            .unwrap()
            .verify(&package)
            .is_err()
    );
    let root = std::env::current_dir().unwrap();
    let tools = root.join("tools");
    assert_eq!(std::env::var_os("PATH").unwrap(), tools.as_os_str());
    assert!(tools.join("pkexec").is_file());
    assert_eq!(bundle_type(), Some(BundleType::Deb));
    let handoff = root.join("handoff");
    assert!(update.install(&package[..package.len() - 1]).is_err());
    assert!(!handoff.exists());
    update.install(&package).unwrap();
    assert!(handoff.exists());
}

#[cfg(all(test, target_os = "linux"))]
fn test_app() -> tauri::App<tauri::test::MockRuntime> {
    use tauri::test::{mock_builder, mock_context, noop_assets};
    let mut context = mock_context(noop_assets());
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
    context
        .config_mut()
        .plugins
        .0
        .insert("updater".into(), config["plugins"]["updater"].clone());
    mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .unwrap()
}
