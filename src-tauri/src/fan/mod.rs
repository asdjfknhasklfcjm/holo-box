//! Separate discovery index. Never insert discovered posts into activities or the member inbox.
mod parse;
#[cfg(desktop)]
use crate::collector::{rejected, Output, Service};
use crate::{
    model::{now, Activity, Member, Source},
    provider, store,
    workspace::{config, error, set_config},
    App,
};
#[cfg(desktop)]
use axum::{extract::State as ApiState, Json};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, LazyLock},
    time::Duration,
};
use tauri::State;
type Result<T> = std::result::Result<T, String>;
const PERSONAL: &str = "fan_personal_v1";
const POLICY: &str = "fan_sources_v1";
const DAY: i64 = 86_400;
const WEEK: i64 = DAY * 7;
const CACHE: &str = "fan_cache_v1";

// Protect the order of rapid changes from the foreground and the retry loop.
static POLICY_SYNC: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
pub fn schema(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS fan_items(id TEXT PRIMARY KEY,source TEXT NOT NULL,published INTEGER NOT NULL,checked INTEGER NOT NULL,data TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS fan_matches(source TEXT NOT NULL,id TEXT NOT NULL,checked INTEGER NOT NULL,PRIMARY KEY(id,source));
 CREATE TABLE IF NOT EXISTS fan_removed(id TEXT PRIMARY KEY,stamp INTEGER NOT NULL);
 CREATE INDEX IF NOT EXISTS fan_order ON fan_items(published DESC);
 CREATE TABLE IF NOT EXISTS fan_jobs(id TEXT PRIMARY KEY,attempt INTEGER,success INTEGER,failures INTEGER,due INTEGER,issue TEXT,found INTEGER,ok INTEGER,total INTEGER);
 CREATE TABLE IF NOT EXISTS fan_refresh(id INTEGER PRIMARY KEY,stamp INTEGER);")
}
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Job {
    id: String,
    name: String,
    kind: String,
    language: String,
    #[serde(default)]
    member: Option<String>,
}
static DIRECTORY: LazyLock<Vec<Job>> =
    LazyLock::new(|| serde_json::from_str(include_str!("directory.json")).unwrap());
static TAGS: LazyLock<BTreeMap<String, String>> =
    LazyLock::new(|| serde_json::from_str(include_str!("tags.json")).unwrap());
#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Policy {
    enabled: bool,
    sites: Vec<String>,
    authors: Vec<String>,
    custom: BTreeMap<String, String>,
    tags: BTreeMap<String, String>,
    members: Vec<String>,
    blocked: Vec<String>,
}
fn valid_handle(s: &str) -> bool {
    !s.is_empty() && s.len() <= 15 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn valid_id(s: &str) -> bool {
    match s.split_once(':') {
        Some(("bilibili", id)) => {
            !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())
        }
        Some(("youtube", id)) => {
            id.len() == 24
                && id.starts_with("UC")
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        }
        Some(("x", id)) => valid_handle(id),
        _ => false,
    }
}
impl Policy {
    fn validate(&self) -> Result<()> {
        if self.custom.len() > 100
            || self.tags.len() > 150
            || self.authors.len() > 2000
            || self.members.len() > 250
            || self.blocked.len() > 2000
            || self.sites.len() > 3
            || self
                .sites
                .iter()
                .any(|s| !matches!(s.as_str(), "youtube" | "x" | "bilibili"))
            || self.custom.keys().any(|s| !valid_id(s))
            || self
                .tags
                .values()
                .any(|s| s.len() > 160 || !s.chars().all(|c| c.is_alphanumeric() || c == '_'))
            || self.custom.values().any(|s| s.chars().count() > 100)
        {
            return Err("请检查二创账号、话题或追踪数量".into());
        }
        Ok(())
    }
    fn jobs(&self, db: &Connection) -> Result<Vec<Job>> {
        if !self.enabled {
            return Ok(Vec::new());
        }
        let subscribed: HashSet<_> = store::sources(db)?
            .into_iter()
            // A disabled video subscription must not silently come back
            // through the built-in creator directory or another channel.
            .filter(|s| s.role == "fan" && matches!(s.kind.as_str(), "biliVideo" | "youtube"))
            .map(|s| format!("{}:{}", s.platform(), s.account))
            .collect();
        let mut jobs = DIRECTORY.clone();
        for (id, name) in &self.custom {
            if !jobs.iter().any(|j| &j.id == id) && valid_id(id) {
                jobs.push(Job {
                    id: id.clone(),
                    name: name.clone(),
                    language: "".into(),
                    kind: "".into(),
                    member: None,
                })
            }
        }
        let mut tags = TAGS.clone();
        tags.extend(self.tags.clone());
        let mut selected = self.members.clone();
        if selected.is_empty() {
            selected = store::settings(db)?.favorites
        }
        if selected.is_empty() {
            selected = vec![
                "sakuramiko".into(),
                "shirakami-fubuki".into(),
                "ookami-mio".into(),
            ]
        }
        let mut seen = HashSet::new();
        for id in selected {
            if let Some(tag) = tags
                .get(&id)
                .filter(|s| !s.is_empty() && seen.insert(s.to_ascii_lowercase()))
            {
                jobs.push(Job {
                    id: format!("tag:{id}:{tag}"),
                    name: tag.clone(),
                    language: "".into(),
                    kind: "post".into(),
                    member: Some(id),
                })
            }
        }
        for id in &self.authors {
            if id.starts_with("x:") && valid_id(id) && !jobs.iter().any(|j| &j.id == id) {
                jobs.push(Job {
                    id: id.clone(),
                    name: format!("@{}", &id[2..]),
                    language: "".into(),
                    kind: "post".into(),
                    member: None,
                })
            }
        }
        jobs.retain(|j| {
            !subscribed.contains(&j.id)
                && !self.blocked.contains(&j.id)
                && self.sites.iter().any(|v| {
                    v == j.id.split(':').next().unwrap_or("") || v == "x" && j.member.is_some()
                })
        });
        // Give each platform an early turn during the first fill.
        let mut ranks = BTreeMap::new();
        jobs.sort_by_cached_key(|j| {
            let platform = if j.member.is_some() {
                "x"
            } else {
                j.id.split(':').next().unwrap_or("")
            };
            let offset = ranks.entry(platform.to_owned()).or_insert(0usize);
            *offset += 1;
            *offset
        });
        jobs.sort_by_key(|j| {
            if self.authors.contains(&j.id) {
                0
            } else if j.member.is_some() {
                1
            } else {
                2
            }
        });
        Ok(jobs)
    }
}

