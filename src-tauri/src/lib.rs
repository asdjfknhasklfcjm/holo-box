mod games;
mod backup;
mod lan;
mod updates;
mod desktop;
mod history;
mod bili_collection;
mod bili_public;
mod feed_routes;
mod calendar;
mod lost;
mod gallery;
mod fan;
mod collector;
mod extras;
mod media;
mod model;
mod native;
mod locale;
mod offline;
#[cfg(target_os="macos")]
mod idle_cache;
mod projects;
mod provider;
mod yahoo_realtime;
mod shorts;
mod store;
mod sync_policy;
mod response;
mod workspace;
mod youtube_comments;
mod platform;
#[cfg(any(mobile,test))]
mod notification_plan;
#[cfg(any(mobile,test))]
mod phone_usage;
mod inline_player;

use shorts::play_shorts;

use futures_util::{stream, StreamExt};
use model::{now, BiliAccount, CollectorStatus, Member, Settings, Snapshot, Source, Translation};
use serde_json::json;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tauri::{Emitter, Manager, State};
use tokio::sync::Notify;

struct App {
    feed_health: feed_routes::Health,
    lan: lan::Runtime,
    db: Mutex<rusqlite::Connection>,
    members: Vec<Member>,
    wake: Notify,
    project_wake: Notify,
    gallery_wake: Notify,
    busy: AtomicBool,
    data_dir: PathBuf,
    collector: Option<collector::Client>,
    workspace_sync: tokio::sync::Mutex<()>,
    inbox_sync: tokio::sync::Mutex<()>,
    snapshot_sync: tokio::sync::Mutex<()>,
    #[cfg(target_os="macos")]
    last_foreground: std::sync::atomic::AtomicI64,
    download_wake: Notify,
    cancel_video: AtomicBool,
    #[cfg(mobile)]
    budget: phone_usage::Budget,
}

impl App {
    fn open(data_dir: PathBuf, collector: Option<collector::Client>) -> std::io::Result<Self> {
        std::fs::create_dir_all(&data_dir)?;
        let members = serde_json::from_str::<Vec<Member>>(include_str!("members.json"))?;
        let fresh = !data_dir.join("holo-box.sqlite3").exists();
        let db = store::open(&data_dir.join("holo-box.sqlite3"), &members)
            .map_err(std::io::Error::other)?;
        // Only our private app directories. A CLI data directory may be a
        // user-selected folder shared with unrelated programs.
        #[cfg(unix)]
        if matches!(data_dir.file_name().and_then(|s|s.to_str()),Some("com.holobox.desktop"|"com.holobox.collector"|"com.holobox.mobile")) && !data_dir.is_symlink() {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&data_dir,std::fs::Permissions::from_mode(0o700))?;
            for name in ["holo-box.sqlite3","holo-box.sqlite3-wal","holo-box.sqlite3-shm","collector-cache.json","collector.json"] {
                let file=data_dir.join(name);
                if file.is_file() && !file.is_symlink() {
                    std::fs::set_permissions(file,std::fs::Permissions::from_mode(0o600))?;
                }
            }
        }
        if fresh {
            workspace::set_config(&db,"fresh_profile",&true).map_err(std::io::Error::other)?;
        }
        Ok(Self {
            lan: lan::Runtime::default(),
            feed_health: Default::default(),
            db: Mutex::new(db),
            members,
            wake: Notify::new(),
            project_wake: Notify::new(),
            gallery_wake: Notify::new(),
            busy: AtomicBool::new(false),
            data_dir,
            collector,
            workspace_sync: tokio::sync::Mutex::new(()),
            inbox_sync: tokio::sync::Mutex::new(()),
            snapshot_sync: tokio::sync::Mutex::new(()),
            #[cfg(target_os="macos")]
            last_foreground: std::sync::atomic::AtomicI64::new(0),
            download_wake: Notify::new(),
            cancel_video: AtomicBool::new(false),
            #[cfg(mobile)]
            budget: phone_usage::Budget::default(),
        })
    }

    fn db(&self) -> Result<std::sync::MutexGuard<'_, rusqlite::Connection>, String> {
        self.db.lock().map_err(|_| "无法打开本地资料库".into())
    }
}

fn local_snapshot(app: &App) -> Result<Snapshot, String> {
    snapshot_from(app, &*app.db()?)
}
fn snapshot_from(app: &App, db:&rusqlite::Connection) -> Result<Snapshot, String> {
    Ok(Snapshot {
        calendar_lives: Vec::new(),
        members: store::all_members(db, &app.members)?,
        lost: lost::list(db)?,
        activities: store::timeline(db)?,
        bookmarks: store::bookmarks(db)?,
        short_catalog: store::short_catalog(db)?,
        sources: store::sources(db)?,
        settings: store::settings(db)?,
        settings_revision: store::settings_revision(db)?,
        collector: None,
        syncing: app.busy.load(Ordering::Relaxed),
        audit_started: store::audit_started(db)?,
        now: now(),
    })
}

fn offline_snapshot(app:&App, service:&collector::Client) -> Result<Snapshot,String> {
    let cached = { let db=app.db()?; offline::cached(&db, || service.cached()) };
    if let Ok(Some(s))=cached {return Ok(s);}
    // After restoring a local pair the previous snapshot belongs to the old
    // selection. Read the restored source of truth without opening it for writes.
    if let Ok(path)=backup::origin(app) {
        if let Ok(db)=rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY) {
            if let Ok(tx)=db.unchecked_transaction() {
                if let Ok(s)=snapshot_from(app,&tx) {return Ok(s);}
            }
        }
    }
    local_snapshot(app)
}

