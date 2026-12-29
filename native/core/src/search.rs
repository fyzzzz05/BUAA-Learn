//! Disposable, owner-scoped full-text index. The Store remains authoritative.
use crate::store::{RecordKind as Kind, Store, StoreError};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

#[derive(Default)]
pub struct Filter {
    pub query: String,
    pub course_id: String,
    pub material_type: String,
    pub date_from: String,
    pub date_to: String,
    pub limit: Option<u32>,
    pub offset: u32,
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

pub(crate) fn prose(v: &Value) -> String {
    match v {
        Value::String(t) => t.trim().into(),
        Value::Array(a) => a
            .iter()
            .map(prose)
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(_) => [
            "title",
            "overview",
            "summary",
            "text",
            "content",
            "body",
            "keywords",
            "key_points",
            "knowledge_points",
            "qa_pairs",
            "question",
            "answer",
        ]
        .iter()
        .filter_map(|k| v.get(*k))
        .map(prose)
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join("\n"),
        _ => String::new(),
    }
}

pub(crate) fn slide(slides: &[Value], start: f64) -> Option<Value> {
    let page = slides
        .iter()
        .filter_map(|p| Some((p, p["start"].as_f64()?)))
        .min_by(|(_, a), (_, b)| match (*a <= start, *b <= start) {
            (true, true) => b.total_cmp(a),
            (false, false) => a.total_cmp(b),
            (true, false) => std::cmp::Ordering::Less,
            _ => std::cmp::Ordering::Greater,
        })?
        .0;
    Some(json!({"id":page["id"],"start":page["start"],"url":page["url"]}))
}

fn index_lesson(
    db: &Connection,
    owner: &str,
    course: &Value,
    l: &Value,
    m: &Value,
    n: &Value,
) -> Result<(), StoreError> {
    let cid = s(&course["id"]);
    let lid = s(&l["id"]);
    let date = s(&l["date"]).split(['T', ' ']).next().unwrap_or_default();
    let slides = rows(&m["slides"]);
    let segments = rows(&m["segments"]);
    let mut insert = db.prepare(
        "INSERT INTO docs(owner,course,lesson,day,kind,body,payload) VALUES(?,?,?,?,?,?,?)",
    )?;
    let mut add = |kind: &str,
                   key: String,
                   row: &Value,
                   body: String,
                   before: &str,
                   after: &str|
     -> Result<(), StoreError> {
        if body.trim().is_empty() {
            return Ok(());
        }
        let id = format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&(owner, cid, lid, kind, key))?)
        );
        let hit = json!({
            "id":id,
            "course_id":cid,
            "course_name":course["name"],
            "lesson_id":lid,
            "lesson_title":l["title"],
            "lesson_date":date,
            "material_type":kind,
            "segment_id":row["id"],
            "start":row["start"].as_f64(),
            "end":row["end"].as_f64(),
            "context_before":before,
            "context_after":after,
            "has_recording":l["has_recording"]==true,
            "has_slides":!slides.is_empty(),
            "nearby_slide":slide(slides,row["start"].as_f64().unwrap_or_default())
        });
        insert.execute(params![owner, cid, lid, date, kind, body, hit.to_string()])?;
        Ok(())
    };
    for (i, r) in segments.iter().enumerate() {
        let key = r["id"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| i.to_string());
        add(
            "transcript",
            key,
            r,
            s(&r["text"]).into(),
            if i > 0 {
                s(&segments[i - 1]["text"])
            } else {
                ""
            },
            segments.get(i + 1).map_or("", |x| s(&x["text"])),
        )?;
    }
    add(
        "summary",
        "overview".into(),
        &Value::Null,
        prose(&m["platform_summary"]),
        "",
        "",
    )?;
    for (kind, field, data) in [
        ("summary", "platform_chapters", m),
        ("note", "sections", n),
        ("note", "timeline", n),
        ("note", "knowledge_points", n),
    ] {
        for (i, r) in rows(&data[field]).iter().enumerate() {
            add(kind, format!("{field}-{i}"), r, prose(r), "", "")?;
        }
    }
    add(
        "note",
        "summary".into(),
        &Value::Null,
        prose(&n["summary"]),
        "",
        "",
    )
}

