//! Local HTTP server. No web server or listener is compiled into a phone.
#[cfg(test)]
use super::Client;
use super::{read_token, MAX_BATCH};
use crate::model::{BiliAccount, Preset, Snapshot, Translation};
use crate::{
    local_add_bili_account, local_add_bili_collection, local_add_youtube_channel, local_refresh,
    local_set_bookmark, local_set_source_enabled, local_snapshot, local_translate_tweet, now,
    store, synchronizer, App,
};
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use subtle::ConstantTimeEq;

const LISTEN: &str = "127.0.0.1:17683";
const VERSION: u8 = 1;
const MAX_INBOX: usize = 256 * 1024;

#[derive(Clone)]
pub(crate) struct Service {
    pub(crate) app: Arc<App>,
    token: Arc<str>,
}

pub async fn serve(data_dir: PathBuf) -> io::Result<()> {
    let token = read_token(&data_dir.join("token"))?;
    let listen = tokio::net::TcpListener::bind(LISTEN).await?;
    crate::backup::recover_on_start(&data_dir, true).map_err(io::Error::other)?;
    let app = Arc::new(App::open(data_dir, None)?);
    {
        let db = app.db().map_err(io::Error::other)?;
        store::heartbeat(&db, now()).map_err(io::Error::other)?;
        #[cfg(target_os = "macos")]
        crate::hold_awake_for_observation(store::audit_started(&db).map_err(io::Error::other)?);
    }
    let service = Service {
        app: app.clone(),
        token: token.into(),
    };
    let router = api_router(service);
    tokio::spawn(synchronizer(app, || {}));
    println!("Holo Box 采集服务 v{VERSION} 正在监听 {LISTEN}");
    axum::serve(listen, router).await
}

fn api_router(service: Service) -> Router {
    Router::new()
        .route("/v1/status", get(status))
        .route("/v1/snapshot", get(snapshot))
        .route("/v1/subscriptions", get(subscriptions))
        .route(
            "/v1/settings",
            post(settings).layer(DefaultBodyLimit::max(MAX_BATCH)),
        )
        .route("/v1/subscriptions/bilibili", post(add_bilibili))
        .route(
            "/v1/subscriptions/bilibili/collection",
            post(add_bili_collection),
        )
        .route("/v1/subscriptions/youtube", post(add_youtube))
        .route("/v1/subscriptions/enabled", post(set_enabled))
        .route("/v1/check-sources", post(check_sources))
        .route("/v1/refresh", post(refresh))
        .route("/v1/resume", post(resume))
        .route("/v1/fan", get(crate::fan::api))
        .route(
            "/v1/fan/settings",
            post(crate::fan::settings_api).layer(DefaultBodyLimit::max(MAX_BATCH)),
        )
        .route("/v1/fan/refresh", post(crate::fan::refresh_api))
        .route(
            "/v1/art",
            get(crate::gallery::api).post(crate::gallery::write_api),
        )
        .route("/v1/audit", get(audit))
        .route("/v1/translation", post(translate))
        .route("/v1/bookmarks", post(set_bookmark))
        .route("/v1/materials", get(materials))
        .route(
            "/v1/materials/changes",
            post(change_material).layer(DefaultBodyLimit::max(MAX_BATCH)),
        )
        .route("/v1/inbox", get(inbox))
        .route("/v1/banners", get(banners))
        .route("/v1/inbox/read", post(mark_inbox))
        .route(
            "/v1/inbox/displayed",
            post(read_displayed).layer(DefaultBodyLimit::max(MAX_INBOX)),
        )
        .route(
            "/v1/inbox/delete",
            post(dismiss_inbox).layer(DefaultBodyLimit::max(MAX_INBOX)),
        )
        .route(
            "/v1/notification-rules",
            get(alert_rules).post(save_alert_rules),
        )
        .route("/v1/games/cards", get(crate::games::cards::api))
        .route("/v1/games", get(crate::games::data_api))
        .route("/v1/games/refresh", post(crate::games::refresh_api))
        .route("/v1/projects", get(crate::projects::api::data_api))
        .route("/v1/projects/agenda", get(crate::projects::api::agenda_api))
        .route(
            "/v1/projects/review",
            get(crate::projects::api::review_api).post(crate::projects::api::write_api),
        )
        .route("/v1/projects/follow", post(crate::projects::api::write_api))
        .route(
            "/v1/projects/alerts",
            get(crate::projects::api::alerts_api).post(crate::projects::api::write_api),
        )
        .route(
            "/v1/projects/refresh",
            post(crate::projects::api::refresh_api),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
        .route_layer(middleware::from_fn_with_state(service.clone(), authorize))
        .with_state(service)
}

async fn authorize(State(service): State<Service>, request: Request, next: Next) -> Response {
    let provided = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let mut result = if provided
        .is_some_and(|value| bool::from(value.as_bytes().ct_eq(service.token.as_bytes())))
    {
        next.run(request).await
    } else {
        failure(StatusCode::UNAUTHORIZED, "采集服务令牌无效").into_response()
    };
    result.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    result
}

pub(crate) type Output<T> = Result<Json<T>, (StatusCode, Json<Value>)>;

fn failure(status: StatusCode, message: impl Into<String>) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "error": message.into() })))
}