#[tauri::command]
async fn snapshot(app: State<'_, Arc<App>>) -> Result<Snapshot, String> {
    #[cfg(target_os="macos")]
    app.last_foreground.store(now(), Ordering::Release);
    let Some(service) = &app.collector else {
        let mut snapshot = local_snapshot(&app)?;
        snapshot.calendar_lives = calendar::followed(&*app.db()?, &snapshot.activities)?;
        return Ok(snapshot);
    };
    let _serial = app.snapshot_sync.lock().await;
    let result = service.get::<Snapshot>("snapshot").await;
    let connected = result.is_ok();
    let mut snapshot = match result {
        Ok(snapshot) => {
            if let Err(error) = app.db().and_then(|db| offline::cache(&db,&snapshot)) {
                eprintln!("无法保存采集服务离线缓存: {error}");
            }
            snapshot
        }
        Err(_) => offline_snapshot(&app,service)?,
    };
    snapshot.calendar_lives = calendar::followed(&*app.db()?, &snapshot.activities)?;
    snapshot.now = now();
    snapshot.syncing &= connected;
    snapshot.collector = Some(CollectorStatus {
        address: service.address().into(),
        connected,
    });
    Ok(snapshot)
}

fn local_refresh(app: &App, reconnect:bool) -> Result<(), String> {
    store::queue_refresh(&*app.db()?,reconnect)?;
    app.wake.notify_one();
    Ok(())
}

#[tauri::command]
async fn refresh(app: State<'_, Arc<App>>, reconnect:Option<bool>) -> Result<(), String> {
    let reconnect=reconnect.unwrap_or(false);
    match &app.collector {
        Some(service) => service.post(if reconnect {"resume"} else {"refresh"}, json!({})).await,
        None => local_refresh(&app, reconnect),
    }
}

fn validate_settings(settings: &Settings) -> Result<(), String> {
    if !settings.x_feed.contains("{handle}") {
        return Err("X 订阅网址需要包含 {handle}，用于替换为成员账号".into());
    }
    provider::validated_url(&settings.x_feed.replace("{handle}", "example"))?;
    let hub = provider::validated_url(&settings.rsshub)?;
    if let Some(root) = settings.rsshub_backup.as_deref().filter(|v| !v.is_empty()) {
        let other = provider::validated_url(root)?;
        if other.query().is_some() || other.fragment().is_some() || other == hub {
            return Err("请填写不同的 RSSHub 备用根地址".into());
        }
    }
    if hub.query().is_some() || hub.fragment().is_some() {
        return Err("RSSHub 地址请填写实例根地址".into());
    }
    Ok(())
}

#[tauri::command]
async fn save_settings(
    app: State<'_, Arc<App>>,
    settings: Settings,
    expected_revision: Option<u64>,
) -> Result<(), String> {
    if let Some(service) = &app.collector {
        return service
            .post(
                "settings",
                json!({
                    "favorites": settings.favorites,
                    "presets": settings.presets,
                "xFeed": settings.x_feed,
                "rsshub": settings.rsshub,
                "rsshubBackup": settings.rsshub_backup,
                "feedProxyPort": settings.feed_proxy_port,
                    "expectedRevision": expected_revision.ok_or("请刷新共享订阅后重新保存")?,
                }),
            )
            .await;
    }
    validate_settings(&settings)?;
    store::save_settings(&mut *app.db()?, &settings, &app.members)?;
    app.gallery_wake.notify_one();
    app.wake.notify_one();
    Ok(())
}

fn bili_number(value: &str, host: &str) -> Result<String, String> {
    let value = value.trim();
    let value = if value.starts_with("https://") || value.starts_with("http://") {
        let url = url::Url::parse(value).map_err(|_| "请输入 B 站空间或直播间链接")?;
        if url.host_str() != Some(host) {
            return Err("请输入对应的 B 站空间或直播间链接".into());
        }
        url.path()
            .trim_matches('/')
            .split('/')
            .next()
            .unwrap_or("")
            .to_owned()
    } else {
        value.to_owned()
    };
    let value = value.trim_start_matches('0');
    if value.is_empty() || value.len() > 20 || value.bytes().any(|c| !c.is_ascii_digit()) {
        return Err("UID 和直播间号必须为正整数".into());
    }
    Ok(value.into())
}

fn local_add_bili_account(app: &App, account: BiliAccount) -> Result<(), String> {
    let uid = bili_number(&account.uid, "space.bilibili.com")?;
    let room = account
        .room
        .as_deref()
        .filter(|room| !room.trim().is_empty())
        .map(|room| bili_number(room, "live.bilibili.com"))
        .transpose()?;
    let mut db = app.db()?;
    let members = store::all_members(&db, &app.members)?;
    let label = account.label.trim();
    let label = if label.is_empty() {
        format!("UP 主 {uid}")
    } else {
        label.chars().take(80).collect()
    };
    if account.creator {
        let official = app
            .members
            .iter()
            .find(|member| member.bilibili.as_deref() == Some(uid.as_str()));
        let custom = Member::custom(
            "bilibili",
            &uid,
            label,
            format!("https://space.bilibili.com/{uid}"),
            String::new(),
        );
        let member = official.unwrap_or(&custom);
        let role = if official.is_some() {
            "official"
        } else {
            "creator"
        };
        let sources = bili_sources(
            &uid,
            room.or_else(|| member.room.clone()),
            &member.name,
            Some(member.id.clone()),
            account.dynamic,
            role,
        );
        store::subscribe_creator(&mut db, member, official.is_none(), sources)?;
    } else {
        if account
            .member_id
            .as_ref()
            .is_some_and(|id| !members.iter().any(|member| &member.id == id))
        {
            return Err("关联成员不存在".into());
        }
        let sources = bili_sources(
            &uid,
            room,
            &label,
            account.member_id,
            account.dynamic,
            "fan",
        );
        store::add_sources(&mut db, sources.into_iter())?;
    }
    app.wake.notify_one();
    Ok(())
}

