//! Public catalog lives in the collector. Ownership, reminder choices and progress never leave the desktop.
pub mod cards;
mod dori;
pub mod indie;
mod news;
mod offline;
mod shops;
#[cfg(desktop)]
use crate::collector::{rejected, success, Output, Service};
use crate::{
    now,
    workspace::{config, set_config},
    App,
};
use reqwest::Client;
use rusqlite::Connection;
use scraper::Element;
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use tauri::State;

type Result<T> = std::result::Result<T, String>;
type Prefs = BTreeMap<String, Value>;
const PERSONAL: &str = "games_personal_v1";
const CACHE: &str = "games_cache_v1";
const ALERTS: &str = "games_alerts_v1";
static REFRESH: tokio::sync::Notify = tokio::sync::Notify::const_new();
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
struct Node {
    id: String,
    label: String,
    kind: String,
    when: String,
}
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
struct Event {
    id: String,
    game: String,
    topic: String,
    title: String,
    date: String,
    source: String,
    url: String,
    desc: String,
    cover: String,
    nodes: Vec<Node>,
    #[serde(default)]
    checked: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    outfits: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize, Default)]
struct Feed {
    events: Vec<Event>,
    first: i64,
    last: i64,
    attempt: i64,
    error: String,
}
#[derive(Clone, Serialize, Deserialize, Default)]
pub(crate) struct Catalog {
    feeds: BTreeMap<String, Feed>,
    #[serde(default)]
    wardrobe: dori::Wardrobe,
}
struct Source(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);
const SOURCES: &[Source] = &[
    Source("indie", "CCMC", "https://ccmc-corp.com/holoIndie/", "", ""),
    Source(
        "dori",
        "Holo Dori 官网",
        "https://www.hololive-dreams.com/news/",
        "a.NewsList__item__link",
        ".NewsList__item__title",
    ),
    Source(
        "dori",
        "GameWith",
        "https://gamewith.jp/gamedb/15524/articles/",
        "a[href^='/gamedb/15524/articles/']",
        "._title",
    ),
    Source(
        "mahjong",
        "Holo 麻将官网",
        "https://www.holo-jong.com/information/",
        "a.pagedoc-news-link",
        ".pagedoc-news-title-text",
    ),
    Source(
        "ocg",
        "OCG 日版",
        "https://hololive-official-cardgame.com/products/",
        "",
        "",
    ),
    Source(
        "ocg",
        "OCG 英文版",
        "https://en.hololive-official-cardgame.com/products/",
        "",
        "",
    ),
];
fn sel(s: &str) -> Selector {
    Selector::parse(s).unwrap()
}
fn txt(e: scraper::ElementRef) -> String {
    e.text()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn parse(s: &Source, body: &str) -> Result<Vec<Event>> {
    if s.0 == "ocg" {
        return news::products(s, body);
    }
    if s.0 == "indie" {
        return indie::parse_page(body).map(|v| v.0);
    }
    let doc = Html::parse_document(body);
    let base = url::Url::parse(s.2).unwrap();
    let mut events = vec![];
    for a in doc.select(&sel(s.3)).take(25) {
        let Some(url) = a
            .attr("href")
            .and_then(|v| base.join(v).ok())
            .filter(|u| u.origin() == base.origin())
        else {
            continue;
        };
        let title = a.select(&sel(s.4)).next().map(txt).unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let date = a
            .select(&sel("time"))
            .next()
            .map(|n| {
                let d = n
                    .attr("datetime")
                    .map(str::to_owned)
                    .unwrap_or_else(|| txt(n));
                let mut nums = d
                    .split(|c: char| !c.is_ascii_digit())
                    .filter(|v| !v.is_empty());
                format!(
                    "{}-{:0>2}-{:0>2}",
                    nums.next().unwrap_or_default(),
                    nums.next().unwrap_or_default(),
                    nums.next().unwrap_or_default()
                )
            })
            .unwrap_or_default();
        let id = format!(
            "game-news-{}-{}",
            s.0,
            url.path()
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or_default()
        );
        let cover = a
            .select(&sel("img"))
            .next()
            .and_then(|n| n.attr("data-original").or(n.attr("src")))
            .and_then(|v| base.join(v).ok())
            .filter(|u| u.scheme() == "https")
            .map(String::from)
            .unwrap_or_default();
        let topic = if title.contains("予告") {
            "预告"
        } else if title.contains("ガチャ") {
            "卡池"
        } else if title.contains("開催") || title.contains("イベント") {
            "活动"
        } else {
            "更新"
        };
        events.push(Event {
            id,
            game: s.0.into(),
            topic: topic.into(),
            title,
            date,
            source: s.1.into(),
            url: url.to_string(),
            desc: "".into(),
            cover,
            nodes: vec![],
            checked: 0,
            outfits: vec![],
        });
    }
    if events.is_empty() {
        Err("未识别到公告，保留上次结果".into())
    } else {
        Ok(events)
    }
}
async fn get(client: &Client, url: &str) -> Result<String> {
    let res = client
        .get(url)
        .timeout(Duration::from_secs(14))
        .send()
        .await
        .map_err(|_| "连接失败")?;
    if !res.status().is_success() {
        return Err(format!("HTTP {}", res.status()));
    }
    let bytes=crate::response::limited(res,8_000_000,"响应过大").await?;
    Ok(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_owned())
}
fn merged(c: &Catalog) -> Vec<Event> {
    static SEED: std::sync::OnceLock<Vec<Event>> = std::sync::OnceLock::new();
    let mut rows = SEED
        .get_or_init(|| serde_json::from_str(include_str!("events.json")).expect("games seed"))
        .clone();
    for e in c.feeds.values().flat_map(|f| &f.events) {
        if e.game == "indie" || e.game == "ocg" {
            if let Some(old) = rows.iter_mut().find(|x| x.id == e.id) {
                if e.game == "ocg" {
                    *old = e.clone();
                    continue;
                }
                old.date = e.date.clone();
                old.nodes = e.nodes.clone();
                continue;
            }
        }
        if (!e.nodes.is_empty() || !e.outfits.is_empty()) && e.id.starts_with("game-news-") {
            if let Some(row) = rows.iter_mut().find(|r| r.id == e.id) {
                if !e.nodes.is_empty() {
                    // Pre-upgrade caches have generic labels and may include unrelated
                    // bonus banners. Prefer verified windows when the same times recur.
                    if row.nodes.is_empty()
                        || !row
                            .nodes
                            .iter()
                            .all(|n| e.nodes.iter().any(|x| n.kind == x.kind && n.when == x.when))
                    {
                        row.nodes = e.nodes.clone();
                    }
                }
                if row.outfits.is_empty() && !e.outfits.is_empty() {
                    row.outfits = e.outfits.clone();
                }
                continue;
            }
        }
        if !rows
            .iter()
            .any(|a| a.url.trim_end_matches('/') == e.url.trim_end_matches('/') || a.id == e.id)
        {
            rows.push(e.clone())
        }
    }
    // This preview and the final campaign share the same four distribution dates.
    // Leave the preview visible if it ever carries a different deadline.
    if let Some(campaign) = rows.iter().find(|e| e.id == "game-kara") {
        let dates = campaign.nodes.clone();
        rows.retain(|e| {
            e.id != "game-news-mahjong-oy5gsqfa5q"
                || e.nodes
                    .iter()
                    .any(|n| !dates.iter().any(|d| d.kind == n.kind && d.when == n.when))
        });
    }
    rows.sort_by(|a, b| b.date.cmp(&a.date));
    rows
}
async fn sync(app: &App, client: &Client, force: bool) -> Result<()> {
    let mut c: Catalog = config(&*app.db()?, CACHE)?;
    for s in SOURCES {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Games).await;
        let f = c.feeds.entry(s.1.to_string()).or_default();
        if now() - f.attempt
            < if force {
                60
            } else if s.0 == "indie" && f.error.is_empty() {
                86400
            } else {
                1800
            }
        {
            continue;
        }
        f.attempt = now();
        let retrieved = if s.0 == "indie" {
            indie::catalog(client).await
        } else {
            get(client, s.2).await.and_then(|html| parse(s, &html))
        };
        match retrieved {
            Ok(mut events) => {
                if matches!(s.0, "dori" | "mahjong") {
                    news::enrich(client, &mut events, &f.events).await;
                }
                for old in &f.events {
                    if !events.iter().any(|n| n.id == old.id) {
                        events.push(old.clone())
                    }
                }
                if s.0 != "indie" {
                    events.truncate(100);
                }
                f.events = events;
                f.error.clear();
                f.last = now();
                if f.first == 0 {
                    f.first = f.last
                }
            }
            Err(e) => f.error = e,
        }
        set_config(&*app.db()?, CACHE, &c)?;
        #[cfg(mobile)]
        crate::notification_plan::changed();
    }
    if c.wardrobe.update(client, force).await {
        set_config(&*app.db()?, CACHE, &c)?;
    }
    Ok(())
}
pub async fn run(app: &App, client: &Client) {
    let mut force = false;
    loop {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Games).await;
        if let Err(e) = sync(app, client, force).await {
            eprintln!("游戏公告：{e}")
        }
        force = tokio::select! {_=REFRESH.notified()=>true,_=tokio::time::sleep(Duration::from_secs(60))=>false};
    }
}
#[cfg(desktop)]
pub async fn data_api(axum::extract::State(s): axum::extract::State<Service>) -> Output<Catalog> {
    success(config(&*s.app.db().map_err(rejected)?, CACHE))
}
#[cfg(desktop)]
pub async fn refresh_api() -> Output<()> {
    REFRESH.notify_one();
    success(Ok(()))
}
#[tauri::command]
pub async fn games_refresh(app: State<'_, Arc<App>>) -> Result<()> {
    if let Some(service) = &app.collector {
        return service.post("games/refresh", json!({})).await;
    }
    REFRESH.notify_one();
    Ok(())
}
#[tauri::command]
pub async fn games_data(app: State<'_, Arc<App>>) -> Result<Value> {
    let mut connected = true;
    if let Some(service) = &app.collector {
        match service.get::<Catalog>("games").await {
            Ok(c) => {
                let db = app.db()?;
                if serde_json::to_vec(&config::<Catalog>(&db, CACHE)?).ok()
                    != serde_json::to_vec(&c).ok()
                {
                    set_config(&db, CACHE, &c)?
                }
            }
            Err(_) => connected = false,
        }
    }
    let db = app.db()?;
    let c: Catalog = config(&db, CACHE)?;
    let mut names = vec![];
    for s in SOURCES {
        let f = c.feeds.get(s.1).cloned().unwrap_or_default();
        names.push(json!({"game":s.0,"name":s.1,"url":s.2,"first":f.first,"last":f.last,"error":f.error,"count":f.events.len()}));
    }
    Ok(
        json!({"connected":connected,"wardrobe":c.wardrobe,"sources":names,"events":merged(&c),"prefs":config::<Prefs>(&db,PERSONAL)?,"alerts":config::<Vec<Value>>(&db,ALERTS)?}),
    )
}
#[tauri::command]
pub fn games_save(app: State<'_, Arc<App>>, key: String, value: Value) -> Result<()> {
    let db = app.db()?;
    if key.starts_with("game-alert-") {
        let mut alerts: Vec<Value> = config(&db, ALERTS)?;
        for a in &mut alerts {
            if a["id"] == key {
                a["read"] = json!(true)
            }
        }
        return set_config(&db, ALERTS, &alerts);
    }
    if key.len() > 240 || value.to_string().len() > 100000 {
        return Err("记录过长".into());
    }
    let mut prefs: Prefs = config(&db, PERSONAL)?;
    if value.is_null() {
        prefs.remove(&key);
    } else {
        prefs.insert(key, value);
    }
    set_config(&db, PERSONAL, &prefs)?;
    #[cfg(mobile)]
    crate::notification_plan::changed();
    Ok(())
}
fn enabled(p: &Prefs, e: &Event) -> bool {
    p.get(&format!("follow:{}", e.id))
        .or_else(|| p.get(&format!("sub:{}:{}", e.game, e.topic)))
        .and_then(Value::as_bool)
        == Some(true)
}
fn timing(n: &Node) -> Option<(i64,i64)> {
    let at = chrono::DateTime::parse_from_rfc3339(&n.when)
        .ok()?
        .timestamp();
    let before = if n.kind == "end" { 86400 } else { 1800 };
    Some((at-before,at))
}
fn due(n: &Node,t:i64) -> Option<i64>{
    let (start,at)=timing(n)?;
    (start<=t && t<at).then_some(at)
}
#[cfg(any(mobile,test))]
pub(crate) fn future_reminders(db:&Connection, stamp:i64) -> Result<Vec<crate::notification_plan::Reminder>> {
    let p:Prefs=config(db,PERSONAL)?;
    let mut out=Vec::new();
    if p.get("banner")!=Some(&Value::Bool(true)){ return Ok(out) }
    for e in merged(&config(db,CACHE)?).iter().filter(|e| enabled(&p,e)) {
        for n in &e.nodes {
            let Some((at,expires))=timing(n) else {continue};
            if at<=stamp { continue }
            let clock=chrono::DateTime::from_timestamp(expires,0).unwrap()
                .with_timezone(&chrono::Local).format("%m/%d %H:%M");
            out.push(crate::notification_plan::Reminder{
                key:format!("project:{}::{}:{}",e.id,n.id,expires),at,expires,
                title:e.title.clone(),body:format!("{} · {clock}",n.label),
            });
        }
    }
    Ok(out)
}
struct GameBanner {
    id: String,
    at: i64,
    deadline: i64,
    title: String,
    body: String,
}

