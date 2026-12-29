pub(super) mod incremental;
use super::*;
use serde_json::{Value, json, value::RawValue};

#[derive(Deserialize)]
struct Conversation<'a> {
    id: String,
    archived: Option<bool>,
    agent: Option<String>,
    #[serde(borrow)]
    turns: Vec<&'a RawValue>,
}

fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}

fn parse<'a>(body: &'a str, id: &str) -> rusqlite::Result<Conversation<'a>> {
    let chat: Conversation = serde_json::from_str(body).map_err(|_| invalid())?;
    if chat.id != id || chat.turns.is_empty() {
        return Err(invalid());
    }
    Ok(chat)
}

fn turn(raw: &RawValue) -> rusqlite::Result<Value> {
    let t: Value = serde_json::from_str(raw.get()).map_err(|_| invalid())?;
    if !t["id"].is_string() || !t["text"].is_string() || !t["steps"].is_array() {
        return Err(invalid());
    }
    Ok(t)
}

fn summary(id: &str, body: &str) -> rusqlite::Result<(String, String)> {
    let c = parse(body, id)?;
    let mut title = String::new();
    let mut protected = Vec::new();
    for (i, raw) in c.turns.iter().enumerate() {
        let t = turn(raw)?;
        if i == 0 {
            title = t["text"].as_str().unwrap().chars().take(160).collect();
        }
        if t["saved"] == true || t["parked"] == true || t["batch"] == true {
            protected.push(json!({"index":i,"id":t["id"],"saved":t["saved"],"parked":t["parked"]}));
        }
    }
    // RawValue slices borrow the original UTF-8 string. Store byte offsets,
    // never a second copy of message text. Pages run backwards from the end.
    let spans = c
        .turns
        .rchunks(40)
        .map(|chunk| {
            let first = chunk[0].get();
            let last = chunk.last().unwrap().get();
            let start = first.as_ptr() as usize - body.as_ptr() as usize;
            let stop = last.as_ptr() as usize - body.as_ptr() as usize + last.len();
            (start, stop)
        })
        .collect::<Vec<_>>();
    Ok((
        json!({"id":id,"archived":c.archived.unwrap_or(false),"agent":c.agent,
              "title":title,"offset":c.turns.len(),"protected":protected,"turns":[]})
        .to_string(),
        serde_json::to_string(&spans).map_err(|_| invalid())?,
    ))
}

pub(super) fn directory(
    db: &mut Connection,
    project: &[u8],
    since: i64,
) -> rusqlite::Result<Vec<Row>> {
    let tx = db.transaction()?;
    let mut rows = Vec::new();
    let mut missing = Vec::new();
    {
        let mut stmt = tx.prepare(
            "SELECT h.id,h.revision,h.body IS NULL,CASE WHEN EXISTS(SELECT 1 FROM history_turns t WHERE t.project=h.project AND t.id=h.id) THEN h.body ELSE s.summary END FROM history h
            LEFT JOIN summaries s USING(project,id,revision)
            WHERE h.project=? AND h.revision>? ORDER BY h.revision DESC",
        )?;
        let mut cursor = stmt.query(params![project, since])?;
        while let Some(r) = cursor.next()? {
            let id: String = r.get(0)?;
            let revision = r.get(1)?;
            let mut body: Option<String> = r.get(3)?;
            if body.is_none() && !r.get::<_, bool>(2)? {
                let raw: String = tx.query_row(
                    "SELECT body FROM history WHERE project=? AND id=?",
                    params![project, id],
                    |r| r.get(0),
                )?;
                let (header, spans) = summary(&id, &raw)?;
                body = Some(header);
                missing.push((rows.len(), spans));
            }
            rows.push(Row { id, revision, body });
        }
    }
    tx.commit()?;
    if !missing.is_empty() {
        let tx = db.transaction_with_behavior(Immediate)?;
        for (pos, spans) in missing {
            let r = &rows[pos];
            tx.execute("INSERT OR REPLACE INTO summaries SELECT project,id,revision,?,? FROM history WHERE project=? AND id=? AND revision=? AND body IS NOT NULL",params![r.body,spans,project,r.id,r.revision])?;
        }
        tx.commit()?;
    }
    Ok(rows)
}

#[derive(Deserialize)]
pub struct Slice {
    id: String,
    revision: i64,
    end: usize,
}