#[tauri::command]
async fn add_bili_account(app: State<'_, Arc<App>>, account: BiliAccount) -> Result<(), String> {
    match &app.collector {
        Some(service) => service.post("subscriptions/bilibili", json!(account)).await,
        None => local_add_bili_account(&app, account),
    }
}

async fn local_add_bili_collection(app: &App, url: String, member_id: Option<String>) -> Result<String, String> {
    let collection = bili_collection::CollectionId::from_link(&url)?;
    let uid = collection.owner.to_string();
    let members = store::all_members(&*app.db()?, &app.members)?;
    let owner = members.iter().find(|member| member.bilibili.as_deref() == Some(&uid));
    let member = match member_id {
        Some(id) => Some(members.iter().find(|member| member.id == id).ok_or("关联成员不存在")?),
        None => owner,
    };
    let role = if member.is_some_and(|item| item.bilibili.as_deref() == Some(&uid) && item.group != "自订主播") {
        "official"
    } else {
        "creator"
    };
    let client = http_client().map_err(|_| "无法连接 B 站")?;
    let (title, publisher) = tokio::join!(collection.title(&client), collection.publisher(&client));
    let title = title?;
    let mut source = Source::new("biliCollection", member.map(|item| item.id.clone()), &title, &collection.account(), role);
    source.publisher = publisher.ok().or_else(|| owner.map(|item| item.name.clone()));
    store::subscribe_collection(&*app.db()?, &source)?;
    app.wake.notify_one();
    Ok(title)
}

#[tauri::command]
async fn add_bili_collection(app: State<'_, Arc<App>>, url: String, member_id: Option<String>) -> Result<String, String> {
    match &app.collector {
        Some(service) => service.post("subscriptions/bilibili/collection", json!({ "url": url, "memberId": member_id })).await,
        None => local_add_bili_collection(&app, url, member_id).await,
    }
}

fn local_set_bookmark(app: &App, id: String, saved: bool) -> Result<(), String> {
    store::set_bookmark(&*app.db()?, &id, saved)
}

#[tauri::command]
async fn set_bookmark(app: State<'_, Arc<App>>, id: String, saved: bool) -> Result<(), String> {
    match &app.collector {
        Some(service) => service.post("bookmarks", json!({ "id": id, "saved": saved })).await,
        None => local_set_bookmark(&app, id, saved),
    }
}

