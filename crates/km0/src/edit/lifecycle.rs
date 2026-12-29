//! Explicit path operations. Model output cannot switch modes or choose a path.
use super::*;
use std::io::ErrorKind;

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Operation {
    #[default]
    Edit,
    Create,
    Delete,
    Mixed,
}

fn validate(root: &Path, name: &str) -> Result<PathBuf> {
    if name.len() > 1024
        || name.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || name.split('/').any(|part| {
            let base = part
                .split('.')
                .next()
                .unwrap()
                .trim_end()
                .to_ascii_uppercase();
            part.is_empty()
                || part.trim() != part
                || part.starts_with('.')
                || part.ends_with('.')
                || matches!(
                    base.as_str(),
                    "CON" | "AUX" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
                )
                || (base.starts_with("COM") || base.starts_with("LPT"))
                    && base.chars().count() == 4
                    && base.ends_with(|c: char| c.is_numeric())
        })
    {
        return Err("请输入项目内的非隐藏文件相对路径".into());
    }
    let path = root.join(name);
    let parent = path.parent().ok_or("路径无效")?;
    if parent.canonicalize()? != parent || !parent.is_dir() {
        return Err("请使用现有目录，不支持链接".into());
    }
    Ok(path)
}

fn absent(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
        Ok(_) => Err("目标路径已存在，已停止以免覆盖".into()),
    }
}

fn git(root: &Path) -> Command {
    let mut cmd = crate::platform::tool("git");
    cmd.current_dir(root)
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false"]);
    cmd
}

fn check_new(root: &Path, name: &str) -> Result<PathBuf> {
    let path = validate(root, name)?;
    absent(&path)?;
    let tracked = git(root)
        .args(["--literal-pathspecs", "ls-files", "-z", "--", name])
        .output()?;
    let ignored = git(root)
        .args(["check-ignore", "-q", "--", name])
        .status()?;
    if !tracked.status.success() || !tracked.stdout.is_empty() || ignored.code() != Some(1) {
        return Err("新增路径必须未被 Git 跟踪且不在忽略范围内".into());
    }
    Ok(path)
}

fn index_entry(root: &Path, name: &str) -> Result<Vec<u8>> {
    let entry = git(root)
        .args([
            "--literal-pathspecs",
            "ls-files",
            "--stage",
            "-z",
            "--",
            name,
        ])
        .output()?;
    if !entry.status.success()
        || !entry.stdout.starts_with(b"100")
        || entry.stdout.iter().filter(|b| **b == 0).count() != 1
    {
        return Err("无法确认 Git 索引中的普通文件".into());
    }
    Ok(entry.stdout)
}

fn clean(root: &Path, name: &str) -> Result<()> {
    let flags = git(root)
        .args(["--literal-pathspecs", "ls-files", "-v", "-z", "--", name])
        .output()?;
    if !flags.status.success() || flags.stdout != format!("H {name}\0").as_bytes() {
        return Err("请先检查 Git 索引状态，无法安全删除".into());
    }
    let result = git(root)
        .args([
            "--literal-pathspecs",
            "status",
            "--porcelain=v1",
            "-z",
            "--",
            name,
        ])
        .output()?;
    if !result.status.success() || !result.stdout.is_empty() {
        return Err("只能删除 Git 中没有暂存或未提交变更的文件".into());
    }
    Ok(())
}

impl Target {
    pub fn for_operation(root: &Path, names: &[String], operation: Operation) -> Result<Self> {
        if operation == Operation::Edit {
            return Self::open_many(root, names);
        }
        if operation == Operation::Mixed {
            let (new, existing): (Vec<_>, Vec<_>) = names
                .iter()
                .cloned()
                .partition(|name| name.starts_with("+ "));
            let [marked] = new.as_slice() else {
                return Err("请用 + 和空格标记一个新增路径".into());
            };
            if !(1..=7).contains(&existing.len()) {
                return Err("请选择 1 到 7 个已跟踪文件和一个新增路径".into());
            }
            let mut target = Self::open_many(root, &existing)?;
            let name = &marked[2..];
            check_new(&target.project, name)?;
            // Keep the explicit new file last throughout proposal, repair and restore.
            target.files.push(File {
                name: name.into(),
                original: String::new(),
            });
            target.operation = operation;
            return Ok(target);
        }
        let [name] = names else {
            return Err("新增或删除每次只允许指定一个文件".into());
        };
        let project = root.canonicalize()?;
        let original = if operation == Operation::Create {
            check_new(&project, name)?;
            String::new()
        } else {
            validate(&project, name)?;
            let original = read(&project, name)?;
            clean(&project, name)?;
            original
        };
        Ok(Self {
            operation,
            project,
            files: vec![File {
                name: name.clone(),
                original,
            }],
        })
    }
    pub(super) fn operation_at(&self, index: usize) -> Operation {
        match self.operation {
            Operation::Mixed if index + 1 == self.files.len() => Operation::Create,
            Operation::Mixed => Operation::Edit,
            other => other,
        }
    }
    pub fn deletion(self) -> Result<Proposal> {
        if self.operation != Operation::Delete {
            return Err("请明确选择删除操作".into());
        }
        let summary = format!(
            "将从工作区删除 {}。仅在确认后执行，Git 暂存区保持不变。",
            self.files[0].name
        );
        self.build(Candidate {
            summary,
            changes: vec![Replacement {
                index: 0,
                content: String::new(),
            }],
        })
    }
}

