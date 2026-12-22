// Collection is shared. Image bytes and downloads remain on the viewing device.
pub mod images;
mod sources;
#[cfg(desktop)]
use crate::collector::{rejected, success, Output, Service};
use crate::{
    model::{now, Member},
    store,
    workspace::error,
    App,
};
#[cfg(desktop)]
use axum::{extract::State as ApiState, Json};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, LazyLock},
    time::Duration,
};
use tauri::State;
type Result<T> = std::result::Result<T, String>;

pub fn schema(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch("CREATE TABLE IF NOT EXISTS art_items(id TEXT PRIMARY KEY,data TEXT NOT NULL,saved_at INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS art_matches(member TEXT,source TEXT,tag TEXT,id TEXT REFERENCES art_items(id) ON DELETE CASCADE,
            published INTEGER,PRIMARY KEY(member,source,id));
        CREATE INDEX IF NOT EXISTS art_matches_id ON art_matches(id);
        CREATE TABLE IF NOT EXISTS art_preferences(member TEXT PRIMARY KEY, hashtag TEXT,pixiv TEXT);
        CREATE TABLE IF NOT EXISTS art_sync(member TEXT,source TEXT,tag TEXT,checked INTEGER,success INTEGER,next_try INTEGER,
            page INTEGER,issue TEXT,PRIMARY KEY(member,source));
        CREATE TABLE IF NOT EXISTS art_cache(id TEXT PRIMARY KEY,data TEXT NOT NULL);")
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Match {
    member: String,
    tag: String,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct Work {
    id: String,
    source: String,
    title: String,
    author: String,
    url: String,
    published: i64,
    images: Vec<String>,
    pages: usize,
    matches: Vec<Match>,
    saved_at: i64,
}
#[derive(Serialize, Deserialize, Debug)]
struct Health {
    source: String,
    success: Option<i64>,
    issue: Option<String>,
    count: i64,
}
#[derive(Serialize, Deserialize, Debug)]
struct Profile {
    member: String,
    hashtag: String,
    pixiv: String,
    status: Vec<Health>,
}
impl Profile {
    fn tag(&self, source: &str) -> &str {
        if source == "pixiv" {
            &self.pixiv
        } else {
            &self.hashtag
        }
    }
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Gallery {
    connected: bool,
    profiles: Vec<Profile>,
    works: Vec<Work>,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Edit {
    Save {
        id: String,
        saved: bool,
    },
    Tags {
        member: String,
        hashtag: String,
        pixiv: String,
    },
    Reset {
        member: String,
    },
}
static TAGS: LazyLock<BTreeMap<String, String>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../art-tags.json")).unwrap());
pub(crate) fn valid_saved_work(id: &str, value: &serde_json::Value) -> bool {
    serde_json::from_value::<Work>(value.clone()).is_ok_and(|w| w.id == id
        && sources::PLATFORMS.contains(&w.source.as_str()) && w.url.starts_with("https://")
        && !w.images.is_empty() && w.images.iter().all(|u| sources::valid_image(u)))
}

fn profiles(db: &Connection, members: &[Member]) -> Result<Vec<Profile>> {
    let settings = store::settings(db)?;
    let all = store::all_members(db, members)?;
    let mut profiles = vec![];
    for id in settings.favorites {
        let Some(member) = all.iter().find(|m| m.id == id) else {
            continue;
        };
        let custom: Option<(String, String)> = db
            .query_row(
                "SELECT hashtag,pixiv FROM art_preferences WHERE member=?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(error)?;
        let (hashtag, pixiv) = custom.unwrap_or_else(|| {
            let pixiv = match id.as_str() {
                "custom:youtube:UC4YaOt1yT-ZeyB0OmxHgolA" => "キズナアイ",
                "custom:bilibili:3546663811549900" => "伊莫可",
                _ if id.starts_with("custom:") || member.group == "官方" => "",
                _ => &member.japanese,
            };
            (TAGS.get(&id).cloned().unwrap_or_default(), pixiv.to_owned())
        });
        profiles.push(Profile {
            member: id,
            hashtag,
            pixiv,
            status: vec![],
        });
    }
    Ok(profiles)
}
fn feed(db: &Connection, members: &[Member]) -> Result<Gallery> {
    let mut profiles = profiles(db, members)?;
    let mut q = db
        .prepare("SELECT success,issue FROM art_sync WHERE member=?1 AND source=?2 AND tag=?3")
        .map_err(error)?;
    for p in &mut profiles {
        for source in sources::PLATFORMS {
            let tag = p.tag(source);
            if tag.is_empty() {
                continue;
            }
            let args = params![p.member, source, tag];
            let (success, issue) = q
                .query_row(args, |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()
                .map_err(error)?
                .unwrap_or_default();
            let count = db
                .query_row(
                    "SELECT count(*) FROM art_matches WHERE member=?1 AND source=?2 AND tag=?3",
                    args,
                    |r| r.get(0),
                )
                .map_err(error)?;
            p.status.push(Health {
                source: source.into(),
                success,
                issue,
                count,
            });
        }
    }
    let mut works = BTreeMap::new();
    let mut q=db.prepare("SELECT i.id,i.data,i.saved_at,m.member,m.tag FROM art_items i LEFT JOIN art_matches m ON i.id=m.id
         WHERE i.saved_at>0 OR m.member IN (SELECT value FROM json_each((SELECT data FROM config WHERE key='settings'),'$.favorites')) ORDER BY i.id,m.member").map_err(error)?;
    let mut rows = q.query([]).map_err(error)?;
    while let Some(row) = rows.next().map_err(error)? {
        let id: String = row.get(0).map_err(error)?;
        let item = match works.entry(id) {
            std::collections::btree_map::Entry::Occupied(v) => v.into_mut(),
            std::collections::btree_map::Entry::Vacant(v) => {
                let mut w: Work = serde_json::from_str(&row.get::<_, String>(1).map_err(error)?)
                    .map_err(error)?;
                w.saved_at = row.get(2).map_err(error)?;
                v.insert(w)
            }
        };
        if let Some(member) = row.get::<_, Option<String>>(3).map_err(error)? {
            let tag: String = row.get(4).map_err(error)?;
            if item.saved_at > 0
                || profiles
                    .iter()
                    .any(|p| p.member == member && p.tag(&item.source) == tag)
            {
                item.matches.push(Match { member, tag });
            }
        }
    }
    Ok(Gallery {
        profiles,
        works: works
            .into_values()
            .filter(|w| w.saved_at > 0 || !w.matches.is_empty())
            .collect(),
        connected: true,
    })
}
fn edit(db: &mut Connection, action: Edit) -> Result<()> {
    let tx = db.transaction().map_err(error)?;
    match action {
        Edit::Save { id, saved } => {
            let n = tx
                .execute(
                    "UPDATE art_items SET saved_at=?1 WHERE id=?2",
                    params![if saved { now() } else { 0 }, id],
                )
                .map_err(error)?;
            if n == 0 {
                return Err("画作已更新，请刷新后再试".into());
            }
        }
        Edit::Tags { ref member, .. } | Edit::Reset { ref member } => {
            if !store::settings(&tx)?.favorites.contains(member) {
                return Err("请先将成员加入我推".into());
            }
            if let Edit::Tags {
                ref hashtag,
                ref pixiv,
                ..
            } = action
            {
                let hashtag = hashtag.trim().trim_start_matches(['#', '＃']);
                let pixiv = pixiv.trim().trim_start_matches(['#', '＃']);
                if [hashtag, pixiv]
                    .iter()
                    .any(|s| s.chars().count() > 50 || s.chars().any(char::is_control))
                    || !hashtag
                        .chars()
                        .all(|c| c.is_alphanumeric() || c == '_' || c == '々')
                    || (!hashtag.is_empty() && hashtag.chars().count() < 2)
                    || (!pixiv.is_empty() && pixiv.chars().count() < 2)
                {
                    return Err("请填写准确的成员标签，话题不含空格，每项 2 至 50 个字符".into());
                }
                tx.execute(
                    "INSERT OR REPLACE INTO art_preferences VALUES(?1,?2,?3)",
                    params![member, hashtag, pixiv],
                )
                .map_err(error)?;
            } else {
                tx.execute("DELETE FROM art_preferences WHERE member=?1", [member])
                    .map_err(error)?;
            }
            tx.execute("DELETE FROM art_sync WHERE member=?1", [member])
                .map_err(error)?;
            tx.execute("DELETE FROM art_matches WHERE member=?1 AND id IN (SELECT id FROM art_items WHERE saved_at=0)",[member]).map_err(error)?;
        }
    }
    tx.commit().map_err(error)
}
struct Job {
    member: String,
    source: &'static str,
    tag: String,
    page: i64,
}
fn next_jobs(db: &Connection, members: &[Member], stamp: i64) -> Result<Vec<Job>> {
    let mut out = vec![];
    // Respect shared limits across members, including after a service restart.
    let mut blocked = BTreeSet::new();
    for source in sources::PLATFORMS {
        let gap = if source == "misskey" { 16 } else { 4 };
        let cooling: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM art_sync WHERE source=?1 AND
             (checked > ?2-?3 OR (issue LIKE '%429%' AND checked > ?2-90)))",
                params![source, stamp, gap],
                |r| r.get(0),
            )
            .map_err(error)?;
        if cooling {
            blocked.insert(source);
        }
    }
    for p in profiles(db, members)? {
        for source in sources::PLATFORMS {
            if blocked.contains(source) {
                continue;
            }
            let tag = p.tag(source);
            if tag.is_empty() {
                continue;
            }
            let (due, page) = db
                .query_row(
                    "SELECT next_try,page FROM art_sync WHERE member=?1 AND source=?2 AND tag=?3",
                    params![p.member, source, tag],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
                )
                .optional()
                .map_err(error)?
                .unwrap_or((0, 1));
            if due <= stamp {
                out.push((
                    due,
                    Job {
                        member: p.member.clone(),
                        source,
                        tag: tag.into(),
                        page,
                    },
                ))
            }
        }
    }
    out.sort_by_key(|x| x.0);
    let mut selected = BTreeSet::new();
    Ok(out
        .into_iter()
        .filter_map(|(_, j)| selected.insert(j.source).then_some(j))
        .collect())
}
fn save(
    db: &mut Connection,
    members: &[Member],
    job: &Job,
    result: Result<Vec<Work>>,
    stamp: i64,
) -> Result<()> {
    if !profiles(db, members)?
        .iter()
        .any(|p| p.member == job.member && p.tag(job.source) == job.tag)
    {
        return Ok(());
    }
    let tx = db.transaction().map_err(error)?;
    let mut page = job.page;
    let (issue, delay) = match result {
        Ok(items) => {
            if job.source == "pixiv" {
                page = if items.is_empty() || page >= 3 {
                    1
                } else {
                    page + 1
                };
            }
            for item in items {
                tx.execute("INSERT INTO art_items(id,data) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
                    params![item.id,serde_json::to_string(&item).map_err(error)?]).map_err(error)?;
                tx.execute(
                    "INSERT OR REPLACE INTO art_matches VALUES(?1,?2,?3,?4,?5)",
                    params![job.member, job.source, job.tag, item.id, item.published],
                )
                .map_err(error)?;
            }
            tx.execute("DELETE FROM art_matches WHERE member=?1 AND source=?2 AND id IN
                (SELECT m.id FROM art_matches m JOIN art_items i ON i.id=m.id WHERE m.member=?1 AND m.source=?2 AND i.saved_at=0 ORDER BY m.published DESC LIMIT -1 OFFSET 120)",params![job.member,job.source]).map_err(error)?;
            tx.execute("DELETE FROM art_items WHERE saved_at=0 AND NOT EXISTS(SELECT 1 FROM art_matches m WHERE m.id=art_items.id)",[]).map_err(error)?;
            (None, 1800)
        }
        Err(msg) => {
            let delay = if msg.contains("429") || msg.contains("403") {
                3600
            } else {
                300
            };
            (Some(msg), delay)
        }
    };
    tx.execute("INSERT INTO art_sync VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
       ON CONFLICT(member,source) DO UPDATE SET tag=excluded.tag,checked=excluded.checked,success=coalesce(excluded.success,art_sync.success),
       next_try=excluded.next_try,page=excluded.page,issue=excluded.issue",
       params![job.member,job.source,job.tag,stamp,issue.is_none().then_some(stamp),stamp+delay,page,issue]).map_err(error)?;
    tx.commit().map_err(error)
}
async fn harvest(app: &App, client: &reqwest::Client) -> Result<bool> {
    use futures_util::{stream, StreamExt};
    let jobs = next_jobs(&*app.db()?, &app.members, now())?;
    let busy = !jobs.is_empty();
    let mut results = stream::iter(jobs)
        .map(|job| async move {
            let r = sources::search(client, job.source, &job.tag, job.page).await;
            (job, r)
        })
        .buffer_unordered(3);
    while let Some((job, r)) = results.next().await {
        save(&mut *app.db()?, &app.members, &job, r, now())?;
    }
    Ok(busy)
}
pub async fn run(app: &App, client: &reqwest::Client) {
    loop {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Art).await;
        let busy = harvest(app, client).await.unwrap_or_else(|e| {
            eprintln!("画册同步失败 · {e}");
            false
        });
        tokio::select! {
            _=tokio::time::sleep(Duration::from_secs(if busy{4}else{9}))=>(),
            _=app.gallery_wake.notified()=>()
        }
    }
}
#[cfg(desktop)]
pub async fn api(ApiState(s): ApiState<Service>) -> Output<Gallery> {
    success(feed(&*s.app.db().map_err(rejected)?, &s.app.members))
}
#[cfg(desktop)]
pub async fn write_api(ApiState(s): ApiState<Service>, Json(change): Json<Edit>) -> Output<()> {
    edit(&mut *s.app.db().map_err(rejected)?, change).map_err(rejected)?;
    s.app.gallery_wake.notify_one();
    success(Ok(()))
}
fn cache(db: &mut Connection, g: &Gallery) -> Result<()> {
    let tx = db.transaction().map_err(error)?;
    // Cache the overview and use a separate ID lookup so image requests never accept arbitrary URLs.
    let ids: Vec<_> = g.works.iter().map(|w| &w.id).collect();
    tx.execute(
        "DELETE FROM art_cache WHERE id NOT IN (SELECT value FROM json_each(?1))",
        [serde_json::to_string(&ids).map_err(error)?],
    )
    .map_err(error)?;
    {
        let mut q = tx
            .prepare("INSERT INTO art_cache VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data WHERE data!=excluded.data")
            .map_err(error)?;
        for w in &g.works {
            q.execute(params![w.id, serde_json::to_string(w).map_err(error)?])
                .map_err(error)?;
        }
    }
    tx.execute("INSERT INTO config VALUES('art_profiles',?1) ON CONFLICT(key) DO UPDATE SET data=excluded.data WHERE data!=excluded.data", [serde_json::to_string(&g.profiles).map_err(error)?]).map_err(error)?;
    tx.commit().map_err(error)
}
fn cached(db: &Connection) -> Result<Gallery> {
    let profiles: Vec<Profile> = crate::workspace::config(db, "art_profiles")?;
    let mut q = db.prepare("SELECT data FROM art_cache").map_err(error)?;
    let rows = q.query_map([], |r| r.get::<_, String>(0)).map_err(error)?;
    let works = rows
        .map(|r| serde_json::from_str(&r.map_err(error)?).map_err(error))
        .collect::<Result<_>>()?;
    Ok(Gallery {
        profiles,
        works,
        connected: false,
    })
}
#[tauri::command]
pub async fn art_feed(app: State<'_, Arc<App>>) -> Result<Gallery> {
    let gallery = if let Some(c) = &app.collector {
        match c.get::<Gallery>("art").await {
            Ok(g) => g,
            Err(e) => {
                let offline = cached(&*app.db()?)?;
                return if offline.profiles.is_empty() && offline.works.is_empty() {
                    Err(e)
                } else {
                    Ok(offline)
                };
            }
        }
    } else {
        feed(&*app.db()?, &app.members)?
    };
    cache(&mut *app.db()?, &gallery)?;
    Ok(gallery)
}
#[tauri::command]
pub async fn art_edit(app: State<'_, Arc<App>>, change: Edit) -> Result<()> {
    let bookmark = match &change {
        Edit::Save { id, saved } => Some((id.clone(), if *saved { now() } else { 0 })),
        _ => None,
    };
    if let Some(c) = &app.collector {
        c.post::<()>("art", serde_json::to_value(&change).map_err(error)?)
            .await?;
    } else {
        edit(&mut *app.db()?, change)?;
        app.gallery_wake.notify_one();
    }
    if let Some((id, stamp)) = bookmark {
        app.db()?
            .execute(
                "UPDATE art_cache SET data=json_set(data,'$.savedAt',?1) WHERE id=?2",
                params![stamp, id],
            )
            .map_err(error)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    #[test]
    fn favorites_and_bookmarks_are_independent_and_cache_works_offline() {
        let members: Vec<Member> = serde_json::from_str(include_str!("../members.json")).unwrap();
        let mut db = store::open(Path::new(":memory:"), &members).unwrap();
        let mut settings = store::settings(&db).unwrap();
        settings.favorites = vec!["shirakami-fubuki".into(), "ookami-mio".into()];
        store::save_settings(&mut db, &settings, &members).unwrap();
        let t = now();
        let work = Work {
            id: "x:1".into(),
            source: "x".into(),
            author: "@artist".into(),
            url: "https://x.com/artist/status/1".into(),
            title: "test".into(),
            pages: 1,
            images: vec![],
            matches: vec![],
            published: t - 10,
            saved_at: 0,
        };
        for p in profiles(&db, &members).unwrap() {
            let job = Job {
                member: p.member,
                source: "x",
                tag: p.hashtag,
                page: 1,
            };
            save(&mut db, &members, &job, Ok(vec![work.clone()]), t).unwrap();
        }
        let g = feed(&db, &members).unwrap();
        assert_eq!(g.works.len(), 1);
        assert_eq!(g.works[0].matches.len(), 2);
        cache(&mut db, &g).unwrap();
        let offline = cached(&db).unwrap();
        assert!(!offline.connected);
        assert_eq!(offline.works.len(), 1);
        edit(
            &mut db,
            Edit::Save {
                id: work.id.clone(),
                saved: true,
            },
        )
        .unwrap();
        settings.favorites.clear();
        store::save_settings(&mut db, &settings, &members).unwrap();
        let saved = feed(&db, &members).unwrap();
        assert!(saved.profiles.is_empty());
        assert!(saved.works[0].saved_at > 0);
        edit(
            &mut db,
            Edit::Save {
                id: work.id.clone(),
                saved: false,
            },
        )
        .unwrap();
        let g = feed(&db, &members).unwrap();
        assert!(g.works.is_empty());
        cache(&mut db, &g).unwrap();
        assert!(cached(&db).unwrap().works.is_empty());
    }
    #[test]
    fn tags_refresh_without_accepting_old_requests_or_hammering_limits() {
        let members: Vec<Member> = serde_json::from_str(include_str!("../members.json")).unwrap();
        let mut db = store::open(Path::new(":memory:"), &members).unwrap();
        let mut settings = store::settings(&db).unwrap();
        settings.favorites = vec!["shirakami-fubuki".into(), "ookami-mio".into()];
        store::save_settings(&mut db, &settings, &members).unwrap();
        let t = now();
        let jobs = next_jobs(&db, &members, t).unwrap();
        let job = jobs.iter().find(|j| j.source == "misskey").unwrap();
        save(&mut db, &members, job, Err("HTTP 429".into()), t).unwrap();
        assert!(next_jobs(&db, &members, t + 30)
            .unwrap()
            .iter()
            .all(|j| j.source != "misskey"));
        assert!(next_jobs(&db, &members, t + 95)
            .unwrap()
            .iter()
            .any(|j| j.source == "misskey"));
        edit(
            &mut db,
            Edit::Tags {
                member: job.member.clone(),
                hashtag: "#NewTag".into(),
                pixiv: "".into(),
            },
        )
        .unwrap();
        save(&mut db, &members, job, Ok(vec![]), t + 1).unwrap();
        let g = feed(&db, &members).unwrap();
        let p = g.profiles.iter().find(|p| p.member == job.member).unwrap();
        assert_eq!(p.hashtag, "NewTag");
        assert_eq!(p.status.len(), 2);
        assert!(p.status.iter().all(|s| s.success.is_none()));
    }
}