fn bili_sources(
    uid: &str,
    room: Option<String>,
    label: &str,
    member_id: Option<String>,
    dynamic: bool,
    role: &str,
) -> Vec<Source> {
    [
        Some(Source::new(
            "biliVideo",
            member_id.clone(),
            label,
            uid,
            role,
        )),
        dynamic.then(|| Source::new("biliDynamic", member_id.clone(), label, uid, role)),
        room.map(|room| Source::new("biliLive", member_id, label, &room, role)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

async fn local_add_youtube_channel(app: &App, channel: String) -> Result<String, String> {
    let url = provider::youtube_channel_url(&channel)?;
    let base = http_client().map_err(|_| "无法初始化频道连接")?;
    let client = app.feed_health.subscription_client(&base, store::settings(&*app.db()?)?.feed_proxy_port)?;
    let body = download(&client, url)
        .await
        .map_err(|error| format!("读取 YouTube 频道失败：{error}"))?;
    let profile = provider::youtube_channel_profile(&body)?;
    let official = app
        .members
        .iter()
        .find(|member| member.youtube.as_deref() == Some(profile.id.as_str()));
    let custom = Member::custom(
        "youtube",
        &profile.id,
        profile.title,
        format!("https://www.youtube.com/channel/{}", profile.id),
        profile.avatar,
    );
    let member = official.unwrap_or(&custom);
    let role = if official.is_some() {
        "official"
    } else {
        "creator"
    };
    let source = Source::new(
        "youtube",
        Some(member.id.clone()),
        &member.name,
        &profile.id,
        role,
    );
    let mut db = app.db()?;
    store::subscribe_creator(&mut db, member, official.is_none(), [source])?;
    app.wake.notify_one();
    Ok(member.name.clone())
}

#[tauri::command]
async fn add_youtube_channel(app: State<'_, Arc<App>>, channel: String) -> Result<String, String> {
    match &app.collector {
        Some(service) => {
            service
                .post("subscriptions/youtube", json!({ "channel": channel }))
                .await
        }
        None => local_add_youtube_channel(&app, channel).await,
    }
}

fn translation_source(db:&rusqlite::Connection,id:&str) -> Result<String,String> {
    use rusqlite::OptionalExtension;
    if let Some(a)=store::load_activity(db,id)? {
        return Ok(if a.summary.is_empty() {a.title} else {a.summary})
    }
    if fan::has_post(db,id)? {
        return db.query_row("SELECT json_extract(data,'$.item.summary') FROM fan_items WHERE id=?1",
            [id],|r|r.get(0)).map_err(workspace::error);
    }
    db.query_row("SELECT json_extract(data,'$.activity.summary') FROM inbox_events
        WHERE id=?1 AND dismissed_at IS NULL",[format!("post:{id}")],|r|r.get(0))
        .optional().map_err(workspace::error)?.ok_or("找不到这条推文".into())
}
async fn local_translate_tweet(app: &App, id: String, target:locale::Language) -> Result<Translation, String> {
    let post = id.strip_prefix("x:").filter(|post| {
        !post.is_empty() && post.len() <= 20 && post.bytes().all(|b| b.is_ascii_digit())
    }).ok_or("请选择一条 X 推文")?;
    let original={
        let db = app.db()?;
        let original=translation_source(&db,&id)?;
        if let Some(cached) = store::translation(&db, &id,target)? {return Ok(cached);}
        original
    };
    let client = http_client().map_err(|_| "无法连接翻译服务")?;
    let url=provider::validated_url(&format!("https://api.fxtwitter.com/status/{post}/{}",target.code()))?;
    let body=download(&client,url).await.map_err(|error|format!("翻译暂不可用：{error}"))?;
    let translated=extras::tweet_translation(&body,post,target)?;
    let db=app.db()?;
    if translation_source(&db,&id)?!=original { return Err("原帖已更新，请重新翻译".into()); }
    store::save_translation(&db,&id,target,&translated)?;
    Ok(translated)
}

fn offline_translation(app:&App,id:&str,target:locale::Language) -> Option<Translation> {
    let path=backup::origin(app).ok()?;
    let db=rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    translation_source(&db,id).ok()?;
    store::translation(&db,id,target).ok()?
}
#[tauri::command]
async fn translate_tweet(app: State<'_, Arc<App>>, id: String, target:Option<locale::Language>) -> Result<Translation, String> {
    let target=target.unwrap_or_else(locale::current);
    if let Some(service)=&app.collector {
        match service.post::<Translation>("translation",json!({"id":id,"target":target})).await {
            Ok(mut t) if t.target_lang.is_empty() && target==locale::Language::Simplified => {
                t.target_lang=target.code().into();
                Ok(t)
            }
            Ok(t) if target.accepts(&t.target_lang)=>Ok(t),
            Ok(_)=>Err("采集服务未返回所选语言的译文，请更新采集服务".into()),
            Err(e) if e=="无法连接 Holo Box 采集服务"=>offline_translation(&app,&id,target).ok_or(e),
            Err(e)=>Err(e)
        }
    } else {local_translate_tweet(&app,id,target).await}
}

fn local_set_source_enabled(app: &App, id: String, enabled: bool) -> Result<(), String> {
    store::set_source_enabled(&*app.db()?, &id, enabled)?;
    app.wake.notify_one();
    Ok(())
}

#[tauri::command]
async fn set_source_enabled(
    app: State<'_, Arc<App>>,
    id: String,
    enabled: bool,
) -> Result<(), String> {
    match &app.collector {
        Some(service) => {
            service
                .post(
                    "subscriptions/enabled",
                    json!({ "id": id, "enabled": enabled }),
                )
                .await
        }
        None => local_set_source_enabled(&app, id, enabled),
    }
}

async fn read_audit(app: &App) -> Result<serde_json::Value, String> {
    match &app.collector {
        Some(service) => service.get("audit").await,
        None => store::audit(&*app.db()?, &app.members),
    }
}

#[tauri::command]
async fn audit(app: State<'_, Arc<App>>) -> Result<serde_json::Value, String> {
    read_audit(&app).await
}

#[tauri::command]
async fn export_report(app: State<'_, Arc<App>>) -> Result<String, String> {
    let report = read_audit(&app).await?;
    let path = app.data_dir.join("holo-box-acceptance.json");
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&report).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

fn http_client() -> Result<reqwest::Client, reqwest::Error> {
    client_builder().build()
}
fn client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .user_agent(concat!("HoloBox/", env!("CARGO_PKG_VERSION"), " (personal RSS reader)"))
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let same_local = attempt.previous().first().is_some_and(|first| {
                first.scheme() == "http" && first.origin() == attempt.url().origin()
            });
            if attempt.previous().len() >= 5 || (attempt.url().scheme() != "https" && !same_local) {
                attempt.error("订阅重定向不受支持")
            } else {
                attempt.follow()
            }
        }))
}

async fn synchronizer(app: Arc<App>, on_change: impl Fn() + Sync) {
    let client = match http_client() {
        Ok(client) => client,
        Err(error) => {
            eprintln!("同步初始化失败: {error}");
            return;
        }
    };
    tokio::join!(
        games::run(&app,&client), games::cards::run(&app,&client), fan::run(&app, &client), gallery::run(&app, &client), lost::run(&app, &client, &on_change),
        sync_sources(&app, &client, &on_change), verify_youtube(&app, &client, &on_change),
        workspace::verify_replays(&app, &client, &on_change), projects::sync(&app, &client, &on_change),
        projects::alert_loop(&app), projects::supplemental_loop(&app,&client), projects::watch_streams(&app, &client, &on_change));
}

async fn sync_sources(app: &App, client: &reqwest::Client, on_change: impl Fn()) {
    loop {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Core).await;
        let pending = app.db().and_then(|db| {
            store::heartbeat(&db, now())?;
            store::next_source(&db)
        });
        if let Ok(Some((source, settings))) = pending {
            if !app.busy.swap(true, Ordering::Relaxed) {
                on_change();
            }
            let result = pull(client, &source, &settings, app).await;
            if let Err(error) = app
                .db()
                .and_then(|mut db| store::record(&mut db, &source, &settings, result))
            {
                eprintln!("写入同步结果失败: {error}");
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
            on_change();
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        } else {
            if app.busy.swap(false, Ordering::Relaxed) {
                on_change();
            }
            tokio::select! {
                _ = app.wake.notified() => {},
                _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => {},
            }
        }
    }
}