pub(super) enum Reverse {
    Edit(Proposal),
    Mixed {
        edited: Box<Proposal>,
        created: Box<Reverse>,
    },
    Created {
        root: PathBuf,
        name: String,
        content: String,
    },
    Deleted {
        root: PathBuf,
        name: String,
        content: String,
        index: Vec<u8>,
        permissions: fs::Permissions,
    },
}

// Publish without replacing an existing directory entry, including dangling links.
fn publish(path: &Path, content: &str, permissions: Option<fs::Permissions>) -> Result<()> {
    let temp = Staged::prepare(path, content.as_bytes(), permissions)?;
    fs::hard_link(&temp.0, path)
        .map_err(|e| format!("无法无覆盖地创建文件，请检查路径及文件系统的硬链接支持：{e}"))?;
    drop(temp);
    if fs::read(path)? != content.as_bytes() {
        return Err("文件已创建但回读不一致，请检查工作区".into());
    }
    Ok(())
}

fn unchanged_new(root: &Path, name: &str, content: &str) -> Result<PathBuf> {
    let path = validate(root, name)?;
    let git = git(root)
        .args([
            "--literal-pathspecs",
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            name,
        ])
        .output()?;
    if !git.status.success()
        || git.stdout != format!("{name}\0").as_bytes()
        || !path.symlink_metadata()?.is_file()
        || path.canonicalize()? != path
        || path.metadata()?.len() != content.len() as u64
        || fs::read(&path)? != content.as_bytes()
    {
        return Err("新增文件已变化、已被跟踪或已忽略，无法撤销".into());
    }
    Ok(path)
}

impl Reverse {
    pub(super) fn restore(self) -> Result<String> {
        match self {
            Self::Edit(p) => p.apply(),
            Self::Mixed { edited, created } => {
                let Self::Created {
                    root,
                    name,
                    content,
                } = created.as_ref()
                else {
                    return Err("新增撤销记录无效".into());
                };
                unchanged_new(root, name, content)?;
                // Edits recheck every original. If the new file changed during
                // undo, leave it alone and attempt to put the edits back.
                let (message, redo) = edited.apply_with_undo()?;
                match created.restore() {
                    Ok(removed) => Ok(format!("{message} · {removed}")),
                    Err(e) => Err(format!(
                        "撤销新增失败：{e}。{}",
                        if redo.restore().is_ok() {
                            "修改已回退"
                        } else {
                            "未能安全回退修改，请检查工作区"
                        }
                    )
                    .into()),
                }
            }
            Self::Created {
                root,
                name,
                content,
            } => {
                let path = unchanged_new(&root, &name, &content)?;
                fs::remove_file(path)?;
                Ok(format!("已移除新增文件 {name}"))
            }
            Self::Deleted {
                root,
                name,
                content,
                permissions,
                index,
            } => {
                let path = validate(&root, &name)?;
                absent(&path)?;
                if index_entry(&root, &name)? != index {
                    return Err("Git 跟踪状态已变化，无法恢复".into());
                }
                publish(&path, &content, Some(permissions))?;
                Ok(format!("已恢复 {name}"))
            }
        }
    }
}

impl Proposal {
    pub fn operation(&self) -> Operation {
        self.target.operation
    }
    pub(super) fn commit_mixed(self) -> Result<(String, Undo)> {
        self.commit_mixed_with(Self::apply_with_undo)
    }