fn sync(db: &Connection, store: &Store, owner: &str) -> Result<Value, StoreError> {
    let mut previous = db
        .prepare("SELECT lesson,digest FROM snapshots WHERE owner=?")?
        .query_map([owner], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<Result<HashMap<_, _>, _>>()?;
    let mut courses = BTreeMap::new();
    for c in store.list(owner, Kind::Course)? {
        courses.insert(s(&c["id"]).to_owned(), (c, 0usize, 0usize));
    }
    let mut total = 0;
    let mut indexed = 0;
    for l in store.list(owner, Kind::Lesson)? {
        let cid = s(&l["course_id"]);
        let Some((course, count, ready)) = courses.get_mut(cid) else {
            continue;
        };
        *count += 1;
        total += 1;
        let lid = s(&l["id"]);
        let material = store.raw_record(owner, Kind::Material, lid)?;
        let analysis = store.raw_record(owner, Kind::Analysis, lid)?;
        if material.is_none() && analysis.is_none() {
            continue;
        }
        let mut hash = Sha256::new();
        hash.update(serde_json::to_vec(&(&*course, &l))?);
        for body in [&material, &analysis] {
            hash.update([0]);
            hash.update(body.as_deref().unwrap_or_default());
        }
        let digest = format!("{:x}", hash.finalize());
        if previous.remove(lid).as_ref() != Some(&digest) {
            let decode = |body: Option<String>| -> Result<Value, StoreError> {
                let record: Option<Value> =
                    body.as_deref().map(serde_json::from_str).transpose()?;
                Ok(record
                    .filter(|x| {
                        x["course_id"].as_str().is_none_or(|c| c == cid)
                            && x["lesson_id"].as_str().is_none_or(|id| id == lid)
                    })
                    .unwrap_or_default())
            };
            let m = decode(material)?;
            let n = decode(analysis)?;
            db.execute("DELETE FROM docs WHERE owner=? AND lesson=?", [owner, lid])?;
            index_lesson(db, owner, course, &l, &m, &n)?;
            db.execute(
                "INSERT OR REPLACE INTO snapshots VALUES(?,?,?)",
                params![owner, lid, digest],
            )?;
        }
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM docs WHERE owner=? AND lesson=?)",
            [owner, lid],
            |r| r.get::<_, bool>(0),
        )? {
            indexed += 1;
            *ready += 1;
        }
    }
    for lid in previous.keys() {
        db.execute("DELETE FROM docs WHERE owner=? AND lesson=?", [owner, lid])?;
        db.execute(
            "DELETE FROM snapshots WHERE owner=? AND lesson=?",
            [owner, lid],
        )?;
    }
    let missing: Vec<_> = courses
        .iter()
        .filter(|(_, (_, t, i))| *i == 0 || i < t)
        .map(|(id, (c, t, i))| {
            json!({
                "course_id":id,"course_name":c["name"],"total_lessons":t,"indexed_lessons":i
            })
        })
        .collect();
    let (segments, summaries, notes) = db.query_row(
        "SELECT count(*) FILTER(WHERE kind='transcript'),
                count(*) FILTER(WHERE kind='summary'),
                count(*) FILTER(WHERE kind='note') FROM docs WHERE owner=?",
        [owner],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        },
    )?;
    Ok(json!({
        "total_courses":courses.len(),"indexed_courses":courses.values().filter(|(_,_,i)|*i>0).count(),
        "total_lessons":total,"indexed_lessons":indexed,"unfetched_lessons":total-indexed,
        "unfetched_courses":missing,"indexed_segments":segments,
        "indexed_summaries":summaries,"indexed_notes":notes
    }))
}

pub fn search(path: &Path, store: &Store, owner: &str, f: &Filter) -> Result<Value, StoreError> {
    scoped(path, store, owner, f, "")
}

/// Keep searching when the disposable index cannot be written.
pub fn search_with_fallback(
    path: &Path,
    store: &Store,
    owner: &str,
    f: &Filter,
    lesson: &str,
) -> Result<Value, StoreError> {
    use rusqlite::ErrorCode;
    let memory = Path::new(":memory:");
    scoped(path, store, owner, f, lesson).or_else(|err| {
        let unavailable = match &err {
            StoreError::Io(_) => true,
            StoreError::Database(e) => matches!(
                e.sqlite_error_code(),
                Some(
                    ErrorCode::CannotOpen
                        | ErrorCode::ReadOnly
                        | ErrorCode::PermissionDenied
                        | ErrorCode::SystemIoFailure
                        | ErrorCode::DiskFull
                )
            ),
            _ => false,
        };
        if path != memory && unavailable {
            scoped(memory, store, owner, f, lesson)
        } else {
            Err(err)
        }
    })
}

pub(crate) fn scoped(
    path: &Path,
    store: &Store,
    owner: &str,
    f: &Filter,
    lesson: &str,
) -> Result<Value, StoreError> {
    #[cfg(unix)]
    if path != Path::new(":memory:") {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)?;
    }
    let mut conn = Connection::open(path)?;
    conn.execute_batch("PRAGMA busy_timeout=5000;")?;
    if path != Path::new(":memory:") {
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;
    }
    // Acquire the writer lock before reading snapshots to avoid WAL upgrade races.
    let db = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS snapshots(owner TEXT,lesson TEXT,digest TEXT,PRIMARY KEY(owner,lesson));