async fn verify_youtube(app: &App, client: &reqwest::Client, on_change: impl Fn()) {
    loop {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Core).await;
        match app.db().and_then(|db| store::youtube_watch_candidates(&db, now())) {
            Ok(candidates) if !candidates.is_empty() => {
                // Do not verify hundreds of old uploads on a metered link.
                // The normal query already orders active/upcoming streams first.
                #[cfg(mobile)]
                let candidates=if app.budget.allowed(phone_usage::Task::Video) {candidates} else {
                    app.db().map(|db|candidates.into_iter().filter(|id| {
                        store::load_activity(&db,id).ok().flatten().is_some_and(|a|matches!(a.live_status.as_deref(),Some("live"|"upcoming")))
                    }).take(2).collect::<Vec<_>>()).unwrap_or_default()
                };
                if candidates.is_empty(){
                    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                    continue;
                }
                let Ok(subscription_client) = app.db().and_then(|db|store::settings(&db))
                    .and_then(|cfg|app.feed_health.subscription_client(client,cfg.feed_proxy_port)) else {
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                    continue;
                };
                let client = &subscription_client;
                let results: Vec<_> = stream::iter(candidates)
                    .map(|activity_id| async move {
                        let result = verify_youtube_video(client, &activity_id).await;
                        (activity_id, result)
                    })
                    .buffer_unordered(4)
                    .collect()
                    .await;
                match app.db().and_then(|mut db| store::record_youtube_watch_checks(&mut db, &results, now())) {
                    Ok(true) => on_change(),
                    Ok(false) => (),
                    Err(error) => eprintln!("写入 YouTube 分类核对结果失败: {error}"),
                }
            }
            Ok(_) => (),
            Err(error) => eprintln!("读取 YouTube 待核对条目失败: {error}"),
        }
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
}

async fn verify_youtube_video(client: &reqwest::Client, activity_id: &str) -> Option<extras::YoutubeWatch> {
    let id = activity_id.strip_prefix("youtube:").filter(|id| extras::valid_youtube_id(id))?;
    let body = download_body(youtube_watch(client, id)).await.ok()?;
    extras::youtube_watch_type(&body, id, now())
}

const YOUTUBE_WEB_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";

fn youtube_watch(client: &reqwest::Client, id: &str) -> reqwest::RequestBuilder {
    client
        .get("https://www.youtube.com/watch")
        .query(&[("v", id), ("hl", "en")])
        .header(reqwest::header::USER_AGENT, YOUTUBE_WEB_AGENT)
        .timeout(std::time::Duration::from_secs(7))
}

async fn pull(
    client: &reqwest::Client,
    source: &Source,
    settings: &Settings,
    app: &App,
) -> Result<provider::FeedResult, String> {
    if source.kind == "biliCollection" {
        return bili_collection::CollectionId::from_account(&source.account)?.fetch(client, source).await;
    }
    if matches!(source.kind.as_str(), "biliLive" | "biliVideo") {
        return feed_routes::pull(client, &app.feed_health, source, settings).await;
    }
    let url = provider::feed_url(source, settings)?;
    if source.kind == "biliDynamic" {
        let public = provider::validated_url(&format!(
            "https://api.bilibili.com/x/polymer/web-dynamic/v1/opus/feed/space?host_mid={}",
            source.account,
        ))?;
        let public_result = download(client, public)
            .await
            .and_then(|body| extras::bili_opus(&body, source, now()));
        match public_result {
            Ok(mut activities) => {
                let confirmed = app.db().and_then(|db| store::confirmed_opus(&db))?;
                // The public list omits publication timestamps. Look up each
                // unknown post so a failed detail request cannot block older posts.
                stream::iter(activities.iter_mut().filter(|a| !confirmed.contains(&a.id)))
                    .for_each_concurrent(4, |activity| {
                        confirm_bili_publication(client, activity, &source.account)
                    })
                    .await;
                return Ok(provider::FeedResult {
                    activities,
                    ..Default::default()
                });
            }
            Err(primary) => {
                return feed_routes::pull(client, &app.feed_health, source, settings)
                    .await
                    .map(|mut feed| {
                        feed.via.get_or_insert_with(|| "RSSHub 1".into());
                        feed
                    })
                    .map_err(|backup| format!("B 站图文：{primary}，RSSHub：{backup}"))
            }
        }
    }

    let subscription_client;
    let client = if feed_routes::uses_proxy(source, settings) {
        subscription_client = app.feed_health.subscription_client(client, settings.feed_proxy_port)?;
        &subscription_client
    } else { client };
    let use_fallback = source.kind == "x" && settings.x_feed == model::DEFAULT_X_FEED;
    let result = if source.kind == "youtube" {
        feed_routes::youtube(client, &app.feed_health, source, settings).await
    } else if use_fallback {
        feed_routes::pull(client, &app.feed_health, source, settings).await
    } else {
        fetch_feed(client, url, source, &app.members).await
    };
    let mut feed = match result {
        Err(primary) if use_fallback => {
            let search_error = match feed_routes::search_x(client, &app.feed_health, source).await {
                Ok(mut feed) => {feed.via=Some("Yahoo!".into()); return Ok(feed)},
                Err(error) => error,
            };
            match feed_routes::fx(client, &app.feed_health, source).await {
                Ok(mut feed) => {feed.via=Some("FxTwitter".into()); Ok(feed)},
                Err(secondary) => {
                    let reason=format!("{primary} | Yahoo!: {search_error} | FxTwitter: {secondary}");
                    if yahoo_realtime::can_recover(source, &search_error, &reason) {
                        if let Some(recovered)=yahoo_realtime::recover(client, source, app, &reason).await {
                            return Ok(recovered)
                        }
                    }
                    Err(reason)
                }
            }
        }
        result => result,
    }?;
    if source.kind == "youtube" {
        let latest = feed
            .activities
            .iter()
            .max_by_key(|a| a.published_at)
            .map(|a| &a.id);
        let changed = source.latest_youtube_upload.as_ref() != latest;
        let shorts_due = source
            .shorts_checked_at
            .is_none_or(|time| now() - time >= 3600)
            || changed;
        let replays_due = source
            .replays_checked_at
            .is_none_or(|time| now() - time >= 1800)
            || changed;
        let (shorts, streams) = tokio::join!(
            youtube_channel_page(client, &source.account, "shorts", shorts_due),
            youtube_channel_page(client, &source.account, "streams", replays_due),
        );
        feed.shorts = shorts.and_then(|body| extras::youtube_shorts(&body, &source.account));
        feed.replays = streams.and_then(|body| extras::youtube_replays(&body, &source.account));
    }
    Ok(feed)
}

