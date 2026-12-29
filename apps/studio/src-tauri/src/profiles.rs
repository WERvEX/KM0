//! Guard the configuration shown by this window against cross-process changes.
use km0::Config;
use std::{fs, path::Path, sync::Mutex};

#[derive(Default)]
pub struct Snapshot(Mutex<Option<Vec<u8>>>);
const STALE: &str = "智能体配置已变化，请在智能体面板重新载入后再操作";
fn bytes(path: &Path, external: bool) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if !external && e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("无法读取配置 {}：{e}", path.display())),
    }
}
fn decode(data: Option<&[u8]>) -> Result<Option<Config>, String> {
    data.map(|raw| {
        let config: Config =
            serde_json::from_slice(raw).map_err(|e| format!("配置格式错误：{e}"))?;
        config.validate().map_err(|e| e.to_string())?;
        Ok(config)
    })
    .transpose()
}
impl Snapshot {
    pub fn read(
        &self,
        path: &Path,
        external: bool,
        reload: bool,
    ) -> Result<Option<Config>, String> {
        let mut seen = self.0.lock().unwrap();
        let raw = bytes(path, external)?;
        if reload {
            *seen = raw.clone()
        } else if *seen != raw {
            return Err(STALE.into());
        }
        decode(raw.as_deref())
    }

    pub fn save(&self, path: &Path, config: &Config, repair: bool) -> Result<(), String> {
        config.validate().map_err(|e| e.to_string())?;
        let data = serde_json::to_vec_pretty(config).map_err(|e| e.to_string())?;
        let mut seen = self.0.lock().unwrap();
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let lock = fs::OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(path.with_extension("lock"))
            .map_err(|e| e.to_string())?;
        lock.try_lock()
            .map_err(|_| "其他窗口正在保存配置，请稍后再试")?;
        if bytes(path, false)? != *seen {
            return Err(STALE.into());
        }
        if let Err(error) = decode(seen.as_deref()) {
            if !repair {
                return Err(error);
            }
            if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
                return Err("只能备份普通配置文件".into());
            }
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?
                .as_nanos();
            let backup = path.with_extension(format!("invalid-{stamp}.json"));
            fs::hard_link(path, &backup).map_err(|e| format!("无法保留原配置，未重建：{e}"))?;
            if bytes(&backup, false)? != *seen {
                return Err(STALE.into());
            }
        } else if repair {
            return Err("当前配置无需重建，请重新载入".into());
        }
        super::checkpoints::write(path, &data).map_err(|e| format!("保存配置失败：{e}"))?;
        *seen = Some(data);
        Ok(())
    }
}

#[test]
fn stale_windows_and_invalid_files_never_get_overwritten() {
    let dir = std::env::temp_dir().join(format!("km0-config-{}", std::process::id()));
    let path = dir.join("profiles.json");
    let a = Snapshot::default();
    let b = Snapshot::default();
    let cfg: Config = serde_json::from_str(r#"{"primary":"","profiles":{}}"#).unwrap();
    assert!(a.read(&path, false, true).unwrap().is_none());
    assert!(b.read(&path, false, true).unwrap().is_none());
    a.save(&path, &cfg, false).unwrap();
    assert!(b.read(&path, false, false).is_err());
    assert!(b.save(&path, &cfg, false).is_err());
    b.read(&path, false, true).unwrap();
    b.save(&path, &cfg, false).unwrap();
    fs::write(&path, b"bad").unwrap();
    assert!(a.read(&path, false, true).is_err());
    assert!(a.save(&path, &cfg, false).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"bad");
    a.save(&path, &cfg, true).unwrap();
    let backup = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .find(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("profiles.invalid-")
        })
        .unwrap();
    assert_eq!(fs::read(backup.path()).unwrap(), b"bad");
    assert!(a.read(&path, false, false).unwrap().is_some());
    assert!(a.save(&path, &cfg, true).is_err());
    fs::remove_dir_all(dir).unwrap();
}
