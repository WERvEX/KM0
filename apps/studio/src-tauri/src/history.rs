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
    // The history lives under app-local data, even for projects on a network drive.
    // WAL lets page/search readers keep their snapshot while a window commits.
    // Keep durable commits and bound writer contention on slow Windows volumes.
    db.execute_batch(
        "PRAGMA busy_timeout=12000;
        PRAGMA journal_mode=WAL;
        PRAGMA synchronous=FULL;
        PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS projects(project BLOB PRIMARY KEY);
        CREATE TABLE IF NOT EXISTS history(
          project BLOB, id TEXT, revision INTEGER NOT NULL, body TEXT,
          PRIMARY KEY(project,id), UNIQUE(project,revision));
        CREATE TABLE IF NOT EXISTS history_turns(
          project BLOB NOT NULL,id TEXT NOT NULL,pos INTEGER NOT NULL,body TEXT NOT NULL,guarded INTEGER NOT NULL,scored INTEGER NOT NULL,context INTEGER NOT NULL,
          PRIMARY KEY(project,id,pos));
        CREATE INDEX IF NOT EXISTS history_scored ON history_turns(project,id,pos) WHERE scored=1;
        CREATE INDEX IF NOT EXISTS history_context ON history_turns(project,id,pos) WHERE context=1;
        CREATE INDEX IF NOT EXISTS history_guarded ON history_turns(project,id,pos) WHERE guarded=1;
        CREATE TRIGGER IF NOT EXISTS protect_incremental BEFORE INSERT ON history
          WHEN EXISTS(SELECT 1 FROM history_turns WHERE project=NEW.project AND id=NEW.id)
          BEGIN SELECT RAISE(ABORT,'Newer Studio history format'); END;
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
    let mut importing = false;
    if let Some(entries) = legacy {
        let tx = db.transaction_with_behavior(Immediate)?;
        if tx.execute("INSERT OR IGNORE INTO projects VALUES (?)", [project])? == 1 {
            importing = true;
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
    let segmented = pages::incremental::segmented(&tx, project, id)?;
    let body = match body {
        Some(text) if offset > 0 && !segmented => {
            Some(pages::prepend(&tx, project, id, expected, offset, text)?)
        }
        body => body,
    };
    let revision: i64 = tx.query_row(
        "SELECT coalesce(max(revision),0)+1 FROM history WHERE project=?",
        [project],
        |r| r.get(0),
    )?;
    if current.is_none() {
        tx.execute(
            "INSERT INTO history VALUES(?,?,?,NULL)",
            params![project, id, revision],
        )?;
    }
    let stored = if let Some(text) = body {
        let header = pages::incremental::save(
            &tx,
            project,
            id,
            &text,
            if segmented { offset } else { 0 },
            segmented,
        )?;
        Some(header.unwrap_or(text))
    } else {
        tx.execute(
            "DELETE FROM history_turns WHERE project=? AND id=?",
            params![project, id],
        )?;
        None
    };
    tx.execute(
        "DELETE FROM summaries WHERE project=? AND id=?",
        params![project, id],
    )?;
    tx.execute(
        "UPDATE history SET revision=?,body=? WHERE project=? AND id=?",
        params![revision, stored, project, id],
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
    fn concurrent_windows_allocate_unique_revisions_and_only_one_wins_each_race() {
        let path =
            std::env::temp_dir().join(format!("studio-contention-{}.db", std::process::id()));
        let mut db = connect(&path).unwrap();
        read(&mut db, b"p", 0, Some(vec![])).unwrap();
        let gate = std::sync::Barrier::new(4);
        let wins = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for index in 0..4 {
                let gate = &gate;
                let path = &path;
                handles.push(scope.spawn(move || {
                    let mut window = connect(path).unwrap();
                    gate.wait();
                    let mut wins = 0;
                    for round in 0..30 {
                        let mut insert = |id: &str| {
                            let content = serde_json::json!({
                                "id": id,
                                "turns": [{
                                    "text": format!("round {round}"),
                                    "id": index.to_string(),
                                    "steps": []
                                }]
                            });
                            write(&mut window, b"p", id, 0, Some(content.to_string()), 0)
                                .unwrap()
                                .is_some()
                        };
                        assert!(insert(&format!("window-{index}-{round}")));
                        if insert(&format!("race-{round}")) {
                            wins += 1;
                        }
                        if round % 5 == 0 {
                            pages::directory(&mut window, b"p", 0).unwrap();
                        }
                    }
                    wins
                }));
            }
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .sum::<usize>()
        });
        assert_eq!(wins, 30);
        let rows = pages::directory(&mut db, b"p", 0).unwrap();
        assert_eq!(rows.len(), 150);
        assert!(
            rows.iter()
                .enumerate()
                .all(|(i, row)| row.revision == 150 - i as i64)
        );
        assert!(pages::directory(&mut db, b"q", 0).unwrap().is_empty());
        drop(db);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn reader_keeps_snapshot_while_another_window_commits() {
        let path = std::env::temp_dir().join(format!("studio-snapshot-{}.db", std::process::id()));
        let mut writer = connect(&path).unwrap();
        let mut reader = connect(&path).unwrap();
        let body = |v: &str| {
            serde_json::json!({"id":"a","turns":[{"id":"a","text":v,"steps":[]}]}).to_string()
        };
        read(
            &mut writer,
            b"p",
            0,
            Some(vec![Entry {
                id: "a".into(),
                body: body("old"),
            }]),
        )
        .unwrap();
        let snapshot = reader.transaction().unwrap();
        let get = |c: &Connection| {
            c.query_row(
                "SELECT revision FROM history WHERE project=? AND id='a'",
                [b"p"],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
        };
        assert_eq!(get(&snapshot), 1);
        writer
            .busy_timeout(std::time::Duration::from_millis(100))
            .unwrap();
        assert_eq!(
            write(&mut writer, b"p", "a", 1, Some(body("new")), 0).unwrap(),
            Some(2)
        );
        assert_eq!(get(&snapshot), 1);
        snapshot.commit().unwrap();
        assert_eq!(get(&reader), 2);
        assert_eq!(write(&mut reader, b"p", "a", 1, None, 0).unwrap(), None);
        drop(reader);
        drop(writer);
        fs::remove_file(path).unwrap();
    }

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