async fn youtube_channel_page(
    client: &reqwest::Client,
    channel: &str,
    tab: &str,
    due: bool,
) -> Option<Vec<u8>> {
    if !due {
        return None;
    }
    let url = provider::validated_url(&format!(
        "https://www.youtube.com/channel/{channel}/{tab}?hl=en"
    ))
    .ok()?;
    download_body(
        client
            .get(url)
            .header(reqwest::header::USER_AGENT, YOUTUBE_WEB_AGENT)
            .timeout(std::time::Duration::from_secs(7)),
    )
    .await
    .ok()
}

async fn confirm_bili_publication(
    client: &reqwest::Client,
    activity: &mut model::Activity,
    uid: &str,
) {
    let Some(id) = activity
        .id
        .strip_prefix("bilibili:dynamic:")
        .and_then(|id| id.parse::<u64>().ok())
    else {
        return;
    };
    let request = |url: String| {
        client
            .get(url)
            .header(
                reqwest::header::USER_AGENT,
                "Mozilla/5.0 (compatible; HoloBox/0.1)",
            )
            .header(reqwest::header::REFERER, "https://www.bilibili.com/")
            .timeout(std::time::Duration::from_secs(5))
    };
    let page = request(format!("https://www.bilibili.com/opus/{id}"));
    if let Ok(body) = download_body(page).await {
        extras::confirm_opus_page_date(&body, activity, uid, now());
    }
    if activity.date_unknown {
        let detail = request(format!(
            "https://api.bilibili.com/x/polymer/web-dynamic/v1/detail?id={id}"
        ));
        if let Ok(body) = download_body(detail).await {
            extras::confirm_opus_date(&body, activity, uid, now());
        }
    }
}

async fn fetch_feed(
    client: &reqwest::Client,
    url: url::Url,
    source: &Source,
    members: &[Member],
) -> Result<provider::FeedResult, String> {
    let body = download(client, url).await?;
    provider::parse(source, &body, members, now())
}

async fn download(client: &reqwest::Client, url: url::Url) -> Result<Vec<u8>, String> {
    download_body(client.get(url)).await
}

async fn download_body(request: reqwest::RequestBuilder) -> Result<Vec<u8>, String> {
    let response = request
        .send()
        .await
        .map_err(feed_routes::network_error)?;
    if !response.status().is_success() {
        return Err(sync_policy::http_failure(response.status().as_u16(),
            response.headers().get(reqwest::header::RETRY_AFTER).and_then(|value| value.to_str().ok()), now()));
    }
    provider::validated_url(response.url().as_str())?;
    response::limited(response,4_000_000,"订阅体积超过 4 MB").await
}