pub(crate) fn rejected(message: String) -> (StatusCode, Json<Value>) {
    failure(StatusCode::UNPROCESSABLE_ENTITY, message)
}

pub(crate) fn success<T>(result: Result<T, String>) -> Output<T> {
    result.map(Json).map_err(rejected)
}

async fn status(State(service): State<Service>) -> Output<Value> {
    let db = service.app.db().map_err(rejected)?;
    let sources = store::sources(&db).map_err(rejected)?;
    let status = json!({ "apiVersion": VERSION, "time": now(), "features": ["workbench", "inbox", "projects", "art", "lost", "fan", "games", "banners", "translationTargets", "fanWeek"],
            "enabledSources": sources.iter().filter(|source| source.enabled).count(),
            "syncing": service.app.busy.load(std::sync::atomic::Ordering::Relaxed)
        });
    // This optional hint must never make the health check fail.
    #[cfg(target_os = "macos")]
    let status = crate::idle_cache::with_activity_hint(status, &db);
    Ok(Json(status))
}

async fn materials(State(service): State<Service>) -> Output<crate::workspace::MaterialList> {
    success(crate::workspace::material_list(
        &*service.app.db().map_err(rejected)?,
    ))
}

async fn change_material(
    State(service): State<Service>,
    Json(change): Json<crate::workspace::MaterialChange>,
) -> Output<()> {
    success(crate::workspace::apply(
        &mut *service.app.db().map_err(rejected)?,
        &change,
        false,
    ))
}

#[derive(Deserialize)]
struct InboxQuery {
    #[serde(default)]
    after: i64,
}

async fn inbox(
    State(service): State<Service>,
    axum::extract::Query(query): axum::extract::Query<InboxQuery>,
) -> Output<Vec<crate::workspace::InboxEvent>> {
    success(crate::workspace::inbox(
        &*service.app.db().map_err(rejected)?,
        query.after,
    ))
}

async fn banners(State(service): State<Service>) -> Output<crate::workspace::BannerBatch> {
    success(crate::workspace::banner_batch(
        &*service.app.db().map_err(rejected)?,
        now(),
    ))
}

async fn read_displayed(
    State(service): State<Service>,
    Json(ids): Json<Vec<String>>,
) -> Output<()> {
    success(crate::workspace::read_ids(
        &*service.app.db().map_err(rejected)?,
        &ids,
    ))
}

