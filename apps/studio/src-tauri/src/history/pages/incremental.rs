// Large conversations use a compact directory row and one independently
// replaceable record per turn. The caller holds an immediate CAS transaction.
use super::*;

pub(in crate::history) fn segmented(
    db: &Connection,
    project: &[u8],
    id: &str,
) -> rusqlite::Result<bool> {
    db.prepare_cached("SELECT 1 FROM history_turns WHERE project=? AND id=? LIMIT 1")?
        .exists(params![project, id])
}

pub(in crate::history) fn save(
    db: &Connection,
    project: &[u8],
    id: &str,
    text: &str,
    offset: usize,
    existing: bool,
) -> rusqlite::Result<Option<String>> {
    let chat = parse(text, id)?;
    if !existing && chat.turns.len() <= 80 {
        return Ok(None);
    }
    let end = offset.checked_add(chat.turns.len()).ok_or_else(invalid)?;
    let previous = if existing {
        db.query_row(
            "SELECT json_extract(body,'$.offset') FROM history WHERE project=? AND id=?",
            params![project, id],
            |r| r.get::<_, u32>(0),
        )? as usize
    } else {
        0
    };
    if previous > end || (existing && offset >= previous) || (!existing && offset != 0) {
        return Err(invalid());
    }
    #[derive(Deserialize)]
    struct Pins<'a> {
        #[serde(default, borrow)]
        earlier: std::collections::BTreeMap<usize, &'a RawValue>,
    }
    let pins: Pins = serde_json::from_str(text).map_err(|_| invalid())?;
    if pins.earlier.keys().any(|i| *i >= offset) {
        return Err(invalid());
    }
    let mut prior =
        db.prepare_cached("SELECT body FROM history_turns WHERE project=? AND id=? AND pos=?")?;
    let mut put=db.prepare_cached("INSERT INTO history_turns(project,id,pos,body,guarded,scored,context) VALUES(?,?,?,?,?,?,?) ON CONFLICT(project,id,pos) DO UPDATE SET body=excluded.body,guarded=excluded.guarded,scored=excluded.scored,context=excluded.context")?;
    for (pos, raw) in pins.earlier.into_iter().chain((offset..).zip(chat.turns)) {
        let old = if pos < previous {
            let old: String = prior.query_row(params![project, id, pos as i64], |r| r.get(0))?;
            if old == raw.get() {
                continue;
            }
            Some(old)
        } else {
            None
        };
        let t = turn(raw)?;
        if let Some(old) = old {
            let old: &RawValue = serde_json::from_str(&old).map_err(|_| invalid())?;
            if turn(old)?["id"] != t["id"] {
                return Err(invalid());
            }
        }
        let guarded = t["saved"] == true || t["parked"] == true || t["batch"] == true;
        let scored = !t["route"].is_null() || t["batch"] == true;
        let context = t["text"] != "/status"
            && t["path"].as_str().unwrap_or("").is_empty()
            && t["answer"].as_str().is_some_and(|a| !a.is_empty());
        put.execute(params![
            project,
            id,
            pos as i64,
            raw.get(),
            guarded,
            scored,
            context
        ])?;
    }
    let title:String=db.query_row("SELECT substr(json_extract(body,'$.text'),1,160) FROM history_turns WHERE project=? AND id=? AND pos=0",params![project,id],|r|r.get(0))?;
    let mut stmt = db.prepare_cached(
        "SELECT pos,body FROM history_turns WHERE project=? AND id=? AND guarded=1 ORDER BY pos",
    )?;
    let mut rows = stmt.query(params![project, id])?;
    let mut protected = Vec::new();
    while let Some(r) = rows.next()? {
        let i: u32 = r.get(0)?;
        let t: Value = serde_json::from_str(r.get_ref(1)?.as_str()?).map_err(|_| invalid())?;
        protected.push(json!({"index":i,"id":t["id"],"saved":t["saved"],"parked":t["parked"]}));
    }
    Ok(Some(json!({"id":id,"title":title,"offset":end,"turns":[],"archived":chat.archived.unwrap_or(false),"agent":chat.agent,"protected":protected}).to_string()))
}

pub(super) fn range(
    db: &Connection,
    project: &[u8],
    s: &Slice,
    start: usize,
) -> rusqlite::Result<String> {
    let mut stmt=db.prepare_cached("SELECT pos,body FROM history_turns WHERE project=? AND id=? AND pos>=? AND pos<? ORDER BY pos")?;
    let mut rows = stmt.query(params![project, s.id, start as i64, s.end as i64])?;
    let mut out = String::from("[");
    let mut next = start;
    while let Some(r) = rows.next()? {
        if r.get::<_, u32>(0)? as usize != next {
            return Err(invalid());
        }
        if next != start {
            out.push(',')
        }
        out.push_str(r.get_ref(1)?.as_str()?);
        next += 1;
    }
    if next != s.end {
        return Err(invalid());
    }
    out.push(']');
    Ok(out)
}

pub(super) fn check(db: &Connection, project: &[u8], s: &Slice) -> rusqlite::Result<usize> {
    let count: u32 = db.query_row(
        "SELECT json_extract(body,'$.offset') FROM history WHERE project=? AND id=? AND revision=?",
        params![project, s.id, s.revision],
        |r| r.get(0),
    )?;
    if s.end > count as usize {
        return Err(invalid());
    }
    Ok(count as usize)
}

// Select only scoring inputs and the last four context candidates. Full
// text search streams in reverse chronological order without a giant JSON blob.
pub(super) fn visit(
    db: &Connection,
    project: &[u8],
    s: &Slice,
    query: bool,
    mut f: impl FnMut(usize, Value),
) -> rusqlite::Result<()> {
    if !segmented(db, project, &s.id)? {
        let text = body(db, project, s)?;
        let chat = parse(&text, &s.id)?;
        let turns = chat.turns.get(..s.end).ok_or_else(invalid)?;
        for n in 0..s.end {
            let i = if query { s.end - 1 - n } else { n };
            f(i, turn(turns[i])?);
        }
        return Ok(());
    }
    check(db, project, s)?;
    let sql = if query {
        "SELECT pos,body FROM history_turns WHERE project=?1 AND id=?2 AND pos<?3 ORDER BY pos DESC"
    } else {
        "SELECT pos,body FROM history_turns WHERE project=?1 AND id=?2 AND pos IN (
            SELECT pos FROM history_turns WHERE project=?1 AND id=?2 AND scored=1 AND pos<?3
            UNION SELECT pos FROM (SELECT pos FROM history_turns WHERE project=?1 AND id=?2 AND context=1 AND pos<?3 ORDER BY pos DESC LIMIT 4)
        ) ORDER BY pos"
    };
    let mut stmt = db.prepare_cached(sql)?;
    let mut rows = stmt.query(params![project, s.id, s.end as i64])?;
    let mut left = s.end;
    while let Some(row) = rows.next()? {
        let i = row.get::<_, u32>(0)? as usize;
        if query {
            left = left.checked_sub(1).ok_or_else(invalid)?;
            if i != left {
                return Err(invalid());
            }
        }
        let raw: &RawValue =
            serde_json::from_str(row.get_ref(1)?.as_str()?).map_err(|_| invalid())?;
        f(i, turn(raw)?);
    }
    if query && left != 0 {
        return Err(invalid());
    }
    Ok(())
}
