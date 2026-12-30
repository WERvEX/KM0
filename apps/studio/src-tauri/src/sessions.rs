// Local chat IDs select an entry. The renderer cannot supply an arbitrary native thread ID.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
struct Binding {
    project: PathBuf,
    profile: String,
    model: String,
    thread: String,
}
pub struct Sessions {
    // The separate lock survives atomic replacement of the binding file. The
    // OS releases it on process exit, even if a CLI crashes or Studio is killed.
    _lease: fs::File,
    file: PathBuf,
    entries: Vec<Binding>,
}
impl Sessions {
    pub fn load(root: &Path, chat: &str) -> km0::Result<Self> {
        if chat.is_empty()
            || chat.len() > 64
            || !chat.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        {
            return Err("对话编号无效".into());
        }
        let file = root.join(format!("{chat}.json"));
        fs::create_dir_all(root)?;
        let lease = fs::OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(file.with_extension("lock"))?;
        match lease.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                return Err("其他窗口正在使用该原生会话，请等待完成后再发送".into());
            }
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        }
        let entries = match fs::read(&file) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            _lease: lease,
            file,
            entries,
        })
    }
    pub fn find(&self, project: &Path, profile: &str, model: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|b| b.project == project && b.profile == profile && b.model == model)
            .map(|b| b.thread.as_str())
    }
    pub fn save(
        mut self,
        project: &Path,
        profile: &str,
        model: &str,
        thread: String,
    ) -> km0::Result<()> {
        if self.find(project, profile, model) == Some(thread.as_str()) {
            return Ok(());
        }
        self.entries
            .retain(|b| b.project != project || b.profile != profile || b.model != model);
        self.entries.push(Binding {
            project: project.to_owned(),
            profile: profile.to_owned(),
            model: model.to_owned(),
            thread,
        });
        super::checkpoints::write(&self.file, &serde_json::to_vec(&self.entries)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bindings_are_scoped_and_survive_reopening() {
        let root = std::env::temp_dir().join(format!("km0-bindings-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        assert!(Sessions::load(&root, "../not-a-chat").is_err());
        Sessions::load(&root, "42")
            .unwrap()
            .save(Path::new("app"), "lead", "v1", "thread-A".into())
            .unwrap();
        let sessions = Sessions::load(&root, "42").unwrap();
        assert_eq!(
            sessions.find(Path::new("app"), "lead", "v1"),
            Some("thread-A")
        );
        assert!(sessions.find(Path::new("other"), "lead", "v1").is_none());
        assert!(sessions.find(Path::new("app"), "other", "v1").is_none());
        assert!(sessions.find(Path::new("app"), "lead", "v2").is_none());
        assert!(
            Sessions::load(&root, "43")
                .unwrap()
                .find(Path::new("app"), "lead", "v1")
                .is_none()
        );
        assert!(Sessions::load(&root, "42").is_err());
        drop(sessions);
        let reopened = Sessions::load(&root, "42").unwrap();
        reopened
            .save(Path::new("app"), "other", "v1", "thread-B".into())
            .unwrap();
        let both = Sessions::load(&root, "42").unwrap();
        assert_eq!(both.find(Path::new("app"), "lead", "v1"), Some("thread-A"));
        assert_eq!(both.find(Path::new("app"), "other", "v1"), Some("thread-B"));
        drop(both);
        fs::remove_dir_all(root).unwrap();
    }
}