#[cfg(target_os = "macos")]
fn hold_awake_for_observation(started: i64) {
    if !std::env::args_os().any(|argument| argument == "--observe") {
        return;
    }
    let remaining = started + 72 * 3600 - now();
    if remaining > 0 {
        let result = std::process::Command::new("/usr/bin/caffeinate")
            .args([
                "-i",
                "-t",
                &remaining.to_string(),
                "-w",
                &std::process::id().to_string(),
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if let Err(error) = result {
            eprintln!("无法延缓空闲休眠: {error}");
        }
    }
}

// Only advertise a ready database after the whole restore check and first
// write succeeded. The UI can retry without a second set of workers or a reset.
fn prepare_local(data_dir: PathBuf) -> Result<Arc<App>, (native::StartupProblem,String)> {
    use native::StartupProblem as Problem;
    backup::recover_on_start(&data_dir, false).map_err(|reason|(Problem::Recovery,reason))?;
    let service = collector::Client::load(&data_dir).map_err(|e|(Problem::Collector,e.to_string()))?;
    let state = Arc::new(App::open(data_dir, service).map_err(|e|(Problem::Database,e.to_string()))?);
    if state.collector.is_none() {
        let db = state.db().map_err(|e|(Problem::Database,e))?;
        store::heartbeat(&db, now()).map_err(|e|(Problem::Database,e))?;
        #[cfg(target_os = "macos")]
        hold_awake_for_observation(store::audit_started(&db).map_err(|e|(Problem::Database,e))?);
    }
    Ok(state)
}

fn start_local(app: &tauri::AppHandle) -> Result<(), (native::StartupProblem, String)> {
    if app.try_state::<Arc<App>>().is_some() {
        return Ok(());
    }
    let dir=app.path().app_data_dir().map_err(|e|(native::StartupProblem::Database,e.to_string()))?;
    let state=prepare_local(dir)?;
    if !app.manage(state.clone()) {
        return Ok(());
    }
    native::init(app.clone());
    #[cfg(mobile)]
    tauri::async_runtime::spawn(platform::listen_mobile(app.clone()));
    #[cfg(mobile)]
    tauri::async_runtime::spawn(phone_usage::monitor(state.clone(),app.clone()));
    locale::init(&state);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    if let Err(err) = install_tray(app) {
        // The main window remains open and can still be quit normally.
        eprintln!("Holo Box tray is unavailable: {err}");
    }
    #[cfg(mobile)]
    tauri::async_runtime::spawn(notification_plan::run(state.clone()));
    #[cfg(target_os="macos")]
    if state.collector.as_ref().is_some_and(|c| c.address()=="http://127.0.0.1:17683") {
        tauri::async_runtime::spawn(idle_cache::run(state.clone()));
    }
    tauri::async_runtime::spawn(workspace::send_alerts(state.clone()));
    tauri::async_runtime::spawn(workspace::notification_clicks(app.clone()));
    tauri::async_runtime::spawn(media::run_downloads(app.clone(), state.clone()));
    if state.collector.is_some(){tauri::async_runtime::spawn(fan::retry_policy(state.clone()));}
    if state.collector.is_none() {
        let handle = app.clone();
        tauri::async_runtime::spawn(synchronizer(state, move || {
            let _ = handle.emit("sync-changed", ());
        }));
    }
    Ok(())
}

// A failing instance exposes the type only, never local paths or config.
// Retry goes through the same checked path as cold launch.
#[derive(Default)]
struct StartupState(Mutex<Option<native::StartupProblem>>);

#[tauri::command]
fn startup_check(gui: tauri::AppHandle, status: tauri::State<'_,StartupState>, retry:bool) -> Option<native::StartupProblem> {
    let Ok(mut problem) = status.0.lock() else {return Some(native::StartupProblem::Database)};
    if retry && problem.is_some() {
        *problem = start_local(&gui).err().map(|e|e.0);
    }
    *problem
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(desktop)]
    let mut args = std::env::args_os().skip(1);
    #[cfg(desktop)]
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--collector")) {
        let data_dir = args
            .next()
            .map(PathBuf::from)
            .expect("请提供采集服务数据目录");
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("无法启动采集服务");
        if let Err(error) = runtime.block_on(collector::serve(data_dir)) {
            eprintln!("采集服务启动失败: {error}");
            std::process::exit(1);
        }
        return;
    }
    let builder = tauri::Builder::default();
    // Acquire the desktop instance before opening SQLite or starting workers.
    #[cfg(target_os = "windows")]
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.unminimize();
                let _ = main.show();
                let _ = main.set_focus();
            }
        }))
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_dialog::init());
    #[cfg(target_os = "windows")]
    let builder = builder.plugin(tauri_plugin_notification::init());
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_holo_portable::init());
    builder
        .plugin(tauri_plugin_opener::init())
        .manage(StartupState::default())
        .setup(|app| {
            let status=app.state::<StartupState>();
            let mut gate=status.0.lock().map_err(|_| std::io::Error::other("Holo Box startup unavailable"))?;
            if let Err((kind, _reason))=start_local(app.handle()){
                *gate=Some(kind);
                #[cfg(target_os="macos")]
                native::startup_error(kind,&_reason);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            backup::personal_data,
            feed_routes::check_sources,
            updates::check_release, updates::download_release,
            lan::devices,
            #[cfg(target_os = "ios")]
            lan::scan_link_code,
            games::indie::game_steam, games::cards::game_cards,games::cards::game_card_detail, games::games_data, games::games_save, games::games_refresh,
            locale::set_language,
            desktop::desktop_options,
            desktop::test_banner,
            history::search_history,
            fan::fan_data,
            fan::fan_preferences,
            fan::fan_save,
            fan::fan_refresh,
            gallery::art_feed,
            gallery::art_edit,
            gallery::images::art_image,
            gallery::images::download_art,
            calendar::calendar_month,
            calendar::set_calendar_live,
            calendar::save_calendar_entry,
            calendar::delete_calendar_entry,
            projects::project_data,
            projects::project_review,
            projects::project_edit,
            projects::project_refresh,
            refresh,
            save_settings,
            add_bili_account,
            add_bili_collection,
            set_bookmark,
            add_youtube_channel,
            translate_tweet,
            play_shorts,
            workspace::workbench,
            workspace::change_material,
            workspace::mark_inbox_read,
            workspace::read_displayed,
            workspace::delete_inbox,
            workspace::save_alert_rules,
            workspace::export_materials,
            native::pick_workbench_path,
            platform::device,
            #[cfg(mobile)]
            phone_usage::mobile_activity,
            startup_check,
            platform::open_notification_settings,
            platform::export_file,
            platform::short_comments,
            platform::player_marker,
            inline_player::inline_video,
            platform::notification_tap,
            platform::player_progress,
            native::notification_access,
            native::notification_window_ready,
            media::downloads,
            media::save_download_settings,
            media::queue_download,
            media::retry_download,
            media::control_download,
            media::download_space,
            media::link_local_media,
            media::open_material_player,
            set_source_enabled,
            audit,
            export_report
        ])
        .build(tauri::generate_context!())
        .expect("启动 Holo Box 失败")
        .run(|_app, _event| {
            #[cfg(mobile)]
            if matches!(_event, tauri::RunEvent::Resumed) { notification_plan::changed(); }
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { has_visible_windows: false, .. } = _event {
                if let Some(window) = _app.get_webview_window("main") {
                    if matches!(window.is_visible(), Ok(false)) {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
            }
        });
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn install_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    let language=locale::current();
    let mut labels=Vec::new();
    let mut item= |id:&str, names:[&'static str;4]| -> tauri::Result<_> {
        let v=MenuItem::with_id(app,id,language.pick(names),true,None::<&str>)?;
        labels.push((v.clone(),names));
        Ok(v)
    };
    let open=item("show",["打开 Holo Box","開啟 Holo Box","Open Holo Box","Holo Box を開く"])?;
    let inbox=item("inbox",["打开我推","開啟我推","Open My Oshi","推しを開く"])?;
    let downloads=item("downloads",["下载队列","下載佇列","Downloads","ダウンロード"])?;
    let prefs=item("prefs",["设置…","設定…","Settings…","設定…"])?;
    let quit=item("quit",["退出 Holo Box","結束 Holo Box","Quit Holo Box","Holo Box を終了"])?;
    app.manage(locale::TrayLabels(labels));
    let menu = Menu::with_items(app, &[&open,&inbox,&downloads,&prefs,&quit])?;
    let mut tray = tauri::tray::TrayIconBuilder::with_id("holo-box")
        .menu(&menu).tooltip("Holo Box")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" | "inbox" | "downloads" | "prefs" => if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
                let _ = window.emit("tray-open",event.id().as_ref());
            },
            "quit" => app.exit(0),
            _ => (),
        });
    if let Some(icon) = app.default_window_icon() { tray = tray.icon(icon.clone()); }
    tray.build(app)?;
    if let Some(window) = app.get_webview_window("main") {
        let main = window.clone();
        // Only a close-to-tray followed by a real reopen counts. Ordinary
        // focus changes, notifications in a visible window and syncs do not.
        let hidden = AtomicBool::new(false);
        window.on_window_event(move |event| match event {
            tauri::WindowEvent::Focused(true) => {
                if hidden.swap(false, Ordering::Relaxed) {
                    let _ = main.emit("main-reopened", ());
                }
                #[cfg(target_os="macos")]
                if idle_cache::stale(&main.state::<Arc<App>>(), now()) {
                    let _ = main.emit("sync-changed", ());
                }
            }
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let exit=main.state::<Arc<App>>().db().and_then(|db|{
                    let active:i64=db.query_row("SELECT count(*) FROM download_jobs WHERE json_extract(data,'$.state') IN ('pending','downloading','merging')",[],|r|r.get(0)).map_err(workspace::error)?;
                    Ok(active==0 && workspace::config::<bool>(&db,"quit_on_close")?)
                }).unwrap_or(false);
                if exit {
                    main.app_handle().exit(0);
                } else if main.hide().is_ok() {
                    hidden.store(true, Ordering::Relaxed);
                }
            }
            _ => (),
        });
    }
    Ok(())
}

