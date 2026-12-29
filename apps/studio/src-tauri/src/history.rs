//! Local conversation log. The project key always comes from the native window.
pub mod pages;
use super::Desktop;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior::Immediate, params};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

type Result<T> = std::result::Result<T, String>;
#[derive(Deserialize)]
pub struct Entry {
    id: String,
    body: String,
}
#[derive(Serialize, Debug)]
pub struct Row {
    id: String,
    revision: i64,
    body: Option<String>,
}

fn connect(path: &Path) -> Result<Connection> {
    fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| e.to_string())?;
    }
    let db = Connection::open(path).map_err(|e| e.to_string())?;
    db.execute_batch(
        "PRAGMA busy_timeout=5000;
        PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS projects(project BLOB PRIMARY KEY);
        CREATE TABLE IF NOT EXISTS history(
          project BLOB, id TEXT, revision INTEGER NOT NULL, body TEXT,
          PRIMARY KEY(project,id), UNIQUE(project,revision));
        CREATE TABLE IF NOT EXISTS summaries(
          project BLOB, id TEXT, revision INTEGER NOT NULL, summary TEXT NOT NULL, spans TEXT NOT NULL,
          PRIMARY KEY(project,id));
        CREATE TRIGGER IF NOT EXISTS invalidate_summary AFTER INSERT ON history
          BEGIN DELETE FROM summaries WHERE project=NEW.project AND id=NEW.id; END;",
    )
    .map_err(|e| e.to_string())?;
    Ok(db)
}

// Imports are all-or-nothing. An empty project still needs a migration marker.
fn read(
    db: &mut Connection,
    project: &[u8],
    since: i64,
    legacy: Option<Vec<Entry>>,
) -> rusqlite::Result<Option<Vec<Row>>> {
    let importing = legacy.is_some();
    if let Some(entries) = legacy {
        let tx = db.transaction_with_behavior(Immediate)?;
        if tx.execute("INSERT OR IGNORE INTO projects VALUES (?)", [project])? == 1 {
            for (i, e) in entries.into_iter().rev().enumerate() {
                tx.execute(
                    "INSERT INTO history VALUES (?,?,?,?)",
                    params![project, e.id, i as i64 + 1, e.body],
                )?;
            }
        }
        tx.commit()?;
    } else if !db
        .prepare("SELECT 1 FROM projects WHERE project=?")?
        .exists([project])?
    {
        return Ok(None);
    }
    if !importing {
        return pages::directory(db, project, since).map(Some);
    }
    let mut stmt=db.prepare("SELECT id,revision,body FROM history WHERE project=? AND revision>? ORDER BY revision DESC")?;
    let rows = stmt.query_map(params![project, since], |r| {
        Ok(Row {
            id: r.get(0)?,
            revision: r.get(1)?,
            body: r.get(2)?,
        })
    })?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map(Some)
}

// Retain the revision on removal so stale windows cannot resurrect a thread.
fn write(
    db: &mut Connection,
    project: &[u8],
    id: &str,
    expected: i64,
    body: Option<String>,
    offset: usize,
) -> rusqlite::Result<Option<i64>> {
    let tx = db.transaction_with_behavior(Immediate)?;
    let current = tx
        .query_row(
            "SELECT revision,body IS NULL FROM history WHERE project=? AND id=?",
            params![project, id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?)),
        )
        .optional()?;
    if current.unwrap_or((0, false)) != (expected, false)
        || !tx
            .prepare("SELECT 1 FROM projects WHERE project=?")?
            .exists([project])?
    {
        return Ok(None);
    }
    let body = match body {
        Some(text) if offset > 0 => Some(pages::prepend(&tx, project, id, expected, offset, text)?),
        body => body,
    };
    let revision: i64 = tx.query_row(
        "SELECT coalesce(max(revision),0)+1 FROM history WHERE project=?",
        [project],
        |r| r.get(0),
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO history VALUES (?,?,?,?)",
        params![project, id, revision, body],
    )?;
    tx.commit()?;
    Ok(Some(revision))
}

#[tauri::command]
pub async fn read_history(
    desktop: tauri::State<'_, Desktop>,
    since: i64,
    legacy: Option<Vec<Entry>>,
) -> Result<Option<Vec<Row>>> {
    let path = desktop.sessions.with_file_name("history.sqlite3");
    let project = desktop.project.clone();
    tauri::async_runtime::spawn_blocking(move || {
        read(
            &mut connect(&path)?,
            project.as_os_str().as_encoded_bytes(),
            since,
            legacy,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn write_history(
    desktop: tauri::State<'_, Desktop>,
    id: String,
    expected: i64,
    body: Option<String>,
    offset: Option<usize>,
) -> Result<Option<i64>> {
    let path = desktop.sessions.with_file_name("history.sqlite3");
    let project = desktop.project.clone();
    tauri::async_runtime::spawn_blocking(move || {
        write(
            &mut connect(&path)?,
            project.as_os_str().as_encoded_bytes(),
            &id,
            expected,
            body,
            offset.unwrap_or_default(),
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_and_two_windows() {
        let path = std::env::temp_dir().join(format!("studio-history-{}.db", std::process::id()));
        {
            let mut a = connect(&path).unwrap();
            let mut b = connect(&path).unwrap();
            let old = || Entry {
                id: "a".into(),
                body: r#"{"id":"a","turns":[{"id":"a","text":"old","steps":[]}]}"#.into(),
            };
            assert!(read(&mut a, b"p", 0, Some(vec![old(), old()])).is_err());
            assert!(read(&mut b, b"p", 0, None).unwrap().is_none());
            read(&mut a, b"p", 0, Some(vec![old()])).unwrap();
            let large = old().body.replace("old", &"测".repeat(2100000));
            assert_eq!(
                write(&mut b, b"p", "a", 1, Some(large.clone()), 0).unwrap(),
                Some(2)
            );
            assert_eq!(write(&mut a, b"p", "a", 1, None, 0).unwrap(), None);
            assert_eq!(
                write(
                    &mut a,
                    b"p",
                    "b",
                    0,
                    Some(old().body.replace("\"a\"", "\"b\"")),
                    0
                )
                .unwrap(),
                Some(3)
            );
            let data = read(&mut a, b"p", 1, None).unwrap().unwrap();
            assert!(data[1].body.as_ref().unwrap().len() < 1024);
            assert_eq!(write(&mut b, b"p", "a", 2, None, 0).unwrap(), Some(4));
            assert_eq!(write(&mut a, b"p", "a", 0, Some(large), 0).unwrap(), None);
            let data = read(&mut a, b"p", 3, Some(vec![old()])).unwrap().unwrap();
            assert_eq!(data.len(), 1);
            assert!(data[0].body.is_none());
            assert!(read(&mut b, b"other", 0, None).unwrap().is_none());
        }
        fs::remove_file(path).unwrap();
    }
}