fn check(db: &Connection, t: i64) -> Result<Vec<GameBanner>> {
    let p: Prefs = config(db, PERSONAL)?;
    let mut alerts: Vec<Value> = config(db, ALERTS)?;
    if alerts.is_empty()
        && !p
            .iter()
            .any(|(k, v)| (k.starts_with("follow:") || k.starts_with("sub:")) && *v == true)
    {
        return Ok(Vec::new());
    }
    let mut send = vec![];
    let events = merged(&config(db, CACHE)?);
    let previous = alerts.len();
    alerts.retain(|a| {
        events.iter().any(|e| {
            a["projectId"] == e.id
                && enabled(&p, e)
                && e.nodes
                    .iter()
                    .any(|n| a["nodeId"] == n.id && a["stamp"] == n.when && due(n, t).is_some())
        })
    });
    let mut changed = alerts.len() != previous;
    let desktop = p.get("banner") == Some(&Value::Bool(true));
    for e in events.iter().filter(|e| enabled(&p, e)) {
        for n in &e.nodes {
            let Some(at) = due(n, t) else { continue };
            let id = format!("game-alert-{}-{}-{}", e.id, n.id, at);
            let clock = chrono::DateTime::from_timestamp(at, 0)
                .unwrap()
                .with_timezone(&chrono::Local)
                .format("%m/%d %H:%M");
            let created = if let Some(a) = alerts.iter().find(|a| a["id"] == id) {
                if a["read"] == true || a["desktop"] != true {
                    continue;
                }
                a["at"].as_i64().unwrap_or(0)
            } else {
                let message = format!("{} · {}", n.label, clock);
                alerts.insert(0,json!({"id":id,"projectId":e.id,"sessionId":"","nodeId":n.id,"at":t,"stamp":n.when,"title":e.title,"message":message,"read":false,"desktop":desktop}));
                changed = true;
                t
            };
            let key = format!("project:{}::{}:{}", e.id, n.id, at);
            if desktop && t - created <= 600 && !crate::workspace::already_sent(db, &key)? {
                let lang = crate::locale::current();
                let label = lang.notice(&n.label);
                send.push(GameBanner {
                    id: key,
                    at: created,
                    deadline: at,
                    title: lang.label(&e.title).to_owned(),
                    body: format!("{label} · {clock}"),
                });
            }
        }
    }
    if changed {
        alerts.truncate(500);
        set_config(db, ALERTS, &alerts)?;
    }
    Ok(send)
}