fn body(db: &Connection, project: &[u8], s: &Slice) -> rusqlite::Result<String> {
    db.query_row(
        "SELECT body FROM history WHERE project=? AND id=? AND revision=? AND body IS NOT NULL",
        params![project, s.id, s.revision],
        |r| r.get(0),
    )
}

#[cfg(test)]
fn reconstruct(db: &Connection, project: &[u8], s: &Slice) -> rusqlite::Result<String> {
    let count = incremental::check(db, project, s)?;
    let mut header: Value = serde_json::from_str(&db.query_row(
        "SELECT body FROM history WHERE project=? AND id=?",
        params![project, s.id],
        |r| r.get::<_, String>(0),
    )?)
    .map_err(|_| invalid())?;
    let all = Slice {
        id: s.id.clone(),
        revision: s.revision,
        end: count,
    };
    header["turns"] =
        serde_json::from_str(&incremental::range(db, project, &all, 0)?).map_err(|_| invalid())?;
    Ok(header.to_string())
}

fn page(db: &Connection, project: &[u8], s: &Slice) -> rusqlite::Result<String> {
    let tx = db.unchecked_transaction()?;
    if incremental::segmented(&tx, project, &s.id)? {
        incremental::check(&tx, project, s)?;
        return incremental::range(&tx, project, s, s.end.saturating_sub(40));
    }
    let range=tx.query_row("SELECT h.rowid,json_extract(summary,'$.offset'),spans FROM history h JOIN summaries USING(project,id,revision) WHERE h.project=? AND h.id=? AND h.revision=?",
        params![project,s.id,s.revision],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,u32>(1)? as usize,r.get::<_,String>(2)?))).optional()?;
    if let Some((row, count, spans)) = range
        && count >= s.end
        && (count - s.end).is_multiple_of(40)
    {
        let spans: Vec<(usize, usize)> = serde_json::from_str(&spans).map_err(|_| invalid())?;
        let &(start, stop) = spans.get((count - s.end) / 40).ok_or_else(invalid)?;
        let blob = tx.blob_open(rusqlite::MAIN_DB, "history", "body", row, true)?;
        if start >= stop || stop > blob.len() {
            return Err(invalid());
        }
        let mut bytes = vec![0; stop - start + 2];
        bytes[0] = b'[';
        bytes[stop - start + 1] = b']';
        blob.read_at_exact(&mut bytes[1..=stop - start], start)?;
        return String::from_utf8(bytes).map_err(|_| invalid());
    }
    // An append can shift page boundaries while a window is open.
    let text = body(&tx, project, s)?;
    let c = parse(&text, &s.id)?;
    let slice = c
        .turns
        .get(s.end.saturating_sub(40)..s.end)
        .ok_or_else(invalid)?;
    serde_json::to_string(slice).map_err(|_| invalid())
}

// CAS was checked inside the same immediate transaction. No hidden turn can
// be replaced by a stale window or omitted on append, archive or rating edits.
pub(super) fn prepend(
    db: &Connection,
    project: &[u8],
    id: &str,
    revision: i64,
    offset: usize,
    text: String,
) -> rusqlite::Result<String> {
    let old = body(
        db,
        project,
        &Slice {
            id: id.into(),
            revision,
            end: offset,
        },
    )?;
    let previous = parse(&old, id)?;
    let next = parse(&text, id)?;
    let prefix = previous.turns.get(..offset).ok_or_else(invalid)?;
    let suffix = &previous.turns[offset..];
    if suffix.is_empty() || suffix.len() > next.turns.len() {
        return Err(invalid());
    }
    for (a, b) in suffix.iter().zip(&next.turns) {
        if turn(a)?["id"] != turn(b)?["id"] {
            return Err(invalid());
        }
    }
    let mut parts: std::collections::BTreeMap<&str, &RawValue> =
        serde_json::from_str(&text).map_err(|_| invalid())?;
    // The common append path has no historical edits. Both arrays have
    // already been parsed, so their borrowed element boundaries include
    // exactly the original separators, even with whitespace or nested JSON.
    if !parts.contains_key("earlier") && !prefix.is_empty() {
        let first = prefix[0].get().as_ptr() as usize - old.as_ptr() as usize;
        let stop = suffix[0].get().as_ptr() as usize - old.as_ptr() as usize;
        let at = next.turns[0].get().as_ptr() as usize - text.as_ptr() as usize;
        let mut merged = text;
        merged.insert_str(at, &old[first..stop]);
        return Ok(merged);
    }
    let mut prefix = prefix.to_vec();
    // Historical search hits may have been rated or resumed. Check the
    // exact position and identity before replacing them inside the CAS.
    if let Some(raw) = parts.remove("earlier") {
        let pins: std::collections::BTreeMap<usize, &RawValue> =
            serde_json::from_str(raw.get()).map_err(|_| invalid())?;
        for (index, replacement) in pins {
            let prior = prefix.get_mut(index).ok_or_else(invalid)?;
            if turn(prior)?["id"] != turn(replacement)?["id"] {
                return Err(invalid());
            }
            *prior = replacement;
        }
    }
    #[derive(Serialize)]
    struct Merged<'a> {
        #[serde(flatten)]
        fields: std::collections::BTreeMap<&'a str, &'a RawValue>,
        turns: Vec<&'a RawValue>,
    }
    parts.remove("turns");
    prefix.extend(next.turns);
    serde_json::to_string(&Merged {
        fields: parts,
        turns: prefix,
    })
    .map_err(|_| invalid())
}