    fn commit_mixed_with(
        mut self,
        apply: impl FnOnce(Self) -> Result<(String, Undo)>,
    ) -> Result<(String, Undo)> {
        for i in 0..self.target.files.len() {
            self.verify(i)?;
        }
        let file = self.target.files.pop().ok_or("缺少新增路径")?;
        let content = self.replacements.pop().flatten().ok_or("缺少新增内容")?;
        self.target.operation = Operation::Edit;
        let root = self.target.project.clone();
        let name = file.name;
        let path = check_new(&root, &name)?;
        publish(&path, &content, None)?;
        let (message, undo) = match apply(self) {
            Ok(result) => result,
            Err(e) => {
                let created = Reverse::Created {
                    root,
                    name,
                    content,
                };
                return Err(format!(
                    "{e}。{}",
                    created
                        .restore()
                        .unwrap_or_else(|e| format!("新增文件未能安全回退：{e}"))
                )
                .into());
            }
        };
        // The new file was published before editing its siblings. An editor
        // or Git may have taken ownership in the meantime.
        if let Err(e) = unchanged_new(&root, &name, &content) {
            let recovery = undo
                .restore()
                .map(|_| "已有文件的修改已回退".to_owned())
                .unwrap_or_else(|reason| format!("已有文件未能安全回退：{reason}"));
            return Err(format!("{name} 状态变化：{e}。{recovery}，请检查工作区").into());
        }
        let Undo(Reverse::Edit(edited)) = undo else {
            unreachable!()
        };
        Ok((
            format!("{message} · 已新增 1 个文件，尚未加入 Git"),
            Undo(Reverse::Mixed {
                edited: Box::new(edited),
                created: Box::new(Reverse::Created {
                    root,
                    name,
                    content,
                }),
            }),
        ))
    }
    pub(super) fn verify_special(&self, index: usize) -> Result<()> {
        let root = &self.target.project;
        let file = &self.target.files[index];
        match self.target.operation_at(index) {
            Operation::Create => {
                check_new(root, &file.name)?;
            }
            Operation::Delete => {
                validate(root, &file.name)?;
                clean(root, &file.name)?;
                if read(root, &file.name)? != file.original {
                    return Err("删除目标已变化".into());
                }
            }
            Operation::Edit | Operation::Mixed => unreachable!(),
        }
        Ok(())
    }
    pub(super) fn commit_special(self) -> Result<(String, Undo)> {
        self.verify_special(0)?;
        let root = self.target.project;
        let file = self.target.files.into_iter().next().unwrap();
        let name = file.name;
        let path = root.join(&name);
        if self.target.operation == Operation::Create {
            let content = self
                .replacements
                .into_iter()
                .next()
                .flatten()
                .ok_or("缺少新增内容")?;
            publish(&path, &content, None)?;
            return Ok((
                format!("已新增 {name} · 内容回读一致 · 尚未加入 Git"),
                Undo(Reverse::Created {
                    root,
                    name,
                    content,
                }),
            ));
        }
        let index = index_entry(&root, &name)?;
        let permissions = path.metadata()?.permissions();
        if path.symlink_metadata()?.file_type().is_symlink()
            || path.canonicalize()? != path
            || fs::read(&path)? != file.original.as_bytes()
        {
            return Err("删除目标已变化".into());
        }
        fs::remove_file(&path)?;
        Ok((
            format!("已删除 {name} · 未暂存"),
            Undo(Reverse::Deleted {
                root,
                name,
                content: file.original,
                index,
                permissions,
            }),
        ))
    }
}

#[test]
fn mixed_publication_races_keep_external_bytes() {
    let root = std::env::temp_dir().join(format!("km0-publish-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let old = root.join("old.txt");
    let new = root.join("new.txt");
    fs::write(&old, b"before\r\n").unwrap();
    for args in [vec!["init", "-q"], vec!["add", "old.txt"]] {
        assert!(
            crate::platform::tool("git")
                .current_dir(&root)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    let propose = || {
        Target::for_operation(&root, &["+ new.txt".into(),"old.txt".into()], Operation::Mixed)
        .unwrap().propose(r#"{"summary":"pair","changes":[{"index":0,"content":"edit"},{"index":1,"content":"created"}]}"#).unwrap()
    };
    let result = propose().commit_mixed_with(|_| {
        assert_eq!(fs::read(&new)?, b"created");
        Err("injected write failure".into())
    });
    assert!(result.is_err() && !new.exists());
    for conflict in [false, true] {
        let result = propose().commit_mixed_with(|p| {
            let success = p.apply_with_undo()?;
            fs::write(&new, "user addition")?;
            if conflict {
                fs::write(&old, "user edit")?;
            }
            Ok(success)
        });
        assert!(result.err().unwrap().to_string().contains("new.txt"));
        assert_eq!(fs::read(&new).unwrap(), b"user addition");
        assert_eq!(
            fs::read_to_string(&old).unwrap(),
            if conflict { "user edit" } else { "before\r\n" }
        );
        fs::remove_file(&new).unwrap();
    }
    fs::remove_dir_all(root).unwrap();
}