#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    item: Activity,
    author: String,
    legacy: bool,
    #[serde(default)]
    checked: i64,
    // The latest post's tags, independent of which search returned it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hashtags: Option<Vec<String>>,
    // Filled only on read, so cached clients can expire individual sources.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    matches: BTreeMap<String, i64>,
    links: Vec<parse::Link>,
}
pub(crate) fn valid_saved_entry(id: &str, value: &Value) -> bool {
    serde_json::from_value::<Entry>(value.clone()).is_ok_and(|e| e.item.id == id
        && e.item.url.starts_with("https://") && e.links.iter().all(|l|l.url.starts_with("https://")))
}
impl Entry {
    fn new(mut item: Activity, author: String, legacy: bool) -> Self {
        let links = parse::links(&item.summary, &item.id);
        if item.platform != "x" {
            item.summary = item.summary.chars().take(550).collect()
        }
        Self {
            item,
            author,
            legacy,
            checked: now(),
            hashtags: None,
            matches: BTreeMap::new(),
            links,
        }
    }

    fn supports_source(&self, source: &str) -> bool {
        if !source.starts_with("tag:") {
            return true;
        }
        let Some((_, tag)) = source.rsplit_once(':') else {
            return false;
        };
        if let Some(tags) = &self.hashtags {
            return tags.iter().any(|s| s.eq_ignore_ascii_case(tag));
        }
        // 0.6.2 stored the post text and a union of all historical members.
        // Only the text can corroborate a tag on that last revision.
        static HASHTAG: LazyLock<regex::Regex> =
            LazyLock::new(|| regex::Regex::new(r"[#＃]([\p{L}\p{M}\p{N}_]+)").unwrap());
        HASHTAG
            .captures_iter(&self.item.summary)
            .any(|c| c[1].eq_ignore_ascii_case(tag))
    }
}