#[tauri::command]
pub async fn history_page(desktop: tauri::State<'_, Desktop>, slice: Slice) -> Result<String> {
    let path = desktop.sessions.with_file_name("history.sqlite3");
    let project = desktop.project.clone();
    tauri::async_runtime::spawn_blocking(move || {
        page(
            &connect(&path)?,
            project.as_os_str().as_encoded_bytes(),
            &slice,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

// Only expose the fields needed for scoring and the last four successful
// exchanges. Never return Git output or file proposals as prompt context.
fn evidence(
    db: &Connection,
    project: &[u8],
    slices: &[Slice],
    current: Option<&str>,
) -> rusqlite::Result<Value> {
    let mut result = json!({});
    for s in slices {
        let mut context = std::collections::VecDeque::new();
        let mut votes = vec![];
        incremental::visit(db, project, s, false, |_, mut t| {
            if current == Some(&s.id)
                && t["text"] != "/status"
                && t["path"].as_str().unwrap_or("").is_empty()
                && let Some(answer) = t["answer"].as_str().filter(|a| !a.is_empty())
            {
                if context.len() == 4 {
                    context.pop_front();
                }
                context.push_back(json!({"question":t["text"].as_str().unwrap().chars().take(1000).collect::<String>(),
                    "answer":answer.chars().take(3000).collect::<String>()}));
            }
            if !t["route"].is_null() || t["batch"] == true {
                t.as_object_mut().unwrap().retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "route"
                            | "accepted"
                            | "ratedAt"
                            | "finishedAt"
                            | "steps"
                            | "batch"
                            | "error"
                            | "decision"
                    )
                });
                if let Some(route) = t["route"].as_object_mut() {
                    route.remove("candidates");
                }
                let steps = t["steps"].as_array_mut().unwrap();
                steps.retain(|v| v["accepted"].is_boolean() && v["credit"].is_object());
                for step in steps {
                    step.as_object_mut()
                        .unwrap()
                        .retain(|k, _| matches!(k.as_str(), "accepted" | "ratedAt" | "credit"));
                    step["credit"].as_object_mut().unwrap().remove("candidates");
                }
                if !t["route"].is_null() || !t["steps"].as_array().unwrap().is_empty() {
                    for key in ["error", "decision"] {
                        if let Some(value) = t.get_mut(key) {
                            *value = json!(!value.as_str().unwrap_or("").is_empty());
                        }
                    }
                    votes.push(t);
                }
            }
        })?;
        result[&s.id] = json!({"context":context,"turns":votes});
    }
    Ok(result)
}

fn search(
    db: &Connection,
    project: &[u8],
    slices: &[Slice],
    query: &str,
    limit: usize,
) -> rusqlite::Result<Value> {
    let needle = query.to_lowercase();
    let mut hits = vec![];
    let mut total = 0;
    for s in slices {
        incremental::visit(db, project, s, true, |index, t| {
            for field in ["text", "path", "answer", "error", "critique", "fallback"] {
                let Some(value) = t[field].as_str() else {
                    continue;
                };
                let folded = value.to_lowercase();
                let Some(at) = folded.find(&needle) else {
                    continue;
                };
                total += 1;
                if hits.len() < limit {
                    let start = folded[..at].chars().count().saturating_sub(9);
                    let snippet = value
                        .chars()
                        .skip(start)
                        .take(needle.chars().count() + 49)
                        .collect::<String>();
                    hits.push(json!({"thread":s.id,"index":index,"id":t["id"],"snippet":if start>0 {format!("…{snippet}")} else {snippet}}));
                }
                break;
            }
        })?;
    }
    Ok(json!({"hits":hits,"total":total}))
}

#[tauri::command]
pub async fn history_lookup(
    desktop: tauri::State<'_, Desktop>,
    slices: Vec<Slice>,
    query: Option<String>,
    limit: Option<usize>,
    current: Option<String>,
) -> Result<Value> {
    let path = desktop.sessions.with_file_name("history.sqlite3");
    let project = desktop.project.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let connection = connect(&path)?;
        let db = connection
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let key = project.as_os_str().as_encoded_bytes();
        match query {
            Some(query) => search(&db, key, &slices, &query, limit.unwrap_or(30)),
            None => evidence(&db, key, &slices, current.as_deref()),
        }
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_and_delta_are_atomic_and_block_legacy_overwrite() {
        let path =
            std::env::temp_dir().join(format!("studio-incremental-{}.db", std::process::id()));
        let mut db = connect(&path).unwrap();
        let mut other = connect(&path).unwrap();
        let mut turns=(0..121).map(|i|json!({"id":i.to_string(),"text":format!("question {i}"),"answer":format!("response {i}"),"steps":[]})).collect::<Vec<_>>();
        turns[3]["route"] = json!({"elapsed_ms":9});
        let initial = json!({"id":"a","turns":turns}).to_string();
        read(
            &mut db,
            b"p",
            0,
            Some(vec![Entry {
                id: "a".into(),
                body: initial.clone(),
            }]),
        )
        .unwrap();
        let tail = json!({"id":"a","turns":turns[81..]}).to_string();
        db.execute_batch("CREATE TEMP TRIGGER inject BEFORE INSERT ON history_turns WHEN NEW.pos=60 BEGIN SELECT RAISE(ABORT,'migration fault'); END;").unwrap();
        assert!(write(&mut db, b"p", "a", 1, Some(tail.clone()), 81).is_err());
        assert!(!incremental::segmented(&other, b"p", "a").unwrap());
        let mut s = Slice {
            id: "a".into(),
            revision: 1,
            end: 81,
        };
        assert_eq!(body(&other, b"p", &s).unwrap(), initial);
        db.execute_batch("DROP TRIGGER inject").unwrap();
        assert_eq!(
            write(&mut db, b"p", "a", 1, Some(tail.clone()), 81).unwrap(),
            Some(2)
        );
        assert!(
            other
                .execute(
                    "INSERT OR REPLACE INTO history VALUES(?,?,3,?)",
                    params![b"p", "a", initial]
                )
                .is_err()
        );
        assert!(page(&other, b"p", &s).is_err());
        assert_eq!(
            write(&mut other, b"p", "a", 1, Some(tail), 81).unwrap(),
            None
        );
        s.revision = 2;
        turns[3]["accepted"] = json!(true);
        turns[3]["saved"] = json!(true);
        turns[120]["answer"] = json!("last");
        let change = json!({"id":"a","turns":turns[81..],"earlier":{"3":turns[3]}}).to_string();
        db.execute_batch("CREATE TEMP TRIGGER inject BEFORE UPDATE ON history WHEN NEW.revision=3 BEGIN SELECT RAISE(ABORT,'commit fault'); END;").unwrap();
        assert!(write(&mut db, b"p", "a", 2, Some(change.clone()), 81).is_err());
        assert!(evidence(&other,b"p",std::slice::from_ref(&s),Some("a")).unwrap()["a"]["turns"][0]["accepted"].is_null());
        db.execute_batch("DROP TRIGGER inject; CREATE TEMP TRIGGER untouched BEFORE UPDATE ON history_turns WHEN NEW.pos NOT IN (3,120) BEGIN SELECT RAISE(ABORT,'unexpected rewrite'); END;").unwrap();
        assert_eq!(
            write(&mut db, b"p", "a", 2, Some(change), 81).unwrap(),
            Some(3)
        );
        s.revision = 3;
        let slices = std::slice::from_ref(&s);
        let scores = evidence(&other, b"p", slices, Some("a")).unwrap();
        assert_eq!(scores["a"]["turns"][0]["accepted"], true);
        assert_eq!(scores["a"]["context"][0]["question"], "question 77");
        assert_eq!(
            search(&other, b"p", slices, "response 3", 1).unwrap()["hits"][0]["index"],
            39
        );
        assert!(
            directory(&mut other, b"p", 2).unwrap()[0]
                .body
                .as_ref()
                .unwrap()
                .contains("saved")
        );
        assert!(page(&other, b"q", &s).is_err());
        assert_eq!(write(&mut db, b"p", "a", 3, None, 0).unwrap(), Some(4));
        assert!(!incremental::segmented(&other, b"p", "a").unwrap());
        assert!(page(&other, b"p", &s).is_err());
        drop(db);
        drop(other);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn append_preserves_nested_json_and_unicode_boundaries() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE history(project BLOB,id TEXT,revision INTEGER,body TEXT)")
            .unwrap();
        let hidden = json!({"id":"🙂","text":"示例 ], [","steps":[{"a":[1,2]}]});
        let tail = json!({"id":"1","text":"旧","steps":[]});
        let old =
            serde_json::to_string_pretty(&json!({"id":"会话","turns":[hidden,tail]})).unwrap();
        db.execute(
            "INSERT INTO history VALUES (?,?,1,?)",
            params![b"p", "会话", old],
        )
        .unwrap();
        let current = json!({"id":"1","text":"新","steps":[]});
        let next = json!({"id":"会话","turns":[current],"agent":"模型"});
        let merged = prepend(&db, b"p", "会话", 1, 1, next.to_string()).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&merged).unwrap(),
            json!({"id":"会话","turns":[hidden,current],"agent":"模型"})
        );
    }

    #[test]
    fn large_history_pages_are_revision_scoped_and_preserve_the_prefix() {
        let path = std::env::temp_dir().join(format!("studio-pages-{}.db", std::process::id()));
        let mut db = connect(&path).unwrap();
        let mut other = connect(&path).unwrap();
        let mut turns=(0..10003).map(|i|json!({"id":i.to_string(),"text":format!("标题🙂 {i}"),"answer":"x".repeat(550),"steps":[]})).collect::<Vec<_>>();
        turns[1]["answer"] = json!("Earlier 一条 Answer");
        turns[1]["saved"] = json!(true);
        turns[2]["route"] = json!({"elapsed_ms":3,"candidates":["omit"]});
        turns[9962]["text"] = json!("/status");
        let text = json!({"id":"a","turns":turns}).to_string();
        assert!(text.len() > 6000000);
        read(
            &mut db,
            b"p",
            0,
            Some(vec![Entry {
                id: "a".into(),
                body: text,
            }]),
        )
        .unwrap();
        for _ in 0..2 {
            let rows = directory(&mut db, b"p", 0).unwrap();
            let header = rows[0].body.as_ref().unwrap();
            assert!(header.len() < 512);
            assert!(header.contains("10003") && header.contains("saved"));
        }
        let mut slice = Slice {
            id: "a".into(),
            revision: 1,
            end: 10003,
        };
        assert!(page(&db, b"other", &slice).is_err());
        let last = page(&db, b"p", &slice).unwrap();
        assert!(last.len() < 30000);
        let mut tail: Vec<Value> = serde_json::from_str(&last).unwrap();
        assert_eq!(tail, turns[9963..]);
        slice.end = 3;
        assert_eq!(
            serde_json::from_str::<Vec<Value>>(&page(&db, b"p", &slice).unwrap()).unwrap(),
            turns[..3]
        );
        slice.end = 9963;
        let range = std::slice::from_ref(&slice);
        let result = search(&db, b"p", range, "earlier 一条", 30).unwrap();
        assert_eq!(result["hits"][0]["index"], 1);
        let result = evidence(&db, b"p", range, Some("a")).unwrap();
        assert_eq!(result["a"]["context"][3]["question"], "标题🙂 9961");
        assert_eq!(result["a"]["turns"][0]["route"], json!({"elapsed_ms":3}));
        tail.push(json!({"id":"new","text":"next","steps":[]}));
        let mut rated = turns[2].clone();
        rated["accepted"] = json!(true);
        let bad = json!({"id":"a","turns":tail,"earlier":{"1":rated}}).to_string();
        assert!(write(&mut other, b"p", "a", 1, Some(bad), 9963).is_err());
        let updated =
            json!({"id":"a","turns":tail,"archived":true,"earlier":{"2":rated}}).to_string();
        assert!(write(&mut other, b"p", "a", 1, Some(updated.clone()), 9962).is_err());
        assert_eq!(
            write(&mut other, b"p", "a", 1, Some(updated.clone()), 9963).unwrap(),
            Some(2)
        );
        assert_eq!(
            write(&mut db, b"p", "a", 1, Some(updated), 9963).unwrap(),
            None
        );
        assert!(page(&db, b"p", &slice).is_err());
        slice.revision = 2;
        let text = reconstruct(&db, b"p", &slice).unwrap();
        let merged = parse(&text, "a").unwrap();
        assert_eq!(merged.archived, Some(true));
        assert_eq!(merged.turns.len(), 10004);
        assert_eq!(turn(merged.turns[2]).unwrap()["accepted"], true);
        assert!(!text.contains("\"earlier\""));
        assert_eq!(turn(merged.turns[1]).unwrap(), turns[1]);
        assert_eq!(turn(merged.turns[10003]).unwrap()["id"], "new");
        assert_eq!(write(&mut db, b"p", "a", 2, None, 0).unwrap(), Some(3));
        assert!(directory(&mut db, b"p", 2).unwrap()[0].body.is_none());
        drop(other);
        drop(db);
        fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore = "bounded local SQLite timing and restart probe"]
    fn history_endurance() {
        use std::time::Instant;
        let path = std::env::temp_dir().join(format!("studio-endurance-{}.db", std::process::id()));
        let mut db = connect(&path).unwrap();
        let make = |i: usize| json!({"id":i.to_string(),"text":format!("turn {i}"),"answer":"x".repeat(550),"steps":[]});
        let turns = (0..10003).map(make).collect::<Vec<_>>();
        let body = json!({"id":"a","turns":turns}).to_string();
        let bytes = body.len();
        read(
            &mut db,
            b"p",
            0,
            Some(vec![Entry {
                id: "a".into(),
                body,
            }]),
        )
        .unwrap();
        let start = Instant::now();
        directory(&mut db, b"p", 0).unwrap();
        eprintln!("initial index {bytes} bytes {:?}", start.elapsed());
        let mut writes = vec![];
        let mut opens = vec![];
        for i in 0..12 {
            let end = 10003 + i;
            let revision = 1 + i as i64;
            let slice = Slice {
                id: "a".into(),
                revision,
                end,
            };
            let start = Instant::now();
            let mut tail: Vec<Value> =
                serde_json::from_str(&page(&db, b"p", &slice).unwrap()).unwrap();
            opens.push(start.elapsed());
            assert_eq!(tail.len(), 40);
            assert_eq!(tail[39]["id"], (end - 1).to_string());
            tail.push(make(end));
            let update = json!({"id":"a","turns":tail}).to_string();
            let start = Instant::now();
            assert_eq!(
                write(&mut db, b"p", "a", revision, Some(update), end - 40).unwrap(),
                Some(revision + 1)
            );
            if i == 0 {
                eprintln!("first append with migration {:?}", start.elapsed());
            }
            writes.push(start.elapsed());
            drop(db);
            db = connect(&path).unwrap();
            let header = directory(&mut db, b"p", 0).unwrap();
            let meta: Value = serde_json::from_str(header[0].body.as_ref().unwrap()).unwrap();
            assert_eq!(meta["offset"], end + 1);
        }
        writes.sort();
        opens.sort();
        eprintln!(
            "12 reopens, page p50 {:?} max {:?}, append p50 {:?} max {:?}",
            (opens[5] + opens[6]) / 2,
            opens[11],
            (writes[5] + writes[6]) / 2,
            writes[11]
        );
        let raw = reconstruct(
            &db,
            b"p",
            &Slice {
                id: "a".into(),
                revision: 13,
                end: 10015,
            },
        )
        .unwrap();
        let final_chat = parse(&raw, "a").unwrap();
        assert_eq!(final_chat.turns.len(), 10015);
        for (i, t) in final_chat.turns.iter().enumerate() {
            assert_eq!(turn(t).unwrap(), make(i));
        }
        assert_eq!(
            db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "ok"
        );
        drop(db);
        fs::remove_file(path).unwrap();
    }
}
