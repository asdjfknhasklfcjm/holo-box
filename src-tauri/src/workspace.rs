use crate::model::{now, Activity};
use crate::{store, App};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeMap;
use tauri::{Emitter, State};

type Result<T> = std::result::Result<T, String>;

pub(crate) fn error(err: impl std::fmt::Display) -> String { err.to_string() }
fn encode(value: &impl Serialize) -> Result<String> { serde_json::to_string(value).map_err(error) }
fn decode<T: DeserializeOwned>(value: &str) -> Result<T> { serde_json::from_str(value).map_err(error) }

pub fn schema(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS materials (id TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS markers (id TEXT PRIMARY KEY, material_id TEXT NOT NULL REFERENCES materials(id) ON DELETE CASCADE, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS material_operations (id TEXT PRIMARY KEY);
         CREATE TABLE IF NOT EXISTS material_outbox (id TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS inbox_events (id TEXT PRIMARY KEY, sequence INTEGER NOT NULL UNIQUE, data TEXT NOT NULL, read_at INTEGER, dismissed_at INTEGER);
         CREATE TABLE IF NOT EXISTS replay_checks (id TEXT PRIMARY KEY, checked INTEGER NOT NULL, available INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS desktop_delivery (id TEXT PRIMARY KEY);
         CREATE TABLE IF NOT EXISTS local_media (id TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS download_jobs (id TEXT PRIMARY KEY, data TEXT NOT NULL);"
    )?;
    let has_dismissed_at: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('inbox_events') WHERE name='dismissed_at')", [], |row| row.get(0),
    )?;
    if !has_dismissed_at {
        db.execute("ALTER TABLE inbox_events ADD COLUMN dismissed_at INTEGER", [])?;
    }
    // memberIds[0] is the publisher/host. Other ids are guests, for discovery only.
    // Filter before LIMIT so old guest matches cannot crowd out followed hosts.
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS inbox_follow_start (member_id TEXT PRIMARY KEY, since INTEGER NOT NULL);
         CREATE TEMP VIEW IF NOT EXISTS followed_inbox AS
         SELECT e.* FROM inbox_events e
         LEFT JOIN inbox_follow_start f ON f.member_id=json_extract(e.data,'$.activity.memberIds[0]')
         WHERE e.dismissed_at IS NULL
           AND json_extract(e.data,'$.activity.memberIds[0]') IN
               (SELECT j.value FROM config c, json_each(c.data,'$.favorites') j WHERE c.key='settings')
           AND (f.since IS NULL OR json_extract(e.data,'$.createdAt')>=f.since);"
    )
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Material {
    pub id: String,
    pub source: Activity,
    pub replay: Option<Activity>,
    pub stage: Stage,
    pub updated_at: i64,
    #[serde(default)]
    pub replay_ready: bool,
    #[serde(default)]
    pub markers: Vec<Marker>,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Stage { Waiting, Review, Editing, Done }

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    pub id: String,
    pub marked_at: i64,
    pub observed_ms: Option<i64>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub part: u32,
    pub note: String,
    pub selected: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialChange {
    pub operation_id: String,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    Add { source: Activity },
    Delete { ids: Vec<String> },
    Stage { id: String, stage: Stage },
    SaveMarker { id: String, marker: Marker },
    RecordMarker { source: Activity, material_id: Option<String>, marker: Marker },
    RemoveMarker { id: String, marker_id: String },
    LinkReplay { id: String, replay: Activity },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlertKind { Upcoming, Live, Replay, Post, Video, Dynamic }

impl AlertKind {
    pub fn key(self) -> &'static str {
        match self { Self::Upcoming => "upcoming", Self::Live => "live", Self::Replay => "replay", Self::Post => "post", Self::Video => "video", Self::Dynamic => "dynamic" }
    }

    pub fn label(self) -> &'static str {
        match self { Self::Upcoming => "开播待机", Self::Live => "正在开播", Self::Replay => "回放可用", Self::Post => "新推文", Self::Video => "新视频", Self::Dynamic => "B 站动态" }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AlertRules {
    pub enabled: Vec<AlertKind>,
    pub shorts: bool,
    pub dynamics: bool,
    pub hide_body: bool,
    pub quiet: Option<[u8;2]>,
    pub members: BTreeMap<String, MemberRule>,
}
impl Default for AlertRules {
    fn default() -> Self {
        Self { enabled: vec![AlertKind::Upcoming, AlertKind::Live, AlertKind::Replay], shorts: true, dynamics:false, hide_body:false, quiet:None, members: BTreeMap::new() }
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct MemberRule {
    pub enabled: Option<Vec<AlertKind>>,
    pub muted_until: Option<i64>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxEvent {
    pub id: String,
    pub sequence: i64,
    pub kind: AlertKind,
    pub activity: Activity,
    pub created_at: i64,
    pub read: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_youtube: Vec<Activity>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    materials: Vec<Material>,
    inbox: Vec<InboxEvent>,
    rules: AlertRules,
    pending: i64,
    connected: bool,
    sync_error: Option<String>,
}

fn values<T: DeserializeOwned>(db: &Connection, sql: &str, parameters: impl rusqlite::Params) -> Result<Vec<T>> {
    let mut query = db.prepare(sql).map_err(error)?;
    let rows = query.query_map(parameters, |row| row.get::<_, String>(0)).map_err(error)?;
    rows.map(|row| decode(&row.map_err(error)?)).collect()
}

fn entry<T: DeserializeOwned>(db: &Connection, sql: &str, id: &str) -> Result<Option<T>> {
    let raw: Option<String> = db.query_row(sql, [id], |row| row.get(0)).optional().map_err(error)?;
    raw.as_deref().map(decode).transpose()
}

pub fn config<T: DeserializeOwned + Default>(db: &Connection, key: &str) -> Result<T> {
    Ok(entry(db, "SELECT data FROM config WHERE key=?1", key)?.unwrap_or_default())
}
pub fn set_config(db: &Connection, key: &str, data: &impl Serialize) -> Result<()> {
    db.execute("INSERT INTO config VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET data=excluded.data WHERE data<>excluded.data", params![key, encode(data)?])
        .map_err(error)?;
    Ok(())
}

pub fn materials(db: &Connection) -> Result<Vec<Material>> {
    list_materials(db, true)
}

fn list_materials(db: &Connection, resolve_activities: bool) -> Result<Vec<Material>> {
    let mut items: Vec<Material> = values(db, "SELECT data FROM materials", [])?;
    for item in &mut items {
        if resolve_activities {
            if let Some(source) = entry(db, "SELECT data FROM activities WHERE id=?1", &item.source.id)? {
                item.source = source;
            }
        }
        let replay = item.replay.as_ref().unwrap_or(&item.source);
        item.replay_ready = replay.is_replay() && replay_available(db, &replay.id)?;
        if item.stage == Stage::Waiting && (item.replay_ready || item.source.kind != "live") {
            item.stage = Stage::Review;
        }
        item.markers = values(db, "SELECT data FROM markers WHERE material_id=?1 ORDER BY rowid", [&item.id])?;
    }
    items.sort_by(|left, right| right.updated_at.cmp(&left.updated_at).then(left.id.cmp(&right.id)));
    Ok(items)
}

fn material(db: &Connection, id: &str) -> Result<Material> {
    entry(db, "SELECT data FROM materials WHERE id=?1", id)?.ok_or("找不到这条素材".into())
}

fn save_material(db: &Connection, item: &Material) -> Result<()> {
    db.execute("INSERT INTO materials VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data WHERE data<>excluded.data",
        params![item.id, encode(item)?]).map_err(error)?;
    Ok(())
}

fn valid_identifier(id: &str) -> bool {
    !id.is_empty() && id.len() <= 140 && id.bytes().all(|c| c.is_ascii_alphanumeric() || b":_-".contains(&c))
}

fn ensure_material(db: &Connection, source: &Activity) -> Result<String> {
    super::media::MediaRef::from_activity(source)?;
    if entry::<Material>(db, "SELECT data FROM materials WHERE id=?1", &source.id)?.is_some() {
        return Ok(source.id.clone());
    }
    if let Some(item) = values::<Material>(db, "SELECT data FROM materials", [])?.into_iter()
        .find(|item| item.replay.as_ref().is_some_and(|replay| replay.id == source.id)) {
        return Ok(item.id);
    }
    let stage = if source.kind == "live" && !replay_available(db, &source.id)? { Stage::Waiting } else { Stage::Review };
    save_material(db, &Material { id: source.id.clone(), source: source.clone(), stage, replay: None, updated_at: now(), replay_ready: false, markers: vec![] })?;
    Ok(source.id.clone())
}

fn save_marker(db: &Connection, mut item: Material, marker: &Marker) -> Result<()> {
    if !valid_identifier(&marker.id) || marker.note.chars().count() > 4000 || !(1..=10000).contains(&marker.part)
        || [marker.observed_ms, marker.start_ms, marker.end_ms].into_iter().flatten().any(|ms| !(0..=7 * 86_400_000).contains(&ms))
        || marker.end_ms.is_some_and(|end| marker.start_ms.is_none_or(|start| end <= start))
        || (marker.selected && marker.start_ms.zip(marker.end_ms).is_none())
    { return Err("请检查时间范围、分 P 和备注。已选片段需要起止点。".into()); }
    db.execute(
        "INSERT INTO markers VALUES(?1,?2,?3)
         ON CONFLICT(id) DO UPDATE SET data=excluded.data WHERE markers.material_id=excluded.material_id",
        params![marker.id, item.id, encode(marker)?],
    ).map_err(error)?;
    item.updated_at = now();
    save_material(db, &item)
}

pub fn apply(db: &mut Connection, change: &MaterialChange, enqueue: bool) -> Result<()> {
    if !valid_identifier(&change.operation_id) { return Err("无效的操作编号".into()); }
    let tx = db.transaction().map_err(error)?;
    let added = tx.execute("INSERT OR IGNORE INTO material_operations VALUES(?1)", [&change.operation_id]).map_err(error)?;
    if added == 0 { return Ok(()); }
    match &change.action {
        Action::Add { source } => {
            ensure_material(&tx, source)?;
        }
        Action::Delete { ids } => {
            if ids.is_empty() || ids.iter().any(|id| !valid_identifier(id)) {
                return Err("请选择要删除的素材".into());
            }
            tx.execute("DELETE FROM materials WHERE id IN (SELECT value FROM json_each(?1))", [encode(ids)?]).map_err(error)?;
        }
        Action::Stage { id, stage } => {
            let mut item = material(&tx, id)?;
            item.stage = *stage;
            item.updated_at = now();
            save_material(&tx, &item)?;
        }
        Action::SaveMarker { id, marker } => {
            save_marker(&tx, material(&tx, id)?, marker)?;
        }
        Action::RecordMarker { source, material_id, marker } => {
            let id = if let Some(id) = material_id { id.clone() } else { ensure_material(&tx, source)? };
            save_marker(&tx, material(&tx, &id)?, marker)?;
        }
        Action::RemoveMarker { id, marker_id } => {
            material(&tx, id)?;
            tx.execute("DELETE FROM markers WHERE id=?1 AND material_id=?2", params![marker_id, id]).map_err(error)?;
        }
        Action::LinkReplay { id, replay } => {
            let mut item = material(&tx, id)?;
            if item.source.platform != "bilibili" || item.source.room.is_none()
                || replay.platform != "bilibili" || !replay.is_replay() || replay.id == *id
            { return Err("请选择对应场次的 B 站回放".into()); }
            super::media::MediaRef::from_activity(replay)?;
            if materials(&tx)?.iter().any(|other| other.id != *id && other.replay.as_ref().is_some_and(|a| a.id == replay.id)) {
                return Err("这条回放已关联到其他直播".into());
            }
            item.replay = Some(replay.clone());
            item.updated_at = now();
            save_material(&tx, &item)?;
            tx.execute("UPDATE markers SET material_id=?1 WHERE material_id=?2", params![id, replay.id]).map_err(error)?;
            tx.execute("DELETE FROM materials WHERE id=?1", [&replay.id]).map_err(error)?;
            observe_replay(&tx, replay, now())?;
        }
    }
    if enqueue {
        let data=encode(change)?;
        if data.len()>crate::collector::MAX_BATCH {
            return Err("素材操作过大，请缩小范围后分批提交".into());
        }
        tx.execute("INSERT INTO material_outbox VALUES(?1,?2)", params![change.operation_id, data]).map_err(error)?;
    }
    tx.commit().map_err(error)
}

pub fn rules(db: &Connection) -> Result<AlertRules> { config(db, "alert_rules_v1") }

pub fn inbox(db: &Connection, after: i64) -> Result<Vec<InboxEvent>> {
    let mut events: Vec<InboxEvent> = values(db, "SELECT json_set(data,'$.read',json(CASE WHEN read_at IS NULL THEN 'false' ELSE 'true' END))
                FROM followed_inbox WHERE sequence>?1 ORDER BY sequence DESC LIMIT 500", [after])?;
    for event in events.iter_mut().filter(|event| event.kind == AlertKind::Post && event.activity.platform == "x") {
        let ids = &mut event.activity.linked_youtube_ids;
        if ids.is_empty() {
            // Earlier notifications retain expanded links as text in their saved body.
            *ids = crate::provider::youtube_links(&event.activity.summary);
        }
        for id in ids.iter().filter(|id| crate::extras::valid_youtube_id(id)).take(12) {
            if let Some(related) = entry::<Activity>(db, "SELECT data FROM activities WHERE id=?1", &format!("youtube:{id}"))? {
                event.linked_youtube.push(related);
            }
        }
    }
    Ok(events)
}

pub fn read_ids(db: &Connection, ids: &[String]) -> Result<()> {
    if ids.len()>500 {return Err("请分批标记".into())}
    db.execute("UPDATE inbox_events SET read_at=?1 WHERE read_at IS NULL
        AND id IN (SELECT id FROM followed_inbox) AND id IN (SELECT value FROM json_each(?2))",
        params![now(), serde_json::to_string(ids).map_err(error)?]).map_err(error)?;
    Ok(())
}

#[tauri::command]
pub async fn read_displayed(app: State<'_, std::sync::Arc<App>>, ids: Vec<String>) -> Result<()> {
    let _guard = app.inbox_sync.lock().await;
    if let Some(service) = &app.collector {
        service.post::<()>("inbox/displayed", serde_json::json!(&ids)).await?;
        let db=app.db()?;
        let mut events:Vec<InboxEvent>=config(&db,"inbox_cache")?;
        for e in &mut events { if ids.contains(&e.id){ e.read=true; } }
        set_config(&db,"inbox_cache",&events)
    } else { read_ids(&*app.db()?,&ids) }
}

pub fn mark_read(db: &Connection, id: Option<&str>) -> Result<()> {
    db.execute("UPDATE inbox_events SET read_at=?1 WHERE id IN (SELECT id FROM followed_inbox) AND read_at IS NULL AND (?2 IS NULL OR id=?2)", params![now(), id]).map_err(error)?;
    Ok(())
}

#[cfg(test)]
pub fn has_inbox_post(db: &Connection, activity_id: &str) -> Result<bool> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM inbox_events WHERE id=?1 AND dismissed_at IS NULL)",
        [format!("post:{activity_id}")], |row| row.get(0)).map_err(error)
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum InboxDelete {
    Selected { ids: Vec<String> },
    Read { through: i64 },
    Kind { kind: AlertKind, through: i64 },
    All { through: i64 },
}

pub fn dismiss_inbox(db: &Connection, target: &InboxDelete) -> Result<Vec<String>> {
    let (ids, through, only_read, kind) = match target {
        InboxDelete::Selected { ids } => {
            if ids.is_empty() || ids.iter().any(|id| !valid_identifier(id)) {
                return Err("请选择要删除的通知".into());
            }
            (Some(encode(ids)?), None, false, None)
        }
        InboxDelete::Read { through } => (None, Some(*through), true, None),
        InboxDelete::Kind { kind, through } => (None, Some(*through), false, Some(kind.key())),
        InboxDelete::All { through } => (None, Some(*through), false, None),
    };
    let mut statement = db.prepare(
        "UPDATE inbox_events SET dismissed_at=?1, read_at=NULL, data='{}'
         WHERE id IN (SELECT id FROM followed_inbox)
           AND (id IN (SELECT value FROM json_each(?2)) OR sequence<=?3)
           AND (?4=0 OR read_at IS NOT NULL)
           AND (?5 IS NULL OR json_extract(data,'$.kind')=?5)
         RETURNING id",
    ).map_err(error)?;
    let rows = statement.query_map(params![now(), ids, through, only_read, kind], |row| row.get(0)).map_err(error)?;
    rows.collect::<rusqlite::Result<Vec<String>>>().map_err(error)
}

fn alert(db: &Connection, kind: AlertKind, activity: &Activity, stamp: i64) -> Result<()> {
    let favorites = store::settings(db)?.favorites;
    if activity.role=="fan" {return Ok(())}
    let Some(host) = activity.member_ids.first().filter(|id| favorites.contains(id)) else { return Ok(()) };
    if matches!(kind, AlertKind::Post | AlertKind::Video | AlertKind::Dynamic) {
        let since: Option<i64> = db.query_row("SELECT since FROM inbox_follow_start WHERE member_id=?1",
            [host], |row| row.get(0)).optional().map_err(error)?;
        if since.is_some_and(|t| activity.published_at < t) { return Ok(()); }
    }
    let id = format!("{}:{}", kind.key(), activity.id);
    let event_query = "SELECT data FROM inbox_events WHERE id=?1 AND dismissed_at IS NULL";
    if let Some(mut existing) = entry::<InboxEvent>(db, event_query, &id)? {
        existing.activity = activity.clone();
        db.execute("UPDATE inbox_events SET data=?1 WHERE id=?2", params![encode(&existing)?, id]).map_err(error)?;
        return Ok(());
    }
    let sequence = db.query_row("SELECT COALESCE(max(sequence),0)+1 FROM inbox_events", [], |row| row.get(0)).map_err(error)?;
    let event = InboxEvent { id, sequence, kind, activity: activity.clone(), created_at: stamp, read: false, linked_youtube: vec![] };
    db.execute("INSERT OR IGNORE INTO inbox_events (id,sequence,data) VALUES(?1,?2,?3)", params![event.id, sequence, encode(&event)?]).map_err(error)?;
    Ok(())
}

pub fn observe_activity(db: &Connection, previous: Option<&Activity>, activity: &Activity, stamp: i64) -> Result<()> {
    let since: i64 = config(db, "inbox_since")?;
    if since == 0 { return Ok(()); }
    let old = previous.and_then(|a| a.live_status.as_deref());
    if old != activity.live_status.as_deref() && matches!(activity.live_status.as_deref(), Some("live" | "ended")) {
        db.execute("UPDATE inbox_events SET data=json_set(data,'$.activity.liveStatus',?1) WHERE id IN (?2,?3) AND dismissed_at IS NULL",
            params![activity.live_status, format!("upcoming:{}", activity.id), format!("live:{}", activity.id)]).map_err(error)?;
    }
    match activity.live_status.as_deref() {
        Some("upcoming") if (old != Some("upcoming") && activity.published_at >= stamp) => {
            alert(db, AlertKind::Upcoming, activity, stamp)?;
        }
        Some("upcoming") => {
            let id = format!("upcoming:{}", activity.id);
            if let Some(mut event) = entry::<InboxEvent>(db, "SELECT data FROM inbox_events WHERE id=?1 AND dismissed_at IS NULL", &id)? {
                event.activity = activity.clone();
                db.execute("UPDATE inbox_events SET data=?1 WHERE id=?2", params![encode(&event)?,id]).map_err(error)?;
            }
        }
        Some("live") if old != Some("live") && activity.published_at >= stamp - 4 * 3600 =>
            alert(db, AlertKind::Live, activity, stamp)?,
        None if !activity.date_unknown && activity.published_at >= since && activity.received_at >= since => {
            match activity.kind.as_str() {
                "dynamic" if rules(db)?.dynamics => alert(db,AlertKind::Dynamic,activity,stamp)?,
                "post" => alert(db, AlertKind::Post, activity, stamp)?,
                "short" | "video" if !activity.is_youtube_video_pending() => alert(db, AlertKind::Video, activity, stamp)?,
                _ => (),
            }
        }
        _ => (),
    }
    Ok(())
}

pub fn replay_available(db: &Connection, id: &str) -> Result<bool> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM replay_checks WHERE id=?1 AND available=1)", [id], |row| row.get(0)).map_err(error)
}

fn observe_replay(db: &Connection, replay: &Activity, stamp: i64) -> Result<()> {
    if replay_available(db, &replay.id)? {
        alert(db, AlertKind::Replay, replay, stamp)?;
    }
    Ok(())
}

pub fn replay_candidates(db: &Connection) -> Result<Vec<Activity>> {
    let since: i64 = config(db, "inbox_since")?;
    values(db,
        "SELECT a.data FROM activities a LEFT JOIN replay_checks c ON a.id=c.id
         WHERE json_extract(a.data,'$.liveStatus')='ended'
         AND ((a.id LIKE 'youtube:%' AND json_extract(a.data,'$.youtubeReplayVerified')=1)
              OR json_extract(a.data,'$.url') LIKE 'https://www.bilibili.com/video/%')
         AND COALESCE(c.available,0)=0 AND COALESCE(c.checked,0)<?1-300
         AND ((a.id LIKE 'youtube:%' AND EXISTS(SELECT 1 FROM live_events e WHERE e.activity_id=a.id AND e.state='ended' AND e.seen_at>=?2) AND a.published>=?1-86400*2)
              OR (a.id LIKE 'bilibili:%' AND a.published>=?2)
              OR EXISTS(SELECT 1 FROM materials m WHERE m.id=a.id OR json_extract(m.data,'$.replay.id')=a.id))
         ORDER BY COALESCE(c.checked,0), a.published DESC LIMIT 8",
        params![now(), since])
}

pub fn record_replay_check(db: &mut Connection, activity: &Activity, available: bool) -> Result<()> {
    let tx = db.transaction().map_err(error)?;
    tx.execute("INSERT OR REPLACE INTO replay_checks VALUES(?1,?2,?3)", params![activity.id, now(), available]).map_err(error)?;
    let since: i64 = config(&tx, "inbox_since")?;
    let linked: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM materials WHERE json_extract(data,'$.replay.id')=?1)",
        [&activity.id], |row| row.get(0)).map_err(error)?;
    if available && (linked || activity.published_at >= since || (activity.platform == "youtube"
        && tx.query_row("SELECT EXISTS(SELECT 1 FROM live_events WHERE activity_id=?1 AND state='ended' AND seen_at>=?2)",
            params![activity.id, since], |row| row.get::<_, bool>(0)).map_err(error)?))
    {
        observe_replay(&tx, activity, now())?;
    }
    tx.commit().map_err(error)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialList {
    pub materials: Vec<Material>,
    pub available_replays: Vec<String>,
}

#[cfg(desktop)]
pub fn material_list(db: &Connection) -> Result<MaterialList> {
    let mut statement = db.prepare("SELECT id FROM replay_checks WHERE available=1").map_err(error)?;
    let ids = statement.query_map([], |row| row.get(0)).map_err(error)?;
    Ok(MaterialList { materials: materials(db)?, available_replays: ids.collect::<rusqlite::Result<_>>().map_err(error)? })
}

#[cfg(desktop)]
#[derive(Serialize, Deserialize)]
pub struct ReadInbox { pub id: Option<String> }

async fn sync_materials(app: &App) -> Result<()> {
    let Some(client) = &app.collector else { return Ok(()) };
    let _guard = app.workspace_sync.lock().await;
    let pending: Vec<MaterialChange> = {
        let db = app.db()?;
        values(&db, "SELECT data FROM material_outbox ORDER BY rowid", [])?
    };
    for change in pending {
        client.post::<()>("materials/changes", serde_json::to_value(&change).map_err(error)?).await?;
        app.db()?.execute("DELETE FROM material_outbox WHERE id=?1", [&change.operation_id]).map_err(error)?;
    }
    let remote: MaterialList = client.get("materials").await?;
    replace_material_cache(&mut *app.db()?,remote)
}
fn replace_material_cache(db:&mut Connection, remote:MaterialList) -> Result<()> {
    let tx=db.transaction().map_err(error)?;
    if tx.query_row("SELECT EXISTS(SELECT 1 FROM material_outbox)",[],|r|r.get::<_,bool>(0)).map_err(error)? {
        return Err("还有待同步的素材操作".into());
    }
    let ids=remote.materials.iter().map(|m| &m.id).collect::<Vec<_>>();
    let marker_ids=remote.materials.iter().flat_map(|m| m.markers.iter().map(|v| &v.id)).collect::<Vec<_>>();
    tx.execute("DELETE FROM markers WHERE id NOT IN (SELECT value FROM json_each(?1))",[encode(&marker_ids)?]).map_err(error)?;
    tx.execute("DELETE FROM materials WHERE id NOT IN (SELECT value FROM json_each(?1))",[encode(&ids)?]).map_err(error)?;
    for mut item in remote.materials {
        let markers = std::mem::take(&mut item.markers);
        save_material(&tx, &item)?;
        for marker in markers {
            tx.execute("INSERT INTO markers VALUES(?1,?2,?3)
                ON CONFLICT(id) DO UPDATE SET material_id=excluded.material_id,data=excluded.data
                WHERE material_id<>excluded.material_id OR data<>excluded.data", params![marker.id, item.id, encode(&marker)?]).map_err(error)?;
        }
    }
    tx.execute("DELETE FROM replay_checks WHERE available=1 AND id NOT IN (SELECT value FROM json_each(?1))",
        [encode(&remote.available_replays)?]).map_err(error)?;
    tx.execute("INSERT INTO replay_checks SELECT value,?1,1 FROM json_each(?2) WHERE true
        ON CONFLICT(id) DO UPDATE SET checked=excluded.checked,available=1 WHERE available<>1",
        params![now(),encode(&remote.available_replays)?]).map_err(error)?;
    tx.commit().map_err(error)
}

#[tauri::command]
pub async fn workbench(app: State<'_, std::sync::Arc<App>>) -> Result<Workspace> {
    workspace(&app).await
}

async fn workspace(app: &App) -> Result<Workspace> {
    let sync_error = sync_materials(app).await.err();
    let mut available = sync_error.is_none();
    if let Some(service) = &app.collector {
        {
            let _guard = app.inbox_sync.lock().await;
            if let Ok(events) = service.get::<Vec<InboxEvent>>("inbox").await {
                let db = app.db()?;
                set_config(&db, "inbox_cache", &events)?;
            } else {available=false;}
            if let Ok(rules) = service.get::<AlertRules>("notification-rules").await {
                let db = app.db()?;
                set_config(&db, "alert_rules_v1", &rules)?;
            } else {available=false;}
        }
    }
    let db = app.db()?;
    let inbox = if app.collector.is_some() { config(&db, "inbox_cache")? } else { inbox(&db, 0)? };
    let pending = db.query_row("SELECT count(*) FROM material_outbox", [], |row| row.get(0)).map_err(error)?;
    Ok(Workspace { materials: list_materials(&db, app.collector.is_none())?, inbox, rules: rules(&db)?, pending, connected: available, sync_error })
}

pub async fn submit(app: &App, change: MaterialChange) -> Result<bool> {
    {
        let _guard = app.workspace_sync.lock().await;
        apply(&mut *app.db()?, &change, app.collector.is_some())?;
    }
    Ok(sync_materials(app).await.is_ok())
}

#[tauri::command]
pub async fn change_material(app: State<'_, std::sync::Arc<App>>, change: MaterialChange) -> Result<bool> {
    submit(&app, change).await
}

#[tauri::command]
pub async fn mark_inbox_read(app: State<'_, std::sync::Arc<App>>, id: Option<String>) -> Result<()> {
    let _guard = app.inbox_sync.lock().await;
    if let Some(service) = &app.collector {
        service.post::<()>("inbox/read", serde_json::json!({"id":id})).await?;
        let db=app.db()?;
        let mut events:Vec<InboxEvent>=config(&db,"inbox_cache")?;
        for e in &mut events { if id.as_ref().is_none_or(|key| key == &e.id){ e.read=true; } }
        set_config(&db,"inbox_cache",&events)
    } else {
        mark_read(&*app.db()?, id.as_deref())
    }
}

#[tauri::command]
pub async fn delete_inbox(app: State<'_, std::sync::Arc<App>>, target: InboxDelete) -> Result<usize> {
    let _guard = app.inbox_sync.lock().await;
    if let Some(service) = &app.collector {
        let removed: std::collections::HashSet<String> = service.post("inbox/delete", serde_json::to_value(&target).map_err(error)?).await?;
        let db = app.db()?;
        let mut events: Vec<InboxEvent> = config(&db, "inbox_cache")?;
        events.retain(|event| !removed.contains(&event.id));
        set_config(&db, "inbox_cache", &events)?;
        Ok(removed.len())
    } else {
        Ok(dismiss_inbox(&*app.db()?, &target)?.len())
    }
}

#[tauri::command]
pub async fn save_alert_rules(app: State<'_, std::sync::Arc<App>>, rules: AlertRules) -> Result<()> {
    let _guard=app.inbox_sync.lock().await;
    if let Some(service) = &app.collector {
        service.post::<()>("notification-rules", serde_json::to_value(&rules).map_err(error)?).await?;
    }
    set_config(&*app.db()?, "alert_rules_v1", &rules)?;
    #[cfg(mobile)]
    crate::notification_plan::changed();
    Ok(())
}

#[tauri::command]
pub fn export_materials(
    app: State<'_, std::sync::Arc<App>>,
    path: std::path::PathBuf,
    points: Vec<(String, String)>,
    include_pending: bool,
) -> Result<()> {
    use std::io::Write;
    #[cfg(mobile)]
    if path.parent()!=Some(crate::platform::handoff(crate::native::handle()?)?.as_path()) || path.extension().is_none_or(|ext|ext!="csv"){
        return Err("无效的文件名".into());
    }
    let db = app.db()?;
    let items = list_materials(&db, app.collector.is_none())?;
    let roster = store::all_members(&db, &app.members)?;
    drop(db);
    let csv = export_text(&items, &roster, points, include_pending)?;
    // The save dialog confirms replacement. Until the export is ready, keep the prior file readable.
    let temporary = path.with_file_name(format!(".holobox-export-{}-{}.csv", std::process::id(), chrono::Utc::now().timestamp_micros()));
    let mut file = std::fs::OpenOptions::new().create_new(true).write(true).open(&temporary).map_err(error)?;
    let result = file.write_all(csv.as_bytes()).and_then(|_|file.sync_all()).and_then(|_|std::fs::rename(&temporary,path));
    if result.is_err() { let _=std::fs::remove_file(temporary); }
    result.map_err(error)
}

fn export_text(items:&[Material], roster:&[crate::model::Member], points:Vec<(String,String)>, include_pending:bool)->Result<String>{
    export_in(items,roster,points,include_pending,crate::locale::current())
}
fn export_in(items:&[Material], roster:&[crate::model::Member], points:Vec<(String,String)>, include_pending:bool,language:crate::locale::Language)->Result<String>{
    let mut selected: std::collections::HashSet<_> = points.into_iter().collect();
    if selected.is_empty() { return Err("没有符合导出条件的时间点".into()); }
    let header=language.pick([
        "主播,发布者,标题,平台,原片链接,分P,起点,终点,备注,记录时间,观察位置,状态",
        "實況主,發布者,標題,平台,原片連結,分段,起點,終點,備註,記錄時間,觀察位置,狀態",
        "Streamer,Publisher,Title,Platform,Source URL,Part,Start,End,Notes,Recorded at,Observed at,Status",
        "配信者,投稿者,タイトル,プラットフォーム,元動画URL,パート,開始,終了,メモ,記録日時,記録位置,状態",
    ]);
    let mut csv = format!("\u{feff}{header}\r\n");
    for item in items {
        let mut markers: Vec<_> = item.markers.iter().filter(|m| {
            let ready = m.start_ms.is_some() && m.end_ms.is_some();
            (if ready { m.selected } else { include_pending }) && selected.remove(&(item.id.clone(),m.id.clone()))
        }).collect();
        markers.sort_by_key(|m| (m.part, m.start_ms.unwrap_or(i64::MAX), m.marked_at));
        let media = item.replay.as_ref().unwrap_or(&item.source);
        let host = item.source.member_ids.first().and_then(|id| roster.iter().find(|member| &member.id == id))
            .map(|m| language.member(m)).unwrap_or(&item.source.publisher);
        for marker in markers {
            let link = crate::media::MediaRef::from_activity(media)?.link(marker.part, marker.start_ms);
            let completed = marker.start_ms.is_some() && marker.end_ms.is_some();
            let part = marker.part.to_string();
            let start = marker.start_ms.map(format_time).unwrap_or_default();
            let end = marker.end_ms.map(format_time).unwrap_or_default();
            let stamped = chrono::DateTime::from_timestamp(marker.marked_at,0).map(|value| value.to_rfc3339()).unwrap_or_default();
            let observed = marker.observed_ms.map(format_time).unwrap_or_default();
            let fields = [host, &media.publisher, &media.title, &media.platform, &link, &part, &start, &end, &marker.note, &stamped, &observed];
            csv.push_str(&fields.into_iter().map(csv_field).collect::<Vec<_>>().join(","));
            csv.push_str(if completed {language.pick([",已选\r\n",",已選\r\n",",Selected\r\n",",選択済み\r\n"])}
                else {language.pick([",待核对\r\n",",待確認\r\n",",Needs review\r\n",",要確認\r\n"])});
        }
    }
    if !selected.is_empty() { return Err("时间点已变更，请重新预览再导出".into()); }
    Ok(csv)
}

fn csv_field(value: &str) -> String {
    let literal = if value.trim_start().starts_with(['=', '+', '-', '@']) { "'" } else { "" };
    format!("\"{literal}{}\"", value.replace('"', "\"\""))
}
pub fn format_time(ms: i64) -> String {
    let seconds = ms / 1000;
    format!("{:02}:{:02}:{:02}.{:03}", seconds / 3600, seconds / 60 % 60, seconds % 60, ms % 1000)
}

pub async fn verify_replays(app: &App, client: &reqwest::Client, on_change: impl Fn()) {
    use futures_util::{stream, StreamExt};
    loop {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Core).await;
        let candidates = app.db().and_then(|db| replay_candidates(&db)).unwrap_or_default();
        let mut results = stream::iter(candidates).map(|activity| async move {
            let available = crate::media::verify_replay(client, &activity).await;
            (activity, available)
        }).buffer_unordered(4);
        while let Some((activity, available)) = results.next().await {
            if let Err(err) = app.db().and_then(|mut db| record_replay_check(&mut db, &activity, available)) {
                eprintln!("核对回放失败: {err}");
            } else if available {
                on_change();
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(15)).await;
    }
}

// The menu bar process needs only unread banner candidates. Do not fetch
// the complete inbox, linked videos, all subscriptions and their errors on
// every tick. Read rules and follows with the same connection lock.
#[derive(Serialize,Deserialize)]
pub(crate) struct BannerBatch {
    rules: AlertRules,
    favorites: Vec<String>,
    events: Vec<InboxEvent>,
}
pub(crate) fn banner_batch(db:&Connection,stamp:i64) -> Result<BannerBatch> {
    let events = values(db, "SELECT data FROM followed_inbox
        WHERE read_at IS NULL AND json_extract(data,'$.createdAt') BETWEEN ?1 AND ?2
        ORDER BY sequence DESC LIMIT 500",params![stamp-6*3600,stamp])?;
    Ok(BannerBatch{rules:rules(db)?,favorites:store::settings(db)?.favorites,events})
}

async fn get_batch(app:&App) -> Result<BannerBatch>{
    let Some(service)=&app.collector else {return banner_batch(&*app.db()?,now())};
    match service.get("banners").await {
        // A desktop may be upgraded a few minutes before its paired collector.
        Err(e) if e=="采集服务返回 HTTP 404" => {
            let (events,settings,rules)=tokio::try_join!(
                service.get("inbox"),service.get::<serde_json::Value>("subscriptions"),service.get("notification-rules")
            )?;
            Ok(BannerBatch{events,favorites:serde_json::from_value(settings["favorites"].clone()).map_err(error)?,rules})
        }
        result=>result,
    }
}

pub(crate) fn already_sent(db:&Connection,id:&str) -> Result<bool>{
    db.query_row("SELECT EXISTS(SELECT 1 FROM desktop_delivery WHERE id=?1)",[id],|r|r.get(0)).map_err(error)
}

// One sender task owns delivery. A failed native send is never marked as
// successful. Retry on the next tick only while the corresponding alert is due.
pub(crate) async fn deliver_once(app:&App,id:&str,title:&str,body:&str)->bool {
    if app.db().and_then(|db|already_sent(&db,id)).unwrap_or(true) {return false;}
    if crate::native::deliver(id,title,body).await {
        return app.db().is_ok_and(|db|db.execute("INSERT OR IGNORE INTO desktop_delivery VALUES(?1)",[id]).is_ok())
    }
    false
}

pub async fn send_alerts(app: std::sync::Arc<App>) {
    loop {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Core).await;
        let batch=get_batch(&app).await;
        if let Ok(batch)=&batch {
            let BannerBatch{rules,events,favorites}=batch;
            let mut pending=Vec::new();
            if let Ok(db)=app.db() {
                for event in events.iter().rev().filter(|event|!event.read && popup_allowed(event,favorites,rules,now())) {
                    if already_sent(&db,&event.id)==Ok(false) {pending.push(event);}
                }
            }
            if !pending.is_empty() && crate::native::notification_permission(false).await.unwrap_or(0)==2 {
                for e in pending {
                    if !popup_allowed(e,favorites,rules,now()) {continue;}
                    let lang=crate::locale::current();
                    let a=&e.activity;
                    let publisher=if a.role != "official" { a.publisher.as_str() } else {
                        app.members.iter().find(|m|m.name==a.publisher && a.member_ids.contains(&m.id))
                            .map(|m|lang.member(m))
                            .unwrap_or_else(||if a.publisher=="hololive 官方"{lang.label(&a.publisher)}else{&a.publisher})
                    };
                    let title=format!("{} · {}",lang.label(e.kind.label()),publisher);
                    let body=if rules.hide_body{lang.message()}else{&e.activity.title};
                    if deliver_once(&app,&e.id,&title,body).await {
                        let _=app.db().and_then(|db|set_config(&db,"last_alert_sent",&now()));
                    }
                }
            }
            crate::projects::deliver_desktop(&app,rules).await;
        }
        // Still create in-app reminders offline. If privacy settings cannot
        // be read, do not use permissive defaults for a desktop banner.
        crate::games::deliver(&app,batch.as_ref().ok().map(|b|&b.rules)).await;
        tokio::time::sleep(std::time::Duration::from_secs(10)).await;
    }
}

pub async fn notification_clicks(handle: tauri::AppHandle) {
    use tauri::Manager;
    loop {
        let id = crate::native::next_notification_click().await;
        if let Some(window) = handle.get_webview_window("main") {
            let _ = window.show();
            let _ = window.set_focus();
        }
        if id=="desktop-test" {let _=handle.emit("tray-open","notifications");}
        else if let Some(key)=id.strip_prefix("project:") {
            let mut parts=key.split(':');
            if let (Some(project),Some(session),Some(node))=(parts.next(),parts.next(),parts.next()) {
                let _=handle.emit("project-open",serde_json::json!({"projectId":project,"sessionId":session,"nodeId":node}));
            }
        } else {
            let _=handle.emit("inbox-open",id);
        }
    }
}

pub(crate) fn banner_allowed(rules:&AlertRules,created:i64,stamp:i64) -> bool {
    created<=stamp && !quiet(rules,stamp) && !quiet(rules,created)
}

fn quiet(rules:&AlertRules,stamp:i64)->bool{
    use chrono::Timelike;
    let Some([a,b])=rules.quiet else{return false};
    let Some(dt)=chrono::DateTime::from_timestamp(stamp,0) else{return false};
    let h=dt.with_timezone(&chrono::Local).hour() as u8;
    if a<b {h>=a && h<b} else {a!=b && (h>=a || h<b)}
}

fn popup_allowed(event: &InboxEvent, favorites: &[String], rules: &AlertRules, stamp: i64) -> bool {
    let activity = &event.activity;
    if activity.role=="fan" || (event.kind==AlertKind::Dynamic && !rules.dynamics)
        || !banner_allowed(rules,event.created_at,stamp) || stamp - event.created_at > 6 * 3600
        || (event.kind == AlertKind::Upcoming && (activity.published_at < stamp || activity.live_status.as_deref() != Some("upcoming")))
        || (event.kind == AlertKind::Live && (stamp - event.created_at > 10 * 60 || activity.live_status.as_deref() != Some("live")))
        || (activity.kind == "short" && !rules.shorts)
    { return false; }
    activity.member_ids.first().filter(|id| favorites.contains(id)).is_some_and(|id| {
        let rule = rules.members.get(id);
        !rule.and_then(|m| m.muted_until).is_some_and(|until| until > stamp || until > event.created_at) &&
            rule.and_then(|m| m.enabled.as_ref()).unwrap_or(&rules.enabled).contains(&event.kind)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_and_replay_cache_avoids_idle_writes_and_preserves_outbox() {
        let mut db=database();
        let mut a=activity();
        a.live_status=Some("ended".into());
        a.youtube_replay_verified=true;
        let id=a.id.clone();
        let list=||MaterialList{materials:vec![Material{id:id.clone(),source:a.clone(),replay:None,stage:Stage::Review,updated_at:33,replay_ready:true,markers:vec![]}],available_replays:vec![id.clone()]};
        replace_material_cache(&mut db,list()).unwrap();
        assert!(replay_available(&db,&id).unwrap());
        let old=db.total_changes();
        replace_material_cache(&mut db,list()).unwrap();
        assert_eq!(db.total_changes(),old);
        let empty=||MaterialList{materials:vec![],available_replays:vec![]};
        db.execute("INSERT INTO material_outbox VALUES('op','{}')",[]).unwrap();
        assert!(replace_material_cache(&mut db,empty()).is_err());
        assert!(material(&db,&id).is_ok());
        db.execute("DELETE FROM material_outbox",[]).unwrap();
        replace_material_cache(&mut db,empty()).unwrap();
        assert!(material(&db,&id).is_err());
        assert!(!replay_available(&db,&id).unwrap());
    }

    fn activity() -> Activity {
        let ts = now();
        Activity {
            id: "youtube:2XnGjQfMzP0".into(), title: "验收场次".into(), platform: "youtube".into(),
            kind: "live".into(), member_ids: vec!["creator".into()], summary: String::new(), linked_youtube_ids: vec![],
            url: "https://www.youtube.com/watch?v=2XnGjQfMzP0".into(), thumbnail: None,
            publisher: "验收主播".into(), role: "creator".into(), published_at: ts + 120,
            received_at: ts, date_unknown: false, youtube_video_verified: false,
            youtube_replay_verified: false,
            live_status: Some("upcoming".into()), status_at: Some(ts), room: None,
        }
    }

    fn database() -> Connection {
        let mut db = store::open(std::path::Path::new(":memory:"), &[]).unwrap();
        let mut settings = store::settings(&db).unwrap();
        settings.favorites = vec!["creator".into()];
        store::save_settings(&mut db, &settings, &[]).unwrap();
        db
    }

    #[test]
    fn oversized_change_rolls_back_before_blocking_the_sync_queue() {
        let mut db = database();
        let mut source = activity();
        let id = source.id.clone();
        let change = |source| MaterialChange {
            operation_id: "large".into(), action: Action::Add { source },
        };
        source.summary = "x".repeat(crate::collector::MAX_BATCH);
        assert!(apply(&mut db, &change(source), true).unwrap_err().contains("过大"));
        assert!(material(&db, &id).is_err());
        for table in ["material_operations", "material_outbox"] {
            let n: i64 = db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap();
            assert_eq!(n, 0);
        }
        // The operation id also has to roll back, or this retry will silently do nothing.
        apply(&mut db, &change(activity()), true).unwrap();
        assert!(material(&db, &id).is_ok());
    }

    #[test]
    fn deleting_materials_cascades_to_markers_and_replaying_the_operation_is_safe() {
        let mut db = database();
        let mut items: Vec<_> = ["m9Eg8K5pDIw", "2XnGjQfMzP0", "Yz593cN8e54"].into_iter().map(|id| {
            let mut item = activity();
            item.id = format!("youtube:{id}");
            item.url = format!("https://www.youtube.com/watch?v={id}");
            item
        }).collect();
        for (i, item) in items.iter().enumerate() {
            let marker = Marker { id: format!("marker-{i}"), marked_at: now(), observed_ms: None,
                start_ms: Some(80_000), end_ms: Some(83_000), part: 1, note: String::new(), selected: true };
            apply(&mut db, &MaterialChange { operation_id: format!("record-{i}"), action: Action::RecordMarker {
                source: item.clone(), material_id: None, marker,
            } }, true).unwrap();
        }
        let kept = items.pop().unwrap();
        let exported_media_id = format!("{}:1", items[0].id);
        db.execute("INSERT INTO local_media VALUES(?1,'{}')", [&exported_media_id]).unwrap();
        let delete = MaterialChange { operation_id: "delete-1".into(), action: Action::Delete {
            ids: items.iter().map(|item| item.id.clone()).collect(),
        } };
        apply(&mut db, &delete, true).unwrap();
        let remaining = materials(&db).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, kept.id);
        assert_eq!(remaining[0].markers.len(), 1);
        assert!(entry::<serde_json::Value>(&db, "SELECT data FROM local_media WHERE id=?1", &exported_media_id).unwrap().is_some());

        apply(&mut db, &MaterialChange { operation_id: "re-add".into(), action: Action::Add { source: items.remove(0) } }, true).unwrap();
        apply(&mut db, &delete, true).unwrap();
        assert_eq!(materials(&db).unwrap().len(), 2);
        let pending: Vec<MaterialChange> = values(&db, "SELECT data FROM material_outbox WHERE id='delete-1'", []).unwrap();
        assert_eq!(pending.len(), 1);
    }

    #[test]
    fn export_cannot_add_unchecked_or_unrequested_points() {
        let mut db=database();
        for (id,selected,end_ms) in [("ready",true,Some(45000)),("unfinished",false,None),("off",false,Some(44000))] {
            let marker=Marker {id:id.into(),part:1,start_ms:Some(42000),end_ms,marked_at:now(),observed_ms:None,selected,note:id.into()};
            apply(&mut db,&MaterialChange {operation_id:format!("op-{id}"),action:Action::RecordMarker{
                source:activity(),material_id:None,marker,
            }},false).unwrap();
        }
        let list=materials(&db).unwrap();
        let key=|id:&str|(list[0].id.clone(),id.to_string());
        let csv=export_text(&list,&[],vec![key("ready")],false).unwrap();
        assert!(csv.contains("ready") && !csv.contains("unfinished") && csv.lines().count()==2);
        assert!(export_text(&list,&[],vec![key("off")],true).is_err());
        assert!(export_text(&list,&[],vec![key("unfinished")],false).is_err());
        let csv=export_text(&list,&[],vec![key("ready"),key("unfinished")],true).unwrap();
        assert!(csv.contains("待核对") && csv.lines().count()==3);
        use crate::locale::Language::*;
        for (language,label,status) in [(Simplified,"主播","待核对"),(Traditional,"實況主","待確認"),(English,"Streamer","Needs review"),(Japanese,"配信者","要確認")] {
            let text=export_in(&list,&[],vec![key("ready"),key("unfinished")],true,language).unwrap();
            assert!(text.starts_with(&format!("\u{feff}{label},")) && text.contains(status));
            assert_eq!(text.lines().count(),3);
            assert!(text.contains("00:00:42.000") && text.contains("unfinished"));
        }
    }

    #[test]
    fn banners_only_use_recent_followed_and_unread_events() {
        let db=database();
        let stamp=now();
        let live=activity();
        observe_activity(&db,None,&live,stamp).unwrap();
        let events=banner_batch(&db,stamp).unwrap();
        assert_eq!(events.events.len(),1);
        assert_eq!(events.favorites,live.member_ids);
        assert!(banner_batch(&db,stamp+6*3600+1).unwrap().events.is_empty());
        mark_read(&db,None).unwrap();
        assert!(banner_batch(&db,stamp).unwrap().events.is_empty());
        assert_eq!(inbox(&db,0).unwrap().len(),1);
        let mut rules=AlertRules{quiet:Some([23,8]),..Default::default()};
        use chrono::TimeZone;
        let t=|day,hour|chrono::Local.with_ymd_and_hms(2026,12,day,hour,0,0).single().unwrap().timestamp();
        assert!(!banner_allowed(&rules,t(16,23),t(17,8)));
        assert!(!banner_allowed(&rules,t(16,22),t(16,23)));
        assert!(banner_allowed(&rules,t(17,8),t(17,9)));
        rules.quiet=Some([10,12]);
        assert!(!banner_allowed(&rules,t(16,10),t(16,11)));
        assert!(banner_allowed(&rules,t(16,12),t(16,15)));
    }

    #[test]
    fn dynamic_opt_in_and_quiet_hours_are_separate() {
        use chrono::Timelike;
        let db=database();
        let mut post=activity();
        post.kind="dynamic".into();
        post.live_status=None;
        post.platform="bilibili".into();
        post.id="bilibili:123456".into();
        post.published_at=now();
        observe_activity(&db,None,&post,now()).unwrap();
        assert!(inbox(&db,0).unwrap().is_empty());
        let mut rules=AlertRules{dynamics:true,..Default::default()};
        set_config(&db,"alert_rules_v1",&rules).unwrap();
        observe_activity(&db,None,&post,now()).unwrap();
        let event=inbox(&db,0).unwrap().pop().unwrap();
        assert_eq!(event.kind,AlertKind::Dynamic);
        assert!(!popup_allowed(&event,&post.member_ids,&rules,now()));
        rules.enabled.push(AlertKind::Dynamic);
        assert!(popup_allowed(&event,&post.member_ids,&rules,now()));
        let h=chrono::Local::now().hour() as u8;
        rules.quiet=Some([h,(h+1)%24]);
        assert!(!popup_allowed(&event,&post.member_ids,&rules,now()));
    }

    #[test]
    fn read_displayed_ignores_another_kind_and_new_arrivals() {
        let db = database();
        let source = activity();
        alert(&db, AlertKind::Upcoming, &source, now()).unwrap();
        let ids=vec![inbox(&db,0).unwrap()[0].id.clone()];
        alert(&db, AlertKind::Live, &source, now()).unwrap();
        read_ids(&db,&ids).unwrap();
        let rows=inbox(&db,0).unwrap();
        assert_eq!(rows.len(),2);
        assert!(!rows[0].read && rows[1].read);
    }

    #[test]
    fn reading_selected_alerts_keeps_unselected_alerts_for_the_same_video_unread() {
        let db = database();
        let source = activity();
        let id = |kind: AlertKind| format!("{}:{}", kind.key(), source.id);
        for kind in [AlertKind::Upcoming, AlertKind::Live, AlertKind::Replay, AlertKind::Video] {
            alert(&db, kind, &source, now()).unwrap();
        }
        read_ids(&db, &[id(AlertKind::Upcoming)]).unwrap();
        let batch = [id(AlertKind::Upcoming), id(AlertKind::Live), id(AlertKind::Video)];
        read_ids(&db, &batch).unwrap();
        read_ids(&db, &batch).unwrap();
        let rows = inbox(&db, 0).unwrap();
        assert_eq!(rows.len(), 4);
        for row in rows {
            assert_eq!(row.read, row.id != id(AlertKind::Replay));
        }
    }

    #[test]
    fn inbox_deletion_scopes_keep_new_events_and_prevent_resync_from_restoring_old_ones() {
        let db = database();
        let source = activity();
        let mut post = source.clone();
        post.id = "x:12".into();
        post.platform = "x".into();
        post.kind = "post".into();
        post.live_status = None;
        for kind in [AlertKind::Upcoming, AlertKind::Live, AlertKind::Replay, AlertKind::Video] {
            alert(&db, kind, &source, now()).unwrap();
        }
        alert(&db, AlertKind::Post, &post, now()).unwrap();
        let id = |kind: AlertKind| format!("{}:{}", kind.key(), source.id);
        let through = inbox(&db, 0).unwrap()[0].sequence;
        assert!(has_inbox_post(&db, &post.id).unwrap());
        mark_read(&db, Some(&id(AlertKind::Upcoming))).unwrap();
        assert_eq!(dismiss_inbox(&db, &InboxDelete::Read { through }).unwrap(), [id(AlertKind::Upcoming)]);
        assert_eq!(dismiss_inbox(&db, &InboxDelete::Kind { kind: AlertKind::Post, through }).unwrap(), ["post:x:12"]);
        assert!(!has_inbox_post(&db, &post.id).unwrap());
        let chosen = [id(AlertKind::Replay), id(AlertKind::Video)];
        assert_eq!(dismiss_inbox(&db, &InboxDelete::Selected { ids: chosen.to_vec() }).unwrap().len(), 2);
        assert!(dismiss_inbox(&db, &InboxDelete::Selected { ids: chosen.to_vec() }).unwrap().is_empty());
        alert(&db, AlertKind::Post, &post, now()).unwrap();
        assert_eq!(inbox(&db, 0).unwrap()[0].id, id(AlertKind::Live));

        post.id = "x:13".into();
        alert(&db, AlertKind::Post, &post, now()).unwrap();
        assert_eq!(dismiss_inbox(&db, &InboxDelete::All { through }).unwrap(), [id(AlertKind::Live)]);
        let future = inbox(&db, through).unwrap();
        assert_eq!(future.len(), 1);
        assert_eq!(future[0].id, "post:x:13");
        assert!(future[0].sequence > through);
    }

    #[test]
    fn inbox_resolves_each_announced_video_to_its_own_activity() {
        let db = database();
        let mut post = activity();
        post.id = "x:2129282542285234356".into();
        post.platform = "x".into();
        post.kind = "post".into();
        post.live_status = None;
        post.summary = "https://youtube.com/live/VNAI94rxz-U https://www.youtube.com/watch?v=VNAI94rxz-U https://youtu.be/I9auhll9ylU".into();
        let post_time = 1_796_495_492;
        post.published_at = post_time;
        db.execute("UPDATE inbox_follow_start SET since=?1 WHERE member_id='creator'", [post_time-1]).unwrap();
        alert(&db, AlertKind::Post, &post, post_time).unwrap();
        let starts = [("VNAI94rxz-U", 1_796_533_229), ("I9auhll9ylU", 1_796_562_047)];
        for (id, timestamp) in starts {
            let mut live = activity();
            live.id = format!("youtube:{id}");
            live.published_at = timestamp;
            db.execute("INSERT INTO activities VALUES(?1, ?2, ?3, ?4)", params![live.id, timestamp, now(), encode(&live).unwrap()]).unwrap();
        }
        let events = inbox(&db, 0).unwrap();
        assert_eq!(events[0].activity.linked_youtube_ids, ["VNAI94rxz-U", "I9auhll9ylU"]);
        for (live, (id, timestamp)) in events[0].linked_youtube.iter().zip(starts) {
            assert_eq!(live.id, format!("youtube:{id}"));
            assert_eq!(live.published_at, timestamp);
        }
        assert_eq!(events[0].linked_youtube.len(), 2);
    }

    #[test]
    fn inbox_schema_upgrades_an_existing_table_without_losing_pending_notifications() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(r#"CREATE TABLE config (key TEXT PRIMARY KEY, data TEXT NOT NULL);
            INSERT INTO config VALUES ('settings','{"favorites":["creator"]}');
            CREATE TABLE inbox_events (id TEXT PRIMARY KEY, sequence INTEGER NOT NULL UNIQUE, data TEXT NOT NULL, read_at INTEGER)"#).unwrap();
        let event = InboxEvent { id: "post:x:12".into(), sequence: 10, kind: AlertKind::Post, activity: activity(), created_at: now(), read: false, linked_youtube: vec![] };
        db.execute("INSERT INTO inbox_events VALUES(?1,?2,?3,NULL)", params![event.id, event.sequence, encode(&event).unwrap()]).unwrap();
        schema(&db).unwrap();
        schema(&db).unwrap();
        assert_eq!(inbox(&db, 0).unwrap()[0].sequence, event.sequence);
        dismiss_inbox(&db, &InboxDelete::All { through: event.sequence }).unwrap();
        assert!(inbox(&db, 0).unwrap().is_empty());
    }

    #[test]
    fn live_inbox_retimes_and_deduplicates_with_a_separate_replay_verification() {
        let mut db = database();
        let mut status = activity();
        let ts = now();
        observe_activity(&db, None, &status, ts).unwrap();
        let original = status.clone();
        status.published_at += 180;
        observe_activity(&db, Some(&original), &status, ts).unwrap();
        let mut events = inbox(&db, 0).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].activity.published_at, status.published_at);
        let original = status.clone();
        status.live_status = Some("live".into());
        observe_activity(&db, Some(&original), &status, ts).unwrap();
        let original = status.clone();
        status.live_status = Some("ended".into());
        observe_activity(&db, Some(&original), &status, ts+1).unwrap();
        record_replay_check(&mut db, &status, false).unwrap();
        assert_eq!(inbox(&db, 0).unwrap().len(), 2);
        record_replay_check(&mut db, &status, true).unwrap();
        record_replay_check(&mut db, &status, true).unwrap();
        events = inbox(&db, 0).unwrap();
        assert_eq!(events.iter().map(|event|event.kind).collect::<Vec<_>>(),
            [AlertKind::Replay,AlertKind::Live,AlertKind::Upcoming]);
        assert!(!popup_allowed(&events[1], &["creator".into()], &AlertRules::default(), ts+1));
        mark_read(&db, Some(&events[0].id)).unwrap();
        assert!(inbox(&db, 0).unwrap()[0].read);
    }

    #[test]
    fn repeated_offline_marks_and_bad_ranges_preserve_the_saved_material() {
        let mut db = database();
        let activity = activity();
        let id = activity.id.clone();
        let add = MaterialChange { operation_id: "add-1".into(), action: Action::Add { source: activity } };
        apply(&mut db, &add, true).unwrap();
        apply(&mut db, &add, true).unwrap();
        let mut marker = Marker { id: "cue-1".into(), marked_at: now(), observed_ms: Some(83_000),
            start_ms: None, end_ms: None, part: 1, note: "回放确认语音".into(), selected: false };
        let change = |marker, operation: &str| MaterialChange {
            operation_id: operation.into(), action: Action::SaveMarker { id: id.clone(), marker },
        };
        apply(&mut db, &change(marker.clone(), "mark-1"), true).unwrap();
        marker.start_ms = Some(85_300);
        marker.end_ms = Some(82_000);
        assert!(apply(&mut db, &change(marker.clone(), "mark-2"), true).is_err());
        assert_eq!(materials(&db).unwrap()[0].markers[0].start_ms, None);
        marker.end_ms = Some(90_000);
        marker.selected = true;
        apply(&mut db, &change(marker, "mark-2"), true).unwrap();
        assert_eq!(materials(&db).unwrap()[0].markers[0].start_ms, Some(85_300));
        let outbox: Vec<MaterialChange> = values(&db, "SELECT data FROM material_outbox ORDER BY rowid", []).unwrap();
        assert_eq!(outbox.len(), 3);
        assert_eq!(outbox[2].operation_id, "mark-2");
    }

    #[test]
    fn historical_posts_are_silent_and_new_posts_and_videos_go_into_inbox() {
        let db = database();
        let mut source = activity();
        let ts = now();
        source.kind = "post".into();
        source.platform = "x".into();
        source.id = "x:123".into();
        source.live_status = None;
        source.published_at = ts - 3600;
        observe_activity(&db, None, &source, ts).unwrap();
        assert_eq!(inbox(&db, 0).unwrap().len(), 0);
        source.published_at = ts;
        observe_activity(&db, None, &source, ts).unwrap();
        let mut source = activity();
        source.kind = "video".into();
        source.live_status = None;
        source.published_at = ts;
        observe_activity(&db, None, &source, ts).unwrap();
        assert_eq!(inbox(&db, 0).unwrap().len(), 1);
        source.kind = "short".into();
        observe_activity(&db, None, &source, ts).unwrap();
        let events = inbox(&db, 0).unwrap();
        assert_eq!(events.iter().map(|event|event.kind).collect::<Vec<_>>(), [AlertKind::Video,AlertKind::Post]);
        let rules = AlertRules { enabled: vec![AlertKind::Video, AlertKind::Post], shorts: false, ..Default::default() };
        assert!(!popup_allowed(&events[0], &["creator".into()], &rules, ts));
        assert!(popup_allowed(&events[1], &["creator".into()], &rules, ts));
        assert_eq!(csv_field("=1,2"), "\"'=1,2\"");
    }


    #[test]
    fn guest_does_not_subscribe_to_host_or_override_host_mute() {
        let mut db = database();
        let mut a = activity();
        a.member_ids.insert(0, "hololive-official".into());
        a.publisher = "hololive 公式".into();
        a.kind = "video".into();
        a.live_status = None;
        a.youtube_video_verified = true;
        let mut rules = AlertRules::default();
        rules.enabled.push(AlertKind::Video);
        alert(&db, AlertKind::Video, &a, now()).unwrap();
        assert_eq!(db.query_row("SELECT count(*) FROM inbox_events", [], |r| r.get::<_,i64>(0)).unwrap(), 0);
        let mut prefs = store::settings(&db).unwrap();
        prefs.favorites.push(a.member_ids[0].clone());
        store::save_settings(&mut db, &prefs, &[]).unwrap();
        let mut historical = a.clone();
        historical.published_at = now()-100;
        alert(&db, AlertKind::Video, &historical, now()).unwrap();
        assert!(inbox(&db, 0).unwrap().is_empty());
        alert(&db, AlertKind::Video, &a, now()).unwrap();
        let event = inbox(&db, 0).unwrap().remove(0);
        assert!(!popup_allowed(&event, &["creator".into()], &rules, now()));
        assert!(popup_allowed(&event, &prefs.favorites, &rules, now()));
        rules.members.insert(a.member_ids[0].clone(), MemberRule { muted_until: Some(now()+3600), enabled: None });
        assert!(!popup_allowed(&event, &prefs.favorites, &rules, now()));
        prefs.favorites.pop();
        store::save_settings(&mut db, &prefs, &[]).unwrap();
        assert!(inbox(&db, 0).unwrap().is_empty());
        assert!(dismiss_inbox(&db, &InboxDelete::All { through: event.sequence }).unwrap().is_empty());
        assert_eq!(db.query_row("SELECT count(*) FROM inbox_events WHERE dismissed_at IS NULL", [], |r| r.get::<_,i64>(0)).unwrap(), 1);
    }
}