pub fn has_post(db: &Connection, id: &str) -> Result<bool> {
    // Only translate a post still supported by at least one subscribed source.
    let policy = config::<Policy>(db, POLICY)?;
    if !policy.enabled || !id.starts_with("x:") {
        return Ok(false);
    }
    let stamp = now();
    let jobs = policy
        .jobs(db)?
        .into_iter()
        .map(|j| j.id)
        .collect::<HashSet<_>>();
    let mut q = db
        .prepare(
            "SELECT f.data,m.source FROM fan_items f JOIN fan_matches m ON f.id=m.id
         WHERE f.id=?1 AND (m.checked>?2 OR (m.checked>?3 AND f.published>?3 AND f.published<=?4))",
        )
        .map_err(error)?;
    let mut rows = q
        .query(params![id, stamp - DAY, stamp - WEEK, stamp])
        .map_err(error)?;
    while let Some(row) = rows.next().map_err(error)? {
        let source: String = row.get(1).map_err(error)?;
        let entry: Entry =
            serde_json::from_str(&row.get::<_, String>(0).map_err(error)?).map_err(error)?;
        if jobs.contains(&source)
            && entry.supports_source(&source)
            && !policy.blocked.contains(&entry.author)
        {
            return Ok(true);
        }
    }
    Ok(false)
}
#[cfg(desktop)]
fn save_policy(app: &App, p: &Policy) -> Result<()> {
    p.validate()?;
    let db = app.db()?;
    if config::<Policy>(&db, POLICY)? != *p {
        set_config(&db, POLICY, p)?
    }
    Ok(())
}
fn schedule(db: &Connection, p: &Policy) -> Result<Vec<(Job, Value, i64)>> {
    let mut out = Vec::new();
    let mut q = db
        .prepare("SELECT due,attempt,success,issue,found,ok,total FROM fan_jobs WHERE id=?1")
        .map_err(error)?;
    for j in p.jobs(db)? {
        let (due,status)=q.query_row([&j.id],|r|Ok((r.get::<_,i64>(0)?,json!({"attempt":r.get::<_,i64>(1)?,"success":r.get::<_,Option<i64>>(2)?,"issue":r.get::<_,Option<String>>(3)?,"count":r.get::<_,i64>(4)?,"ok":r.get::<_,i64>(5)?,"total":r.get::<_,i64>(6)?})))).optional().map_err(error)?.unwrap_or((0,json!({})));
        out.push((j, status, due))
    }
    Ok(out)
}
fn feed(app: &App) -> Result<Value> {
    feed_at(app, now())
}
fn feed_at(app: &App, stamp: i64) -> Result<Value> {
    let db = app.db()?;
    let p: Policy = config(&db, POLICY)?;
    let jobs = schedule(&db, &p)?;
    let active = jobs
        .iter()
        .map(|(j, _, _)| (j.id.as_str(), j.member.as_ref()))
        .collect::<BTreeMap<_, _>>();
    let mut works = Vec::new();
    let mut unique = HashSet::new();
    let subs = store::sources(&db)?
        .into_iter()
        .filter(|s| s.role == "fan")
        .collect::<Vec<_>>();
    let mut query=db.prepare("SELECT data FROM activities WHERE json_extract(data,'$.role')='fan' AND json_extract(data,'$.kind') IN ('short','video','dynamic') ORDER BY published DESC LIMIT 1200").map_err(error)?;
    for row in query
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(error)?
    {
        let a: Activity = serde_json::from_str(&row.map_err(error)?).map_err(error)?;
        if !parse::acceptable(&a.title) {
            continue;
        }
        let kind = match (a.platform.as_str(), a.kind.as_str()) {
            ("bilibili", "dynamic") => "biliDynamic",
            ("bilibili", _) => "biliVideo",
            ("youtube", _) => "youtube",
            _ => continue,
        };
        let Some(source) = subs.iter().find(|s| {
            s.kind == kind && s.enabled && (s.publisher.as_ref() == Some(&a.publisher) || s.label == a.publisher)
        }) else {
            continue;
        };
        let author = format!("{}:{}", source.platform(), source.account);
        unique.insert(a.id.clone());
        works.push(Entry::new(a, author, true))
    }
    if p.enabled {
        // fan_matches is already keyed by (post, source). Each tag source ID
        // encodes its member and exact tag. Group before limiting or deduplicating.
        let mut q = db
            .prepare(
                "SELECT f.data, json_group_object(coalesce(m.source,f.source),coalesce(m.checked,f.checked))
                 FROM fan_items f LEFT JOIN fan_matches m ON f.id=m.id
                 WHERE coalesce(m.checked,f.checked)>CASE WHEN f.id NOT LIKE 'x:%' THEN ?2
                    WHEN f.published>?4 AND f.published<=?5 THEN ?4 ELSE ?1 END
                   AND (m.id IS NOT NULL OR f.id NOT LIKE 'x:%')
                   AND coalesce(m.source,f.source) IN (SELECT value FROM json_each(?3))
                 GROUP BY f.id
                 ORDER BY f.published DESC,f.id",
            )
            .map_err(error)?;
        let mut other_count = 0;
        let sources = serde_json::to_string(&active.keys().collect::<Vec<_>>()).map_err(error)?;
        for row in q
            .query_map(
                params![stamp - DAY, stamp - 30 * DAY, sources, stamp - WEEK, stamp],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .map_err(error)?
        {
            let (raw, matches) = row.map_err(error)?;
            let mut item: Entry = serde_json::from_str(&raw).map_err(error)?;
            // A busy week of X results must not push the video catalogue off the page.
            if item.item.platform != "x" {
                other_count += 1;
                if other_count > 3500 {
                    continue;
                }
            }
            let mut matches: BTreeMap<String, i64> =
                serde_json::from_str(&matches).map_err(error)?;
            matches.retain(|source, _| {
                active.contains_key(source.as_str()) && item.supports_source(source)
            });
            let Some(checked) = matches.values().max() else {
                continue;
            };
            item.checked = *checked;
            if item.item.platform == "x" {
                item.item.member_ids = matches
                    .keys()
                    .filter_map(|s| active[s.as_str()].cloned())
                    .collect();
                item.matches = matches;
            }
            if unique.insert(item.item.id.clone()) {
                works.push(item)
            }
        }
    }
    let mut origins = BTreeMap::new();
    let mut checked = HashSet::new();
    let mut banned = HashSet::new();
    let mut q = db
        .prepare("SELECT reason FROM media_availability WHERE id=?1 AND reason IS NOT NULL")
        .map_err(error)?;
    let mut removed = db
        .prepare("SELECT id FROM fan_removed WHERE stamp>?1")
        .map_err(error)?
        .query_map([stamp - WEEK], |row| row.get::<_, String>(0))
        .map_err(error)?
        .collect::<rusqlite::Result<HashSet<_>>>()
        .map_err(error)?;
    for entry in &works {
        if q.exists([&entry.item.id]).map_err(error)? {
            removed.insert(entry.item.id.clone());
            continue;
        }
        for l in &entry.links {
            if l.role == "version" || !checked.insert(l.id.clone()) {
                continue;
            }
            if q.exists([&l.id]).map_err(error)? {
                banned.insert(l.id.clone());
                continue;
            }
            if let Some(mut a) = store::load_activity(&db, &l.id)? {
                if a.role != "fan" && a.is_replay() && parse::acceptable(&a.title) {
                    a.summary.clear();
                    origins.insert(a.id.clone(), a);
                }
            }
        }
    }
    // Keep /fan.works on the original 24h contract. Only send an extra
    // entry when the retrospective has additional, still valid evidence.
    let mut archive = Vec::new();
    works.retain_mut(|e| {
        if removed.contains(&e.item.id) {
            return false;
        }
        e.links
            .retain(|l| !banned.contains(&l.id) && !removed.contains(&l.id));
        if e.item.platform == "x" && !e.legacy && e.matches.values().any(|v| *v <= stamp - DAY) {
            archive.push(e.clone());
            e.matches.retain(|_, checked| *checked > stamp - DAY);
            if e.matches.is_empty() {
                return false;
            }
            e.item.member_ids = e
                .matches
                .keys()
                .filter_map(|s| active[s.as_str()].cloned())
                .collect();
        }
        true
    });
    let status = jobs
        .iter()
        .map(|(j, s, due)| json!({"job":j,"state":s,"due":due}))
        .collect::<Vec<_>>();
    drop(q);
    drop(query);
    drop(db);
    Ok(
        json!({"works":works,"archive":archive,"unavailable":removed.union(&banned).collect::<Vec<_>>(),"origins":origins,"jobs":status,"directory":&*DIRECTORY,"tags":&*TAGS,"connected":true,"at":stamp}),
    )
}
#[derive(Default)]
struct Batch {
    items: Vec<Entry>,
    removed: HashSet<String>,
}
impl From<Vec<Entry>> for Batch {
    fn from(items: Vec<Entry>) -> Self {
        Self {
            items,
            ..Default::default()
        }
    }
}
async fn pull(app: &App, client: &reqwest::Client, j: &Job) -> Result<Batch> {
    let (site, id) = j.id.split_once(':').ok_or("无效作者")?;
    if site == "tag" || site == "x" {
        let key = if site == "tag" {
            format!("#{}", j.name)
        } else {
            format!("id:{id}")
        };
        let bytes = crate::download_body(
            client
                .get("https://search.yahoo.co.jp/realtime/search")
                .query(&[("p", key)]),
        )
        .await?;
        return parse::tweets(j, &bytes, &app.members);
    }
    if !valid_id(&j.id) {
        return Err("无效的频道".into());
    }
    let settings = store::settings(&*app.db()?)?;
    let src = Source::new(
        if site == "youtube" {
            "youtube"
        } else {
            "biliVideo"
        },
        None,
        &j.name,
        id,
        "fan",
    );
    let bytes = crate::download(client, provider::feed_url(&src, &settings)?).await?;
    parse::from_feed(j, &bytes, &app.members).map(Batch::from)
}
fn record(db: &mut Connection, job: &Job, result: Result<Batch>, interval: i64) -> Result<()> {
    let tx = db.transaction().map_err(error)?;
    let stamp = now();
    let mut found = 0;
    let issue = result.as_ref().err().cloned();
    if let Ok(batch) = result {
        // Search omission is not a deletion. An explicit withdrawal, however,
        // invalidates every match and cannot be undone by another stale result.
        for id in batch.removed {
            // The withdrawal can arrive before an old search hit, including
            // in the same batch. Don't let a stale copy create the item later.
            tx.execute("DELETE FROM fan_items WHERE id=?1", [&id]).map_err(error)?;
            tx.execute("DELETE FROM fan_matches WHERE id=?1", [&id]).map_err(error)?;
            store::clear_translations(&tx, &id)?;
            tx.execute(
                "INSERT OR REPLACE INTO fan_removed VALUES(?1,?2)",
                params![id, stamp],
            ).map_err(error)?;
        }
        for mut entry in batch.items {
            let id = &entry.item.id;
            if entry.item.platform == "x"
                && tx
                    .prepare_cached("SELECT 1 FROM fan_removed WHERE id=?1")
                    .map_err(error)?
                    .exists([id])
                    .map_err(error)?
            {
                continue;
            }
            found += 1;
            if let Some(old) = tx
                .query_row("SELECT data FROM fan_items WHERE id=?1", [id], |r| {
                    r.get::<_, String>(0)
                })
                .optional()
                .map_err(error)?
            {
                let old: Entry = serde_json::from_str(&old).map_err(error)?;
                if old.item.summary != entry.item.summary {
                    store::clear_translations(&tx,id)?;
                }
                entry.item.received_at = old.item.received_at;
            }
            if entry.item.platform == "x" {
                // An author refresh must not renew a tag match. Retire removed
                // hashtags now, even if its original 24h lease has not expired.
                let mut q = tx
                    .prepare_cached(
                        "SELECT source FROM fan_matches WHERE id=?1 AND source LIKE 'tag:%'",
                    )
                    .map_err(error)?;
                let sources = q
                    .query_map([id], |r| r.get::<_, String>(0))
                    .map_err(error)?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(error)?;
                for source in sources {
                    if !entry.supports_source(&source) {
                        tx.execute(
                            "DELETE FROM fan_matches WHERE id=?1 AND source=?2",
                            params![id, source],
                        )
                        .map_err(error)?;
                    }
                }
                entry.item.member_ids.clear();
            }
            entry.checked = stamp;
            tx.execute(
                "INSERT OR REPLACE INTO fan_matches(source,id,checked) VALUES(?1,?2,?3)",
                params![job.id, id, stamp],
            )
            .map_err(error)?;
            tx.execute(
                "INSERT OR REPLACE INTO fan_items VALUES(?1,?2,?3,?4,?5)",
                params![
                    id,
                    job.id,
                    entry.item.published_at,
                    stamp,
                    serde_json::to_string(&entry).map_err(error)?
                ],
            )
            .map_err(error)?;
        }
    }
    let failures = if issue.is_some() {
        1 + tx
            .query_row(
                "SELECT failures FROM fan_jobs WHERE id=?1",
                [&job.id],
                |r| r.get::<_, u32>(0),
            )
            .optional()
            .map_err(error)?
            .unwrap_or(0)
    } else {
        0
    };
    let next = stamp
        + if failures == 0 {
            interval
        } else {
            (600i64 << failures.min(6)).min(21600)
        };
    tx.execute("INSERT INTO fan_jobs VALUES(?1,?2,?3,?4,?5,?6,?7,?8,1) ON CONFLICT(id) DO UPDATE SET attempt=?2,success=COALESCE(?3,success),failures=?4,due=?5,issue=?6,found=CASE WHEN ?6 IS NULL THEN ?7 ELSE found END,ok=ok+?8,total=total+1",params![job.id,stamp,issue.is_none().then_some(stamp),failures,next,issue,found,issue.is_none()]).map_err(error)?;
    tx.execute(
        "DELETE FROM fan_items WHERE (id LIKE 'x:%' AND checked<=?1 AND (published<=?2 OR published>?4 OR checked<=?2))
          OR (id NOT LIKE 'x:%' AND checked<=?3)",
        params![stamp-DAY, stamp-WEEK, stamp-30*DAY, stamp],
    )
    .map_err(error)?;
    tx.execute(
        "DELETE FROM fan_matches WHERE checked<=CASE WHEN id LIKE 'x:%' THEN ?1 ELSE ?2 END
           OR NOT EXISTS (SELECT 1 FROM fan_items f WHERE f.id=fan_matches.id)",
        params![stamp - WEEK, stamp - 30 * DAY],
    )
    .map_err(error)?;
    tx.execute("DELETE FROM fan_removed WHERE stamp<=?1", [stamp - WEEK])
        .map_err(error)?;
    tx.commit().map_err(error)
}
async fn step(app: &App, client: &reqwest::Client) -> Result<bool> {
    let next = {
        let db = app.db()?;
        let p: Policy = config(&db, POLICY)?;
        if !p.enabled {
            return Ok(false);
        }
        let mut jobs = schedule(&db, &p)?;
        jobs.sort_by_key(|(_, _, due)| *due);
        jobs.into_iter()
            .find(|(_, _, due)| *due <= now())
            .map(|(j, _, _)| {
                let seconds = if p.authors.contains(&j.id) || j.member.is_some() {
                    1800
                } else {
                    21600
                };
                (j, seconds)
            })
    };
    let Some((j, seconds)) = next else {
        return Ok(false);
    };
    let items = pull(app, client, &j).await;
    let mut db = app.db()?;
    let policy = config::<Policy>(&db, POLICY)?;
    if policy.jobs(&db)?.iter().any(|v| v.id == j.id) {
        let inactive = items.as_ref().is_ok_and(|batch| {
            let entries = &batch.items;
            !entries.is_empty()
                && entries
                    .iter()
                    .all(|v| v.item.published_at > 0 && v.item.published_at < now() - 90 * 86400)
        });
        record(
            &mut db,
            &j,
            items,
            if inactive && seconds == 21600 {
                86400
            } else {
                seconds
            },
        )?
    }
    Ok(true)
}
pub async fn run(app: &App, client: &reqwest::Client) {
    loop {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Fan).await;
        for _ in 0..6 {
            if !app.busy.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Fan).await;
        let wait = match step(app, client).await {
            Ok(true) => 4,
            Ok(false) => 15,
            Err(_) => 60,
        };
        tokio::time::sleep(Duration::from_secs(wait)).await
    }
}
fn refresh(app: &App) -> Result<()> {
    let db = app.db()?;
    let now = now();
    if db.execute("INSERT INTO fan_refresh VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET stamp=?1 WHERE stamp<?1-300",[now]).map_err(error)?==0{return Err("刚刚已安排刷新，请稍后再试".into())}
    db.execute(
        "UPDATE fan_jobs SET due=0 WHERE attempt<?1-300 AND failures=0",
        [now],
    )
    .map_err(error)?;
    Ok(())
}
#[cfg(desktop)]
pub async fn api(ApiState(s): ApiState<Service>) -> Output<Value> {
    feed(&s.app).map(Json).map_err(rejected)
}
#[cfg(desktop)]
pub async fn settings_api(
    ApiState(s): ApiState<Service>,
    Json(policy): Json<Policy>,
) -> Output<()> {
    save_policy(&s.app, &policy).map(Json).map_err(rejected)
}
#[cfg(desktop)]
pub async fn refresh_api(ApiState(s): ApiState<Service>) -> Output<()> {
    refresh(&s.app).map(Json).map_err(rejected)
}