async fn mark_inbox(
    State(service): State<Service>,
    Json(read): Json<crate::workspace::ReadInbox>,
) -> Output<()> {
    success(crate::workspace::mark_read(
        &*service.app.db().map_err(rejected)?,
        read.id.as_deref(),
    ))
}

async fn dismiss_inbox(
    State(service): State<Service>,
    Json(target): Json<crate::workspace::InboxDelete>,
) -> Output<Vec<String>> {
    success(crate::workspace::dismiss_inbox(
        &*service.app.db().map_err(rejected)?,
        &target,
    ))
}

async fn alert_rules(State(service): State<Service>) -> Output<crate::workspace::AlertRules> {
    success(crate::workspace::rules(
        &*service.app.db().map_err(rejected)?,
    ))
}

async fn save_alert_rules(
    State(service): State<Service>,
    Json(rules): Json<crate::workspace::AlertRules>,
) -> Output<()> {
    success(crate::workspace::set_config(
        &*service.app.db().map_err(rejected)?,
        "alert_rules_v1",
        &rules,
    ))
}

async fn snapshot(State(service): State<Service>) -> Output<Snapshot> {
    success(local_snapshot(&service.app))
}

async fn subscriptions(State(service): State<Service>) -> Output<Value> {
    let db = service.app.db().map_err(rejected)?;
    let settings = store::settings(&db).map_err(rejected)?;
    Ok(Json(json!({
        "revision": store::settings_revision(&db).map_err(rejected)?,
        "sources": store::sources(&db).map_err(rejected)?,
        "favorites": settings.favorites,
        "presets": settings.presets,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsUpdate {
    expected_revision: u64,
    favorites: Vec<String>,
    presets: Vec<Preset>,
    x_feed: Option<String>,
    rsshub: Option<String>,
    rsshub_backup: Option<String>,
    feed_proxy_port: Option<u16>,
}

async fn settings(
    State(service): State<Service>,
    Json(update): Json<SettingsUpdate>,
) -> Output<()> {
    let mut db = service.app.db().map_err(rejected)?;
    if store::settings_revision(&db).map_err(rejected)? != update.expected_revision {
        return Err(failure(
            StatusCode::CONFLICT,
            "订阅设置已在另一台设备更新，请刷新后再保存",
        ));
    }
    let mut settings = store::settings(&db).map_err(rejected)?;
    settings.favorites = update.favorites;
    settings.presets = update.presets;
    if let Some(url) = update.x_feed {
        settings.x_feed = url;
    }
    if let Some(url) = update.rsshub {
        settings.rsshub = url;
    }
    if let Some(port) = update.feed_proxy_port {
        settings.feed_proxy_port = port;
    }
    if let Some(url) = update.rsshub_backup {
        settings.rsshub_backup=Some(url);
    }
    crate::validate_settings(&settings).map_err(rejected)?;
    store::save_settings(&mut db, &settings, &service.app.members).map_err(rejected)?;
    service.app.wake.notify_one();
    service.app.gallery_wake.notify_one();
    Ok(Json(()))
}

async fn check_sources(State(service): State<Service>) -> Output<Value> {
    success(crate::feed_routes::diagnose(&service.app).await)
}

async fn refresh(State(service): State<Service>) -> Output<()> {
    success(local_refresh(&service.app, false))
}
async fn resume(State(service): State<Service>) -> Output<()> {
    success(local_refresh(&service.app, true))
}

async fn add_bilibili(
    State(service): State<Service>,
    Json(account): Json<BiliAccount>,
) -> Output<()> {
    success(local_add_bili_account(&service.app, account))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CollectionRequest {
    url: String,
    member_id: Option<String>,
}

async fn add_bili_collection(
    State(service): State<Service>,
    Json(input): Json<CollectionRequest>,
) -> Output<String> {
    success(local_add_bili_collection(&service.app, input.url, input.member_id).await)
}

#[derive(Deserialize)]
struct BookmarkRequest {
    id: String,
    saved: bool,
}

async fn set_bookmark(
    State(service): State<Service>,
    Json(input): Json<BookmarkRequest>,
) -> Output<()> {
    success(local_set_bookmark(&service.app, input.id, input.saved))
}

#[derive(Deserialize)]
struct Channel {
    channel: String,
}

async fn add_youtube(State(service): State<Service>, Json(input): Json<Channel>) -> Output<String> {
    success(local_add_youtube_channel(&service.app, input.channel).await)
}

#[derive(Deserialize)]
struct Enabled {
    id: String,
    enabled: bool,
}

async fn set_enabled(State(service): State<Service>, Json(input): Json<Enabled>) -> Output<()> {
    success(local_set_source_enabled(
        &service.app,
        input.id,
        input.enabled,
    ))
}

#[derive(Deserialize)]
struct ActivityRequest {
    id: String,
    #[serde(default)]
    target: crate::locale::Language,
}

async fn translate(
    State(service): State<Service>,
    Json(input): Json<ActivityRequest>,
) -> Output<Translation> {
    success(local_translate_tweet(&service.app, input.id, input.target).await)
}

async fn audit(State(service): State<Service>) -> Output<Value> {
    let db = service.app.db().map_err(rejected)?;
    success(store::audit(&db, &service.app.members))
}

#[cfg(test)]
#[tokio::test]
async fn fan_api_is_isolated_and_retries_after_disconnection() {
    // No production address, credentials, databases or external refreshes.
    let dir = std::env::temp_dir().join(format!("holo-fan-http-{}-{}", std::process::id(), now()));
    std::fs::create_dir(&dir).unwrap();
    let listen = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listen.local_addr().unwrap());
    let token = "c".repeat(64);
    std::fs::write(dir.join("token"), &token).unwrap();
    let conf = json!({"url":url,"tokenFile":dir.join("token")});
    std::fs::write(dir.join("collector.json"), conf.to_string()).unwrap();
    let app = Arc::new(App::open(dir.join("server"), None).unwrap());
    let client = App::open(dir.join("client"), Client::load(&dir).unwrap()).unwrap();
    let service = Service {
        app: app.clone(),
        token: token.into(),
    };
    let router = api_router(service);
    let task = tokio::spawn(async move { axum::serve(listen, router).await.unwrap() });
    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .get(format!("{url}/v1/fan"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let api = client.collector.as_ref().unwrap();
    let initial = crate::fan::read_feed(&client).await.unwrap();
    assert_eq!(initial["jobs"], json!([]));
    let before: Value = api.get("subscriptions").await.unwrap();
    crate::workspace::set_config(
        &client.db().unwrap(),
        "fan_personal_v1",
        &json!({"policy":{"enabled":true,"sites":["youtube","bilibili","x"]}}),
    )
    .unwrap();
    let feed = crate::fan::read_feed(&client).await.unwrap();
    assert_eq!(feed["connected"], true);
    assert!(feed["jobs"].as_array().unwrap().len() >= 24);
    assert_eq!(api.get::<Value>("subscriptions").await.unwrap(), before);
    assert!(api
        .post::<()>("fan/settings", json!({"custom":{"x:/invalid":"bad"}}))
        .await
        .is_err());
    // A valid large policy used to exceed the generic 64 KiB request limit.
    let blocked = (0..2000)
        .map(|i| format!("youtube:UC{i:022}"))
        .collect::<Vec<_>>();
    let large = json!({"enabled":true, "blocked":blocked});
    assert!(large.to_string().len() > 65536);
    api.post::<()>("fan/settings", large).await.unwrap();
    assert!(api
        .post::<()>("fan/settings", json!({"blocked":["x".repeat(MAX_BATCH)]}))
        .await
        .unwrap_err()
        .contains("过大的操作"));
    api.post::<()>("fan/refresh", json!({})).await.unwrap();
    assert!(api.post::<()>("fan/refresh", json!({})).await.is_err());
    task.abort();
    let _ = task.await;
    crate::workspace::set_config(
        &client.db().unwrap(),
        "fan_personal_v1",
        &json!({"policy":{"enabled":false,"sites":[]}}),
    )
    .unwrap();
    let cached = crate::fan::read_feed(&client).await.unwrap();
    assert_eq!(cached["connected"], false);
    assert_eq!(cached["jobs"], feed["jobs"]);
    let back = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut conf = conf;
    conf["url"] = json!(format!("http://{}", back.local_addr().unwrap()));
    std::fs::write(dir.join("collector.json"), conf.to_string()).unwrap();
    drop(client);
    let client = App::open(dir.join("client"), Client::load(&dir).unwrap()).unwrap();
    let router = api_router(Service {
        app: app.clone(),
        token: "c".repeat(64).into(),
    });
    let task = tokio::spawn(async move { axum::serve(back, router).await.unwrap() });
    let again = crate::fan::read_feed(&client).await.unwrap();
    assert_eq!(again["connected"], true);
    assert_eq!(again["jobs"], json!([]));
    task.abort();
    let _ = task.await;
    drop(client);
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(all(test, target_os = "macos"))]
#[tokio::test]
async fn suspended_window_updates_local_cache_without_overwriting_restores() {
    use crate::idle_cache::{stale, Idle};
    use std::sync::atomic::Ordering;

    let at = now();
    let dir = std::env::temp_dir().join(format!("hb-idle-{}-{at}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let listen = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listen.local_addr().unwrap());
    let token = "a".repeat(64);
    std::fs::write(dir.join("token"), &token).unwrap();
    let conf = json!({"url":url,"tokenFile":dir.join("token")});
    std::fs::write(dir.join("collector.json"), conf.to_string()).unwrap();
    let app = Arc::new(App::open(dir.join("server"), None).unwrap());
    let client = App::open(dir.join("client"), Client::load(&dir).unwrap()).unwrap();
    let router = api_router(Service {
        app: app.clone(),
        token: token.into(),
    });
    let task = tokio::spawn(async move { axum::serve(listen, router).await.unwrap() });
    let mut idle = Idle::default();
    client.last_foreground.store(at, Ordering::Release);
    assert!(!idle.tick(&client, at + 60).await.unwrap());
    assert!(stale(&client, at - 1));
    assert!(idle.tick(&client, at + 120).await.unwrap());
    assert!(!idle.tick(&client, at + 180).await.unwrap());

    let post = json!({"id":"x:1","memberIds":[],"platform":"x","kind":"post","title":"one",
        "publisher":"user","role":"fan","summary":"a","publishedAt":at,"receivedAt":at,
        "url":"https://x.com/one/status/1"});
    app.db()
        .unwrap()
        .execute(
            "INSERT INTO activities VALUES('x:1',?1,?1,?2)",
            rusqlite::params![at, post.to_string()],
        )
        .unwrap();
    {
        let _restore = client.snapshot_sync.lock().await;
        assert!(!idle.tick(&client, at + 240).await.unwrap());
    }
    assert!(idle.tick(&client, at + 300).await.unwrap());
    assert!(!idle.tick(&client, at + 360).await.unwrap());
    app.db()
        .unwrap()
        .execute(
            "INSERT INTO live_events VALUES('youtube:1',?1,'live')",
            [at],
        )
        .unwrap();
    assert!(idle.tick(&client, at + 420).await.unwrap());
    assert!(idle.tick(&client, at + 2220).await.unwrap());
    task.abort();
    let _ = task.await;
    assert!(idle.tick(&client, at + 2280).await.is_err());
    let fallback = crate::offline_snapshot(&client, client.collector.as_ref().unwrap()).unwrap();
    assert_eq!(fallback.activities[0].id, "x:1");
    drop((client, app));
    std::fs::remove_dir_all(dir).unwrap();
}
