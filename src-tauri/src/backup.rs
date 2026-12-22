// Personal records only. Never attach an arbitrary path supplied by a webview.
use crate::{workspace::error, App};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use tauri::State;

type Result<T> = std::result::Result<T, String>;
const USER: &[&str] = &[
    "custom_members",
    "sources",
    "bookmarks",
    "bookmark_restore",
    "inbox_follow_start",
    "materials",
    "markers",
    "project_follows",
    "art_preferences",
];
const LOCAL: &[&str] = &[
    "calendar_days",
    "calendar_entries",
    "calendar_lives",
    "local_media",
];
const SHARED_KEYS: &str = "'settings','alert_rules_v1','fan_sources_v1'";
const LOCAL_KEYS: &str = "'download_settings','fan_personal_v1','games_personal_v1'";
const FOLDER: &str = "资料备份";

const UI_PENDING: &str = "restore_interface_pending_v1";
const BEFORE: &str = "恢复前自动备份";
const PENDING: &str = "restore_pending_pair_v1";
const DESKTOP: &str = "com.holobox.desktop";
const COLLECTOR: &str = "com.holobox.collector";

fn collector_db(root: &Path) -> Result<PathBuf> {
    Ok(root
        .parent()
        .ok_or("找不到本机采集库")?
        .join(COLLECTOR)
        .join("holo-box.sqlite3"))
}

pub fn origin(app: &App) -> Result<PathBuf> {
    if let Some(c) = &app.collector {
        if c.address() != "http://127.0.0.1:17683" {
            return Err("仅支持本机采集库".into());
        }
        let path = collector_db(&app.data_dir)?;
        if !path.is_file() {
            return Err("采集资料库不可用".into());
        }
        Ok(path)
    } else {
        Ok(app.data_dir.join("holo-box.sqlite3"))
    }
}
fn file(root: &Path, id: &str) -> Result<PathBuf> {
    if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("无效的备份编号".into());
    }
    let p = root.join(FOLDER).join(format!("{id}.sqlite3"));
    if p.is_symlink() || root.join(FOLDER).is_symlink() {
        return Err("备份路径无法验证".into());
    }
    Ok(p)
}
fn count(db: &Connection, sql: &str) -> Result<i64> {
    db.query_row(sql, [], |r| r.get(0)).map_err(error)
}
fn check(db: &Connection) -> Result<()> {
    let status: String = db
        .query_row("PRAGMA arc.quick_check", [], |r| r.get(0))
        .map_err(error)?;
    if status != "ok"
        || count(db, "SELECT count(*) FROM arc.meta")? != 1
        || count(db, "SELECT count(*) FROM arc.meta WHERE format=1")? != 1
        || count(
            db,
            "SELECT count(*) FROM arc.preferences WHERE key='settings' AND json_valid(data)",
        )? != 1
    {
        return Err("备份损坏或格式不兼容".into());
    }
    Ok(())
}
fn attach(db: &Connection, path: &Path, name: &str) -> Result<()> {
    db.execute(
        &format!("ATTACH ?1 AS {name}"),
        [path.to_str().ok_or("无法读取路径")?],
    )
    .map_err(error)?;
    Ok(())
}
// No CREATE here. A missing live database must never become a blank replacement.
pub(crate) fn open_existing(path: &Path) -> Result<Connection> {
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(error)?;
    db.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(error)?;
    db.execute_batch(
        "PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;
        PRAGMA fullfsync=ON; PRAGMA main.synchronous=FULL;",
    )
    .map_err(error)?;
    Ok(db)
}