pub async fn deliver(app: &App, rules: Option<&crate::workspace::AlertRules>) {
    let Ok(list) = app.db().and_then(|db| check(&db, now())) else {
        return;
    };
    let Some(rules) = rules else { return };
    if list.is_empty()
        || crate::native::notification_permission(false)
            .await
            .unwrap_or(0)
            != 2
    {
        return;
    }
    for e in list {
        if !crate::workspace::banner_allowed(rules, e.at, now()) || e.deadline <= now() {
            continue;
        }
        let lang = crate::locale::current();
        let (title, body) = if rules.hide_body {
            (lang.reminder(), lang.message())
        } else {
            (e.title.as_str(), e.body.as_str())
        };
        crate::workspace::deliver_once(app, &e.id, title, body).await;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "fetches the current public games index pages without reading any account data"]
    async fn live_game_indexes() {
        let client = crate::http_client().unwrap();
        let mut failures=Vec::new();
        for source in SOURCES {
            let response=get(&client,source.2).await.and_then(|s|parse(source,&s));
            match response {
                Ok(rows) if !rows.is_empty() => {
                    println!("{} · {}",source.1,rows.len());
                    assert!(rows.iter().all(|e| !e.title.trim().is_empty() && e.url.starts_with("https://")));
                }
                other => failures.push((source.1, other.err().unwrap_or_else(||"empty".into()))),
            }
        }
        for (lang,domain) in [("jp","hololive-official-cardgame.com"),("en","en.hololive-official-cardgame.com")] {
            let url=format!("https://{domain}/cardlist/cardsearch/?view=text");
            let response=get(&client,&url).await.and_then(|s| cards::page(lang,&s));
            match response {
                Ok(rows) if !rows.is_empty() => {
                    println!("{lang} · {} printed cards",rows.len());
                    assert!(rows.iter().all(|r|r["id"].as_str().is_some_and(|id|id.starts_with(lang)) && r["img"].as_str().is_some_and(|v|v.starts_with("/wp-content/"))));
                }
                other => failures.push((lang, other.err().unwrap_or_else(||"empty".into()))),
            }
        }
        assert!(failures.is_empty(),"{failures:?}");
    }

    #[test]
    fn mahjong_preview_only_survives_if_it_has_a_distinct_date() {
        let mut c = Catalog::default();
        let mut preview = merged(&c)
            .into_iter()
            .find(|e| e.id == "game-kara")
            .unwrap();
        preview.id = "game-news-mahjong-oy5gsqfa5q".into();
        preview.nodes.truncate(4);
        let found = |c: &Catalog| {
            merged(c)
                .iter()
                .any(|e| e.id == "game-news-mahjong-oy5gsqfa5q")
        };
        assert!(!found(&c));
        c.feeds
            .entry("mahjong".into())
            .or_default()
            .events
            .push(preview);
        assert!(!found(&c));
        c.feeds.get_mut("mahjong").unwrap().events[0].nodes[0].when = "2026-11-28".into();
        assert!(found(&c));
    }
    #[test]
    fn cached_generic_periods_keep_verified_dori_links_and_follow_new_times() {
        let mut c = Catalog::default();
        let find = |cat: &Catalog| {
            merged(cat)
                .into_iter()
                .find(|e| e.id == "game-news-dori-66855")
                .unwrap()
        };
        let mut cache = find(&c);
        assert_eq!(cache.outfits.len(), 2);
        cache.outfits.clear();
        cache.nodes.sort_by_key(|n| n.when.clone());
        for n in &mut cache.nodes {
            n.label = "时段 1".into()
        }
        c.feeds
            .entry("archive".into())
            .or_default()
            .events
            .push(cache);
        let current = find(&c);
        assert_eq!(current.outfits.len(), 2);
        assert_eq!(current.nodes[0].label, "活动 · 开始");
        assert_eq!(current.nodes[3].label, "招募 · 截止");
        c.feeds.get_mut("archive").unwrap().events[0].nodes[0].when =
            "2026-12-06T10:00:00+09:00".into();
        assert_eq!(find(&c).nodes[0].when, "2026-12-06T10:00:00+09:00");
    }
    #[test]
    fn real_deadlines() {
        let rows = merged(&Catalog::default());
        let e = rows.iter().find(|e| e.id == "game-kara").unwrap();
        assert_eq!(e.nodes.len(), 5);
        assert!(due(&e.nodes[0], 0).is_none());
        let n = &e.nodes[4];
        let at = chrono::DateTime::parse_from_rfc3339(&n.when)
            .unwrap()
            .timestamp();
        assert_eq!(due(n, at - 86400), Some(at));
        assert_eq!(due(n, at), None);
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("create table config(key text primary key,data text);")
            .unwrap();
        set_config(
            &db,
            PERSONAL,
            &json!({"sub:mahjong:活动":true,"follow:game-kara":true,"banner":true}),
        )
        .unwrap();
        crate::workspace::schema(&db).unwrap();
        let plan=future_reminders(&db,at-86401).unwrap();
        assert!(plan.iter().any(|r|r.at==at-86400 && r.expires==at));
        assert!(future_reminders(&db,at-86400).unwrap().iter().all(|r|r.expires!=at));
        let first = check(&db, at - 60).unwrap();
        assert_eq!(first.len(), 1);
        // Failed sends remain retryable without duplicating the in-app reminder.
        assert_eq!(check(&db, at - 45).unwrap()[0].id, first[0].id);
        assert_eq!(config::<Vec<Value>>(&db, ALERTS).unwrap().len(), 1);
        db.execute("INSERT INTO desktop_delivery VALUES(?1)", [&first[0].id])
            .unwrap();
        assert!(plan.iter().any(|r|r.key==first[0].id));
        assert!(check(&db, at - 30).unwrap().is_empty());
        assert!(check(&db, at).unwrap().is_empty());
        assert!(config::<Vec<Value>>(&db, ALERTS).unwrap().is_empty());
        set_config(
            &db,
            PERSONAL,
            &json!({"sub:mahjong:活动":true,"follow:game-kara":false}),
        )
        .unwrap();
        assert!(!enabled(&config(&db, PERSONAL).unwrap(), e));
    }
    #[test]
    fn unknown_layout() {
        for source in SOURCES {
            assert!(parse(source, "<html>not found</html>").is_err())
        }
    }
}