#[cfg(test)]
mod network_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn broken_service_or_storage_never_launches_empty_or_destroys_the_store() {
        use native::StartupProblem;
        use std::fs;
        let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("holo-cold-start-{}-{id}",std::process::id()));
        fs::create_dir(&root).unwrap();
        let cfg=root.join("collector.json");
        let db=root.join("holo-box.sqlite3");
        fs::write(&cfg,b"{").unwrap();
        assert_eq!(prepare_local(root.clone()).err().unwrap().0, StartupProblem::Collector);
        assert!(!db.exists());
        assert_eq!(fs::read(&cfg).unwrap(),b"{");
        fs::remove_file(&cfg).unwrap();
        fs::write(&db,b"incomplete database").unwrap();
        assert!(matches!(prepare_local(root.clone()).err().unwrap().0,StartupProblem::Recovery|StartupProblem::Database));
        assert_eq!(fs::read(&db).unwrap(), b"incomplete database");
        fs::remove_file(&db).unwrap();
        let app=prepare_local(root.clone()).unwrap();
        workspace::set_config(&app.db().unwrap(),"probe", &17_i32).unwrap();
        drop(app);
        fs::write(&cfg,b"[]").unwrap();
        assert_eq!(prepare_local(root.clone()).err().unwrap().0,StartupProblem::Collector);
        fs::remove_file(&cfg).unwrap();
        let second=prepare_local(root.clone()).unwrap();
        assert_eq!(workspace::config::<i32>(&second.db().unwrap(),"probe").unwrap(),17);
        drop(second);
        fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn polling_recovers_after_an_http_outage_and_imports_the_new_item() {
        let members: Vec<Member> = serde_json::from_str(include_str!("members.json")).unwrap();
        let mut db = store::open(std::path::Path::new(":memory:"), &members).unwrap();
        let source = store::sources(&db)
            .unwrap()
            .into_iter()
            .find(|source| source.id == "biliVideo:366690056")
            .unwrap();
        let settings = Settings::default();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url =
            url::Url::parse(&format!("http://{}/feed", listener.local_addr().unwrap())).unwrap();
        let stream = |video: &str| {
            format!(
                r#"
            <rss version="2.0"><channel><title>樱巫女Official 的 bilibili 空间</title>
            <link>https://space.bilibili.com/366690056</link>
            <description>投稿</description>
            <item><title>{video}</title><link>https://www.bilibili.com/video/{video}</link>
            <guid>{video}</guid><pubDate>Sat, 05 Dec 2026 01:00:00 +0800</pubDate></item>
            </channel></rss>"#
            )
        };
        let first = stream("BVFirst12345");
        let second = stream("BVSecond1234");
        let server = std::thread::spawn(move || {
            for (code, body) in [
                ("200 OK", first),
                ("503 Service Unavailable", String::new()),
                ("200 OK", second),
            ] {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                    .unwrap();
                let mut request = [0; 4096];
                let _ = socket.read(&mut request).unwrap();
                write!(socket, "HTTP/1.1 {code}\r\nContent-Type: application/rss+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(3))
            .build()
            .unwrap();
        for (expected_items, expected_success) in [(1, true), (1, false), (2, true)] {
            let response = fetch_feed(&client, url.clone(), &source, &members).await;
            assert_eq!(response.is_ok(), expected_success);
            store::record(&mut db, &source, &settings, response).unwrap();
            assert_eq!(store::timeline(&db).unwrap().len(), expected_items);
        }
        server.join().unwrap();
    }
}
