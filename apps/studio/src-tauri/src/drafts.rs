//! Local, explicit parking of proposals. No model or project command runs on save.
use super::{Desktop, Pending, checkpoints, startup};
use km0::edit::{SavedProposal, Target};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use tauri::State;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Draft {
    version: u8,
    id: String,
    author: String,
    model: String,
    codex: bool,
    native: bool,
    batch: bool,
    request: String,
    revision: u32,
    route: Option<km0::routing::Route>,
    proposal: SavedProposal,
}
#[derive(Serialize)]
pub(super) struct Review {
    author: String,
    revision: u32,
    changes: Vec<km0::edit::Change>,
}
fn location(desktop: &Desktop, id: &str) -> Result<PathBuf, String> {
    let valid = checkpoints::path(&desktop.sessions, id).map_err(|e| e.to_string())?;
    Ok(desktop
        .sessions
        .with_file_name("drafts")
        .join(valid.file_name().unwrap()))
}
#[tauri::command]
pub(super) fn shelve(desktop: State<Desktop>, id: String, revision: u32) -> Result<(), String> {
    let active = desktop.active.lock().unwrap();
    if active.is_some() {
        return Err("请等待当前任务结束".into());
    }
    let mut slot = desktop.proposal.lock().unwrap();
    let item = slot
        .as_ref()
        .filter(|p| p.id == id && p.revision == revision)
        .ok_or("提案版本已变化")?;
    let file = location(&desktop, &id)?;
    let data = Draft {
        version: 1,
        id,
        revision,
        author: item.author.clone(),
        model: item.model.clone(),
        codex: item.codex,
        native: item.native,
        batch: item.batch,
        request: item.request.clone(),
        route: item.route.clone(),
        proposal: item.proposal.save(),
    };
    let bytes = serde_json::to_vec(&data).map_err(|e| e.to_string())?;
    checkpoints::write(&file, &bytes).map_err(|e| e.to_string())?;
    slot.take();
    Ok(())
}

#[tauri::command]
pub(super) fn delete_draft(desktop: State<Desktop>, id: String) -> Result<(), String> {
    let active = desktop.active.lock().unwrap();
    if active.is_some() {
        return Err("请等待当前任务结束".into());
    }
    match fs::remove_file(location(&desktop, &id)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

#[tauri::command]
pub(super) async fn restore_draft(
    desktop: State<'_, Desktop>,
    id: String,
    request: String,
    paths: String,
    operation: km0::edit::Operation,
) -> Result<Review, String> {
    let file = location(&desktop, &id)?;
    let project = desktop.project.clone();
    let pending = tauri::async_runtime::spawn_blocking(move || -> km0::Result<_> {
        let saved: Draft = serde_json::from_slice(&checkpoints::read_file(&file)?)?;
        if saved.id != id
            || saved.version != 1
            || saved.request != request
            || saved.revision == u32::MAX
        {
            return Err("暂存内容与会话不匹配".into());
        }
        let target =
            Target::for_operation(&project, &startup::paths(&paths, cfg!(windows)), operation)?;
        let proposal = saved.proposal.restore(target)?;
        Ok(Pending {
            id: saved.id,
            author: saved.author,
            model: saved.model,
            codex: saved.codex,
            native: saved.native,
            batch: saved.batch,
            revision: saved.revision,
            route: saved.route,
            request,
            proposal,
            verdict: None,
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let active = desktop.active.lock().unwrap();
    let mut slot = desktop.proposal.lock().unwrap();
    if active.is_some() || slot.is_some() {
        return Err("请先结束当前任务并处理待审提案".into());
    }
    let review = Review {
        changes: pending.proposal.changes.clone(),
        author: pending.author.clone(),
        revision: pending.revision,
    };
    fs::remove_file(location(&desktop, &pending.id)?).map_err(|e| e.to_string())?;
    *slot = Some(pending);
    Ok(review)
}