#[cfg(test)]
mod recorded_pages {
    use super::*;
    #[test]
    #[ignore = "requires privately stored official HTML snapshots"]
    fn verify_sources() {
        let dir = std::path::PathBuf::from(std::env::var("HOLO_GAME_FIXTURES").unwrap());
        let read = |s: &str| std::fs::read_to_string(dir.join(s)).unwrap();
        for (label, file) in [
            ("Holo Dori 官网", "dori"),
            ("Holo 麻将官网", "mj"),
            ("GameWith", "dorigame"),
        ] {
            let s = SOURCES.iter().find(|s| s.1 == label).unwrap();
            let rows = parse(s, &read(file)).unwrap();
            assert!(
                rows.iter()
                    .all(|e| chrono::NaiveDate::parse_from_str(&e.date, "%Y-%m-%d").is_ok()),
                "{}",
                rows[0].date
            );
            println!("{} {} {}", label, rows.len(), rows[0].date);
        }
        for (label, file, expected) in [
            ("OCG 日版", "productjp", "2027-02-12"),
            ("OCG 英文版", "producten", "2027-03-19"),
        ] {
            let rows = parse(SOURCES.iter().find(|s| s.1 == label).unwrap(), &read(file)).unwrap();
            std::fs::write(
                dir.join(format!("{file}.json")),
                serde_json::to_vec(&rows).unwrap(),
            )
            .unwrap();
            assert!(
                rows.iter().any(|e| e.date == expected),
                "{label} dates {:?}",
                rows.iter().map(|e| &e.date).collect::<Vec<_>>()
            );
        }
        let mut games = std::collections::BTreeSet::new();
        for i in 1..=8 {
            let (rows, _) = indie::parse_page(&read(&format!("indie{i}"))).unwrap();
            games.extend(rows.into_iter().map(|e| e.id));
        }
        assert_eq!(games.len(), 60);
        for (lang, count, max) in [("jp", 3318, 222), ("en", 2283, 153)] {
            let mut ids = std::collections::BTreeSet::new();
            for i in 1..=max {
                let rows = cards::page(lang, &read(&format!("{lang}-{i}"))).unwrap();
                for row in rows {
                    assert!(ids.insert(row["id"].as_str().unwrap().to_string()));
                    assert!(!row["name"].as_str().unwrap().is_empty());
                    if row["no"] == "hBP01-104" {
                        assert!(row["lines"].as_array().is_some_and(|a| !a.is_empty()))
                    }
                }
            }
            assert_eq!(ids.len(), count);
        }
    }
}
