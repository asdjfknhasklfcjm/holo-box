use crate::locale::Language;
use crate::extras::YoutubeWatch;
use crate::model::{
    now, Activity, Member, Settings, Source, Translation, DEFAULT_X_FEED, FXTWITTER_FEED,
};
use crate::provider::{feed_url, FeedResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use std::path::Path;

type Result<T> = std::result::Result<T, String>;

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}
fn encode<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(error)
}
fn decode<T: DeserializeOwned>(value: &str) -> Result<T> {
    serde_json::from_str(value).map_err(error)
}

pub fn open(path: &Path, members: &[Member]) -> Result<Connection> {
    let mut db = Connection::open(path).map_err(error)?;
    db.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA foreign_keys=ON;
         CREATE TABLE IF NOT EXISTS config (key TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS sources (id TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS custom_members (id TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS calendar_days (date TEXT PRIMARY KEY, entries TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS translations (activity_id TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS translation_variants (
            activity_id TEXT NOT NULL, target TEXT NOT NULL, data TEXT NOT NULL,
            PRIMARY KEY(activity_id, target)
         );
         CREATE TABLE IF NOT EXISTS short_catalog (
             source_id TEXT NOT NULL, activity_id TEXT NOT NULL, data TEXT NOT NULL,
             PRIMARY KEY (source_id, activity_id)
         );
         CREATE TABLE IF NOT EXISTS activities (
             id TEXT PRIMARY KEY, published INTEGER NOT NULL, received INTEGER NOT NULL, data TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS bookmarks (activity_id TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS bookmark_restore (activity_id TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE INDEX IF NOT EXISTS activities_time ON activities(published DESC, id);
         CREATE TABLE IF NOT EXISTS youtube_watch_checks (
             activity_id TEXT PRIMARY KEY, checked_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS sync_runs (
             source_id TEXT NOT NULL, ran_at INTEGER NOT NULL, ok INTEGER NOT NULL,
             items INTEGER NOT NULL, added INTEGER NOT NULL, detail TEXT, scheduled INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS sync_runs_time ON sync_runs(ran_at);
         CREATE TABLE IF NOT EXISTS live_events (
             activity_id TEXT NOT NULL, seen_at INTEGER NOT NULL, state TEXT NOT NULL
         );"
    ).map_err(error)?;
    crate::offline::schema(&db).map_err(error)?;
    crate::workspace::schema(&db).map_err(error)?;
    crate::fan::schema(&db).map_err(error)?;
    crate::gallery::schema(&db).map_err(error)?;
    crate::lost::schema(&db).map_err(error)?;
    crate::projects::schema(&db).map_err(error)?;
    let config_exists: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM config WHERE key='started')",
            [],
            |row| row.get(0),
        )
        .map_err(error)?;
    if !config_exists {
        let tx = db.transaction().map_err(error)?;
        tx.execute(
            "INSERT INTO config VALUES('started', ?1), ('settings', ?2)",
            params![now().to_string(), encode(&Settings::default())?],
        )
        .map_err(error)?;
        insert_source(
            &tx,
            &Source::new(
                "schedule",
                None,
                "Hololive 官方节目表",
                "holodule",
                "official",
            ),
        )?;
        insert_source(
            &tx,
            &Source::new("biliVideo", None, "hololive 官方", "286700005", "official"),
        )?;
        for member in members {
            if matches!(
                member.id.as_str(),
                "shirakami-fubuki" | "sakuramiko" | "hakui-koyori" | "la-darknesss"
            ) {
                add_member_sources(&tx, member)?;
            } else if let Some(uid) = &member.bilibili {
                add_bili_member_sources(&tx, member, uid)?;
            }
        }
        tx.commit().map_err(error)?;
    }
    let tx = db.transaction().map_err(error)?;
    crate::calendar::migrate(&tx).map_err(error)?;
    // Link the original official Bilibili feed without resetting its polling preferences.
    if tx.execute(
        "UPDATE sources SET data=json_set(data,'$.memberId','hololive-official')
         WHERE id='biliVideo:286700005' AND json_extract(data,'$.memberId') IS NULL
           AND json_extract(data,'$.role')='official'",
        [],
    ).map_err(error)? > 0 {
        // Retain any guest IDs already attached to the upload.
        tx.execute(
            "UPDATE activities SET data=json_insert(data, '$.memberIds[#]', 'hololive-official')
             WHERE id LIKE 'bilibili:%' AND json_extract(data,'$.publisher')='hololive 官方'
               AND json_extract(data,'$.role')='official'
               AND NOT EXISTS(SELECT 1 FROM json_each(activities.data,'$.memberIds') WHERE value='hololive-official')",
            [],
        ).map_err(error)?;
    }
    if tx
        .execute(
            "INSERT OR IGNORE INTO config VALUES('short_catalog_v1', '1')",
            [],
        )
        .map_err(error)?
        > 0
    {
        tx.execute(
            "UPDATE sources SET data=json_set(data, '$.shortsCheckedAt', NULL, '$.nextPoll', 0)
             WHERE id LIKE 'youtube:%' AND json_extract(data, '$.enabled')=1
               AND json_extract(data, '$.lastSuccess') IS NOT NULL",
            [],
        )
        .map_err(error)?;
    }
    if tx
        .execute(
            "INSERT OR IGNORE INTO config VALUES('youtube_replays_v1', '1')",
            [],
        )
        .map_err(error)?
        > 0
    {
        tx.execute(
            "UPDATE sources SET data=json_set(data, '$.nextPoll', 0)
             WHERE id LIKE 'youtube:%' AND json_extract(data, '$.enabled')=1
               AND json_extract(data, '$.lastSuccess') IS NOT NULL
               AND json_extract(data, '$.error') IS NULL",
            [],
        )
        .map_err(error)?;
    }
    if tx.execute("INSERT OR IGNORE INTO config VALUES('youtube_replay_verification_v2', '1')", [])
        .map_err(error)? > 0
    {
        let known_shorts = select_json::<Activity>(&tx,
            "SELECT a.data FROM activities a WHERE json_extract(a.data,'$.kind') != 'short'
             AND EXISTS (SELECT 1 FROM short_catalog c WHERE c.activity_id=a.id)", [])?;
        for activity in known_shorts {
            classify_youtube_upload(&tx, &activity, true, None)?;
        }
        tx.execute("DELETE FROM youtube_watch_checks WHERE activity_id IN (
            SELECT id FROM activities WHERE id LIKE 'youtube:%' AND json_extract(data,'$.liveStatus')='ended'
        )", []).map_err(error)?;
    }
    if tx.execute("INSERT OR IGNORE INTO config VALUES('bilibili_replay_labels_v1', '1')", [])
        .map_err(error)? > 0
    {
        let videos: Vec<Activity> = select_json(&tx,
            "SELECT data FROM activities WHERE id LIKE 'bilibili:%' AND json_extract(data,'$.kind')='video'",
            [],
        )?;
        for video in videos.iter().filter(|video| is_labeled_bili_replay(video)) {
            upsert_activity(&tx, video)?;
        }
    }
    migrate_default_x_feed(&tx)?;
    tx.execute("INSERT OR IGNORE INTO config VALUES('inbox_since', ?1)", [now().to_string()]).map_err(error)?;
    tx.commit().map_err(error)?;
    Ok(db)
}

fn migrate_default_x_feed(tx: &rusqlite::Transaction<'_>) -> Result<()> {
    let first_run = tx
        .execute(
            "INSERT OR IGNORE INTO config VALUES('x_feed_rsshub_v1', '1')",
            [],
        )
        .map_err(error)?;
    if first_run > 0
        && tx.execute(
            "UPDATE config SET data=json_set(data, '$.xFeed', ?1)
             WHERE key='settings' AND json_extract(data, '$.xFeed')=?2",
            params![DEFAULT_X_FEED, FXTWITTER_FEED],
        ).map_err(error)? > 0
    {
        tx.execute(
            "UPDATE sources SET data=json_set(data, '$.nextPoll', 0, '$.failures', 0)
             WHERE id LIKE 'x:%' AND json_extract(data, '$.enabled')=1",
            [],
        ).map_err(error)?;
        advance_settings_revision(tx)?;
    }
    Ok(())
}

fn select_json<T: DeserializeOwned>(
    db: &Connection,
    sql: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<T>> {
    let mut statement = db.prepare(sql).map_err(error)?;
    let rows = statement
        .query_map(args, |row| row.get::<_, String>(0))
        .map_err(error)?;
    rows.map(|row| decode(&row.map_err(error)?)).collect()
}

pub fn sources(db: &Connection) -> Result<Vec<Source>> {
    select_json(db, "SELECT data FROM sources ORDER BY id", [])
}

pub fn short_catalog(db: &Connection) -> Result<Vec<Activity>> {
    select_json(
        db,
        "SELECT c.data FROM short_catalog c JOIN sources s ON s.id=c.source_id
        WHERE json_extract(s.data,'$.enabled')=1 ORDER BY c.source_id, c.activity_id",
        [],
    )
}

pub fn youtube_watch_candidates(db: &Connection, timestamp: i64) -> Result<Vec<String>> {
    let mut statement = db.prepare(
        "SELECT a.id FROM activities a LEFT JOIN youtube_watch_checks c ON c.activity_id=a.id
         WHERE a.id LIKE 'youtube:%' AND NOT EXISTS (SELECT 1 FROM media_availability m WHERE m.id=a.id AND m.reason IS NOT NULL) AND (
            (json_extract(a.data,'$.kind')='video'
                AND coalesce(json_extract(a.data,'$.youtubeVideoVerified'),0)=0
                AND coalesce(c.checked_at,0)<=?1-900)
            OR (json_extract(a.data,'$.liveStatus') IN ('live','upcoming')
                AND a.published>=?1-24*3600
                AND max(coalesce(c.checked_at,0),coalesce(json_extract(a.data,'$.statusAt'),0))
                    <=?1-CASE WHEN a.published>?1+300 THEN 900 ELSE 100 END)
            OR (json_extract(a.data,'$.liveStatus')='ended'
                AND (coalesce(json_extract(a.data,'$.youtubeReplayVerified'),0)=0 OR json_extract(a.data,'$.statusAt') IS NULL)
                AND coalesce(c.checked_at,0)<=?1-900)
         )
         ORDER BY coalesce(json_extract(a.data,'$.liveStatus') IN ('upcoming','live'),0) DESC,
                  coalesce(c.checked_at,0), a.published DESC LIMIT 8",
    ).map_err(error)?;
    let ids = statement.query_map([timestamp], |row| row.get(0)).map_err(error)?;
    ids.collect::<std::result::Result<_, _>>().map_err(error)
}

pub fn record_youtube_watch_checks(
    db: &mut Connection,
    results: &[(String, Option<YoutubeWatch>)],
    timestamp: i64,
) -> Result<bool> {
    let tx = db.transaction().map_err(error)?;
    let mut changed = false;
    for (id, result) in results {
        tx.execute(
            "INSERT INTO youtube_watch_checks VALUES(?1,?2)
             ON CONFLICT(activity_id) DO UPDATE SET checked_at=excluded.checked_at",
            params![id, timestamp],
        ).map_err(error)?;
        let Some(result) = result else { continue };
        let data: Option<String> = tx.query_row("SELECT data FROM activities WHERE id=?1", [id], |row| row.get(0))
            .optional().map_err(error)?;
        let Some(mut activity) = data.as_deref().map(decode::<Activity>).transpose()? else { continue };
        changed |= tx.execute("DELETE FROM media_availability WHERE id=?1 AND reason IS NOT NULL", [id]).map_err(error)? > 0;
        let (status, start) = match result {
            YoutubeWatch::Video => {
                if activity.kind != "short" && (activity.kind != "video" || !activity.youtube_video_verified) {
                    classify_youtube_upload(&tx, &activity, false, None)?;
                    changed = true;
                }
                continue;
            }
            YoutubeWatch::Short(published_at) => {
                if activity.kind != "short" {
                    classify_youtube_upload(&tx, &activity, true, *published_at)?;
                    changed = true;
                }
                continue;
            }
            YoutubeWatch::Upcoming(start) => ("upcoming", *start),
            YoutubeWatch::Live(start) => ("live", *start),
            YoutubeWatch::Ended(start) => ("ended", *start),
        };
        if (activity.live_status.as_deref() == Some("ended") && activity.youtube_replay_verified
                && (status != "ended" || activity.status_at.is_some()))
            || (activity.live_status.as_deref() == Some("live") && status == "upcoming")
        {
            continue;
        }
        activity.kind = "live".into();
        activity.live_status = Some(status.into());
        activity.status_at = Some(timestamp);
        activity.published_at = start;
        activity.date_unknown = false;
        activity.youtube_video_verified = false;
        activity.youtube_replay_verified = status == "ended";
        upsert_activity(&tx, &activity)?;
        changed = true;
    }
    tx.commit().map_err(error)?;
    Ok(changed)
}

pub fn all_members(db: &Connection, official: &[Member]) -> Result<Vec<Member>> {
    let mut members = official.to_vec();
    let custom: Vec<Member> = select_json(db, "SELECT data FROM custom_members ORDER BY id", [])?;
    members.extend(custom);
    Ok(members)
}

pub fn timeline(db: &Connection) -> Result<Vec<Activity>> {
    select_json(db,
        "WITH ranked AS (
            SELECT data, published, id,
                   json_extract(data, '$.liveStatus') IN ('upcoming', 'live') AS current_live,
                   ROW_NUMBER() OVER (
                       PARTITION BY json_extract(data, '$.platform'), json_extract(data, '$.kind'),
                         CASE WHEN json_extract(data, '$.role')='creator'
                              THEN json_extract(data, '$.memberIds[0]') END
                       ORDER BY (json_extract(data, '$.liveStatus') IN ('upcoming', 'live')) DESC, published DESC, id
                   ) AS rank
            FROM activities WHERE NOT EXISTS (SELECT 1 FROM media_availability m WHERE m.id=activities.id AND m.reason IS NOT NULL)
         )
         SELECT data FROM ranked WHERE rank <= 350 ORDER BY current_live DESC, published DESC, id",
        [])
}

pub fn bookmarks(db: &Connection) -> Result<Vec<Activity>> {
    select_json(db,
        "SELECT coalesce(a.data, b.data) FROM bookmarks b
         LEFT JOIN activities a ON a.id=b.activity_id ORDER BY b.rowid DESC",
        [],
    )
}

pub fn set_bookmark(db: &Connection, id: &str, saved: bool) -> Result<()> {
    let tx = db.unchecked_transaction().map_err(error)?;
    if !saved {
        tx.execute(
            "INSERT OR REPLACE INTO bookmark_restore(activity_id, data)
             SELECT activity_id, data FROM bookmarks WHERE activity_id=?1",
            [id],
        ).map_err(error)?;
        tx.execute("DELETE FROM bookmarks WHERE activity_id=?1", [id]).map_err(error)?;
        return tx.commit().map_err(error);
    }
    let data: Option<String> = tx.query_row(
        "SELECT coalesce(
           (SELECT data FROM activities WHERE id=?1),
           (SELECT data FROM short_catalog WHERE activity_id=?1 ORDER BY source_id LIMIT 1),
           (SELECT data FROM bookmarks WHERE activity_id=?1),
           (SELECT data FROM bookmark_restore WHERE activity_id=?1)
         )",
        [id], |row| row.get(0),
    ).map_err(error)?;
    let data = data.ok_or("找不到这条活动")?;
    let activity: Activity = decode(&data)?;
    if !matches!(activity.kind.as_str(), "post" | "dynamic" | "video" | "short") && !activity.is_replay()
    {
        return Err("此活动暂不支持收藏".into());
    }
    tx.execute("INSERT OR IGNORE INTO bookmarks VALUES (?1, ?2)", params![id, data]).map_err(error)?;
    tx.execute("DELETE FROM bookmark_restore WHERE activity_id=?1", [id]).map_err(error)?;
    tx.commit().map_err(error)
}

pub fn settings(db: &Connection) -> Result<Settings> {
    let value: String = db
        .query_row("SELECT data FROM config WHERE key='settings'", [], |row| {
            row.get(0)
        })
        .map_err(error)?;
    decode(&value)
}

pub fn settings_revision(db: &Connection) -> Result<u64> {
    db.query_row(
        "SELECT CAST(data AS INTEGER) FROM config WHERE key='settings_revision'",
        [],
        |row| row.get::<_,i64>(0),
    )
    .optional()
    .map_err(error)
    .and_then(|value| u64::try_from(value.unwrap_or(0)).map_err(error))
}

pub fn audit_started(db: &Connection) -> Result<i64> {
    db.query_row(
        "SELECT CAST(data AS INTEGER) FROM config WHERE key='started'",
        [],
        |row| row.get(0),
    )
    .map_err(error)
}

fn insert_source(db: &Connection, source: &Source) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO sources VALUES (?1, ?2)",
        params![source.id, encode(source)?],
    )
    .map_err(error)?;
    Ok(())
}

fn update_source(db: &Connection, source: &Source) -> Result<()> {
    db.execute(
        "UPDATE sources SET data=?2 WHERE id=?1",
        params![source.id, encode(source)?],
    )
    .map_err(error)?;
    Ok(())
}

pub fn subscribe_collection(db: &Connection, source: &Source) -> Result<()> {
    if source_by_id(db, &source.id)?.is_some() {
        return Err("此合集已订阅，可在订阅状态中查看".into());
    }
    insert_source(db, source)
}

fn add_member_sources(db: &Connection, member: &Member) -> Result<()> {
    for (kind, account) in [
        ("x", &member.x),
        ("youtube", &member.youtube),
        ("biliLive", &member.room),
    ] {
        if let Some(account) = account {
            insert_source(
                db,
                &Source::new(
                    kind,
                    Some(member.id.clone()),
                    &member.name,
                    account,
                    "official",
                ),
            )?;
        }
    }
    if let Some(uid) = &member.bilibili {
        add_bili_member_sources(db, member, uid)?;
    }
    Ok(())
}

fn add_bili_member_sources(db: &Connection, member: &Member, uid: &str) -> Result<()> {
    insert_source(
        db,
        &Source::new(
            "biliVideo",
            Some(member.id.clone()),
            &member.name,
            uid,
            "official",
        ),
    )?;
    let mut dynamic = Source::new(
        "biliDynamic",
        Some(member.id.clone()),
        &member.name,
        uid,
        "official",
    );
    dynamic.enabled = false;
    insert_source(db, &dynamic)
}

pub fn heartbeat(db: &Connection, timestamp: i64) -> Result<()> {
    let previous: Option<i64> = db
        .query_row(
            "SELECT CAST(data AS INTEGER) FROM config WHERE key='heartbeat'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(error)?;
    if previous.is_some_and(|previous| timestamp - previous > 180) {
        db.execute(
            "UPDATE config SET data=?1 WHERE key='started'",
            [timestamp.to_string()],
        )
        .map_err(error)?;
    }
    if previous.is_none_or(|previous| timestamp - previous >= 20) {
        db.execute(
            "INSERT OR REPLACE INTO config VALUES ('heartbeat', ?1)",
            [timestamp.to_string()],
        )
        .map_err(error)?;
    }
    Ok(())
}

fn advance_settings_revision(db: &Connection) -> Result<()> {
    db.execute(
        "INSERT INTO config VALUES('settings_revision', '1')
         ON CONFLICT(key) DO UPDATE SET data=CAST(data AS INTEGER)+1",
        [],
    )
    .map_err(error)?;
    Ok(())
}

pub fn save_settings(db: &mut Connection, new: &Settings, members: &[Member]) -> Result<()> {
    let tx = db.transaction().map_err(error)?;
    write_settings(&tx, new, members)?;
    tx.commit().map_err(error)
}

pub(crate) fn write_settings(tx: &Connection, new: &Settings, members: &[Member]) -> Result<()> {
    let old = settings(tx)?;
    tx.execute(
        "UPDATE config SET data=?1 WHERE key='settings'",
        [encode(new)?],
    )
    .map_err(error)?;
    advance_settings_revision(tx)?;
    let followed_at = now();
    for id in new.favorites.iter().filter(|id| !old.favorites.contains(id)) {
        tx.execute("INSERT OR REPLACE INTO inbox_follow_start VALUES (?1,?2)", params![id, followed_at]).map_err(error)?;
    }
    for member in members.iter().filter(|m| new.favorites.contains(&m.id)) {
        add_member_sources(tx, member)?;
    }
    for mut source in sources(tx)? {
        if crate::feed_routes::changed(&source, &old, new) {
            source.next_poll = 0;
            source.failures = 0;
            source.error = None;
            source.via = None;
            if feed_url(&source, &old) != feed_url(&source, new) { source.last_success = None; }
            update_source(tx, &source)?;
        }
    }
    Ok(())
}

pub fn add_sources(db: &mut Connection, list: impl Iterator<Item = Source>) -> Result<()> {
    let tx = db.transaction().map_err(error)?;
    let list: Vec<Source> = list.collect();
    let video = list.first().ok_or("缺少投稿订阅")?;
    let existing = source_by_id(&tx, &video.id)?;
    if existing.as_ref().is_some_and(|source| source.role != "fan") {
        return Err("此 UID 已作为主播来源订阅".into());
    }
    for source in list {
        let existing = source_by_id(&tx, &source.id)?;
        if existing
            .as_ref()
            .is_some_and(|current| current.role != "fan")
        {
            return Err("此直播间已作为主播来源订阅".into());
        }
        insert_source(&tx, &source)?;
        update_source(&tx, &source)?;
    }
    tx.commit().map_err(error)
}

pub fn subscribe_creator(
    db: &mut Connection,
    member: &Member,
    custom: bool,
    requested: impl IntoIterator<Item = Source>,
) -> Result<()> {
    let tx = db.transaction().map_err(error)?;
    if custom {
        tx.execute(
            "INSERT OR IGNORE INTO custom_members VALUES (?1, ?2)",
            params![member.id, encode(member)?],
        )
        .map_err(error)?;
    }
    for source in requested {
        match source_by_id(&tx, &source.id)? {
            Some(current)
                if current.role == source.role && current.member_id == source.member_id =>
            {
                set_source_enabled(&tx, &current.id, true)?;
            }
            Some(_) => return Err("该账号或直播间已通过其他来源订阅，请在订阅状态中查看".into()),
            None => insert_source(&tx, &source)?,
        }
    }
    tx.commit().map_err(error)
}

fn update_custom_bili_profile(
    db: &Connection,
    source: &Source,
    publisher: Option<&str>,
    avatar: Option<&str>,
) -> Result<()> {
    if source.role != "creator" || source.kind != "biliVideo" {
        return Ok(());
    }
    let Some(id) = &source.member_id else {
        return Ok(());
    };
    let value: Option<String> = db
        .query_row("SELECT data FROM custom_members WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(error)?;
    let Some(mut member) = value.as_deref().map(decode::<Member>).transpose()? else {
        return Ok(());
    };
    if member.name == format!("UP 主 {}", source.account) {
        if let Some(name) = publisher {
            member.name = name.to_owned();
        }
    }
    if let Some(avatar) = avatar {
        member.avatar = avatar.to_owned();
    }
    let next = encode(&member)?;
    if value.as_deref() != Some(&next) {
        db.execute(
            "UPDATE custom_members SET data=?2 WHERE id=?1",
            params![id, next],
        )
        .map_err(error)?;
    }
    Ok(())
}

pub fn confirmed_opus(db: &Connection) -> Result<std::collections::HashSet<String>> {
    let mut stmt = db
        .prepare(
            "SELECT id FROM activities WHERE id LIKE 'bilibili:dynamic:%'
        AND coalesce(json_extract(data,'$.dateUnknown'), 0)=0",
        )
        .map_err(error)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(error)?;
    rows.collect::<std::result::Result<_, _>>().map_err(error)
}

// Existing versions only stored Simplified Chinese. Keep that table readable
// on rollback and never treat a legacy translation as a different language.
pub fn translation(db: &Connection, id: &str, target: Language) -> Result<Option<Translation>> {
    let data: Option<String> = if target==Language::Simplified {
        db.query_row("SELECT data FROM translations WHERE activity_id=?1",[id],|r| r.get(0))
    } else {
        db.query_row("SELECT data FROM translation_variants WHERE activity_id=?1 AND target=?2",
            params![id,target.code()], |r| r.get(0))
    }.optional().map_err(error)?;
    let Some(raw)=data else {return Ok(None)};
    let mut t:Translation=decode(&raw)?;
    if t.target_lang.is_empty() && target==Language::Simplified {t.target_lang=target.code().into();}
    Ok((target.accepts(&t.target_lang) && !t.text.trim().is_empty()).then_some(t))
}
pub fn clear_translations(db:&Connection,id:&str)->Result<()> {
    db.execute("DELETE FROM translations WHERE activity_id=?1", [id]).map_err(error)?;
    db.execute("DELETE FROM translation_variants WHERE activity_id=?1", [id]).map_err(error)?;
    Ok(())
}

pub fn has_activity(db: &Connection, id: &str) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM activities WHERE id=?1)",
        [id],
        |row| row.get(0),
    )
    .map_err(error)
}

pub fn load_activity(db: &Connection, id: &str) -> Result<Option<Activity>> {
    let data: Option<String> = db.query_row("SELECT data FROM activities WHERE id=?1", [id], |row| row.get(0))
        .optional().map_err(error)?;
    data.as_deref().map(decode).transpose()
}

pub fn save_translation(db:&Connection,id:&str,target:Language,translation:&Translation)->Result<()> {
    if !target.accepts(&translation.target_lang) || translation.text.trim().is_empty(){
        return Err("翻译服务返回的语言与所选语言不符".into());
    }
    if target==Language::Simplified {
        db.execute("INSERT OR REPLACE INTO translations VALUES (?1,?2)",params![id, encode(translation)?])
    } else {
        db.execute("INSERT OR REPLACE INTO translation_variants VALUES (?1,?2,?3)",
            params![id,target.code(),encode(translation)?])
    }.map_err(error)?;
    Ok(())
}

pub fn set_source_enabled(db: &Connection, id: &str, enabled: bool) -> Result<()> {
    let mut source = source_by_id(db, id)?.ok_or("订阅不存在")?;
    if source.enabled != enabled {
        source.enabled = enabled;
        source.next_poll = 0;
        update_source(db, &source)?;
    }
    Ok(())
}

/// Merge portable subscription choices without importing another device's
/// poll schedule, refresh queue, publisher metadata or failure history.
pub(crate) fn sync_source(db: &Connection, incoming: Source, sync_bindings: bool) -> Result<()> {
    let Some(mut local) = source_by_id(db, &incoming.id)? else {
        return insert_source(db, &incoming);
    };
    if local.enabled != incoming.enabled {
        local.enabled = incoming.enabled;
        local.next_poll = 0;
    }
    if sync_bindings {
        local.member_id = incoming.member_id;
        local.role = incoming.role;
    }
    update_source(db, &local)
}

fn source_by_id(db: &Connection, id: &str) -> Result<Option<Source>> {
    let row: Option<String> = db
        .query_row("SELECT data FROM sources WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(error)?;
    row.as_deref().map(decode).transpose()
}

pub fn queue_refresh(db: &Connection, reconnect:bool) -> Result<()> {
    let timestamp = now();
    let tx=db.unchecked_transaction().map_err(error)?;
    if !reconnect {
        tx.execute("DELETE FROM youtube_watch_checks WHERE checked_at<=?1-20", [timestamp]).map_err(error)?;
    }
    for mut source in sources(&tx)?.into_iter().filter(|s| s.enabled) {
        if !crate::sync_policy::can_refresh(&source, timestamp) ||
            (reconnect && !crate::sync_policy::resume_early(&source,timestamp)) {
            continue;
        }
        source.next_poll = 0;
        source.manual = true;
        update_source(&tx, &source)?;
    }
    tx.commit().map_err(error)
}

pub fn next_source(db: &Connection) -> Result<Option<(Source, Settings)>> {
    let settings = settings(db)?;
    let next = sources(db)?
        .into_iter()
        .filter(|s| s.enabled && s.next_poll <= now())
        .min_by_key(|s| {
            // A large manual refresh should not starve short-cadence live feeds.
            let priority = if s.kind == "schedule" { 0 }
                else if s.kind == "biliLive" { 1 }
                else if s.member_id.as_ref().is_some_and(|id| settings.favorites.contains(id)) { 2 }
                else { 3 };
            (priority, s.next_poll, s.id.clone())
        });
    Ok(next.map(|source| (source, settings)))
}

pub fn record(
    db: &mut Connection,
    attempted: &Source,
    request_settings: &Settings,
    result: Result<FeedResult>,
) -> Result<()> {
    let tx = db.transaction().map_err(error)?;
    let mut source = source_by_id(&tx, &attempted.id)?.ok_or("订阅已移除")?;
    if !source.enabled
        || source.member_id != attempted.member_id
        || source.role != attempted.role
        || crate::feed_routes::changed(&source, &settings(&tx)?, request_settings)
        || feed_url(&source, request_settings) != feed_url(attempted, request_settings)
    {
        return Ok(());
    }
    let timestamp = now();
    source.last_attempt = Some(timestamp);
    source.manual = false;
    source.via = result.as_ref().ok().and_then(|feed| feed.via.clone());
    let (failure, items, added) = match result {
        Ok(feed) => {
            let mut added = 0;
            let ids: Vec<&str> = feed.activities.iter().map(|a| a.id.as_str()).collect();
            if source.kind == "biliLive" {
                finish_bili_streams(&tx, &source.account, &ids, timestamp)?;
            }
            for activity in &feed.activities {
                if upsert_activity(&tx, activity)? {
                    added += 1;
                }
            }
            update_custom_bili_profile(
                &tx,
                &source,
                feed.publisher.as_deref(),
                feed.avatar.as_deref(),
            )?;
            if let Some(name) = feed
                .publisher
                .filter(|_| source.platform() == "bilibili" && source.role != "official")
            {
                source.label = name;
            }
            if let Some(shorts) = feed.shorts {
                source.shorts_checked_at = Some(timestamp);
                source.latest_youtube_upload = feed
                    .activities
                    .iter()
                    .max_by_key(|a| a.published_at)
                    .map(|a| a.id.clone());
                tx.execute("DELETE FROM short_catalog WHERE source_id=?1", [&source.id])
                    .map_err(error)?;
                for short in shorts {
                    let id = format!("youtube:{}", short.id);
                    let url = format!("https://www.youtube.com/shorts/{}", short.id);
                    let existing: Option<String> = tx.query_row(
                        "SELECT data FROM activities WHERE id=?1 AND json_extract(data,'$.kind')!='short'",
                        [&id], |row| row.get(0),
                    ).optional().map_err(error)?;
                    if let Some(data) = existing {
                        classify_youtube_upload(&tx, &decode(&data)?, true, None)?;
                    }
                    if !short.title.trim().is_empty() {
                        let entry = Activity {
                            id,
                            url,
                            platform: "youtube".into(),
                            kind: "short".into(),
                            member_ids: source.member_id.iter().cloned().collect(),
                            title: short.title,
                            summary: String::new(),
                            linked_youtube_ids: Vec::new(),
                            thumbnail: short.thumbnail,
                            publisher: source.label.clone(),
                            role: source.role.clone(),
                            published_at: 0,
                            date_unknown: true,
                            youtube_video_verified: false,
                            youtube_replay_verified: false,
                            received_at: timestamp,
                            live_status: None,
                            status_at: None,
                            room: None,
                        };
                        tx.execute(
                            "INSERT OR REPLACE INTO short_catalog VALUES(?1,?2,?3)",
                            params![source.id, entry.id, encode(&entry)?],
                        )
                        .map_err(error)?;
                    }
                }
            }
            if let Some(replays) = feed.replays {
                source.replays_checked_at = Some(timestamp);
                for id in replays {
                    let data: Option<String> = tx
                        .query_row(
                            "SELECT data FROM activities WHERE id=?1
                         AND json_extract(data,'$.kind') IN ('video','live')
                         AND coalesce(json_extract(data,'$.youtubeReplayVerified'),0)=0",
                            [format!("youtube:{id}")],
                            |row| row.get(0),
                        )
                        .optional()
                        .map_err(error)?;
                    if let Some(data) = data {
                        let mut activity: Activity = decode(&data)?;
                        activity.kind = "live".into();
                        activity.youtube_video_verified = false;
                        activity.youtube_replay_verified = true;
                        activity.live_status = Some("ended".into());
                        // The channel grid confirms the replay. The watch page supplies its start time.
                        activity.status_at = None;
                        upsert_activity(&tx, &activity)?;
                    }
                }
            }
            (feed.incomplete, feed.activities.len(), added)
        }
        Err(reason) => (Some(reason), 0, 0)
    };
    let ok = failure.is_none();
    if let Some(reason) = failure {
        source.failures = source.failures.saturating_add(1);
        source.next_poll = timestamp + crate::sync_policy::retry_delay(&source, &reason);
        source.error = Some(reason);
    } else {
        source.last_success = Some(timestamp);
        source.error = None;
        source.failures = 0;
        source.next_poll = timestamp + source.interval;
    }
    update_source(&tx, &source)?;
    tx.execute(
        "INSERT INTO sync_runs VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            source.id,
            timestamp,
            ok,
            i64::try_from(items).map_err(error)?,
            added,
            source.error,
            !attempted.manual
        ],
    )
    .map_err(error)?;
    tx.commit().map_err(error)
}

fn finish_bili_streams(
    db: &Connection,
    room: &str,
    current: &[&str],
    timestamp: i64,
) -> Result<()> {
    let live: Vec<Activity> = select_json(db,
        "SELECT data FROM activities WHERE json_extract(data, '$.room')=?1 AND json_extract(data, '$.liveStatus')='live'",
        [room])?;
    for mut activity in live
        .into_iter()
        .filter(|a| !current.contains(&a.id.as_str()))
    {
        activity.live_status = Some("ended".into());
        activity.status_at = Some(timestamp);
        upsert_activity(db, &activity)?;
    }
    Ok(())
}

fn is_labeled_bili_replay(activity: &Activity) -> bool {
    if activity.platform != "bilibili" || activity.kind != "video" || activity.role == "fan" {
        return false;
    }
    let title = activity.title.trim_start();
    ["【直播回放】", "【直播回放补】", "[直播回放]", "[直播回放补]"].iter()
        .filter_map(|prefix| title.strip_prefix(prefix))
        .any(|rest| !["切片", "集锦", "节选", "精华", "【切片】", "【集锦】", "【节选】", "【精华】"]
            .iter().any(|clip| rest.trim_start().starts_with(clip)))
}

fn upsert_activity(db: &Connection, next: &Activity) -> Result<bool> {
    let previous: Option<String> = db
        .query_row(
            "SELECT data FROM activities WHERE id=?1",
            [&next.id],
            |row| row.get(0),
        )
        .optional()
        .map_err(error)?;
    let previous: Option<Activity> = previous.as_deref().map(decode).transpose()?;
    let mut merged = next.clone();
    if is_labeled_bili_replay(&merged) {
        merged.kind = "live".into();
        merged.live_status = Some("ended".into());
    }
    if let Some(old) = &previous {
        merged.received_at = old.received_at;
        if old.platform == "bilibili" && old.is_replay() && next.kind == "video" {
            merged.publisher.clone_from(&old.publisher);
            merged.role.clone_from(&old.role);
            merged.member_ids.clone_from(&old.member_ids);
            for member in &next.member_ids {
                if !merged.member_ids.contains(member) {
                    merged.member_ids.push(member.clone());
                }
            }
        }
        if merged.date_unknown {
            merged.published_at = old.published_at;
            merged.date_unknown = old.date_unknown;
        }
        let youtube_upload = old.platform == "youtube" && (old.kind == "short"
            || (old.kind == "video" && old.youtube_video_verified && merged.kind != "short"));
        if youtube_upload {
            merged.kind = old.kind.clone();
            merged.url = old.url.clone();
            if next.kind == "live" {
                merged.published_at = old.published_at;
            }
            merged.youtube_video_verified = old.youtube_video_verified;
        }
        if merged.platform == "youtube" && (merged.kind == "short" || youtube_upload) {
            merged.live_status = None;
            merged.status_at = None;
            merged.youtube_replay_verified = false;
        } else if (merged.live_status.is_none() && old.live_status.is_some())
            || (old.platform == "youtube"
                && ((old.youtube_replay_verified && !merged.youtube_replay_verified)
                    || (old.live_status.as_deref() == Some("live") && merged.live_status.as_deref() == Some("upcoming"))))
        {
            merged.kind = old.kind.clone();
            merged.live_status = old.live_status.clone();
            merged.status_at = old.status_at;
            merged.published_at = old.published_at;
            merged.youtube_replay_verified = old.youtube_replay_verified;
        }
        // A subtitle upload or text post has one account assignment. Re-reading
        // it after reassignment must not resurrect the former member. Keep
        // combining credits for schedules and multi-source replay collections.
        let subtitle_post = merged.platform == "bilibili"
            && matches!(merged.kind.as_str(), "video" | "dynamic")
            && (old.role == "fan" || merged.role == "fan");
        if !subtitle_post {
            for member in &old.member_ids {
                if !merged.member_ids.contains(member) {
                    merged.member_ids.push(member.clone());
                }
            }
        }
        if merged.summary.is_empty() {
            merged.summary = old.summary.clone();
        }
        if merged.linked_youtube_ids.is_empty() && (merged.platform!="x" || merged.summary==old.summary) {
            merged.linked_youtube_ids.clone_from(&old.linked_youtube_ids);
        }
        if merged.thumbnail.is_none() {
            merged.thumbnail = old.thumbnail.clone();
        }
    }
    write_activity(db, previous.as_ref(), &merged)?;
    Ok(previous.is_none())
}

fn classify_youtube_upload(db: &Connection, previous: &Activity, short: bool, published_at: Option<i64>) -> Result<()> {
    let mut activity = previous.clone();
    let id = activity.id.strip_prefix("youtube:").ok_or("YouTube 视频编号无效")?;
    activity.url = if short { format!("https://www.youtube.com/shorts/{id}") } else { format!("https://www.youtube.com/watch?v={id}") };
    activity.kind = if short { "short" } else { "video" }.into();
    activity.youtube_video_verified = !short;
    activity.youtube_replay_verified = false;
    activity.live_status = None;
    activity.status_at = None;
    if let Some(published_at) = published_at {
        activity.published_at = published_at;
        activity.date_unknown = false;
    }
    write_activity(db, Some(previous), &activity)
}

fn write_activity(db: &Connection, previous: Option<&Activity>, merged: &Activity) -> Result<()> {
    if merged.platform=="youtube" && (merged.youtube_replay_verified || merged.youtube_video_verified ||
        (merged.live_status.as_deref()==Some("live") && merged.status_at.unwrap_or(0)>now()-270)) {
        db.execute("DELETE FROM media_availability WHERE id=?1", [&merged.id]).map_err(error)?;
    }
    if merged.platform=="x" && previous.is_some_and(|p| p.summary!=merged.summary || p.title!=merged.title) {
        clear_translations(db,&merged.id)?;
    }
    let old_status = previous.and_then(|a| a.live_status.as_ref());
    if let Some(status) = merged
        .live_status
        .as_ref()
        .filter(|status| {
            if merged.platform == "youtube" && status.as_str() == "ended" {
                return merged.youtube_replay_verified && !previous.is_some_and(|item| item.youtube_replay_verified);
            }
            Some(*status) != old_status && (merged.platform == "youtube" || merged.room.is_some())
        })
    {
        db.execute(
            "INSERT INTO live_events SELECT ?1, ?2, ?3
             WHERE ?4=0 OR NOT EXISTS (SELECT 1 FROM live_events WHERE activity_id=?1 AND state=?3)",
            params![merged.id, merged.status_at.unwrap_or_else(now), status, merged.platform == "youtube" && status == "ended"],
        )
        .map_err(error)?;
    }
    db.execute(
        "INSERT INTO activities VALUES (?1, ?2, ?3, ?4)
        ON CONFLICT(id) DO UPDATE SET published=excluded.published,data=excluded.data",
        params![
            merged.id,
            merged.published_at,
            merged.received_at,
            encode(merged)?
        ],
    )
    .map_err(error)?;
    if merged.platform == "youtube" && old_status.is_some() && merged.live_status.is_none() {
        // Keep content IDs and bookmarks while discarding events derived from the wrong classification.
        db.execute("DELETE FROM live_events WHERE activity_id=?1", [&merged.id]).map_err(error)?;
        db.execute("DELETE FROM replay_checks WHERE id=?1", [&merged.id]).map_err(error)?;
        db.execute("DELETE FROM inbox_events WHERE id IN (?1,?2,?3) AND dismissed_at IS NULL",
            ["upcoming", "live", "replay"].map(|kind| format!("{kind}:{}", merged.id))).map_err(error)?;
        let data = encode(merged)?;
        db.execute("UPDATE bookmarks SET data=?1 WHERE activity_id=?2", params![data, merged.id]).map_err(error)?;
        db.execute("UPDATE bookmark_restore SET data=?1 WHERE activity_id=?2", params![data, merged.id]).map_err(error)?;
    }
    crate::workspace::observe_activity(db, previous, merged, now())
}

pub fn audit(db: &Connection, members: &[Member]) -> Result<Value> {
    let started = audit_started(db)?;
    let timestamp = now();
    let activities: Vec<Activity> =
        select_json(db, "SELECT data FROM activities ORDER BY received, id", [])?;
    let mut source_rows = Vec::new();
    for source in sources(db)? {
        let (attempts, successful, items, added): (i64, i64, i64, i64) = db.query_row(
            "SELECT count(*), coalesce(sum(ok),0), coalesce(sum(items),0), coalesce(sum(added),0)
             FROM sync_runs WHERE source_id=?1 AND ran_at>=?2 AND scheduled=1",
            params![source.id, started], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        ).map_err(error)?;
        source_rows.push(json!({
            "id": source.id, "platform": source.platform(), "label": source.label, "enabled": source.enabled,
            "attempts": attempts, "successful": successful,
            "successRate": (attempts > 0).then(|| successful as f64 / attempts as f64),
            "itemsSeen": items, "added": added, "lastError": source.error, "lastSuccess": source.last_success
        }));
    }
    let mut coverage = Vec::new();
    for platform in ["x", "youtube", "bilibili"] {
        for member in members {
            let items: Vec<&Activity> = activities
                .iter()
                .filter(|a| {
                    a.platform == platform
                        && a.role == "official"
                        && !a.is_youtube_video_pending()
                        && a.member_ids.first() == Some(&member.id)
                })
                .collect();
            if !items.is_empty() {
                let fresh = items
                    .iter()
                    .filter(|a| {
                        !a.date_unknown
                            && a.published_at >= started
                            && a.published_at <= timestamp
                            && a.received_at >= started
                            && a.live_status.as_deref() != Some("upcoming")
                    })
                    .count();
                coverage.push(
                    json!({"platform": platform, "member": member.name, "memberId": member.id,
                    "items": items.len(), "fresh": fresh}),
                );
            }
        }
    }
    let mut transitions = db
        .prepare("SELECT e.activity_id, e.seen_at, e.state FROM live_events e JOIN activities a ON a.id=e.activity_id
                  WHERE e.activity_id NOT LIKE 'youtube:%' OR e.state!='ended' OR json_extract(a.data,'$.youtubeReplayVerified')=1
                  ORDER BY e.seen_at, e.rowid")
        .map_err(error)?;
    let events = transitions.query_map([], |row| Ok(json!({
        "activityId": row.get::<_, String>(0)?, "seenAt": row.get::<_, i64>(1)?, "state": row.get::<_, String>(2)?
    }))).map_err(error)?.collect::<std::result::Result<Vec<_>, _>>().map_err(error)?;
    let mut polls = db.prepare("SELECT source_id, ran_at, ok, items, added, detail, scheduled FROM sync_runs ORDER BY ran_at, rowid").map_err(error)?;
    let runs = polls.query_map([], |row| Ok(json!({
        "sourceId": row.get::<_, String>(0)?, "at": row.get::<_, i64>(1)?,
        "ok": row.get::<_, bool>(2)?, "items": row.get::<_, i64>(3)?, "added": row.get::<_, i64>(4)?, "error": row.get::<_, Option<String>>(5)?, "scheduled": row.get::<_, bool>(6)?
    }))).map_err(error)?.collect::<std::result::Result<Vec<_>, _>>().map_err(error)?;
    Ok(
        json!({ "started": started, "generatedAt": timestamp, "requiredHours": 72,
        "sources": source_rows, "coverage": coverage, "liveEvents": events, "runs": runs, "activities": activities }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider;
    use serde_json::json;

    fn members() -> Vec<Member> {
        serde_json::from_str(include_str!("members.json")).unwrap()
    }

    #[test]
    fn translation_cache_is_language_scoped_and_tracks_the_post_revision() {
        let db=open(std::path::Path::new(":memory:"),&[]).unwrap();
        let mut post:Activity=serde_json::from_value(serde_json::json!({
            "id":"x:123","url":"https://x.com/author/status/123","platform":"x","kind":"post","memberIds":[],
            "publishedAt":5,"receivedAt":7,"title":"post","summary":"first","publisher":"author","role":"official"
        })).unwrap();
        upsert_activity(&db,&post).unwrap();
        db.execute("INSERT INTO translations VALUES(?1,?2)",params![post.id,r#"{"text":"旧译文","source_lang":"id"}"#]).unwrap();
        assert_eq!(translation(&db,&post.id,Language::Simplified).unwrap().unwrap().text,"旧译文");
        let locales = [Language::Simplified,Language::English,Language::Japanese,Language::Traditional];
        for lang in &locales[1..] {
            assert!(translation(&db,&post.id,*lang).unwrap().is_none());
            let new=Translation{text:lang.code().into(),source_lang:"id".into(),target_lang:lang.code().into()};
            assert!(save_translation(&db,&post.id,Language::Simplified,&new).is_err());
            save_translation(&db,&post.id,*lang,&new).unwrap();
        }
        upsert_activity(&db,&post).unwrap();
        for lang in locales {
            assert_eq!(translation(&db,&post.id,lang).unwrap().unwrap().target_lang,lang.code());
        }
        post.summary="second".into();
        upsert_activity(&db,&post).unwrap();
        for lang in locales {
            assert!(translation(&db,&post.id,lang).unwrap().is_none());
        }
    }

    #[test]
    fn official_channels_are_individually_subscribable() {
        let roster = members();
        let mut db = open(Path::new(":memory:"), &roster).unwrap();
        let mut prefs = settings(&db).unwrap();
        let official: Vec<_> = roster.iter().filter(|m| m.group == "官方").collect();
        assert!(official.iter().any(|m| m.x.as_deref() == Some("holodori_event") && m.youtube.is_none()));
        assert!(official.iter().any(|m| m.x.as_deref() == Some("hololive_OCG") && m.youtube.is_some()));
        let mut feed = source_by_id(&db, "biliVideo:286700005").unwrap().unwrap();
        assert_eq!(feed.member_id.as_deref(), Some("hololive-official"));
        feed.enabled = false;
        update_source(&db, &feed).unwrap();
        for m in &official {
            assert!(!prefs.favorites.contains(&m.id));
            prefs.favorites.push(m.id.clone());
        }
        save_settings(&mut db, &prefs, &roster).unwrap();
        let all = sources(&db).unwrap();
        assert!(!all.iter().find(|s| s.id == feed.id).unwrap().enabled);
        for m in official {
            assert!(m.x.is_some() || m.youtube.is_some());
            for (kind, account) in [("x", &m.x), ("youtube", &m.youtube)] {
                let Some(account) = account else { continue };
                let matches: Vec<_> = all.iter()
                    .filter(|s| s.kind == kind && s.account.eq_ignore_ascii_case(account))
                    .collect();
                assert_eq!(matches.len(), 1);
                assert_eq!(matches[0].member_id.as_ref(), Some(&m.id));
                assert!(matches[0].enabled);
            }
        }
        for (label, id) in [("ホロライブ", "hololive-official"), ("holoAN room", "holoan-room"),
                            ("ホロカ公式", "hololive-ocg"), ("ホロドリ", "hololive-dreams")] {
            let hosts: Vec<_> = roster.iter().filter(|m| m.matches_schedule_name(label)).collect();
            assert_eq!(hosts.len(), 1);
            assert_eq!(hosts[0].id, id);
        }
    }

    fn parse_schedule(status: u8, now: i64, members: &[Member]) -> FeedResult {
        let body = json!({ "dateGroupList": [{ "videoList": [{
            "datetime": "2026/12/05 20:00:00",
            "status": status,
            "isLive": status == 2,
            "url": "https://www.youtube.com/watch?v=123456789_A",
            "thumbnail": null,
            "title": "测试直播",
            "name": "白上フブキ"
        }] }] });
        let source = Source::new(
            "schedule",
            None,
            "Hololive 官方节目表",
            "holodule",
            "official",
        );
        provider::parse(&source, body.to_string().as_bytes(), members, now).unwrap()
    }

    #[test]
    fn youtube_lifecycle_keeps_one_row_across_rss_and_schedule() {
        let members = members();
        let mut db = open(Path::new(":memory:"), &members).unwrap();
        let settings = Settings::default();
        let schedule = source_by_id(&db, "schedule:holodule").unwrap().unwrap();
        let timestamp = now();
        for (offset, status) in [3, 2, 1].into_iter().enumerate() {
            let feed = parse_schedule(status, timestamp + offset as i64, &members);
            record(&mut db, &schedule, &settings, Ok(feed)).unwrap();
        }
        let scheduled = timeline(&db).unwrap().pop().unwrap();
        assert!(!scheduled.is_replay());
        record_youtube_watch_checks(&mut db, &[(scheduled.id, Some(YoutubeWatch::Ended(scheduled.published_at)))], timestamp + 3).unwrap();
        let Some(mut upload) = timeline(&db).unwrap().pop() else {
            panic!("missing stream")
        };
        upload.live_status = None;
        upload.status_at = None;
        upload.kind = "video".into();
        upload.received_at += 500;
        assert!(!upsert_activity(&db, &upload).unwrap());
        let timeline = timeline(&db).unwrap();
        assert_eq!(timeline.len(), 1);
        assert_eq!(timeline[0].received_at, timestamp);
        assert_eq!(timeline[0].live_status.as_deref(), Some("ended"));
        assert!(timeline[0].is_replay());
        let report = audit(&db, &members).unwrap();
        let states: Vec<&str> = report["liveEvents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["state"].as_str().unwrap())
            .collect();
        assert_eq!(states, ["upcoming", "live", "ended"]);
    }

    #[test]
    fn a_schedule_upload_is_reclassified_once_and_keeps_its_bookmark() {
        let members = members();
        let mut db = open(Path::new(":memory:"), &members).unwrap();
        let timestamp = now();
        let short = parse_schedule(1, timestamp, &members).activities.pop().unwrap();
        let mut video = short.clone();
        video.id = "youtube:LP7gCuEWqn4".into();
        for activity in [&short, &video] {
            upsert_activity(&db, activity).unwrap();
        }
        db.execute("INSERT INTO bookmarks VALUES(?1,?2)", params![short.id, encode(&short).unwrap()]).unwrap();
        assert!(timeline(&db).unwrap().iter().all(|item| !item.is_replay()));
        assert_eq!(youtube_watch_candidates(&db, timestamp).unwrap().len(), 2);

        record_youtube_watch_checks(&mut db, &[
            (short.id.clone(), Some(YoutubeWatch::Short(Some(timestamp - 10)))),
            (video.id.clone(), Some(YoutubeWatch::Video)),
        ], timestamp).unwrap();
        for activity in [&short, &video] {
            upsert_activity(&db, activity).unwrap();
        }
        let items = timeline(&db).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|item| item.live_status.is_none()));
        let saved = bookmarks(&db).unwrap();
        assert_eq!(saved[0].id, short.id);
        assert_eq!(saved[0].kind, "short");
        assert_eq!(saved[0].published_at, timestamp - 10);
        assert_eq!(saved[0].received_at, timestamp);
        assert!(saved[0].url.ends_with("/shorts/123456789_A"));
        assert!(items.iter().any(|item| item.id == video.id && item.kind == "video" && item.youtube_video_verified));
        assert!(youtube_watch_candidates(&db, timestamp + 900).unwrap().is_empty());
    }

    #[test]
    fn confirmed_archive_reclassifies_cached_upload_without_duplicating_it() {
        let members = members();
        let mut db = open(Path::new(":memory:"), &members).unwrap();
        let source = sources(&db)
            .unwrap()
            .into_iter()
            .find(|item| item.kind == "youtube")
            .unwrap();
        let timestamp = now();
        let mut upload = parse_schedule(1, timestamp, &members)
            .activities
            .pop()
            .unwrap();
        upload.live_status = None;
        upload.status_at = None;
        upload.kind = "video".into();
        upsert_activity(&db, &upload).unwrap();
        record(
            &mut db,
            &source,
            &Settings::default(),
            Ok(FeedResult {
                replays: Some(["123456789_A".into()].into_iter().collect()),
                ..Default::default()
            }),
        )
        .unwrap();
        upsert_activity(&db, &upload).unwrap();
        let timeline = timeline(&db).unwrap();
        assert_eq!(timeline.len(), 1);
        assert_eq!(timeline[0].kind, "live");
        assert_eq!(timeline[0].live_status.as_deref(), Some("ended"));
        assert_eq!(timeline[0].received_at, timestamp);
    }

    #[test]
    fn watch_verification_backfills_cached_uploads_and_preserves_classification_through_rss() {
        let members = members();
        let mut db = open(Path::new(":memory:"), &members).unwrap();
        let timestamp = now();
        let mut upload = parse_schedule(1, timestamp, &members).activities.pop().unwrap();
        upload.kind = "video".into();
        upload.live_status = None;
        upload.status_at = None;
        upload.published_at = timestamp - 86_400;
        let id = upload.id.clone();
        upsert_activity(&db, &upload).unwrap();
        assert!(timeline(&db).unwrap()[0].is_youtube_video_pending());
        assert_eq!(youtube_watch_candidates(&db, timestamp).unwrap(), std::slice::from_ref(&id));
        assert!(!record_youtube_watch_checks(&mut db, &[(id.clone(), None)], timestamp).unwrap());
        assert!(youtube_watch_candidates(&db, timestamp + 1).unwrap().is_empty());

        let start = timestamp + 300;
        for (observed, result, expected) in [
            (timestamp, YoutubeWatch::Upcoming(start), "upcoming"),
            (start, YoutubeWatch::Live(start), "live"),
            (start + 120, YoutubeWatch::Upcoming(start), "live"),
            (start + 600, YoutubeWatch::Ended(start), "ended"),
        ] {
            record_youtube_watch_checks(&mut db, &[(id.clone(), Some(result))], observed).unwrap();
            upsert_activity(&db, &upload).unwrap();
            let timeline = timeline(&db).unwrap();
            assert_eq!(timeline.len(), 1);
            assert_eq!(timeline[0].kind, "live");
            assert_eq!(timeline[0].live_status.as_deref(), Some(expected));
            assert_eq!(timeline[0].published_at, start);
            assert_eq!(timeline[0].received_at, timestamp);
        }

        let mut video = upload;
        video.id = "youtube:LP7gCuEWqn4".into();
        upsert_activity(&db, &video).unwrap();
        record_youtube_watch_checks(&mut db, &[(video.id.clone(), Some(YoutubeWatch::Video))], timestamp).unwrap();
        upsert_activity(&db, &video).unwrap();
        let current = timeline(&db).unwrap().into_iter().find(|item| item.id == video.id).unwrap();
        assert_eq!(current.kind, "video");
        assert!(current.youtube_video_verified);
        assert!(youtube_watch_candidates(&db, start + 900).unwrap().is_empty());
    }

    #[test]
    fn bilibili_collection_merges_an_existing_upload_and_keeps_its_bookmark() {
        let db = open(Path::new(":memory:"), &[]).unwrap();
        let mut upload = parse_schedule(1, now(), &members()).activities.pop().unwrap();
        upload.id = "bilibili:BV1test12345".into();
        upload.platform = "bilibili".into();
        upload.url = "https://www.bilibili.com/video/BV1test12345".into();
        upload.kind = "video".into();
        upload.live_status = None;
        upload.status_at = None;
        upsert_activity(&db, &upload).unwrap();
        set_bookmark(&db, &upload.id, true).unwrap();
        set_bookmark(&db, &upload.id, true).unwrap();

        let mut replay = upload.clone();
        replay.kind = "live".into();
        replay.live_status = Some("ended".into());
        replay.publisher = "录播上传者".into();
        replay.member_ids = vec!["linked-creator".into()];
        assert!(!upsert_activity(&db, &replay).unwrap());
        assert!(!upsert_activity(&db, &upload).unwrap());

        let timeline = timeline(&db).unwrap();
        assert_eq!(timeline.len(), 1);
        assert!(timeline[0].is_replay());
        assert_eq!(timeline[0].publisher, replay.publisher);
        assert_eq!(timeline[0].member_ids[0], "linked-creator");
        assert_eq!(timeline[0].received_at, upload.received_at);
        let saved = bookmarks(&db).unwrap();
        assert_eq!(saved.len(), 1);
        assert!(saved[0].is_replay());
        assert_eq!(audit(&db, &[]).unwrap()["liveEvents"], json!([]));
        set_bookmark(&db, &upload.id, false).unwrap();
        assert!(bookmarks(&db).unwrap().is_empty());
    }

    #[test]
    fn uploader_replay_labels_reclassify_full_recordings_without_matching_clips() {
        let db = open(Path::new(":memory:"), &[]).unwrap();
        let mut upload = parse_schedule(1, now(), &members()).activities.pop().unwrap();
        upload.id = "bilibili:BV1PGGU6kE7W".into();
        upload.platform = "bilibili".into();
        upload.url = "https://www.bilibili.com/video/BV1PGGU6kE7W".into();
        upload.kind = "video".into();
        upload.live_status = None;
        upload.status_at = None;
        for title in ["普通录像提到直播回放", "【直播回放切片】测试", "【直播回放】切片集锦"] {
            upload.title = title.into();
            assert!(!is_labeled_bili_replay(&upload));
        }
        upload.title = "【直播回放补】小僵尸的520中文情话回".into();
        assert!(is_labeled_bili_replay(&upload));
        upsert_activity(&db, &upload).unwrap();
        upsert_activity(&db, &upload).unwrap();
        let items = timeline(&db).unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].is_replay());
        assert_eq!(audit(&db, &[]).unwrap()["liveEvents"], json!([]));
    }

    #[test]
    fn a_bookmarked_short_can_be_restored_after_leaving_the_catalog() {
        let db = open(Path::new(":memory:"), &[]).unwrap();
        let mut short = parse_schedule(1, now(), &members()).activities.pop().unwrap();
        short.kind = "short".into();
        short.live_status = None;
        short.url = "https://www.youtube.com/shorts/123456789_A".into();
        db.execute("INSERT INTO short_catalog VALUES(?1,?2,?3)", params!["youtube:channel", short.id, encode(&short).unwrap()]).unwrap();
        set_bookmark(&db, &short.id, true).unwrap();
        db.execute("DELETE FROM short_catalog WHERE activity_id=?1", [&short.id]).unwrap();
        set_bookmark(&db, &short.id, false).unwrap();
        set_bookmark(&db, &short.id, false).unwrap();
        assert!(bookmarks(&db).unwrap().is_empty());
        set_bookmark(&db, &short.id, true).unwrap();
        let items = bookmarks(&db).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].url, short.url);
        assert_eq!(items[0].kind, "short");
    }

    #[test]
    fn offline_keeps_cache_and_recovers_without_duplicates() {
        let members = members();
        let mut db = open(Path::new(":memory:"), &members).unwrap();
        let settings = Settings::default();
        let schedule = source_by_id(&db, "schedule:holodule").unwrap().unwrap();
        let timestamp = now();
        record(
            &mut db,
            &schedule,
            &settings,
            Ok(parse_schedule(3, timestamp, &members)),
        )
        .unwrap();
        record(&mut db, &schedule, &settings, Err("网络连接失败".into())).unwrap();
        let cached = timeline(&db).unwrap();
        assert_eq!(cached.len(), 1);
        assert_eq!(cached[0].live_status.as_deref(), Some("upcoming"));
        let failed = source_by_id(&db, &schedule.id).unwrap().unwrap();
        assert!(failed.next_poll > failed.last_attempt.unwrap());
        assert_eq!(failed.last_success, Some(timestamp));
        record(
            &mut db,
            &schedule,
            &settings,
            Ok(parse_schedule(2, timestamp + 1, &members)),
        )
        .unwrap();
        let latest = timeline(&db).unwrap();
        assert_eq!(latest.len(), 1);
        assert_eq!(latest[0].live_status.as_deref(), Some("live"));
        assert_eq!(latest[0].received_at, timestamp);
        let recovered = source_by_id(&db, &schedule.id).unwrap().unwrap();
        assert!(recovered.error.is_none());
        assert_eq!(recovered.failures, 0);
    }

    #[test]
    fn migrates_only_the_retired_default_x_feed_and_requeues_enabled_x_sources() {
        let custom = "https://rss.example.org/{handle}.xml";
        for (old_template, expected_template) in [
            (FXTWITTER_FEED, DEFAULT_X_FEED),
            (custom, custom),
        ] {
            let mut db = open(Path::new(":memory:"), &members()).unwrap();
            db.execute("DELETE FROM config WHERE key='x_feed_rsshub_v1'", []).unwrap();
            let settings_before = Settings {
                x_feed: old_template.into(),
                rsshub: "https://rss.example.org".into(),
                ..Settings::default()
            };
            db.execute("UPDATE config SET data=?1 WHERE key='settings'",
                [encode(&settings_before).unwrap()]).unwrap();
            let mut original = sources(&db).unwrap();
            for source in &mut original {
                source.next_poll = 3000;
                source.last_success = Some(1000);
                source.failures = 4;
                if source.account == "sakuramiko35" {
                    source.enabled = false;
                }
                update_source(&db, source).unwrap();
            }

            let tx = db.transaction().unwrap();
            migrate_default_x_feed(&tx).unwrap();
            migrate_default_x_feed(&tx).unwrap();
            tx.commit().unwrap();

            let migrated = old_template != expected_template;
            let current = settings(&db).unwrap();
            assert_eq!(current.x_feed, expected_template);
            assert_eq!(current.rsshub, settings_before.rsshub);
            assert_eq!(settings_revision(&db).unwrap(), u64::from(migrated));
            for (source, before) in sources(&db).unwrap().iter().zip(original) {
                assert_eq!(source.id, before.id);
                assert_eq!(source.enabled, before.enabled);
                assert_eq!(source.last_success, before.last_success);
                let requeued = migrated && source.kind == "x" && source.enabled;
                assert_eq!(source.next_poll, if requeued { 0 } else { before.next_poll });
                assert_eq!(source.failures, if requeued { 0 } else { before.failures });
            }
        }
    }

    #[test]
    fn adding_a_creator_preserves_subscriptions_and_the_observation() {
        let official = members();
        let mut db = open(Path::new(":memory:"), &official).unwrap();
        let started = audit_started(&db).unwrap();
        let creator = Member::custom(
            "bilibili",
            "777",
            "UP 主 777".into(),
            "https://space.bilibili.com/777".into(),
            String::new(),
        );
        let source = Source::new(
            "biliVideo",
            Some(creator.id.clone()),
            &creator.name,
            "777",
            "creator",
        );
        subscribe_creator(&mut db, &creator, true, [source.clone()]).unwrap();
        subscribe_creator(&mut db, &creator, true, [source.clone()]).unwrap();
        let actual = source_by_id(&db, &source.id).unwrap().unwrap();
        let body = r#"<rss version="2.0"><channel><title>测试主播 的 bilibili 空间</title>
            <link>https://space.bilibili.com/777</link><description>投稿</description>
            <image><url>https://i1.hdslb.com/bfs/face/profile.jpg</url><title>头像</title><link>https://space.bilibili.com/777</link></image>
            <item><title>一条投稿</title><link>https://www.bilibili.com/video/BV1_test1234</link>
            <pubDate>Sat, 05 Dec 2026 01:00:00 +0800</pubDate></item></channel></rss>"#;
        let feed = provider::parse(&actual, body.as_bytes(), &official, now()).unwrap();
        record(&mut db, &actual, &Settings::default(), Ok(feed)).unwrap();
        let custom: Vec<Member> = all_members(&db, &official)
            .unwrap()
            .into_iter()
            .filter(|member| member.id == creator.id)
            .collect();
        assert_eq!(custom.len(), 1);
        assert_eq!(custom[0].name, "测试主播");
        assert_eq!(
            custom[0].avatar,
            "https://i1.hdslb.com/bfs/face/profile.jpg"
        );
        assert_eq!(timeline(&db).unwrap()[0].role, "creator");
        assert_eq!(timeline(&db).unwrap()[0].member_ids, std::slice::from_ref(&creator.id));
        assert!(add_sources(
            &mut db,
            [Source::new("biliVideo", None, "字幕组", "777", "fan")].into_iter()
        )
        .is_err());
        assert_eq!(audit_started(&db).unwrap(), started);
        let report = audit(&db, &official).unwrap();
        assert_eq!(report["coverage"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn idle_gap_restarts_the_observation_clock() {
        let mut db = open(Path::new(":memory:"), &members()).unwrap();
        let timestamp = audit_started(&db).unwrap();
        heartbeat(&db, timestamp).unwrap();
        heartbeat(&db, timestamp + 120).unwrap();
        assert_eq!(audit_started(&db).unwrap(), timestamp);
        heartbeat(&db, timestamp + 360).unwrap();
        assert_eq!(audit_started(&db).unwrap(), timestamp + 360);
        let snapshot_settings = settings(&db).unwrap();
        save_settings(&mut db, &snapshot_settings, &members()).unwrap();
        assert_eq!(audit_started(&db).unwrap(), timestamp + 360);
    }
}
