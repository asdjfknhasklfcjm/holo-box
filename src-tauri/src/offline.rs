//! A single transaction per snapshot. Store the stable, ordered lists by ID
//! so a changed heartbeat or publication doesn't rewrite thousands of objects.
use crate::model::{Activity, Snapshot, Source};
use crate::workspace::{config, error, set_config};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::collections::HashMap;

type Result<T> = std::result::Result<T, String>;
const HEADER: &str = "snapshot_header_v1";

pub fn schema(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS offline_rows (
            section TEXT NOT NULL, id TEXT NOT NULL, data TEXT NOT NULL,
            PRIMARY KEY(section,id)
        ) WITHOUT ROWID;",
    )
}

fn write<T: Serialize>(
    db: &Connection,
    section: &str,
    items: &[T],
    id: impl Fn(&T) -> &str,
) -> Result<()> {
    let mut statement = db
        .prepare_cached(
            "INSERT INTO offline_rows VALUES(?1,?2,?3)
        ON CONFLICT(section,id) DO UPDATE SET data=excluded.data WHERE data<>excluded.data",
        )
        .map_err(error)?;
    let mut order = Vec::with_capacity(items.len());
    let mut seen = HashMap::new();
    for item in items {
        let name = id(item);
        let index = seen.entry(name).or_insert(0);
        // One Short can appear in several subscriptions. Keep each entry.
        let key = format!("{index}:{name}");
        *index += 1;
        statement
            .execute(params![
                section,
                key,
                serde_json::to_string(item).map_err(error)?
            ])
            .map_err(error)?;
        order.push(key);
    }
    db.execute(
        "DELETE FROM offline_rows WHERE section=?1 AND id NOT IN (SELECT value FROM json_each(?2))",
        params![section, serde_json::to_string(&order).map_err(error)?],
    )
    .map_err(error)?;
    set_config(db, section, &order)
}

fn read<T: DeserializeOwned>(db: &Connection, section: &str) -> Result<Vec<T>> {
    let order: Vec<String> = config(db, section)?;
    let mut query = db
        .prepare(
            "SELECT r.data FROM json_each(?2) k
        JOIN offline_rows r ON r.section=?1 AND r.id=k.value ORDER BY k.key",
        )
        .map_err(error)?;
    let mut rows = query
        .query(params![
            section,
            serde_json::to_string(&order).map_err(error)?
        ])
        .map_err(error)?;
    let mut out = Vec::with_capacity(order.len());
    while let Some(row) = rows.next().map_err(error)? {
        let data = row.get::<_, String>(0).map_err(error)?;
        out.push(serde_json::from_str(&data).map_err(error)?);
    }
    if out.len() != order.len() {
        return Err("离线缓存不完整，请重新连接采集服务".into());
    }
    Ok(out)
}

pub fn cache(db: &Connection, s: &Snapshot) -> Result<()> {
    let tx = db.unchecked_transaction().map_err(error)?;
    fn activity(a: &Activity) -> &str {
        &a.id
    }
    write(&tx, "offline:timeline", &s.activities, activity)?;
    write(&tx, "offline:shorts", &s.short_catalog, activity)?;
    write(&tx, "offline:bookmarks", &s.bookmarks, activity)?;
    write(&tx, "offline:sources", &s.sources, |source: &Source| {
        &source.id
    })?;
    let header = Snapshot {
        members: s.members.clone(),
        activities: Vec::new(),
        bookmarks: Vec::new(),
        short_catalog: Vec::new(),
        sources: Vec::new(),
        settings: s.settings.clone(),
        settings_revision: s.settings_revision,
        lost: s.lost.clone(),
        audit_started: s.audit_started,
        // Live process flags and the user's calendar are always supplied locally.
        now: 0,
        syncing: false,
        calendar_lives: Vec::new(),
        collector: None,
    };
    set_config(&tx, HEADER, &header)?;
    tx.commit().map_err(error)
}

pub fn cached(
    db: &Connection,
    legacy: impl FnOnce() -> Option<Snapshot>,
) -> Result<Option<Snapshot>> {
    let tx = db.unchecked_transaction().map_err(error)?;
    let header = tx
        .query_row("SELECT data FROM config WHERE key=?1", [HEADER], |r| {
            r.get::<_, String>(0)
        })
        .optional()
        .map_err(error)?;
    let Some(data) = header else {
        return Ok(legacy());
    };
    // A restore invalidates the old user state, including pre-upgrade JSON.
    let Some(mut snapshot): Option<Snapshot> = serde_json::from_str(&data).map_err(error)? else {
        return Ok(None);
    };
    snapshot.activities = read(&tx, "offline:timeline")?;
    snapshot.short_catalog = read(&tx, "offline:shorts")?;
    snapshot.bookmarks = read(&tx, "offline:bookmarks")?;
    snapshot.sources = read(&tx, "offline:sources")?;
    Ok(Some(snapshot))
}

pub fn invalidate(db: &Connection) -> Result<()> {
    schema(db).map_err(error)?;
    db.execute_batch(
        "DELETE FROM main.offline_rows;
        DELETE FROM main.config WHERE key LIKE 'offline:%';",
    )
    .map_err(error)?;
    set_config(db, HEADER, &serde_json::Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::now;
    #[test]
    fn offline_roundtrip_avoids_unchanged_writes_and_stale_recovery() {
        let dir = std::env::temp_dir().join(format!("hb-offline-{}-{}", std::process::id(), now()));
        let app = crate::App::open(dir.clone(), None).unwrap();
        let mut snapshot = crate::local_snapshot(&app).unwrap();
        let a:Activity=serde_json::from_str(r#"{"id":"x:1","memberIds":[],"platform":"x","kind":"post","title":"Title","publisher":"By","role":"fan","summary":"Summary","publishedAt":1,"receivedAt":2,"url":"https://x.com/one/status/1"}"#).unwrap();
        snapshot.activities.push(a.clone());
        snapshot.short_catalog.extend([a.clone(), a.clone()]);
        snapshot.short_catalog[1].title = "Second".into();
        snapshot.bookmarks.push(a);
        let db = app.db().unwrap();
        assert!(cached(&db, || Some(snapshot.clone())).unwrap().is_some());
        cache(&db, &snapshot).unwrap();
        let before = db.total_changes();
        snapshot.now += 100;
        snapshot.syncing = !snapshot.syncing;
        cache(&db, &snapshot).unwrap();
        assert_eq!(db.total_changes(), before);
        snapshot.activities[0].summary = "Revised".into();
        cache(&db, &snapshot).unwrap();
        assert_eq!(db.total_changes(), before + 1);
        snapshot.now = 0;
        snapshot.syncing = false;
        assert_eq!(
            serde_json::to_value(cached(&db, || None).unwrap()).unwrap(),
            serde_json::to_value(&snapshot).unwrap()
        );
        snapshot.bookmarks.clear();
        snapshot.short_catalog.reverse();
        cache(&db, &snapshot).unwrap();
        let read = cached(&db, || None).unwrap().unwrap();
        assert_eq!(read.bookmarks.len(), 0);
        assert_eq!(read.short_catalog[0].title, "Second");
        invalidate(&db).unwrap();
        assert!(cached(&db, || Some(snapshot)).unwrap().is_none());
        drop(db);
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