CREATE TABLE IF NOT EXISTS docs(id INTEGER PRIMARY KEY,owner TEXT,course TEXT,lesson TEXT,day TEXT,kind TEXT,body TEXT,payload TEXT);
CREATE INDEX IF NOT EXISTS by_lesson ON docs(owner,lesson);
CREATE VIRTUAL TABLE IF NOT EXISTS ft USING fts5(body,content='docs',content_rowid='id',tokenize='trigram');
CREATE TRIGGER IF NOT EXISTS added AFTER INSERT ON docs BEGIN INSERT INTO ft(rowid,body) VALUES(new.id,new.body); END;
CREATE TRIGGER IF NOT EXISTS removed AFTER DELETE ON docs BEGIN INSERT INTO ft(ft,rowid,body) VALUES('delete',old.id,old.body); END;")?;
    let coverage = sync(&db, store, owner)?;
    db.commit()?;
    let terms: Vec<_> = f.query.split_whitespace().collect();
    let mut hits = Vec::new();
    let mut total = 0i64;
    if !terms.is_empty() {
        let kinds = format!(",{},", f.material_type.replace(' ', ""));
        let mut args = vec![
            owner.to_owned(),
            f.course_id.clone(),
            f.date_from.clone(),
            f.date_to.clone(),
            kinds,
            lesson.to_owned(),
        ];
        let mut sql=String::from(" FROM docs WHERE owner=?1 AND (?6='' OR lesson=?6) AND (?2='' OR course=?2) AND day>=?3 AND (?4='' OR (day<>'' AND day<=?4)) AND (?5=',,' OR instr(?5,',all,') OR instr(?5,','||kind||','))");
        for term in &terms {
            if term.chars().count() >= 3 {
                sql.push_str(" AND id IN (SELECT rowid FROM ft WHERE ft MATCH ?)");
                args.push(format!("\"{}\"", term.replace('"', "\"\"")));
            } else {
                sql.push_str(" AND body LIKE ? ESCAPE '!'");
                args.push(format!(
                    "%{}%",
                    term.replace('!', "!!")
                        .replace('%', "!%")
                        .replace('_', "!_")
                ));
            }
        }
        total = conn.query_row(
            &format!("SELECT count(*){sql}"),
            rusqlite::params_from_iter(&args),
            |r| r.get(0),
        )?;
        let bookmarks = store
            .get(owner, Kind::Meta, "search_bookmarks")?
            .unwrap_or_default();
        let mut stmt = conn.prepare(&format!(
            "SELECT payload,body{sql} ORDER BY day DESC,lesson,id LIMIT {} OFFSET {}",
            f.limit.unwrap_or(40).min(100),
            f.offset
        ))?;
        let mut results = stmt.query(rusqlite::params_from_iter(&args))?;
        while let Some(row) = results.next()? {
            let mut hit: Value = serde_json::from_str(&row.get::<_, String>(0)?)?;
            hit["text"] = json!(row.get::<_, String>(1)?);
            hit["matched_terms"] = json!(terms);
            hit["bookmarked"] = json!(rows(&bookmarks).iter().any(|b| b["id"] == hit["id"]));
            hits.push(hit);
        }
    }
    Ok(json!({"query":f.query,"hits":hits,"total":total,"coverage":coverage}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disk_and_memory_fallback_preserve_lesson_filter() {
        let dir = std::env::temp_dir().join(format!("buaa-search-fallback-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let main = dir.join("buaa.sqlite3");
        let index = dir.join("search-index.sqlite3");
        let mut store = Store::open(&main).unwrap();
        store
            .put("u", Kind::Course, "c", &json!({"id":"c"}))
            .unwrap();
        for id in ["a", "b"] {
            store
                .put("u", Kind::Lesson, id, &json!({"id":id,"course_id":"c"}))
                .unwrap();
            store
                .put(
                    "u",
                    Kind::Material,
                    id,
                    &json!({"course_id":"c","segments":[{"text":"线性代数"}]}),
                )
                .unwrap();
        }
        let reader = Store::open_readonly(&main).unwrap();
        let filter = Filter {
            query: "线性代数".into(),
            ..Default::default()
        };
        let run = |path: &Path| search_with_fallback(path, &reader, "u", &filter, "b").unwrap();
        let disk = run(&index);
        assert!(index.is_file());
        assert_eq!(disk["total"], 1);
        assert_eq!(disk["hits"][0]["lesson_id"], "b");
        assert_eq!(run(&main.join("invalid")), disk);
        drop(reader);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn trigram_filters_and_incremental_sync() {
        let dir = std::env::temp_dir().join(format!(
            "search-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("search-index.sqlite3");
        let main = dir.join("buaa.sqlite3");
        let mut store = Store::open(&main).unwrap();
        for id in ["a", "b", "empty"] {
            store
                .put("u", Kind::Course, id, &json!({"id":id,"name":id}))
                .unwrap();
        }
        let run = |store: &Store, q: &str| {
            search(
                &path,
                store,
                "u",
                &Filter {
                    query: q.into(),
                    ..Default::default()
                },
            )
            .unwrap()
        };
        for (id, date) in [("a", "2026-01-01"), ("b", "2026-02-01")] {
            store
                .put(
                    "u",
                    Kind::Lesson,
                    id,
                    &json!({"id":id,"date":date,"course_id":id,"title":id,"has_recording":id=="b"}),
                )
                .unwrap();
            let mut m = json!({"course_id":id,"segments":[{"text":"上文"},{"id":"s1","text":"线性代数基础","start":12.5,"end":16},{"text":"下文"}]});
            if id == "b" {
                m["slides"] =
                    json!([{"id":"p2","start":14,"url":"2"},{"id":"p1","start":5,"url":"1"}]);
                m["platform_summary"] =
                    json!({"qa_pairs":[{"question":"什么","answer":"线性代数"}]});
                m["platform_chapters"] =
                    json!([{"title":"矩阵","summary":"分解","start":2,"end":4}]);
            }
            store.put("u", Kind::Material, id, &m).unwrap();
            assert_eq!(
                run(&store, "性代数")["total"],
                if id == "a" { 1 } else { 3 }
            );
        }
        store
            .put(
                "u",
                Kind::Analysis,
                "b",
                &json!({"sections":[{"knowledge_points":[{"text":"线性代数"}]}]}),
            )
            .unwrap();
        store
            .put(
                "u",
                Kind::Lesson,
                "missing",
                &json!({"id":"missing","course_id":"a"}),
            )
            .unwrap();
        for q in ["代", "代数", "性代数", "线性 基础"] {
            assert_eq!(run(&store, q)["total"], if q.contains(' ') { 2 } else { 4 });
        }
        for q in ["%", "_", "a\"b", "OR *"] {
            assert_eq!(run(&store, q)["total"], 0);
        }
        let r = run(&store, "基础");
        assert_eq!(
            r["coverage"],
            json!({"total_courses":3,"indexed_courses":2,"total_lessons":3,"indexed_lessons":2,"unfetched_lessons":1,"indexed_segments":6,"indexed_summaries":2,"indexed_notes":1,"unfetched_courses":[{"course_id":"a","course_name":"a","total_lessons":2,"indexed_lessons":1},{"course_id":"empty","course_name":"empty","total_lessons":0,"indexed_lessons":0}]})
        );
        let h = &r["hits"][0];
        assert_eq!(h["context_before"], "上文");
        assert_eq!(h["context_after"], "下文");
        assert_eq!(h["nearby_slide"]["id"], "p1");
        assert_eq!(run(&store, "分解")["hits"][0]["nearby_slide"]["id"], "p1");
        assert_eq!(r["hits"][1]["has_recording"], false);
        assert!(r["hits"][1]["nearby_slide"].is_null());
        let mut f = Filter {
            query: "线性代数".into(),
            course_id: "b".into(),
            material_type: "note,summary".into(),
            date_from: "2026-02-01".into(),
            date_to: "2026-02-01".into(),
            limit: Some(1),
            offset: 1,
        };
        let filtered = search(&path, &store, "u", &f).unwrap();
        assert_eq!(filtered["total"], 2);
        assert_eq!(filtered["hits"].as_array().unwrap().len(), 1);
        f.material_type = "all".into();
        f.course_id = "a".into();
        assert_eq!(search(&path, &store, "u", &f).unwrap()["total"], 0);
        assert_eq!(
            search(
                &path,
                &store,
                "other",
                &Filter {
                    query: "基础".into(),
                    ..Default::default()
                }
            )
            .unwrap()["total"],
            0
        );
        std::fs::remove_file(&path).unwrap();
        assert_eq!(run(&store, "基础")["hits"][0]["id"], h["id"]);
        store
            .put(
                "u",
                Kind::Material,
                "a",
                &json!({"segments":[{"text":"新课程"}]}),
            )
            .unwrap();
        assert_eq!(run(&store, "新课程")["total"], 1);
        assert_eq!(run(&store, "基础")["total"], 1);
        Connection::open(&main)
            .unwrap()
            .execute(
                "DELETE FROM records WHERE owner='u' AND id='b' AND kind=?",
                ["course"],
            )
            .unwrap();
        assert_eq!(run(&store, "线性代数")["total"], 0);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