#[tauri::command]
pub fn fan_preferences(app: State<'_, Arc<App>>) -> Result<Value> {
    config(&*app.db()?, PERSONAL)
}
#[tauri::command]
pub async fn fan_save(app: State<'_, Arc<App>>, preferences: Value) -> Result<()> {
    if !preferences.is_object() || preferences.to_string().len() > 4_000_000 {
        return Err("二创偏好数据无效或过大".into());
    }
    let p: Policy = serde_json::from_value(preferences["policy"].clone()).map_err(error)?;
    p.validate()?;
    let db = app.db()?;
    let tx = db.unchecked_transaction().map_err(error)?;
    set_config(&tx, PERSONAL, &preferences)?;
    if app.collector.is_none() {
        set_config(&tx, POLICY, &p)?
    }
    tx.commit().map_err(error)
}
async fn sync_policy(app: &App) -> Result<()> {
    let Some(service) = &app.collector else {
        return Ok(());
    };
    let _guard = POLICY_SYNC.lock().await;
    let prefs: Value = config(&*app.db()?, PERSONAL)?;
    let Some(value) = prefs.get("policy") else {
        return Ok(());
    };
    let previous: Value = config(&*app.db()?, "fan_synced_policy")?;
    if value != &previous {
        service.post::<()>("fan/settings", value.clone()).await?;
        set_config(&*app.db()?, "fan_synced_policy", value)?;
    }
    Ok(())
}
pub async fn retry_policy(app: Arc<App>) {
    loop {
        let _ = sync_policy(&app).await;
        tokio::time::sleep(Duration::from_secs(20)).await
    }
}
#[tauri::command]
pub async fn fan_refresh(app: State<'_, Arc<App>>) -> Result<()> {
    match &app.collector {
        Some(service) => {
            sync_policy(&app).await?;
            service.post("fan/refresh", json!({})).await
        }
        None => refresh(&app),
    }
}
#[tauri::command]
pub async fn fan_data(app: State<'_, Arc<App>>) -> Result<Value> {
    read_feed(&app).await
}
pub(crate) async fn read_feed(app: &App) -> Result<Value> {
    let Some(service) = &app.collector else {
        return feed(app);
    };
    let outcome: Result<Value> = async {
        sync_policy(app).await?;
        service.get("fan").await
    }
    .await;
    match outcome {
        Ok(mut data) => {
            let at = data["at"].take();
            { let db = app.db()?;
              let tx=db.unchecked_transaction().map_err(error)?;
              set_config(&tx, CACHE, &data)?;
              set_config(&tx, "fan_cache_at", &at)?;
              tx.commit().map_err(error)?;
            }
            data["at"]=at;
            Ok(data)
        }
        Err(e) => {
            let mut old: Value = config(&*app.db()?, CACHE)?;
            if !old.is_object() {
                return Err(format!("二创采集服务暂不可用，请检查服务版本。{e}"));
            }
            if old["at"].is_null() {
                old["at"] = config::<Value>(&*app.db()?, "fan_cache_at")?;
            }
            old["connected"] = json!(false);
            Ok(old)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn x_members_follow_current_source_evidence() {
        let dir =
            std::env::temp_dir().join(format!("hb-x-members-{}-{}", std::process::id(), now()));
        std::fs::create_dir(&dir).unwrap();
        let app = App::open(dir.clone(), None).unwrap();
        let mut policy = Policy {
            enabled: true,
            sites: vec!["x".into()],
            authors: vec!["x:fan".into()],
            members: vec!["shirakami-fubuki".into(), "ookami-mio".into()],
            ..Default::default()
        };
        save_policy(&app, &policy).unwrap();
        let jobs = policy.jobs(&app.db().unwrap()).unwrap();
        let fubuki = jobs.iter().find(|j| j.name == "フブキCh").unwrap();
        let mio = jobs.iter().find(|j| j.name == "ミオかわいい").unwrap();
        let author = jobs.iter().find(|j| j.id == "x:fan").unwrap();
        let receive = |job: &Job, tags: &[&str]| {
            let post = json!({"id":"456","url":"https://x.com/fan/status/456","screenName":"fan",
                "createdAt":now()-100,"possiblySensitive":false,
                "displayText":format!("hololive 直播观后感 {}",tags.iter().map(|s|format!("#{s}")).collect::<Vec<_>>().join(" ")),
                "hashtags":tags.iter().map(|s|json!({"text":s})).collect::<Vec<_>>()});
            let data = json!({"props":{"pageProps":{"pageData":{"timeline":{"entry":[post]}}}}});
            let html = format!(r#"<script id="__NEXT_DATA__">{data}</script>"#);
            let items = parse::tweets(job, html.as_bytes(), &app.members).unwrap();
            assert_eq!(items.items.len(), 1);
            record(&mut app.db().unwrap(), job, Ok(items), 1800).unwrap();
        };
        let read = || {
            let result = feed(&app).unwrap();
            let works = result["works"].as_array().unwrap();
            assert_eq!(works.len(), 1);
            works[0].clone()
        };
        let both = ["フブキCh", "ミオかわいい"];
        receive(fubuki, &both);
        let first = read()["item"]["receivedAt"].clone();
        receive(mio, &both);
        receive(author, &["ミオかわいい"]);
        assert_eq!(read()["item"]["memberIds"], json!(["ookami-mio"]));
        receive(author, &both);
        assert_eq!(read()["item"]["memberIds"], json!(["ookami-mio"]));
        receive(fubuki, &both);
        assert_eq!(read()["item"]["memberIds"].as_array().unwrap().len(), 2);
        // Simulate a 0.6.2 record with a stale union and no structured hashtags.
        app.db()
            .unwrap()
            .execute(
                "UPDATE fan_items SET data=json_set(json_remove(data,'$.hashtags'),
             '$.item.memberIds',json_array('shirakami-fubuki','ookami-mio'),
             '$.item.summary','hololive #フブキChPlus #ミオかわいい')",
                [],
            )
            .unwrap();
        assert_eq!(read()["item"]["memberIds"], json!(["ookami-mio"]));
        receive(author, &both);
        policy.members.retain(|s| s == "ookami-mio");
        save_policy(&app, &policy).unwrap();
        assert_eq!(read()["item"]["memberIds"], json!(["ookami-mio"]));
        app.db()
            .unwrap()
            .execute(
                "UPDATE fan_matches SET checked=?1 WHERE source=?2",
                params![now() - 86400, mio.id],
            )
            .unwrap();
        let item = read();
        assert_eq!(item["item"]["memberIds"], json!([]));
        assert_eq!(item["item"]["receivedAt"], first);
        assert!(item["checked"].as_i64().unwrap() > now() - 10);
        policy.authors.clear();
        save_policy(&app, &policy).unwrap();
        assert_eq!(feed(&app).unwrap()["works"], json!([]));
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn weekly_keeps_only_live_evidence_and_respects_deletions() {
        let dir = std::env::temp_dir().join(format!("hb-week-{}-{}", std::process::id(), now()));
        std::fs::create_dir(&dir).unwrap();
        let app = App::open(dir.clone(), None).unwrap();
        let mut p = Policy {
            enabled: true,
            sites: vec!["x".into()],
            members: vec!["shirakami-fubuki".into()],
            authors: vec!["x:fan".into()],
            ..Default::default()
        };
        save_policy(&app, &p).unwrap();
        let jobs = p.jobs(&app.db().unwrap()).unwrap();
        let tag = jobs.iter().find(|j| j.member.is_some()).unwrap();
        let author = jobs.iter().find(|j| j.id == "x:fan").unwrap();
        let t = now();
        let parse = |job: &Job, post: Value| {
            let data = json!({"props":{"pageProps":{"pageData":{"timeline":{"entry":[post]}}}}});
            let html = format!(r#"<script id="__NEXT_DATA__">{data}</script>"#);
            parse::tweets(job, html.as_bytes(), &app.members).unwrap()
        };
        let receive = |job: &Job, post: &Value| {
            let batch = parse(job, post.clone());
            record(&mut app.db().unwrap(), job, Ok(batch), 1800).unwrap();
        };
        let post = json!({"id":"123","screenName":"fan","url":"https://x.com/fan/status/123",
            "createdAt":t-2*DAY,"displayText":"hololive 观后感 #フブキCh","possiblySensitive":false,
            "hashtags":[{"text":"フブキCh"}]});
        receive(tag, &post);
        let age = || {
            app.db()
                .unwrap()
                .execute_batch(
                    "UPDATE fan_items SET checked=unixepoch()-172799;
             UPDATE fan_matches SET checked=unixepoch()-172799;",
                )
                .unwrap()
        };
        age();
        // A failed pull and a missing search result must not revoke the evidence.
        record(&mut app.db().unwrap(), tag, Err("HTTP 503".into()), 1800).unwrap();
        record(&mut app.db().unwrap(), tag, Ok(Batch::default()), 1800).unwrap();
        let read = |time| feed_at(&app, time).unwrap();
        assert_eq!(read(t)["works"], json!([]));
        assert_eq!(read(t)["archive"][0]["item"]["id"], "x:123");
        assert_eq!(
            read(t + 5 * DAY - 1)["archive"].as_array().unwrap().len(),
            1
        );
        assert_eq!(read(t + 5 * DAY)["archive"], json!([]));
        assert!(has_post(&app.db().unwrap(), "x:123").unwrap());
        // An active author can refresh the post, never the tag's proof.
        receive(author, &post);
        assert_eq!(read(t)["works"][0]["item"]["memberIds"], json!([]));
        assert_eq!(
            read(t)["archive"][0]["item"]["memberIds"],
            json!(["shirakami-fubuki"])
        );
        let mut edited = post.clone();
        edited["hashtags"] = json!([]);
        edited["displayText"] = json!("hololive 今天的直播非常精彩！");
        receive(author, &edited);
        assert_eq!(read(t)["archive"], json!([]));
        age();
        p.authors.clear();
        save_policy(&app, &p).unwrap();
        assert_eq!(read(t)["archive"], json!([]));
        assert!(!has_post(&app.db().unwrap(), "x:123").unwrap());
        receive(tag, &post);
        age();
        assert_eq!(read(t)["archive"].as_array().unwrap().len(), 1);
        receive(tag, &json!({"deleted":true,"id":"123"}));
        receive(tag, &post); // stale search replay
        assert_eq!(read(t)["archive"], json!([]));
        assert_eq!(read(t)["works"], json!([]));
        assert_eq!(read(t)["unavailable"], json!(["x:123"]));
        assert!(!has_post(&app.db().unwrap(), "x:123").unwrap());
        let mut late = post.clone();
        late["id"] = json!("456");
        receive(tag, &json!({"deleted":true,"id":"456"}));
        receive(tag, &late);
        assert_eq!(read(t)["works"], json!([]));
        assert!(!has_post(&app.db().unwrap(), "x:456").unwrap());
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn disabled_subscriber_does_not_reappear_via_directory_or_other_feed() {
        let dir = std::env::temp_dir().join(format!("hb-fan-sub-{}-{}", std::process::id(), now()));
        std::fs::create_dir(&dir).unwrap();
        let app = App::open(dir.clone(), None).unwrap();
        let job = DIRECTORY.iter().find(|j| j.id.starts_with("bilibili:")).unwrap();
        let uid = job.id.strip_prefix("bilibili:").unwrap();
        let source = Source::new("biliVideo", None, "Test author", uid, "fan");
        let dynamic = Source::new("biliDynamic", None, "Test author", uid, "fan");
        let mut policy = Policy { enabled: true, sites: vec!["bilibili".into()], ..Default::default() };
        policy.custom.insert(job.id.clone(),"Test author".into());
        save_policy(&app, &policy).unwrap();
        {
            let mut db = app.db().unwrap();
            store::add_sources(&mut db, [source.clone(),dynamic].into_iter()).unwrap();
            let item = json!({"id":"bilibili:BV12abcdef99","platform":"bilibili","kind":"video",
                "title":"hololive clip","memberIds":[],"url":"https://www.bilibili.com/video/BV12abcdef99",
                "publisher":"Test author","summary":"","role":"fan","publishedAt":now(),"receivedAt":now()});
            db.execute("INSERT INTO activities VALUES(?1,?2,?2,?3)",
                params![item["id"].as_str().unwrap(),now(),item.to_string()]).unwrap();
        }
        assert_eq!(feed(&app).unwrap()["works"].as_array().unwrap().len(),1);
        store::set_source_enabled(&app.db().unwrap(), &source.id, false).unwrap();
        let data = feed(&app).unwrap();
        assert_eq!(data["works"],json!([]));
        assert!(!data["jobs"].as_array().unwrap().iter().any(|v|v["job"]["id"]==job.id));
        store::set_source_enabled(&app.db().unwrap(), &source.id, true).unwrap();
        assert_eq!(feed(&app).unwrap()["works"].as_array().unwrap().len(),1);
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn opt_in_job_limits_and_failure_retention() {
        let db = Connection::open_in_memory().unwrap();
        assert!(Policy::default().jobs(&db).unwrap().is_empty());
        assert!(DIRECTORY.len() >= 24);
        assert!(DIRECTORY.iter().all(|j| valid_id(&j.id)));
        assert!(!valid_id("bilibili:0/../private"));
        assert!(!valid_id("youtube:bad"));
        assert_eq!(TAGS.get("sakuramiko").unwrap(), "みこなま");
        let mut db = db;
        schema(&db).unwrap();
        let job = &DIRECTORY[0];
        record(&mut db, job, Ok(Batch::default()), 3600).unwrap();
        record(&mut db, job, Err("HTTP 503".into()), 3600).unwrap();
        assert_eq!(
            db.query_row(
                "SELECT ok,total,success IS NOT NULL FROM fan_jobs",
                [],
                |r| Ok((
                    r.get::<_, i32>(0)?,
                    r.get::<_, i32>(1)?,
                    r.get::<_, bool>(2)?
                ))
            )
            .unwrap(),
            (1, 2, true)
        )
    }
    #[tokio::test]
    #[ignore = "contacts public channel feeds and three public hashtags with a fresh local store"]
    async fn live_fan_sources() {
        let dir =
            std::env::temp_dir().join(format!("hb-fan-smoke-{}-{}", std::process::id(), now()));
        std::fs::create_dir(&dir).unwrap();
        let app = App::open(dir.clone(), None).unwrap();
        let p = Policy {
            enabled: true,
            sites: vec!["bilibili".into(), "youtube".into(), "x".into()],
            members: vec![
                "sakuramiko".into(),
                "ookami-mio".into(),
                "shirakami-fubuki".into(),
            ],
            ..Default::default()
        };
        save_policy(&app, &p).unwrap();
        let jobs = p.jobs(&app.db().unwrap()).unwrap();
        let client = crate::http_client().unwrap();
        let mut received = HashSet::new();
        for job in jobs.iter().filter(|j| j.member.is_some()).chain(
            ["youtube:", "bilibili:"]
                .into_iter()
                .filter_map(|platform| jobs.iter().find(|j| j.id.starts_with(platform))),
        ) {
            let result = pull(&app, &client, job).await;
            println!("{} {:?}", job.id, result.as_ref().map(|v| v.items.len()));
            if let Ok(items) = &result {
                for e in &items.items {
                    received.insert(e.item.platform.clone());
                }
            }
            record(&mut app.db().unwrap(), job, result, 1800).unwrap();
            tokio::time::sleep(Duration::from_secs(4)).await;
        }
        let data = feed(&app).unwrap();
        println!("{} indexed items", data["works"].as_array().unwrap().len());
        assert!(store::timeline(&app.db().unwrap()).unwrap().is_empty());
        save_policy(&app, &Policy::default()).unwrap();
        assert_eq!(feed(&app).unwrap()["works"], json!([]));
        drop(app);
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(received.len(), 3);
    }
    #[test]
    #[ignore = "uses an isolated test directory with copies of public feeds and historical records"]
    fn fan_private_probe() {
        let dir = std::path::PathBuf::from(std::env::var("HB_FAN_TEST").unwrap());
        assert!(dir.join("fixtures").is_dir() && dir.join(".isolated").exists());
        let app = App::open(dir.clone(), None).unwrap();
        let feeds = dir.join("fixtures");
        let policy = Policy {
            enabled: true,
            sites: vec!["bilibili".into(), "youtube".into(), "x".into()],
            members: vec![
                "sakuramiko".into(),
                "ookami-mio".into(),
                "shirakami-fubuki".into(),
            ],
            ..Default::default()
        };
        save_policy(&app, &policy).unwrap();
        let jobs = policy.jobs(&app.db().unwrap()).unwrap();
        for job in jobs {
            let key = job
                .member
                .as_deref()
                .unwrap_or_else(|| job.id.split_once(':').unwrap().1);
            if let Ok(bytes) = std::fs::read(feeds.join(key)) {
                let items = if job.member.is_some() {
                    parse::tweets(&job, &bytes, &app.members)
                } else {
                    parse::from_feed(&job, &bytes, &app.members).map(Batch::from)
                };
                println!(
                    "{} {:?}",
                    job.id,
                    items.as_ref().map(|e| (
                        e.items.len(),
                        e.items.iter().filter(|it| !it.links.is_empty()).count()
                    ))
                );
                record(&mut app.db().unwrap(), &job, items, 1800).unwrap()
            }
        }
        let feed = feed(&app).unwrap();
        let items = feed["works"].as_array().unwrap();
        println!(
            "{} works, {} matches",
            items.len(),
            feed["origins"].as_object().unwrap().len()
        );
        assert!(items.len() > 100);
        assert!(items
            .iter()
            .any(|a| a["item"]["id"] == "bilibili:BV1VbUnz9EZZ"
                && a["links"].as_array().unwrap().len() == 3));
        std::fs::write(dir.join("feed.json"), serde_json::to_vec(&feed).unwrap()).unwrap()
    }
}