fn setup(root: &Path, bank: &Path) -> Result<(Connection, &'static str)> {
    let local = root.join("holo-box.sqlite3");
    if !local.is_file() || !bank.is_file() {
        return Err("找不到原资料库".into());
    }
    let db = open_existing(&local)?;
    let alias = if local == bank {
        "main"
    } else {
        attach(&db, bank, "bank")?;
        db.execute_batch("PRAGMA bank.synchronous=FULL;")
            .map_err(error)?;
        "bank"
    };
    Ok((db, alias))
}
pub(crate) fn snapshot(root: &Path, bank: &Path, label: &str, prefs: &Value) -> Result<Value> {
    let id = chrono::Utc::now().timestamp_micros().to_string();
    let path = file(root, &id)?;
    fs::create_dir_all(root.join(FOLDER)).map_err(error)?;
    let mut opts = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.write(true)
        .create_new(true)
        .open(&path)
        .map_err(error)?;
    let result = (|| {
        let (mut db, b) = setup(root, bank)?;
        attach(&db, &path, "arc")?;
        db.execute_batch("PRAGMA arc.synchronous=EXTRA;")
            .map_err(error)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        if count(&tx, "SELECT count(*) FROM material_outbox")? > 0 {
            return Err("素材还有待同步操作，请联网同步后再备份".into());
        }
        for (alias, tables) in [(b, USER), ("main", LOCAL)] {
            for t in tables {
                tx.execute_batch(&format!(
                    "CREATE TABLE arc.{t} AS SELECT * FROM {alias}.{t}"
                ))
                .map_err(error)?;
            }
        }
        tx.execute_batch(&format!("
            CREATE TABLE arc.preferences AS SELECT * FROM {b}.config WHERE key IN ({SHARED_KEYS})
             UNION ALL SELECT * FROM main.config WHERE key IN ({LOCAL_KEYS});
            INSERT INTO arc.preferences SELECT 'games_personal_v1','{{}}' WHERE NOT EXISTS(SELECT 1 FROM arc.preferences WHERE key='games_personal_v1');
            UPDATE arc.preferences SET data=json_remove(data,'$.read') WHERE key='fan_personal_v1';
            CREATE TABLE arc.works AS SELECT * FROM {b}.art_items WHERE saved_at>0;
            CREATE TABLE arc.matches AS SELECT * FROM {b}.art_matches WHERE id IN (SELECT id FROM arc.works);
            CREATE TABLE arc.meta(format INTEGER, info TEXT, prefs TEXT);")).map_err(error)?;
        let info = json!({"id":id,"at":crate::now(),"label":label,"version":env!("CARGO_PKG_VERSION"),
            "members":count(&tx,"SELECT json_array_length(data,'$.favorites') FROM arc.preferences WHERE key='settings'")?,
            "bookmarks":count(&tx,"SELECT count(*) FROM arc.bookmarks")?,
            "art":count(&tx,"SELECT count(*) FROM arc.works")?,
            "calendar":count(&tx,"SELECT (SELECT count(*) FROM arc.calendar_entries)+(SELECT count(*) FROM arc.calendar_lives)")?,
            "materials":count(&tx,"SELECT count(*) FROM arc.materials")?,
            "markers":count(&tx,"SELECT count(*) FROM arc.markers")?});
        tx.execute(
            "INSERT INTO arc.meta VALUES(1,?1,?2)",
            params![info.to_string(), prefs.to_string()],
        )
        .map_err(error)?;
        check(&tx)?;
        tx.commit().map_err(error)?;
        Ok(info)
    })();
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

// Hold the same process-independent lock across prepare, commit and acknowledgement.
// The OS releases it on process exit, including an abrupt exit during recovery.
pub(crate) fn lock(root: &Path) -> Result<fs::File> {
    // Windows LockFileEx rejects an append-only handle. Reuse the same
    // file without replacing/truncating it while another process owns it.
    let guard = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(root.join(".restore.lock"))
        .map_err(error)?;
    guard.lock().map_err(error)?;
    Ok(guard)
}

pub(crate) fn pending(db: &Connection) -> Result<Option<String>> {
    db.query_row("SELECT data FROM config WHERE key=?1", [PENDING], |r| {
        r.get(0)
    })
    .optional()
    .map_err(error)
}

fn acknowledge(db: &Connection, id: &str) -> Result<()> {
    let removed = db
        .execute(
            "DELETE FROM config WHERE key=?1 AND data=?2",
            params![PENDING, id],
        )
        .map_err(error)?;
    if removed != 1 {
        return Err("恢复记录已改变，请重新启动 Holo Box".into());
    }
    Ok(())
}

// The marker is a separate, durable desktop-only commit. Never remove it in
// the ATTACH transaction: either WAL may be the last one written.
fn recover_locked(root: &Path, db: &Connection) -> Result<()> {
    if let Some(id) = pending(db)? {
        let bank = collector_db(root)?;
        apply(root, &bank, &id, Mode::Rollback)
            .map_err(|e| format!("无法从恢复前自动备份 {id} 回滚两份资料库：{e}"))?;
        acknowledge(db, &id)?;
        eprintln!("已撤回中断的恢复，桌面与采集资料已回到恢复前的版本。");
    }
    Ok(())
}

// Both entry points run before schema migrations, synchronizers or HTTP handlers.
// Resolve the original pair even if collector.json has since been removed.
pub fn recover_on_start(dir: &Path, service: bool) -> Result<()> {
    let root = if service {
        if dir.file_name() != Some(std::ffi::OsStr::new(COLLECTOR)) {
            return Ok(());
        }
        dir.with_file_name(DESKTOP)
    } else {
        dir.to_owned()
    };
    let local = root.join("holo-box.sqlite3");
    if !local.try_exists().map_err(error)? {
        return Ok(());
    }
    let _guard = lock(&root)?;
    let db = open_existing(&local)?;
    if count(
        &db,
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='config'",
    )? == 0
    {
        return Ok(());
    }
    recover_locked(&root, &db)
}

fn restore(root: &Path, bank: &Path, id: &str, prefs: &Value) -> Result<Value> {
    let _guard = lock(root)?;
    let local = root.join("holo-box.sqlite3");
    let db = open_existing(&local)?;
    if pending(&db)?.is_some() {
        return Err("上次恢复尚未结束，请重新启动 Holo Box 完成回滚".into());
    }
    if !file(root, id)?.is_file() {
        return Err("备份已移走".into());
    }
    let split = bank != local;
    if split && bank != collector_db(root)? {
        return Err("无法确认采集资料库位置".into());
    }
    ready(&db)?;
    let before = snapshot(root, bank, BEFORE, prefs)?;
    if !split {
        return apply(root, bank, id, Mode::Single);
    }
    let undo = before["id"].as_str().ok_or("找不到恢复前备份编号")?;
    arm(&db, undo)?;
    apply(root, bank, id, Mode::Pair { status: &db, undo })
}

fn arm(db: &Connection, undo: &str) -> Result<()> {
    db.execute(
        "INSERT INTO config(key,data) VALUES(?1,?2)",
        params![PENDING, undo],
    )
    .map_err(error)?;
    Ok(())
}

fn ready(db: &Connection) -> Result<()> {
    if count(db, "SELECT count(*) FROM main.material_outbox")? > 0
        || count(
            db,
            "SELECT count(*) FROM main.download_jobs
            WHERE json_extract(data,'$.state') IN ('pending','downloading','merging')",
        )? > 0
    {
        return Err("还有下载或待同步素材，请完成后再恢复".into());
    }
    Ok(())
}

enum Mode<'a> {
    Single,
    Pair {
        status: &'a Connection,
        undo: &'a str,
    },
    Rollback,
}

fn apply(root: &Path, bank: &Path, id: &str, mode: Mode<'_>) -> Result<Value> {
    // Only a failure during COMMIT can leave the files out of step. All earlier
    // errors drop an uncommitted transaction before the record is cleared.
    let mut committing = false;
    let result = (|| {
        let (mut db, b) = setup(root, bank)?;
        let from = file(root, id)?;
        if !from.is_file() {
            return Err("备份已移走".into());
        }
        attach(&db, &from, "arc")?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let prefs = replace_records(&tx, b, id, matches!(mode, Mode::Rollback))?;
        committing = true;
        tx.commit().map_err(error)?;
        Ok(prefs)
    })();
    if let Mode::Pair { status, undo } = mode {
        if result.is_err() && committing {
            recover_locked(root, status)?;
        } else {
            acknowledge(status, undo)
                .map_err(|e| format!("恢复完成状态未保存，请重启以回滚：{e}"))?;
        }
    }
    result
}

fn replace_records(
    tx: &rusqlite::Transaction<'_>,
    b: &str,
    id: &str,
    rollback: bool,
) -> Result<Value> {
    check(tx)?;
    {
        let info: String = tx
            .query_row("SELECT info FROM arc.meta", [], |r| r.get(0))
            .map_err(error)?;
        let meta: Value = serde_json::from_str(&info).map_err(error)?;
        if meta["id"] != id || (rollback && meta["label"] != BEFORE) {
            return Err("恢复前备份编号或类型不匹配".into());
        }
    }
    let text: String = tx
        .query_row("SELECT prefs FROM arc.meta", [], |r| r.get(0))
        .map_err(error)?;
    let prefs: Value = serde_json::from_str(&text).map_err(error)?;
    if !prefs.is_object() || count(tx,"SELECT COUNT(*) FROM arc.preferences WHERE NOT json_valid(data)")? > 0 {
        return Err("备份损坏或格式不兼容".into());
    }
    ready(tx)?;
    for (alias, tables) in [(b, USER), ("main", LOCAL)] {
        for t in tables.iter().rev() {
            tx.execute_batch(&format!("DELETE FROM {alias}.{t}"))
                .map_err(error)?;
        }
        for t in tables {
            tx.execute_batch(&format!("INSERT INTO {alias}.{t} SELECT * FROM arc.{t}"))
                .map_err(error)?;
        }
    }
    tx.execute_batch(&format!("
        DELETE FROM {b}.config WHERE key IN ({SHARED_KEYS});
        INSERT INTO {b}.config SELECT * FROM arc.preferences WHERE key IN ({SHARED_KEYS});
        DELETE FROM main.config WHERE key IN ({LOCAL_KEYS}) AND (key!='games_personal_v1' OR EXISTS(SELECT 1 FROM arc.preferences WHERE key='games_personal_v1'));
        INSERT INTO main.config SELECT * FROM arc.preferences WHERE key IN ({LOCAL_KEYS});
        DELETE FROM main.config WHERE key IN ('lan_link_v1','lan_personal_base','lan_ui','lan_ui_seen');
        DELETE FROM {b}.config WHERE key='lan_shared_base';
        DELETE FROM main.config WHERE key IN ('fan_synced_policy','fan_cache_v1','fan_cache_at');
        UPDATE {b}.art_items SET saved_at=0 WHERE saved_at>0;
        INSERT OR REPLACE INTO {b}.art_items SELECT * FROM arc.works;
        INSERT OR REPLACE INTO {b}.art_matches SELECT * FROM arc.matches;
        INSERT INTO {b}.config VALUES('settings_revision','1') ON CONFLICT(key) DO UPDATE SET data=CAST(data AS INTEGER)+1;")).map_err(error)?;
    crate::offline::invalidate(tx)?;
    if b == "bank" {
        // An offline reopen must not display the previous user state.
        tx.execute_batch("DELETE FROM main.config WHERE key IN ('inbox_cache','alert_rules_v1');
            DELETE FROM main.project_feed_health WHERE key='cache';
            DELETE FROM main.art_cache;
            DELETE FROM main.markers;
            DELETE FROM main.materials;
            INSERT INTO main.materials SELECT * FROM arc.materials;
            INSERT INTO main.markers SELECT * FROM arc.markers;").map_err(error)?;
    }
    // WebKit preferences live outside SQLite. Journal the desired state in the
    // very same transaction, including on a crash rollback. Preview/launch can
    // then retry an interrupted write without repeating the database restore.
    crate::workspace::set_config(tx, UI_PENDING, &json!({
        "stamp":chrono::Utc::now().timestamp_micros().to_string(),"prefs":prefs
    }))?;
    Ok(prefs)
}

fn finish_interface(db:&Connection, stamp:&str) -> Result<()> {
    db.execute("DELETE FROM config WHERE key=?1 AND json_extract(data,'$.stamp')=?2",
        params![UI_PENDING,stamp]).map_err(error)?;
    Ok(())
}

#[tauri::command]
pub async fn personal_data(
    app: State<'_, Arc<App>>,
    action: String,
    id: Option<String>,
    prefs: Option<Value>,
) -> Result<Value> {
    if action == "pending-interface" {
        return crate::workspace::config(&*app.db()?, UI_PENDING);
    }
    if action == "finish-interface" {
        finish_interface(&*app.db()?, id.as_deref().ok_or("无效的备份编号")?)?;
        return Ok(Value::Null);
    }
    let root = &app.data_dir;
    let bank = origin(&app)?;
    if action == "list" {
        let mut list = Vec::<Value>::new();
        let dir = root.join(FOLDER);
        if dir.is_dir() {
            for entry in fs::read_dir(&dir).map_err(error)?.flatten() {
                let path = entry.path();
                let stem = path.file_stem().and_then(|v| v.to_str()).unwrap_or("");
                if file(root, stem).ok().as_ref() != Some(&path) {
                    continue;
                }
                let Ok(c) =
                    Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                else {
                    continue;
                };
                if let Ok(text) = c.query_row("SELECT info FROM meta WHERE format=1", [], |r| {
                    r.get::<_, String>(0)
                }) {
                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                        if v["id"] == stem {
                            list.push(v)
                        }
                    }
                }
            }
        }
        list.sort_by(|a, b| b["id"].as_str().cmp(&a["id"].as_str()));
        return Ok(json!({"list":list,"dir":dir}));
    }
    let prefs = prefs.unwrap_or(json!({}));
    let _snapshots = app.snapshot_sync.lock().await;
    let _work = app.workspace_sync.lock().await;
    let _inbox = app.inbox_sync.lock().await;
    let _local = app.db()?;
    match action.as_str() {
        "create" => snapshot(root, &bank, "手动备份", &prefs),
        "restore" => {
            let target = id.ok_or("请选择备份")?;
            let result = restore(root, &bank, &target, &prefs)?;
            app.wake.notify_one();
            #[cfg(mobile)]
            crate::notification_plan::changed();
            Ok(result)
        }
        _ => Err("不支持的资料操作".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "hb-pair-{}-{}-{}",
                std::process::id(),
                chrono::Utc::now().timestamp_nanos_opt().unwrap(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let mut builder = std::fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(&root).unwrap();
            fs::create_dir(root.join(DESKTOP)).unwrap();
            fs::create_dir(root.join(COLLECTOR)).unwrap();
            Self(root)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn relaunch_acquires_and_reuses_the_recovery_lock() {
        let scratch = Scratch::new();
        let root = scratch.0.join(DESKTOP);
        let path = root.join(".restore.lock");
        let db = root.join("holo-box.sqlite3");
        Connection::open(&db).unwrap().execute_batch(
            "CREATE TABLE config(key TEXT PRIMARY KEY, data TEXT);
             INSERT INTO config VALUES('ui_locale', '\"ja\"');"
        ).unwrap();
        recover_on_start(&root, false).unwrap();
        fs::write(&path, b"existing").unwrap();
        recover_on_start(&root, false).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"existing");
        let locale: String = open_existing(&db).unwrap().query_row(
            "SELECT data FROM config WHERE key='ui_locale'", [], |r| r.get(0)
        ).unwrap();
        assert_eq!(locale, "\"ja\"");
    }

    // Input files must be standalone SQLite backups. Only scratch copies are opened.
    #[test]
    #[ignore = "requires a pair of desktop and collector backup files"]
    fn upgrade_pair_on_private_copies() {
        let original = PathBuf::from(std::env::var_os("HB_TEST_PAIR").unwrap());
        let scratch = Scratch::new();
        let root = scratch.0.join(DESKTOP);
        let bank = collector_db(&root).unwrap();
        let local = root.join("holo-box.sqlite3");
        fs::copy(original.join("com.holobox.desktop.sqlite3"), &local).unwrap();
        fs::copy(original.join("com.holobox.collector.sqlite3"), &bank).unwrap();
        let members: Vec<crate::model::Member> =
            serde_json::from_str(include_str!("members.json")).unwrap();
        let desktop = crate::store::open(&local, &members).unwrap();
        let db = crate::store::open(&bank, &members).unwrap();
        let previous = crate::store::settings(&db).unwrap().favorites;
        let legacy: Vec<String>=db.prepare("SELECT activity_id FROM translations").unwrap()
            .query_map([],|r|r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        for id in &legacy {
            assert!(crate::store::translation(&db,id,crate::locale::Language::Simplified).unwrap().is_some());
        }
        println!("{} legacy translations readable",legacy.len());
        let rev = crate::store::settings_revision(&db).unwrap();
        crate::workspace::set_config(&desktop,"fan_personal_v1",&json!({"authors":{"youtube:test":"test"},"waiting":{},"following":{"show":42},"read":{"old":1}})).unwrap();
        crate::workspace::set_config(&db,"fan_sources_v1",&json!({"enabled":true})).unwrap();
        let info = snapshot(&root, &bank, "smoke", &json!({})).unwrap();
        desktop.execute("DELETE FROM config WHERE key='fan_personal_v1'",[]).unwrap();
        db.execute("DELETE FROM config WHERE key='fan_sources_v1'",[]).unwrap();
        println!("personal {}", info);
        db.execute_batch("DELETE FROM bookmarks;DELETE FROM markers")
            .unwrap();
        desktop
            .execute_batch("DELETE FROM local_media;DELETE FROM calendar_entries")
            .unwrap();
        restore(&root, &bank, info["id"].as_str().unwrap(), &json!({})).unwrap();
        assert_eq!(crate::workspace::config::<Value>(&desktop,"fan_personal_v1").unwrap()["following"]["show"],42);
        assert!(crate::workspace::config::<Value>(&desktop,"fan_personal_v1").unwrap().get("read").is_none());
        assert_eq!(crate::workspace::config::<Value>(&db,"fan_sources_v1").unwrap()["enabled"],true);
        let after = snapshot(&root, &bank, "comparison", &json!({})).unwrap();
        for field in [
            "members",
            "bookmarks",
            "art",
            "calendar",
            "materials",
            "markers",
        ] {
            assert_eq!(info[field], after[field]);
        }
        assert_eq!(previous, crate::store::settings(&db).unwrap().favorites);
        assert!(crate::store::settings_revision(&db).unwrap() > rev);
        assert!(!crate::store::timeline(&db).unwrap().is_empty());
        assert_eq!(
            crate::workspace::materials(&db).unwrap().len() as i64,
            info["materials"].as_i64().unwrap()
        );
    }

    #[test]
    fn restored_interface_and_materials_survive_interrupted_relaunch() {
        let scratch = Scratch::new();
        let root = scratch.0.join(DESKTOP);
        let bank = collector_db(&root).unwrap();
        let local = crate::store::open(&root.join("holo-box.sqlite3"), &[]).unwrap();
        let service = crate::store::open(&bank, &[]).unwrap();
        service.execute("INSERT INTO materials VALUES('original','{}')", []).unwrap();
        service.execute("INSERT INTO markers VALUES('mark','original','{}')", []).unwrap();
        local.execute("INSERT INTO materials VALUES('stale','{}')", []).unwrap();
        let prefs = json!({"hb-language":"ja","holo-theme":"dark"});
        let info = snapshot(&root,&bank,"saved",&prefs).unwrap();
        let id=info["id"].as_str().unwrap();
        restore(&root,&bank,id,&json!({})).unwrap();
        assert_eq!(count(&local,"SELECT count(*) FROM markers WHERE material_id='original'").unwrap(),1);
        assert_eq!(count(&local,"SELECT count(*) FROM materials WHERE id='stale'").unwrap(),0);
        drop(local);
        recover_on_start(&root,false).unwrap();
        let local = open_existing(&root.join("holo-box.sqlite3")).unwrap();
        let pending = || crate::workspace::config::<Value>(&local,UI_PENDING).unwrap();
        assert_eq!(pending()["prefs"],prefs);
        finish_interface(&local,"stale callback").unwrap();
        let stamp=pending()["stamp"].as_str().unwrap().to_owned();
        finish_interface(&local,&stamp).unwrap();
        assert!(pending().is_null());
        Connection::open(file(&root,id).unwrap()).unwrap()
            .execute("UPDATE meta SET prefs='[]'",[]).unwrap();
        assert!(restore(&root,&bank,id,&json!({})).is_err());
        assert!(pending().is_null());
    }

    #[test]
    fn games_roundtrip_and_legacy_pair() {
        let scratch = Scratch::new();
        let root = scratch.0.join(DESKTOP);
        let bank = collector_db(&root).unwrap();
        let local = crate::store::open(&root.join("holo-box.sqlite3"), &[]).unwrap();
        let _service = crate::store::open(&bank, &[]).unwrap();
        let legacy = snapshot(&root, &bank, "legacy", &json!({})).unwrap();
        let legacy_id = legacy["id"].as_str().unwrap();
        Connection::open(file(&root,legacy_id).unwrap()).unwrap()
            .execute("DELETE FROM preferences WHERE key='games_personal_v1'", []).unwrap();
        let library = json!({"qty:jp27":3, "qty:en12":2, "book:jp26":true,
            "secret:光合作用":true, "sub:mahjong:活动":true, "follow:game-kara":false});
        let key="games_personal_v1";
        crate::workspace::set_config(&local,key,&library).unwrap();
        restore(&root,&bank,legacy_id,&json!({})).unwrap();
        assert_eq!(crate::workspace::config::<Value>(&local,key).unwrap(), library);
        let new=snapshot(&root,&bank,"with games",&json!({})).unwrap();
        crate::workspace::set_config(&local,key,&json!({})).unwrap();
        restore(&root,&bank,new["id"].as_str().unwrap(),&json!({})).unwrap();
        assert_eq!(crate::workspace::config::<Value>(&local,key).unwrap(), library);
    }

    #[test]
    fn roundtrip_and_rollback() {
        let scratch = Scratch::new();
        let root = scratch.0.join(DESKTOP);
        let bank = collector_db(&root).unwrap();
        let local = crate::store::open(&root.join("holo-box.sqlite3"), &[]).unwrap();
        let service = crate::store::open(&bank, &[]).unwrap();
        local
            .execute("INSERT INTO calendar_lives VALUES('id','{}')", [])
            .unwrap();
        service
            .execute("INSERT INTO bookmarks VALUES('old','{}')", [])
            .unwrap();
        let clip = json!({"id":"clip","note":"二次核对 · 日本語","part":2,"selected":true,
             "markedAt":100,"observedMs":null,"startMs":42000,"endMs":51000});
        let linked = json!({"id":"show","part":2,"offsetMs":30000,"path":"/tmp/demo.mp4"});
        service
            .execute("INSERT INTO materials VALUES('show','{}')", [])
            .unwrap();
        service
            .execute(
                "INSERT INTO markers VALUES('clip','show',?1)",
                [clip.to_string()],
            )
            .unwrap();
        local
            .execute(
                "INSERT INTO local_media VALUES('show:2',?1)",
                [linked.to_string()],
            )
            .unwrap();
        let info = snapshot(&root, &bank, "test", &json!({"pref":"dark"})).unwrap();
        let id = info["id"].as_str().unwrap();
        local
            .execute_batch("DELETE FROM calendar_lives; DELETE FROM local_media")
            .unwrap();
        service
            .execute_batch("DELETE FROM bookmarks; DELETE FROM materials")
            .unwrap();
        assert_eq!(
            restore(&root, &bank, id, &json!({})).unwrap()["pref"],
            "dark"
        );
        assert_eq!(
            count(&service, "SELECT count(*) FROM bookmarks").unwrap(),
            1
        );
        assert_eq!(
            count(&local, "SELECT count(*) FROM calendar_lives").unwrap(),
            1
        );
        assert_eq!(pending(&local).unwrap(), None);
        let restored: String = service
            .query_row(
                "SELECT data FROM markers WHERE material_id='show'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let track: String = local
            .query_row(
                "SELECT data FROM local_media WHERE id='show:2'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(serde_json::from_str::<Value>(&restored).unwrap(), clip);
        assert_eq!(serde_json::from_str::<Value>(&track).unwrap(), linked);
        let copy = Connection::open(file(&root, id).unwrap()).unwrap();
        copy.execute_batch("DROP TABLE markers").unwrap();
        service
            .execute_batch("INSERT INTO bookmarks VALUES('new','{}')")
            .unwrap();
        assert!(restore(&root, &bank, id, &json!({})).is_err());
        assert_eq!(
            count(&service, "SELECT count(*) FROM bookmarks").unwrap(),
            2
        );
        assert!(restore(&root, &bank, "../other", &json!({})).is_err());
        assert_eq!(pending(&local).unwrap(), None);
    }

    fn test_pair(root: &Path) -> (Connection, Connection, String) {
        let local = crate::store::open(&root.join("holo-box.sqlite3"), &[]).unwrap();
        let service = crate::store::open(&collector_db(root).unwrap(), &[]).unwrap();
        local
            .execute("INSERT INTO calendar_lives VALUES('before','{}')", [])
            .unwrap();
        service
            .execute("INSERT INTO bookmarks VALUES('before','{}')", [])
            .unwrap();
        let before = snapshot(root, &collector_db(root).unwrap(), BEFORE, &json!({})).unwrap();
        let id = before["id"].as_str().unwrap().to_owned();
        arm(&local, &id).unwrap();
        (local, service, id)
    }

    #[test]
    fn interrupted_wal_pair() {
        // Model each possible durable subset of a two-file commit. Exit without
        // unwinding to leave live WALs and the recovery lock behind.
        const CHILD: &str = "HB_TEST_INTERRUPTED_PAIR";
        if let Some(mask) = std::env::var_os(CHILD) {
            let mask: u8 = mask.to_str().unwrap().parse().unwrap();
            let root = std::env::current_dir().unwrap().join(DESKTOP);
            assert!(!root.join("holo-box.sqlite3").exists());
            let _guard = lock(&root).unwrap();
            let (local, service, _) = test_pair(&root);
            if mask & 1 != 0 {
                local
                    .execute_batch("UPDATE calendar_lives SET id='target'")
                    .unwrap();
            }
            if mask & 2 != 0 {
                service
                    .execute_batch("UPDATE bookmarks SET activity_id='target'")
                    .unwrap();
            }
            std::process::exit(73);
        }
        for mask in 0..4 {
            let scratch = Scratch::new();
            let root = scratch.0.join(DESKTOP);
            let dir = scratch.0.join(COLLECTOR);
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "backup::tests::interrupted_wal_pair"])
                .current_dir(&scratch.0)
                .env(CHILD, mask.to_string())
                .status()
                .unwrap();
            assert_eq!(child.code(), Some(73));
            let local = open_existing(&root.join("holo-box.sqlite3")).unwrap();
            let service = open_existing(&collector_db(&root).unwrap()).unwrap();
            let calendar = || {
                count(
                    &local,
                    "SELECT count(*) FROM calendar_lives WHERE id='before'",
                )
                .unwrap()
            };
            let bookmarks = || {
                count(
                    &service,
                    "SELECT count(*) FROM bookmarks WHERE activity_id='before'",
                )
                .unwrap()
            };
            assert!(pending(&local).unwrap().is_some());
            assert_eq!(calendar(), i64::from(mask & 1 == 0));
            assert_eq!(bookmarks(), i64::from(mask & 2 == 0));
            if mask == 3 {
                std::thread::scope(|s| {
                    s.spawn(|| recover_on_start(&root, false).unwrap());
                    s.spawn(|| recover_on_start(&dir, true).unwrap());
                });
            } else if mask == 2 {
                recover_on_start(&dir, true).unwrap();
            } else {
                recover_on_start(&root, false).unwrap();
            }
            assert_eq!((calendar(), bookmarks()), (1, 1));
            assert_eq!(pending(&local).unwrap(), None);
            assert_eq!(crate::store::settings_revision(&service).unwrap(), 1);
            // Subsequent launches must not undo newer edits.
            service.execute_batch("DELETE FROM bookmarks").unwrap();
            recover_on_start(&root, false).unwrap();
            assert_eq!(bookmarks(), 0);
        }
    }

    #[test]
    fn recovery_preserves_marker_on_failure_and_retries() {
        let scratch = Scratch::new();
        let root = scratch.0.join(DESKTOP);
        let (local, service, id) = test_pair(&root);
        service.execute_batch("DELETE FROM bookmarks").unwrap();
        let undo = file(&root, &id).unwrap();
        let moved = undo.with_extension("moved");
        fs::rename(&undo, &moved).unwrap();
        assert!(recover_on_start(&root, false).is_err());
        assert!(restore(&root, &collector_db(&root).unwrap(), &id, &json!({})).is_err());
        assert!(!undo.exists());
        // A different valid backup must not be substituted for the rollback point.
        let wrong = snapshot(&root, &collector_db(&root).unwrap(), "手动备份", &json!({})).unwrap();
        fs::copy(file(&root, wrong["id"].as_str().unwrap()).unwrap(), &undo).unwrap();
        assert!(recover_on_start(&root, false).is_err());
        fs::write(&undo, b"broken").unwrap();
        assert!(recover_on_start(&root, false).is_err());
        fs::rename(&moved, &undo).unwrap();
        assert_eq!(pending(&local).unwrap().as_deref(), Some(id.as_str()));
        assert_eq!(
            count(&service, "SELECT count(*) FROM bookmarks").unwrap(),
            0
        );
        // Interrupt the rollback itself after both files have been written.
        apply(&root, &collector_db(&root).unwrap(), &id, Mode::Rollback).unwrap();
        assert_eq!(pending(&local).unwrap().as_deref(), Some(id.as_str()));
        recover_on_start(&scratch.0.join(COLLECTOR), true).unwrap();
        assert_eq!(pending(&local).unwrap(), None);
        assert_eq!(
            count(&service, "SELECT count(*) FROM bookmarks").unwrap(),
            1
        );
        assert_eq!(
            count(&local, "SELECT count(*) FROM calendar_lives").unwrap(),
            1
        );
    }

    #[test]
    fn local_restore_and_queue_guard_do_not_arm_pair_recovery() {
        let scratch = Scratch::new();
        let root = scratch.0.join(DESKTOP);
        let path = root.join("holo-box.sqlite3");
        let db = crate::store::open(&path, &[]).unwrap();
        db.execute_batch("INSERT INTO bookmarks VALUES('b','{}')")
            .unwrap();
        let point = snapshot(&root, &path, "test", &json!({})).unwrap();
        let id = point["id"].as_str().unwrap();
        db.execute_batch(
            r#"DELETE FROM bookmarks; INSERT INTO download_jobs VALUES('j','{"state":"pending"}')"#,
        )
        .unwrap();
        assert!(restore(&root, &path, id, &json!({})).is_err());
        assert!(pending(&db).unwrap().is_none());
        db.execute_batch("DELETE FROM download_jobs").unwrap();
        restore(&root, &path, id, &json!({})).unwrap();
        assert!(pending(&db).unwrap().is_none());
        assert_eq!(count(&db, "SELECT count(*) FROM bookmarks").unwrap(), 1);
        assert!(!collector_db(&root).unwrap().exists());
    }

    #[test]
    fn deferred_commit_error_undoes_restore_immediately() {
        let scratch = Scratch::new();
        let root = scratch.0.join(DESKTOP);
        let bank = collector_db(&root).unwrap();
        let local = crate::store::open(&root.join("holo-box.sqlite3"), &[]).unwrap();
        let service = crate::store::open(&bank, &[]).unwrap();
        local
            .execute_batch("INSERT INTO calendar_lives VALUES('target','{}')")
            .unwrap();
        service
            .execute_batch("INSERT INTO bookmarks VALUES('target','{}')")
            .unwrap();
        let target = snapshot(&root, &bank, "test", &json!({})).unwrap();
        // The trigger allows all writes to finish, then fails only at COMMIT.
        local.execute_batch("
            UPDATE calendar_lives SET id='before';
            CREATE TABLE commit_fault(id TEXT REFERENCES calendar_lives(id) DEFERRABLE INITIALLY DEFERRED);
            CREATE TRIGGER force_commit_error AFTER INSERT ON calendar_lives WHEN new.id='target'
            BEGIN INSERT INTO commit_fault VALUES('missing'); END;").unwrap();
        service
            .execute_batch("UPDATE bookmarks SET activity_id='before'")
            .unwrap();
        let error = restore(&root, &bank, target["id"].as_str().unwrap(), &json!({})).unwrap_err();
        assert!(error.contains("FOREIGN KEY"), "{error}");
        assert!(pending(&local).unwrap().is_none());
        assert_eq!(crate::store::settings_revision(&service).unwrap(), 1);
        assert_eq!(
            count(
                &service,
                "SELECT count(*) FROM bookmarks WHERE activity_id='before'"
            )
            .unwrap(),
            1
        );
        assert_eq!(
            count(
                &local,
                "SELECT count(*) FROM calendar_lives WHERE id='before'"
            )
            .unwrap(),
            1
        );
    }
}
