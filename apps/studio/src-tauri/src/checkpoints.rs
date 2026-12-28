use super::Desktop;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const LIMIT: u64 = 4 * 1024 * 1024;

pub(super) fn path(root: &Path, id: &str) -> km0::Result<PathBuf> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        return Err("恢复点编号无效".into());
    }
    Ok(root
        .with_file_name("checkpoints")
        .join(format!("{id}.json")))
}

pub fn read(root: &Path, id: &str) -> km0::Result<Vec<u8>> {
    read_file(&path(root, id)?)
}
pub(super) fn read_file(file: &Path) -> km0::Result<Vec<u8>> {
    if !file.symlink_metadata()?.is_file() {
        return Err("恢复点文件无效".into());
    }
    let mut data = vec![];
    fs::File::open(file)?
        .take(LIMIT + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > LIMIT {
        return Err("恢复点过大".into());
    }
    Ok(data)
}

pub(super) fn write(file: &Path, data: &[u8]) -> km0::Result<()> {
    if data.len() as u64 > LIMIT {
        return Err("恢复点过大".into());
    }
    fs::create_dir_all(file.parent().unwrap())?;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.create_new(true).write(true).open(&tmp)?;
    let result = (|| {
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, file)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    Ok(result?)
}

#[tauri::command]
pub fn checkpoint_file(
    desktop: tauri::State<Desktop>,
    id: String,
    save: bool,
) -> Result<(), String> {
    let active = desktop.active.lock().unwrap();
    if active.is_some() {
        return Err("请等待当前任务结束".into());
    }
    let file = path(&desktop.sessions, &id).map_err(|e| e.to_string())?;
    if !save {
        return match fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    let guard = desktop.checkpoint.lock().unwrap();
    let (_, batch) = guard
        .as_ref()
        .filter(|(key, _)| key == &id)
        .ok_or("内存恢复点已过期")?;
    batch
        .snapshot(&id)
        .and_then(|bytes| write(&file, &bytes))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_roundtrip() {
        let root = std::env::temp_dir()
            .join(format!("km0-save-{}", std::process::id()))
            .join("sessions");
        assert!(path(&root, "../bad").is_err());
        let file = path(&root, "12-34").unwrap();
        write(&file, b"first").unwrap();
        write(&file, b"updated").unwrap();
        assert_eq!(read(&root, "12-34").unwrap(), b"updated");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
        fs::remove_file(file).unwrap();
    }
}
