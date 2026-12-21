mod discovery;
use crate::{
    model::{now, Activity},
    native, provider, App,
};
use chrono::{DateTime, FixedOffset, NaiveDate};
pub use discovery::supplemental_loop;
use futures_util::{stream, StreamExt};
use rusqlite::{params, Connection, OptionalExtension};
use scraper::{Html, Selector};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::Duration,
};
use tauri::State;
use url::Url;

type Result<T> = std::result::Result<T, String>;
const SITE: &str = "https://hololive.hololivepro.com";
const POLL: u64 = 30 * 60;
const INDEXES: [&str; 4] = ["/news/", "/en/news/", "/events/", "/en/events/"];

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}
fn encode<T: Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(err)
}
fn decode<T: DeserializeOwned>(value: &str) -> Result<T> {
    serde_json::from_str(value).map_err(err)
}
fn json_rows<T: DeserializeOwned>(db: &Connection, sql: &str) -> Result<Vec<T>> {
    let mut stmt = db.prepare(sql).map_err(err)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(err)?;
    rows.map(|row| decode(&row.map_err(err)?)).collect()
}

pub fn schema(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS projects (id TEXT PRIMARY KEY, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS project_sources (
             url TEXT PRIMARY KEY, data TEXT NOT NULL, reviewed TEXT, project_id TEXT REFERENCES projects(id),
             scanned_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS project_follows (
             project_id TEXT NOT NULL, session_id TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY(project_id,session_id)
         );
         CREATE TABLE IF NOT EXISTS project_alerts (id TEXT PRIMARY KEY, at INTEGER NOT NULL, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS project_tracked_sources (url TEXT PRIMARY KEY, project_id TEXT NOT NULL REFERENCES projects(id));
         CREATE TABLE IF NOT EXISTS project_stream_checks (id TEXT PRIMARY KEY, checked_at INTEGER NOT NULL, data TEXT);
         CREATE TABLE IF NOT EXISTS project_posts (id TEXT PRIMARY KEY, published INTEGER NOT NULL, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS project_handles (account TEXT PRIMARY KEY, next_poll INTEGER NOT NULL, last_success INTEGER, failures INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS project_feed_health (key TEXT PRIMARY KEY, data TEXT NOT NULL);"
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Start,
    Ticket,
    Archive,
    Sale,
}
impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Start => "开演",
            Self::Ticket => "购票截止",
            Self::Archive => "回放截止",
            Self::Sale => "预售截止",
        }
    }
    fn lead(self) -> i64 {
        if self == Self::Start {
            1800
        } else {
            86400
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct When {
    pub day: String,
    #[serde(default)]
    pub time: String,
    #[serde(default)]
    pub offset: String,
}
impl When {
    fn timestamp(&self) -> Option<i64> {
        if self.time.is_empty() {
            return None;
        }
        DateTime::<FixedOffset>::parse_from_rfc3339(&format!(
            "{}T{}:00{}",
            self.day, self.time, self.offset
        ))
        .ok()
        .map(|date| date.timestamp())
    }
    fn validate(&self) -> Result<()> {
        if self.day.is_empty() && self.time.is_empty() {
            return Ok(());
        }
        let date = NaiveDate::parse_from_str(&self.day, "%Y-%m-%d").map_err(|_| "日期格式无效")?;
        if date.to_string() != self.day || (!self.time.is_empty() && self.timestamp().is_none()) {
            return Err("请填写有效日期、时间和时区，例如 +09:00".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Stream {
    title: String,
    url: String,
    #[serde(default)]
    member_id: String,
    #[serde(default)]
    replay: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    id: String,
    title: String,
    when: When,
    status: String,
    #[serde(default)]
    participants: Vec<String>,
    #[serde(default)]
    streams: Vec<Stream>,
    #[serde(default)]
    source_url: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Deadline {
    id: String,
    title: String,
    kind: Kind,
    when: When,
    #[serde(default)]
    url: String,
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    source_url: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub title: String,
    category: String,
    #[serde(default)]
    section: String,
    #[serde(default)]
    live_until: i64,
    #[serde(default)]
    listed_until: i64,
    #[serde(default)]
    official_listed_until: i64,
    #[serde(default)]
    talents: Vec<String>,
    organizer: String,
    summary: String,
    cover: String,
    featured: bool,
    status: String,
    official_url: String,
    #[serde(default)]
    sources: Vec<String>,
    #[serde(default)]
    sessions: Vec<Session>,
    #[serde(default)]
    deadlines: Vec<Deadline>,
    #[serde(default)]
    pending_sources: Vec<String>,
    #[serde(default)]
    changes: Vec<Change>,
    #[serde(default)]
    updated_at: i64,
    #[serde(default)]
    revision: u64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Change {
    at: i64,
    note: String,
    url: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgendaNode {
    project_id: String,
    session_id: String,
    id: String,
    title: String,
    kind: Kind,
    when: When,
    url: String,
    status: String,
    pending: bool,
}
impl Project {
    fn agenda(&self) -> Vec<AgendaNode> {
        let pending = |source: &str| {
            if source.is_empty() {
                !self.pending_sources.is_empty()
            } else {
                self.pending_sources.iter().any(|url| url == source)
            }
        };
        let status = |status: &str| {
            if self.status == "scheduled" {
                status.to_owned()
            } else {
                self.status.clone()
            }
        };
        self.sessions
            .iter()
            .map(|item| AgendaNode {
                project_id: self.id.clone(),
                session_id: item.id.clone(),
                id: item.id.clone(),
                title: item.title.clone(),
                kind: Kind::Start,
                when: item.when.clone(),
                url: item
                    .streams
                    .first()
                    .map(|link| link.url.clone())
                    .unwrap_or_default(),
                status: status(&item.status),
                pending: pending(&item.source_url),
            })
            .chain(self.deadlines.iter().map(|item| {
                AgendaNode {
                    project_id: self.id.clone(),
                    session_id: item.session_id.clone(),
                    id: item.id.clone(),
                    title: item.title.clone(),
                    kind: item.kind,
                    when: item.when.clone(),
                    url: item.url.clone(),
                    status: status(
                        self.sessions
                            .iter()
                            .find(|session| session.id == item.session_id)
                            .map(|session| session.status.as_str())
                            .unwrap_or("scheduled"),
                    ),
                    pending: pending(&item.source_url),
                }
            }))
            .collect()
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Follow {
    project_id: String,
    session_id: String,
    kinds: Vec<Kind>,
    #[serde(default)]
    muted_sale_stores: Vec<String>,
    desktop: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Article {
    url: String,
    title: String,
    text: String,
    cover: String,
    checked_at: i64,
    #[serde(default)]
    related: Vec<String>,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    article: Article,
    previous: Option<Article>,
    draft: Project,
    project_id: Option<String>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Health {
    #[serde(default)]
    pages_read: usize,
    #[serde(default)]
    documents_read: usize,
    last_success: Option<i64>,
    last_attempt: Option<i64>,
    error: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    pub id: String,
    pub project_id: String,
    pub session_id: String,
    pub title: String,
    pub message: String,
    at: i64,
    node_id: String,
    deadline: i64,
    read: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Data {
    projects: Vec<Project>,
    agenda: Vec<AgendaNode>,
    follows: Vec<Follow>,
    alerts: Vec<Alert>,
    activities: Vec<Activity>,
    health: Health,
    #[serde(default)]
    shop: discovery::ShopHealth,
    #[serde(default)]
    extra_x: i64,
    #[serde(default)]
    review_count: usize,
    connected: bool,
}

fn get_project(db: &Connection, id: &str) -> Result<Option<Project>> {
    let data: Option<String> = db
        .query_row("SELECT data FROM projects WHERE id=?1", [id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(err)?;
    data.as_deref().map(decode).transpose()
}
fn projects(db: &Connection) -> Result<Vec<Project>> {
    let mut projects: Vec<Project> = json_rows(db, "SELECT data FROM projects ORDER BY id")?;
    let mut query = db.prepare(
        "SELECT project_id,url FROM project_sources WHERE project_id IS NOT NULL AND (reviewed IS NULL OR json_remove(data,'$.checkedAt') != json_remove(reviewed,'$.checkedAt'))"
    ).map_err(err)?;
    let rows = query
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(err)?;
    let mut pending = BTreeMap::<String, Vec<String>>::new();
    for row in rows {
        let (project, url) = row.map_err(err)?;
        pending.entry(project).or_default().push(url);
    }
    for project in &mut projects {
        discovery::classify(project);
        project.pending_sources = pending.remove(&project.id).unwrap_or_default();
    }
    Ok(projects)
}
fn follows(db: &Connection) -> Result<Vec<Follow>> {
    json_rows(
        db,
        "SELECT data FROM project_follows ORDER BY project_id,session_id",
    )
}
fn health(db: &Connection) -> Result<Health> {
    let state: Option<String> = db
        .query_row(
            "SELECT data FROM project_feed_health WHERE key = 'official'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(err)?;
    state
        .as_deref()
        .map(decode)
        .transpose()
        .map(Option::unwrap_or_default)
}
fn save_health(db: &Connection, state: &Health) -> Result<()> {
    db.execute("INSERT INTO project_feed_health VALUES('official',?1) ON CONFLICT(key) DO UPDATE SET data=excluded.data", [encode(state)?]).map_err(err)?;
    Ok(())
}

fn same_article(left: &Article, right: &Article) -> bool {
    left.title == right.title
        && left.text == right.text
        && left.cover == right.cover
        && left.related == right.related
}
fn canonical_official(url: &Url) -> Option<String> {
    if url.scheme() != "https" || url.host_str() != Some("hololive.hololivepro.com") {
        return None;
    }
    let path = url.path().trim_matches('/');
    let path = path
        .strip_prefix("en/")
        .or_else(|| path.strip_prefix("id/"))
        .unwrap_or(path);
    let (section, slug) = path.split_once('/')?;
    if !matches!(section, "news" | "events")
        || slug.is_empty()
        || !slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    if matches!(slug, "archive" | "shoptyo" | "shopumeda" | "shopharajuku")
        || slug.starts_with("popup")
    {
        return None;
    }
    Some(format!("{SITE}{}/", url.path().trim_end_matches('/')))
}
fn allowed_link(value: &str) -> bool {
    Url::parse(value).is_ok_and(|url| {
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
    })
}
fn monitored_link(value: &str) -> bool {
    allowed_link(value)
        && Url::parse(value).is_ok_and(|url| {
            url.port().is_none()
                && url
                    .host_str()
                    .is_some_and(|host| host.ends_with(".hololivepro.com"))
        })
}
fn article_urls(body: &str, base: &Url) -> Option<Vec<String>> {
    let document = Html::parse_document(body);
    let links = Selector::parse(if base.path().ends_with("/events/") {
        ".event_list a[href]"
    } else {
        ".news_list a[href]"
    })
    .unwrap();
    document.select(&links).next()?;
    let mut unique = BTreeSet::new();
    Some(
        document
            .select(&links)
            .filter_map(|anchor| base.join(anchor.value().attr("href")?).ok())
            .filter_map(|url| canonical_official(&url))
            .filter(|url| unique.insert(url.clone()))
            .take(25)
            .collect(),
    )
}
// Follow only the next numbered page of the same official section.
fn next_index(body: &str, base: &Url, number: usize) -> Option<Url> {
    let document = Html::parse_document(body);
    let links = Selector::parse("#pagination a.next[href]").unwrap();
    document.select(&links).find_map(|a| {
        let url = base.join(a.value().attr("href")?).ok()?;
        (url.origin() == base.origin()
            && url.path() == base.path()
            && url.query()? == format!("paged={number}"))
        .then_some(url)
    })
}
fn parse_article(body: &str, url: &str, stamp: i64) -> Result<Article> {
    let document = Html::parse_document(body);
    let base = Url::parse(url).map_err(err)?;
    let title = Selector::parse("meta[property='og:title']").unwrap();
    let cover = Selector::parse("meta[property='og:image']").unwrap();
    let content = Selector::parse("article.single_box .txt_box").unwrap();
    let fallback = Selector::parse("article.single_box, main, article").unwrap();
    let links = Selector::parse("a[href], iframe[src]").unwrap();
    let title = document
        .select(&title)
        .find_map(|item| item.value().attr("content"))
        .map(|title| title.split(" | ").next().unwrap_or(title).trim().to_owned())
        .filter(|title| !title.is_empty())
        .ok_or("公告缺少标题")?;
    let cover = document
        .select(&cover)
        .find_map(|item| item.value().attr("content"))
        .filter(|link| allowed_link(link))
        .unwrap_or("")
        .to_owned();
    let area = document
        .select(&content)
        .next()
        .or_else(|| document.select(&fallback).next())
        .ok_or("未找到官方公告正文")?;
    let text: String = area
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(24000)
        .collect();
    if text.len() < 35 {
        return Err("官方公告正文不完整".into());
    }
    let related = area
        .select(&links)
        .filter_map(|anchor| {
            let link = anchor
                .value()
                .attr("href")
                .or_else(|| anchor.value().attr("src"))?;
            let parsed = base.join(link).ok()?;
            (parsed.scheme() == "https").then(|| {
                provider::youtube_id(&parsed)
                    .map(|id| format!("https://www.youtube.com/watch?v={id}"))
                    .unwrap_or_else(|| parsed.to_string())
            })
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .take(60)
        .collect();
    Ok(Article {
        url: url.into(),
        title,
        text,
        cover,
        checked_at: stamp,
        related,
    })
}
fn eligible(article: &Article) -> bool {
    let title = article
        .title
        .to_lowercase()
        .replace("ホロライブ", "")
        .replace("hololive production", "")
        .replace("hololive", "");
    // Names like "hololive", "lively" or "delivery" alone are not live shows.
    if title.split(|c: char| !c.is_ascii_alphabetic()).any(|word| {
        matches!(
            word,
            "live" | "collab" | "showcase" | "fes" | "festival" | "stream" | "livestream"
        )
    }) {
        return true;
    }
    [
        "生誕",
        "誕生日",
        "birthday",
        "3ｄ",
        "特別ライブ",
        "大型コラボ",
        "特別番組",
        "特別配信",
        "記念生配信",
        "お披露目",
        "歌謡祭",
        "大会",
        "対抗戦",
        "音楽祭",
        "生放送",
        "ライブ",
        "公演",
        "年末",
        "3d",
        "周年",
        "フェス",
        "コンサート",
        "特番",
        "concert",
        "countdown",
        "expo",
        "anniversary",
        "stage",
        "tournament",
        "トーナメント",
        "企画",
    ]
    .iter()
    .any(|keyword| title.contains(keyword))
}
fn known_sources(db: &Connection) -> Result<Vec<String>> {
    let mut stmt = db
        .prepare(
            "SELECT url FROM (SELECT url FROM project_tracked_sources
                UNION SELECT url FROM project_sources WHERE project_id IS NOT NULL)
             LEFT JOIN project_sources USING(url) ORDER BY scanned_at ASC, url LIMIT 40",
        )
        .map_err(err)?;
    let rows = stmt.query_map([], |row| row.get(0)).map_err(err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(err)
}
fn record_article(db: &Connection, article: &Article) -> Result<()> {
    let stored: Option<String> = db
        .query_row(
            "SELECT data FROM project_sources WHERE url=?1",
            [&article.url],
            |row| row.get(0),
        )
        .optional()
        .map_err(err)?;
    if let Some(value) = stored {
        let previous: Article = decode(&value)?;
        if same_article(&previous, article) {
            db.execute(
                "UPDATE project_sources SET scanned_at=?2 WHERE url=?1",
                params![article.url, article.checked_at],
            )
            .map_err(err)?;
        } else {
            db.execute(
                "UPDATE project_sources SET data=?2,scanned_at=?3 WHERE url=?1",
                params![article.url, encode(article)?, article.checked_at],
            )
            .map_err(err)?;
        }
    } else if let Some(project_id) = db
        .query_row(
            "SELECT project_id FROM project_tracked_sources WHERE url=?1",
            [&article.url],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(err)?
    {
        let raw = encode(article)?;
        db.execute("INSERT INTO project_sources(url,data,reviewed,project_id,scanned_at) VALUES(?1,?2,?2,?3,?4)",
            params![article.url,raw,project_id,article.checked_at]).map_err(err)?;
    } else if eligible(article) {
        db.execute(
            "INSERT INTO project_sources(url,data,scanned_at) VALUES(?1,?2,?3)",
            params![article.url, encode(article)?, article.checked_at],
        )
        .map_err(err)?;
    }
    Ok(())
}
async fn fetch(client: &reqwest::Client, url: &str) -> Result<String> {
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(err)?
        .error_for_status()
        .map_err(err)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(err)? {
        if bytes.len() + chunk.len() > 2_000_000 {
            return Err("官方页面内容过大".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes).map_err(err)
}
async fn poll(app: &App, client: &reqwest::Client) -> Result<()> {
    let known = known_sources(&*app.db()?)?;
    let stamp = now();
    let indices = stream::iter(INDEXES.map(String::from))
        .map(|path| async move {
            let mut url = Url::parse(&format!("{SITE}{path}")).unwrap();
            let mut links = BTreeSet::new();
            let mut pages = 0;
            let mut error = None;
            let limit = if path.ends_with("/events/") { 8 } else { 3 };
            for page in 1..=limit {
                let body = match fetch(client, url.as_str()).await {
                    Ok(body) => body,
                    Err(reason) => {
                        error = Some(format!("{url} · {reason}"));
                        break;
                    }
                };
                let Some(items) = article_urls(&body, &url) else {
                    error = Some(format!("{url} 未找到官方列表"));
                    break;
                };
                links.extend(items);
                pages += 1;
                let Some(next) = next_index(&body, &url, page + 1) else {
                    break;
                };
                url = next;
            }
            (links, pages, error)
        })
        .buffer_unordered(3)
        .collect::<Vec<_>>()
        .await;
    let mut links = BTreeSet::from_iter(known);
    let mut errors = Vec::new();
    let mut good = 0;
    for (urls, pages, error) in indices {
        links.extend(urls);
        good += pages;
        if let Some(reason) = error {
            errors.push(reason);
        }
    }
    let documents = stream::iter(links)
        .map(|url| async move {
            let body = fetch(client, &url).await?;
            parse_article(&body, &url, stamp).map_err(|reason| format!("{url} · {reason}"))
        })
        .buffer_unordered(4);
    futures_util::pin_mut!(documents);
    let mut read = 0;
    while let Some(result) = documents.next().await {
        match result {
            Ok(article) => {
                record_article(&*app.db()?, &article)?;
                read += 1;
            }
            Err(error) => {
                if errors.len() < 3 {
                    errors.push(error);
                }
            }
        }
    }
    discovery::publish_official(&mut *app.db()?, &app.members, stamp)?;
    discovery::sync_members(&mut *app.db()?, &app.members, now())?;
    discovery::sync_shop(app, client, stamp).await?;
    let db = app.db()?;
    let previous = health(&db)?;
    if read == 0 && errors.is_empty() {
        errors.push("没有读到官方资料".to_owned());
    }
    let success = errors.is_empty();
    save_health(
        &db,
        &Health {
            pages_read: good,
            documents_read: read,
            last_success: if success {
                Some(now())
            } else {
                previous.last_success
            },
            last_attempt: Some(now()),
            error: errors.first().map(|reason| {
                let status = if good == 0 || read == 0 {
                    "企划同步失败"
                } else {
                    "部分官方来源待恢复"
                };
                format!("{status} · {reason}")
            }),
        },
    )
}
pub async fn sync(app: &App, client: &reqwest::Client, on_change: &(impl Fn() + Sync)) {
    loop {
        let delay = app
            .db()
            .ok()
            .and_then(|db| health(&db).ok())
            .and_then(|state| state.last_attempt)
            .map(|stamp| (stamp + POLL as i64 - now()).max(0) as u64)
            .unwrap_or(0);
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(delay)) => {}
            _ = app.project_wake.notified() => {}
        }
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Shop).await;
        match poll(app, client).await {
            Ok(()) => {
                #[cfg(mobile)]
                crate::notification_plan::changed();
                on_change();
            },
            Err(error) => {
                eprintln!("官方企划同步失败: {error}");
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
        }
    }
}

fn blank_project(article: &Article) -> Project {
    Project {
        id: String::new(),
        title: article.title.clone(),
        category: "特别企划".into(),
        section: String::new(),
        live_until: 0,
        listed_until: 0,
        official_listed_until: 0,
        talents: vec![],
        organizer: "hololive production".into(),
        summary: String::new(),
        cover: article.cover.clone(),
        featured: false,
        status: "scheduled".into(),
        official_url: article.url.clone(),
        sources: vec![article.url.clone()],
        sessions: vec![],
        deadlines: vec![],
        pending_sources: vec![],
        changes: vec![],
        updated_at: 0,
        revision: 0,
    }
}
#[cfg(test)]
fn review_count(db: &Connection) -> Result<i64> {
    db.query_row(
        "SELECT count(*) FROM project_sources WHERE reviewed IS NULL OR
        json_remove(data,'$.checkedAt') != json_remove(reviewed,'$.checkedAt')",
        [],
        |row| row.get(0),
    )
    .map_err(err)
}
fn review_list(db: &Connection) -> Result<Vec<Candidate>> {
    let mut stmt = db.prepare("SELECT data,reviewed,project_id FROM project_sources WHERE reviewed IS NULL OR json_remove(data,'$.checkedAt') != json_remove(reviewed,'$.checkedAt') ORDER BY (project_id IS NULL),url DESC").map_err(err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(err)?;
    let samples: Vec<Project> = decode(include_str!("project-samples.json"))?;
    let published = projects(db)?;
    let mut list = Vec::new();
    for row in rows {
        let (article, previous, project_id) = row.map_err(err)?;
        let article: Article = decode(&article)?;
        let previous: Option<Article> = previous.as_deref().map(decode).transpose()?;
        if previous
            .as_ref()
            .is_some_and(|old| same_article(old, &article))
        {
            continue;
        }
        let existing = project_id
            .as_deref()
            .map(|id| get_project(db, id))
            .transpose()?
            .flatten();
        let sample = samples
            .iter()
            .find(|p| p.sources.contains(&article.url))
            .cloned();
        let already_published = sample
            .as_ref()
            .and_then(|sample| {
                published
                    .iter()
                    .find(|project| project.official_url == sample.official_url)
            })
            .cloned();
        let mut draft = existing
            .or(already_published)
            .or(sample)
            .unwrap_or_else(|| blank_project(&article));
        if draft.revision == 0 {
            draft.id.clear();
        }
        list.push(Candidate {
            article,
            previous,
            draft,
            project_id,
        });
    }
    Ok(list)
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Edit {
    Publish {
        url: String,
        checked_at: i64,
        project: Box<Project>,
        note: String,
    },
    Ignore {
        url: String,
        checked_at: i64,
    },
    Follow {
        follow: Follow,
        enabled: bool,
    },
    ReadAlert {
        id: String,
    },
}
fn key_valid(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 90
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}
fn valid_status(status: &str) -> bool {
    matches!(status, "scheduled" | "postponed" | "cancelled")
}
fn validate(project: &mut Project) -> Result<()> {
    if project.title.trim().is_empty()
        || project.title.chars().count() > 240
        || !valid_status(&project.status)
    {
        return Err("请填写有效的企划标题和状态".into());
    }
    for link in std::iter::once(&project.official_url).chain(std::iter::once(&project.cover)) {
        if !link.is_empty() && !allowed_link(link) {
            return Err("请使用有效的 HTTPS 官方链接".into());
        }
    }
    let mut ids = BTreeSet::new();
    for session in &mut project.sessions {
        if !key_valid(&session.id)
            || !ids.insert(session.id.clone())
            || session.title.trim().is_empty()
            || !valid_status(&session.status)
        {
            return Err("请填写有效的场次名称和状态".into());
        }
        session.when.validate()?;
        if !session.source_url.is_empty() && !monitored_link(&session.source_url) {
            return Err("场次来源须为 Hololive 官方 HTTPS 页面".into());
        }
        let mut seen = BTreeSet::new();
        session.participants = session
            .participants
            .iter()
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty() && seen.insert(name.clone()))
            .collect();
        let mut streams = BTreeSet::new();
        for link in &mut session.streams {
            if !allowed_link(&link.url) || link.title.trim().is_empty() {
                return Err("请填写有效的视角名称与 HTTPS 链接".into());
            }
            if let Some(id) = Url::parse(&link.url)
                .ok()
                .and_then(|url| provider::youtube_id(&url))
            {
                link.url = format!("https://www.youtube.com/watch?v={id}");
            }
        }
        session
            .streams
            .retain(|entry| streams.insert(entry.url.clone()));
    }
    let session_ids = ids.clone();
    for item in &project.deadlines {
        if !key_valid(&item.id)
            || !ids.insert(item.id.clone())
            || item.kind == Kind::Start
            || item.title.trim().is_empty()
            || (!item.url.is_empty() && !allowed_link(&item.url))
        {
            return Err("请填写有效的截止事项".into());
        }
        if !item.session_id.is_empty() && !session_ids.contains(&item.session_id) {
            return Err("截止日期引用了已删除的场次".into());
        }
        item.when.validate()?;
        let geek_sale = project.section == "goods"
            && item.kind == Kind::Sale
            && item.source_url == item.url
            && discovery::geekjack::product_link(&item.url);
        if !item.source_url.is_empty() && !monitored_link(&item.source_url) && !geek_sale {
            return Err("请使用官方来源或 Geek Jack 周边商品页作为截止事项来源".into());
        }
    }
    Ok(())
}

fn differences(previous: &Project, next: &Project) -> Vec<String> {
    let old = previous.agenda();
    let new = next.agenda();
    let label = |node: &AgendaNode| {
        if node.status == "cancelled" {
            return "已取消".to_owned();
        }
        if node.status == "postponed" {
            return "延期，待公布".to_owned();
        }
        if node.when.day.is_empty() {
            return "待公布".to_owned();
        }
        format!("{} {} {}", node.when.day, node.when.time, node.when.offset)
            .trim()
            .to_owned()
    };
    let mut changes = Vec::new();
    for item in new {
        let before = old.iter().find(|node| node.id == item.id);
        if before.is_none_or(|node| node.when != item.when || node.status != item.status) {
            changes.push(format!(
                "{} · {} → {}",
                item.title,
                before.map(&label).unwrap_or_else(|| "新增".into()),
                label(&item)
            ));
        }
    }
    for session in &next.sessions {
        if previous
            .sessions
            .iter()
            .find(|old| old.id == session.id)
            .is_some_and(|old| old.participants != session.participants)
        {
            changes.push(format!("{} · 阵容已更新", session.title));
        }
    }
    changes
}
fn apply(db: &mut Connection, action: Edit) -> Result<()> {
    let tx = db.transaction().map_err(err)?;
    match action {
        Edit::Publish {
            url,
            checked_at,
            project,
            note,
        } => {
            let mut project = *project;
            let (raw, linked): (String, Option<String>) = tx
                .query_row(
                    "SELECT data,project_id FROM project_sources WHERE url=?1",
                    [&url],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(err)?;
            let article: Article = decode(&raw)?;
            if article.checked_at != checked_at {
                return Err("官方资料已更新，请重新打开候选后再发布".into());
            }
            let original = if project.id.is_empty() {
                if linked.is_some() {
                    return Err("此公告已关联企划，请重新打开".into());
                }
                None
            } else {
                if !key_valid(&project.id) || linked.as_ref().is_some_and(|id| id != &project.id) {
                    return Err("已发布公告只能更新原企划".into());
                }
                Some(get_project(&tx, &project.id)?.ok_or("找不到要合并的企划")?)
            };
            if original
                .as_ref()
                .is_some_and(|o| o.revision != project.revision)
            {
                return Err("企划已修改，请重新打开候选".into());
            }
            validate(&mut project)?;
            if project.id.is_empty() {
                let id: String = tx
                    .query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))
                    .map_err(err)?;
                project.id = id;
            }
            project.pending_sources.clear();
            project.updated_at = now();
            project.revision = original.as_ref().map(|p| p.revision + 1).unwrap_or(1);
            project.sources = original
                .as_ref()
                .map(|p| p.sources.clone())
                .unwrap_or_default();
            if !project.sources.contains(&url) {
                project.sources.push(url.clone());
            }
            for source in std::iter::once(&project.official_url)
                .chain(project.sessions.iter().map(|item| &item.source_url))
                .chain(project.deadlines.iter().map(|item| &item.source_url))
                .filter(|source| monitored_link(source) && !project.sources.contains(source))
                .cloned()
                .collect::<BTreeSet<_>>()
            {
                project.sources.push(source);
            }
            project.changes = original
                .as_ref()
                .map(|p| p.changes.clone())
                .unwrap_or_default();
            if let Some(original) = &original {
                let mut details = differences(original, &project);
                if !note.trim().is_empty() {
                    details.push(note.trim().to_owned());
                }
                if details.is_empty() {
                    details.push("已重新核对官方公告".into());
                }
                project.changes.push(Change {
                    at: now(),
                    note: details.join("\n"),
                    url: url.clone(),
                });
            }
            tx.execute("INSERT INTO projects VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data", params![project.id,encode(&project)?]).map_err(err)?;
            tx.execute(
                "UPDATE project_sources SET reviewed=data,project_id=?2 WHERE url=?1",
                params![url, project.id],
            )
            .map_err(err)?;
            for source in project
                .sources
                .iter()
                .filter(|source| monitored_link(source))
            {
                tx.execute(
                    "INSERT OR IGNORE INTO project_tracked_sources VALUES(?1,?2)",
                    params![source, project.id],
                )
                .map_err(err)?;
            }
        }
        Edit::Ignore { url, checked_at } => {
            let changed = tx.execute("UPDATE project_sources SET reviewed=data WHERE url=?1 AND json_extract(data,'$.checkedAt')=?2", params![url,checked_at]).map_err(err)?;
            if changed == 0 {
                return Err("官方资料已更新，请重新打开候选".into());
            }
        }
        Edit::Follow {
            mut follow,
            enabled,
        } => {
            let project = get_project(&tx, &follow.project_id)?.ok_or("企划已不存在")?;
            if !follow.session_id.is_empty()
                && !project.sessions.iter().any(|s| s.id == follow.session_id)
            {
                return Err("场次已不存在".into());
            }
            if !enabled {
                tx.execute(
                    "DELETE FROM project_follows WHERE project_id=?1 AND session_id=?2",
                    params![follow.project_id, follow.session_id],
                )
                .map_err(err)?;
            } else {
                follow
                    .muted_sale_stores
                    .retain(|s| matches!(s.as_str(), "official" | "geekJack"));
                follow.muted_sale_stores.sort();
                follow.muted_sale_stores.dedup();
                follow.kinds = [Kind::Start, Kind::Ticket, Kind::Archive, Kind::Sale]
                    .into_iter()
                    .filter(|kind| follow.kinds.contains(kind))
                    .collect();
                tx.execute("INSERT INTO project_follows VALUES(?1,?2,?3) ON CONFLICT(project_id,session_id) DO UPDATE SET data=excluded.data",
                    params![follow.project_id,follow.session_id,encode(&follow)?]).map_err(err)?;
            }
        }
        Edit::ReadAlert { id } => {
            tx.execute(
                "UPDATE project_alerts SET data=json_set(data,'$.read',json('true')) WHERE id=?1",
                [id],
            )
            .map_err(err)?;
        }
    }
    tx.commit().map_err(err)
}
fn subscribed(follow: &Follow, node: &AgendaNode) -> bool {
    follow.project_id == node.project_id
        && (follow.session_id.is_empty() || follow.session_id == node.session_id)
        && follow.kinds.contains(&node.kind)
        && (node.kind != Kind::Sale
            || !follow.muted_sale_stores.iter().any(|s| {
                s == if discovery::geekjack::product_link(&node.url) {
                    "geekJack"
                } else {
                    "official"
                }
            }))
}
fn due(node: &AgendaNode, stamp: i64) -> Option<i64> {
    let time = node.when.timestamp()?;
    (node.status == "scheduled"
        && !node.pending
        && time - node.kind.lead() <= stamp
        && stamp < time)
        .then_some(time)
}
fn alert_for(project:&Project,node:AgendaNode,deadline:i64,stamp:i64)->Alert {
    let id = format!(
        "project:{}:{}:{}:{}",
        project.id, node.session_id, node.id, deadline
    );
    Alert {
        id,
        project_id: project.id.clone(),
        session_id: node.session_id,
        title: format!("{} · {}", node.kind.label(), project.title),
        message: if node.kind == Kind::Sale {
            let store = if discovery::geekjack::product_link(&node.url) {
                "Geek Jack"
            } else {
                "官方商店"
            };
            format!(
                "{store} · {} {} UTC{}",
                node.when.day, node.when.time, node.when.offset
            )
        } else {
            node.title
        },
        at: stamp,
        node_id: node.id,
        deadline,
        read: false,
    }
}

#[cfg(any(mobile,test))]
pub(crate) fn future_reminders(db:&Connection, stamp:i64) -> Result<Vec<crate::notification_plan::Reminder>> {
    let rules=follows(db)?;
    let mut out=Vec::new();
    if !rules.iter().any(|r|r.desktop) {return Ok(out)}
    for project in projects(db)? {
        for node in project.agenda(){
            let Some(deadline)=node.when.timestamp() else {continue};
            let at=deadline-node.kind.lead();
            if at<=stamp || (project.listed_until>0 && project.listed_until<=at)
                || due(&node,at)!=Some(deadline)
                || !rules.iter().any(|r|r.desktop && subscribed(r,&node)) { continue }
            let a=alert_for(&project,node,deadline,at);
            out.push(crate::notification_plan::Reminder{key:a.id,at,expires:deadline,title:a.title,body:a.message});
        }
    }
    Ok(out)
}
fn tick(db: &Connection, projects: &[Project], follows: &[Follow], stamp: i64) -> Result<()> {
    for project in projects {
        if project.listed_until > 0 && project.listed_until <= stamp {
            continue;
        }
        for node in project.agenda() {
            let Some(deadline) = due(&node, stamp)
                .filter(|_| follows.iter().any(|follow| subscribed(follow, &node)))
            else {
                continue;
            };
            let alert=alert_for(project,node,deadline,stamp);
            db.execute(
                "INSERT OR IGNORE INTO project_alerts VALUES(?1,?2,?3)",
                params![alert.id, stamp, encode(&alert)?],
            )
            .map_err(err)?;
        }
    }
    Ok(())
}
fn alert_rows(db: &Connection) -> Result<Vec<Alert>> {
    json_rows(
        db,
        "SELECT data FROM project_alerts ORDER BY at DESC,id LIMIT 150",
    )
}
fn desktop_rows(db: &Connection) -> Result<Vec<Alert>> {
    let projects = projects(db)?;
    let rules = follows(db)?;
    let stamp = now();
    tick(db, &projects, &rules, stamp)?;
    let nodes: Vec<AgendaNode> = projects
        .iter()
        .filter(|p| p.listed_until == 0 || p.listed_until > stamp)
        .flat_map(Project::agenda)
        .collect();
    Ok(alert_rows(db)?
        .into_iter()
        .rev()
        .filter(|a| {
            !a.read
                && nodes.iter().any(|node| {
                    node.id == a.node_id
                        && node.project_id == a.project_id
                        && due(node, stamp) == Some(a.deadline)
                        && rules
                            .iter()
                            .any(|rule| rule.desktop && subscribed(rule, node))
                })
        })
        .collect())
}
pub async fn alert_loop(app: &App) {
    let mut next_scan = 0;
    loop {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Core).await;
        if now() >= next_scan {
            next_scan = now() + 60;
            if let Err(reason) = app
                .db()
                .and_then(|mut db| discovery::sync_members(&mut db, &app.members, now()))
            {
                eprintln!("成员企划同步失败 · {reason}");
            }
        }
        if let Ok(db) = app.db() {
            if let Ok((projects, follows)) =
                projects(&db).and_then(|projects| Ok((projects, follows(&db)?)))
            {
                let _ = tick(&db, &projects, &follows, now());
            }
        }
        tokio::time::sleep(Duration::from_secs(15)).await;
    }
}

fn data(db: &Connection) -> Result<Data> {
    let projects = projects(db)?;
    let agenda: Vec<AgendaNode> = projects.iter().flat_map(Project::agenda).collect();
    let follows = follows(db)?;
    tick(db, &projects, &follows, now())?;
    let mut activities = Vec::new();
    let mut seen = BTreeSet::new();
    for link in projects
        .iter()
        .flat_map(|p| &p.sessions)
        .flat_map(|s| &s.streams)
    {
        if let Some(id) = Url::parse(&link.url)
            .ok()
            .and_then(|url| provider::youtube_id(&url))
            .map(|id| format!("youtube:{id}"))
        {
            if seen.insert(id.clone()) {
                if let Some(activity) = crate::store::load_activity(db, &id)? {
                    activities.push(activity);
                } else if let Some(raw) = db
                    .query_row(
                        "SELECT data FROM project_stream_checks WHERE id=?1",
                        [&id],
                        |row| row.get::<_, Option<String>>(0),
                    )
                    .optional()
                    .map_err(err)?
                    .flatten()
                {
                    activities.push(decode(&raw)?);
                }
            }
        }
    }
    let alerts = alert_rows(db)?
        .into_iter()
        .filter(|alert| {
            agenda_matches(&agenda, alert)
                && alert.deadline > now()
                && agenda.iter().any(|node| {
                    node.project_id == alert.project_id
                        && node.id == alert.node_id
                        && follows.iter().any(|rule| subscribed(rule, node))
                })
        })
        .collect();
    Ok(Data {
        projects,
        agenda,
        follows,
        alerts,
        activities,
        health: health(db)?,
        shop: discovery::shop_health(db)?,
        extra_x:db.query_row("SELECT COUNT(*) FROM project_handles WHERE last_success>?1 AND NOT EXISTS (SELECT 1 FROM sources s WHERE s.id='x:'||account)", [now()-7200], |r|r.get(0)).map_err(err)?,
        review_count: 0,
        connected: true,
    })
}
fn agenda_matches(agenda: &[AgendaNode], alert: &Alert) -> bool {
    agenda.iter().any(|node| {
        node.project_id == alert.project_id
            && node.id == alert.node_id
            && node.status == "scheduled"
            && !node.pending
            && node.when.timestamp() == Some(alert.deadline)
    })
}

fn unchecked_streams(db: &Connection) -> Result<Vec<Activity>> {
    let mut candidates = BTreeMap::new();
    let stamp = now();
    for project in projects(db)? {
        for session in project
            .sessions
            .into_iter()
            .filter(|item| item.status == "scheduled")
        {
            for link in session.streams {
                let Some(id) = Url::parse(&link.url)
                    .ok()
                    .and_then(|url| provider::youtube_id(&url))
                    .map(|id| format!("youtube:{id}"))
                else {
                    continue;
                };
                let checked: Option<i64> = db
                    .query_row(
                        "SELECT checked_at FROM project_stream_checks WHERE id=?1",
                        [&id],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(err)?;
                if checked.is_some_and(|checked| checked > stamp - 240)
                    || crate::store::has_activity(db, &id)?
                {
                    continue;
                }
                candidates.insert(
                    (checked.unwrap_or(0), id.clone()),
                    Activity {
                        id,
                        platform: "youtube".into(),
                        kind: "live".into(),
                        member_ids: (!link.member_id.is_empty())
                            .then_some(link.member_id.clone())
                            .into_iter()
                            .collect(),
                        title: link.title.clone(),
                        summary: String::new(),
                        linked_youtube_ids: vec![],
                        url: link.url,
                        thumbnail: None,
                        publisher: if link.member_id.is_empty() {
                            project.organizer.clone()
                        } else {
                            link.title
                        },
                        role: "official".into(),
                        published_at: session.when.timestamp().unwrap_or(stamp),
                        date_unknown: session.when.timestamp().is_none(),
                        youtube_video_verified: false,
                        youtube_replay_verified: link.replay,
                        received_at: stamp,
                        live_status: None,
                        status_at: None,
                        room: None,
                    },
                );
            }
        }
    }
    Ok(candidates.into_values().take(8).collect())
}
pub async fn watch_streams(app: &App, client: &reqwest::Client, on_change: &(impl Fn() + Sync)) {
    use crate::extras::YoutubeWatch;
    loop {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Core).await;
        let items = app
            .db()
            .and_then(|db| unchecked_streams(&db))
            .unwrap_or_default();
        let results = stream::iter(items)
            .map(|mut activity| async move {
                let stamp = now();
                let result = crate::verify_youtube_video(client, &activity.id).await;
                let state = match result {
                    Some(YoutubeWatch::Live(time)) => Some(("live", time)),
                    Some(YoutubeWatch::Upcoming(time)) => Some(("upcoming", time)),
                    Some(YoutubeWatch::Ended(time)) => {
                        activity.youtube_replay_verified =
                            crate::media::verify_replay(client, &activity).await;
                        Some(("ended", time))
                    }
                    _ => None,
                };
                if let Some((state, time)) = state {
                    activity.live_status = Some(state.into());
                    activity.status_at = Some(stamp);
                    activity.published_at = time;
                    activity.date_unknown = false;
                }
                (activity, stamp)
            })
            .buffer_unordered(3)
            .collect::<Vec<_>>()
            .await;
        if !results.is_empty() {
            if let Ok(db) = app.db() {
                for (activity, stamp) in results {
                    let raw = (activity.status_at.is_some())
                        .then(|| encode(&activity).ok())
                        .flatten();
                    let _ = db.execute("INSERT INTO project_stream_checks VALUES(?1,?2,?3)
                       ON CONFLICT(id) DO UPDATE SET checked_at=excluded.checked_at,data=excluded.data",
                       params![activity.id,stamp,raw]);
                }
            }
            on_change();
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}

#[tauri::command]
pub async fn project_data(app: State<'_, Arc<App>>) -> Result<Data> {
    let Some(service) = &app.collector else {
        return data(&*app.db()?);
    };
    match service.get::<Data>("projects").await {
        Ok(data) => {
            let db = app.db()?;
            db.execute("INSERT INTO project_feed_health VALUES('cache',?1) ON CONFLICT(key) DO UPDATE SET data=excluded.data WHERE data<>excluded.data", [encode(&data)?]).map_err(err)?;
            Ok(data)
        }
        Err(error) => {
            let saved: Option<String> = app
                .db()?
                .query_row(
                    "SELECT data FROM project_feed_health WHERE key = 'cache'",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .map_err(err)?;
            let mut data: Data = saved.as_deref().map(decode).transpose()?.ok_or(error)?;
            data.connected = false;
            Ok(data)
        }
    }
}
#[tauri::command]
pub async fn project_review(app: State<'_, Arc<App>>) -> Result<Vec<Candidate>> {
    if let Some(service) = &app.collector {
        return service.get("projects/review").await;
    }
    Ok(vec![])
}
#[tauri::command]
pub async fn project_edit(app: State<'_, Arc<App>>, action: Edit) -> Result<()> {
    if let Some(service) = &app.collector {
        let route = match action {
            Edit::Follow { .. } => "projects/follow",
            Edit::ReadAlert { .. } => "projects/alerts",
            _ => "projects/review",
        };
        return service
            .post(route, serde_json::to_value(action).map_err(err)?)
            .await;
    }
    apply(&mut *app.db()?, action)?;
    #[cfg(mobile)]
    crate::notification_plan::changed();
    Ok(())
}
#[tauri::command]
pub async fn project_refresh(app: State<'_, Arc<App>>) -> Result<()> {
    if let Some(service) = &app.collector {
        return service
            .post("projects/refresh", serde_json::json!({}))
            .await;
    }
    app.project_wake.notify_one();
    Ok(())
}
pub async fn deliver_desktop(app: &App, rules: &crate::workspace::AlertRules) {
    let alerts = if let Some(service) = &app.collector {
        service
            .get::<Vec<Alert>>("projects/alerts")
            .await
            .unwrap_or_default()
    } else {
        app.db()
            .and_then(|db| desktop_rows(&db))
            .unwrap_or_default()
    };
    let alerts = alerts
        .into_iter()
        .filter(|a| {
            crate::workspace::banner_allowed(rules, a.at, now())
                && a.deadline > now()
                && app
                    .db()
                    .and_then(|db| crate::workspace::already_sent(&db, &a.id))
                    == Ok(false)
        })
        .collect::<Vec<_>>();
    if alerts.is_empty() || native::notification_permission(false).await.unwrap_or(0) != 2 {
        return;
    }
    for alert in alerts {
        if alert.deadline <= now() || !crate::workspace::banner_allowed(rules, alert.at, now()) {
            continue;
        }
        let lang = crate::locale::current();
        let (title, body) = if rules.hide_body {
            (lang.reminder().to_string(), lang.message().to_string())
        } else {
            (lang.notice(&alert.title), lang.notice(&alert.message))
        };
        crate::workspace::deliver_once(app, &alert.id, &title, &body).await;
    }
}

#[cfg(desktop)]
pub mod api {
    use super::*;
    use crate::collector::{rejected, success, Output, Service};
    use axum::{extract::State, Json};

    pub async fn data_api(State(s): State<Service>) -> Output<Data> {
        success(data(&*s.app.db().map_err(rejected)?))
    }
    pub async fn agenda_api(State(s): State<Service>) -> Output<Vec<AgendaNode>> {
        success(
            projects(&*s.app.db().map_err(rejected)?)
                .map(|projects| projects.iter().flat_map(Project::agenda).collect()),
        )
    }
    pub async fn review_api(State(s): State<Service>) -> Output<Vec<Candidate>> {
        let _ = s;
        success(Ok(vec![]))
    }
    pub async fn alerts_api(State(s): State<Service>) -> Output<Vec<Alert>> {
        success(desktop_rows(&*s.app.db().map_err(rejected)?))
    }
    pub async fn write_api(State(s): State<Service>, Json(action): Json<Edit>) -> Output<()> {
        success(apply(&mut *s.app.db().map_err(rejected)?, action))
    }
    pub async fn refresh_api(State(s): State<Service>) -> Output<()> {
        s.app.project_wake.notify_one();
        success(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(stamp: i64) -> Article {
        let body = r#"<meta property="og:title" content="hololive COUNTDOWN LIVE">
           <article class="single_box"><div class="txt_box"><p>2026年12月31日 夜の特別番組と全体ライブを一つの公式ライブ枠で配信します。</p>
           <iframe src="https://www.youtube.com/embed/1hEmuJOxNTI"></iframe></div></article>"#;
        parse_article(body, &format!("{SITE}/news/20261120-02-87/"), stamp).unwrap()
    }
    fn accept(db: &mut Connection, candidate: Candidate, draft: Project) {
        apply(
            db,
            Edit::Publish {
                url: candidate.article.url,
                checked_at: candidate.article.checked_at,
                project: Box::new(draft),
                note: String::new(),
            },
        )
        .unwrap();
    }

    #[test]
    fn pagination_and_candidates_stay_in_official_section() {
        let base = Url::parse(&format!("{SITE}/en/news/")).unwrap();
        let body = r#"<a href="/news/irrelevant/">menu</a>
          <ul class="news_list"><li><a href="/en/news/special/">event</a>
          <a href="https://other.example/news/event/">outside</a></li></ul>
          <div id="pagination"><a class="next page-numbers" href="?paged=2">2</a></div>"#;
        assert_eq!(
            article_urls(body, &base).unwrap(),
            [format!("{SITE}/en/news/special/")]
        );
        assert_eq!(next_index(body, &base, 2).unwrap().query(), Some("paged=2"));
        assert!(next_index(body, &base, 3).is_none());
        assert!(next_index(&body.replace("?paged=2", "/events/?paged=2"), &base, 2).is_none());
        assert!(next_index(
            &body.replace("?paged=2", "https://other.example/en/news/?paged=2"),
            &base,
            2
        )
        .is_none());
        let mut article = sample(1);
        article.title = "hololive makes a lively comeback".into();
        assert!(!eligible(&article));
        article.title = "ホロライブ新衣装お披露目".into();
        assert!(eligible(&article));
        let old: Health = decode(r#"{"lastAttempt":123,"lastSuccess":122,"error":null}"#).unwrap();
        assert_eq!(old.pages_read, 0);
    }

    #[test]
    fn verified_drafts_do_not_publish_or_duplicate_without_review() {
        let mut db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        let drafts: Vec<Project> = decode(include_str!("project-samples.json")).unwrap();
        for mut draft in drafts {
            validate(&mut draft).unwrap();
            let mut article = sample(123);
            article.url = draft.sources[0].clone();
            article.title = draft.title.clone() + " Live";
            record_article(&db, &article).unwrap();
            let candidate = review_list(&db).unwrap().pop().unwrap();
            assert!(candidate.draft.id.is_empty());
            assert_eq!(candidate.draft.title, draft.title);
            accept(&mut db, candidate, draft.clone());
            if draft.sources.len() > 1 {
                article.url = draft.sources[1].clone();
                record_article(&db, &article).unwrap();
                let second = review_list(&db).unwrap().pop().unwrap();
                assert!(!second.draft.id.is_empty());
                let merged = second.draft.clone();
                accept(&mut db, second, merged);
                assert_eq!(review_count(&db).unwrap(), 0);
            }
        }
        assert_eq!(projects(&db).unwrap().len(), 8);
    }

    #[test]
    fn real_samples_keep_separate_stages_and_historical_viewpoints() {
        let mut db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        let new_year = sample(1);
        assert_eq!(
            new_year.related,
            ["https://www.youtube.com/watch?v=1hEmuJOxNTI"]
        );
        record_article(&db, &new_year).unwrap();
        assert!(projects(&db).unwrap().is_empty());
        assert_eq!(review_count(&db).unwrap(), 1);
        let candidate = review_list(&db).unwrap().pop().unwrap();
        let draft = candidate.draft.clone();
        assert_eq!(draft.sessions.len(), 2);
        assert_eq!(
            draft.sessions[0].streams[0].url,
            draft.sessions[1].streams[0].url
        );
        accept(&mut db, candidate, draft);
        assert!(review_list(&db).unwrap().is_empty());
        assert_eq!(review_count(&db).unwrap(), 0);
        assert_eq!(known_sources(&db).unwrap(), std::slice::from_ref(&new_year.url));
        let mut fes = new_year.clone();
        fes.url = format!("{SITE}/en/events/hololivesuperexpo2027/");
        fes.title = "hololive 8th fes. Live Concert".into();
        record_article(&db, &fes).unwrap();
        let mut candidate = review_list(&db).unwrap().pop().unwrap();
        assert_eq!(candidate.draft.sessions.len(), 4);
        let beijing = FixedOffset::east_opt(8 * 3600).unwrap();
        let clocks = candidate
            .draft
            .deadlines
            .iter()
            .map(|item| {
                DateTime::from_timestamp(item.when.timestamp().unwrap(), 0)
                    .unwrap()
                    .with_timezone(&beijing)
                    .format("%H:%M")
                    .to_string()
            })
            .collect::<Vec<_>>();
        assert_eq!(clocks, ["19:00", "22:59"]);

        let mut collab = candidate.draft.clone();
        collab.sessions.truncate(1);
        collab.sessions[0].streams = vec![
            Stream {
                title: "Aki Rosenthal".into(),
                url: "https://www.youtube.com/live/-E74H_GecA4".into(),
                member_id: "aki-rosenthal".into(),
                replay: true,
            },
            Stream {
                title: "Aki duplicate".into(),
                url: "https://youtu.be/-E74H_GecA4".into(),
                member_id: "aki-rosenthal".into(),
                replay: true,
            },
            Stream {
                title: "星街すいせい".into(),
                url: "https://www.youtube.com/watch?v=2v4DYYf7hB0".into(),
                member_id: "hoshimachi-suisei".into(),
                replay: true,
            },
        ];
        validate(&mut collab).unwrap();
        assert_eq!(collab.sessions[0].streams.len(), 2);
        assert!(collab.sessions[0].streams[0].url.contains("/watch?v="));
        candidate.draft.title = "8th fes.".into();
        let draft = candidate.draft.clone();
        accept(&mut db, candidate, draft);
        assert_eq!(projects(&db).unwrap().len(), 2);
    }

    #[test]
    fn phone_schedules_only_opted_in_sessions_and_matches_delivered_id() {
        let mut db=Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        record_article(&db,&sample(1)).unwrap();
        let candidate=review_list(&db).unwrap().pop().unwrap();
        let draft=candidate.draft.clone();
        let deadline=draft.sessions[1].when.timestamp().unwrap();
        accept(&mut db,candidate,draft);
        let current=projects(&db).unwrap().pop().unwrap();
        let mut rule=Follow{project_id:current.id.clone(),session_id:current.sessions[1].id.clone(),
            kinds:vec![Kind::Start],muted_sale_stores:vec![],desktop:false};
        apply(&mut db,Edit::Follow{follow:rule.clone(),enabled:true}).unwrap();
        assert!(future_reminders(&db,deadline-1801).unwrap().is_empty());
        rule.desktop=true;
        apply(&mut db,Edit::Follow{follow:rule.clone(),enabled:true}).unwrap();
        let future=future_reminders(&db,deadline-1801).unwrap();
        assert_eq!(future.len(),1);
        assert_eq!(future[0].at,deadline-1800);
        assert!(future_reminders(&db,deadline-1800).unwrap().is_empty());
        tick(&db,&[current],std::slice::from_ref(&rule),deadline-1800).unwrap();
        assert_eq!(alert_rows(&db).unwrap()[0].id,future[0].key);
        apply(&mut db,Edit::Follow{follow:rule,enabled:false}).unwrap();
        assert!(future_reminders(&db,deadline-1801).unwrap().is_empty());
    }
    #[test]
    fn changed_sources_pause_their_nodes_and_rescheduled_reminders_do_not_duplicate() {
        let mut db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        let article = sample(1);
        record_article(&db, &article).unwrap();
        let candidate = review_list(&db).unwrap().pop().unwrap();
        let initial = candidate.draft.clone();
        let deadline = initial.sessions[1].when.timestamp().unwrap();
        accept(&mut db, candidate, initial);
        let current = projects(&db).unwrap().pop().unwrap();
        for scope in [String::new(), current.sessions[1].id.clone()] {
            apply(
                &mut db,
                Edit::Follow {
                    follow: Follow {
                        project_id: current.id.clone(),
                        session_id: scope,
                        kinds: vec![Kind::Start],
                        muted_sale_stores: vec![],
                        desktop: false,
                    },
                    enabled: true,
                },
            )
            .unwrap();
        }
        let rules = follows(&db).unwrap();
        tick(&db, std::slice::from_ref(&current), &rules, deadline - 1700).unwrap();
        tick(&db, std::slice::from_ref(&current), &rules, deadline - 1200).unwrap();
        assert_eq!(alert_rows(&db).unwrap().len(), 1);
        let pending = Article {
            checked_at: 2,
            text: format!("{} 変更しました", article.text),
            ..article.clone()
        };
        record_article(&db, &pending).unwrap();
        let paused = projects(&db).unwrap().pop().unwrap();
        assert!(paused.agenda().iter().all(|node| node.pending));
        assert!(!agenda_matches(
            &paused.agenda(),
            &alert_rows(&db).unwrap()[0]
        ));
        let candidate = review_list(&db).unwrap().pop().unwrap();
        let mut rescheduled = candidate.draft.clone();
        rescheduled.sessions[1].when.time = "23:00".into();
        accept(&mut db, candidate, rescheduled);
        let project = projects(&db).unwrap().pop().unwrap();
        let new_time = project.sessions[1].when.timestamp().unwrap();
        tick(&db, std::slice::from_ref(&project), &rules, new_time - 60).unwrap();
        assert_eq!(
            alert_rows(&db)
                .unwrap()
                .iter()
                .filter(|alert| agenda_matches(&project.agenda(), alert))
                .count(),
            1
        );
        assert!(project.pending_sources.is_empty());
        assert!(project.changes[0].note.contains("22:30"));
        assert!(project.changes[0].note.contains("23:00"));

        record_article(
            &db,
            &Article {
                checked_at: 3,
                text: format!("{} 公演中止", article.text),
                ..article
            },
        )
        .unwrap();
        let candidate = review_list(&db).unwrap().pop().unwrap();
        let mut cancelled = candidate.draft.clone();
        cancelled.sessions[1].status = "cancelled".into();
        accept(&mut db, candidate, cancelled);
        let project = projects(&db).unwrap().pop().unwrap();
        tick(&db, std::slice::from_ref(&project), &rules, new_time - 30).unwrap();
        assert!(alert_rows(&db)
            .unwrap()
            .iter()
            .all(|alert| !agenda_matches(&project.agenda(), alert)));
        assert!(project.changes.last().unwrap().note.contains("已取消"));
    }
}
