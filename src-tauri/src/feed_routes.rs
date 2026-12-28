//! Route health is private to this process and tracked per endpoint family.
//! A broken video route should not interrupt working live room checks.
use crate::{
    model::{now, Settings, Source},
    provider::{self, FeedResult},
    App,
};
use futures_util::{stream, StreamExt};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};
use url::Url;

const PRIMARY: &str = "https://rss.materium.io";
const BACKUP: &str = "https://rsshub.rssforever.com";

pub fn backup(settings: &Settings) -> Option<&str> {
    let primary = settings.rsshub.trim_end_matches('/');
    let root = settings
        .rsshub_backup
        .as_deref()
        .or_else(|| (primary == PRIMARY).then_some(BACKUP))?
        .trim_end_matches('/');
    (!root.is_empty() && root != primary).then_some(root)
}
pub fn uses_proxy(source: &Source, settings: &Settings) -> bool {
    source.kind == "youtube"
        || (source.kind == "x" && settings.x_feed == crate::model::DEFAULT_X_FEED)
}
pub fn changed(source: &Source, old: &Settings, new: &Settings) -> bool {
    (uses_proxy(source, old) && old.feed_proxy_port != new.feed_proxy_port)
        || provider::feed_url(source, old) != provider::feed_url(source, new)
        || alternate(source, old) != alternate(source, new)
}
fn alternate(s: &Source, cfg: &Settings) -> Option<Url> {
    let root = backup(cfg)?;
    match s.kind.as_str() {
        "biliLive" | "biliVideo" | "biliDynamic" => {
            let mut other = cfg.clone();
            other.rsshub = root.into();
            provider::feed_url(s, &other).ok()
        }
        // Never forward a custom template, its query parameters or its suffix.
        "x" if cfg.x_feed == crate::model::DEFAULT_X_FEED
            && cfg.rsshub.trim_end_matches('/') == PRIMARY
            && root == BACKUP =>
        {
            provider::validated_url(&format!("{root}/twitter/user/{}", s.account)).ok()
        }
        _ => None,
    }
}

#[derive(Default)]
pub struct Health {
    proxy: Mutex<Option<(u16, reqwest::Client)>>,
    paused: Mutex<HashMap<(String, String), (i64, String)>>,
    last_check: Mutex<Option<Instant>>,
    uploads_failed: Mutex<Option<Instant>>,
}

impl Health {
    fn blocked(&self, key: &(String, String), clock: i64) -> Option<String> {
        let mut map = self.paused.lock().ok()?;
        map.retain(|_, (until, _)| *until > clock);
        let (until, error) = map.get(key)?;
        Some(format!(
            "{} (Retry-After: {})",
            error.split(" (Retry-After:").next()?,
            until - clock
        ))
    }
    fn pause(&self, key: (String, String), reason: &str, clock: i64) {
        let seconds = crate::sync_policy::retry_after(reason).max(if reason.contains("HTTP 429") {
            900
        } else if [
            "HTTP 50",
            "HTTP 403",
            "HTTP 412",
            "返回 -352",
            "连接超时",
            "网络连接失败",
            "传输中断",
            "DNS 解析失败",
            "代理连接失败",
            "TLS 证书或握手失败",
            "有效的 RSS",
        ]
        .iter()
        .any(|tag| reason.contains(tag))
        {
            120
        } else {
            0
        });
        if seconds > 0 {
            if let Ok(mut map) = self.paused.lock() {
                map.insert(key, (clock + seconds, reason.into()));
            }
        }
    }
}

#[derive(Clone)]
enum Route {
    Feed(&'static str, Url),
    Official,
    Website,
    Uploads,
    Yahoo,
}
impl Route {
    fn label(&self) -> &'static str {
        match self {
            Self::Feed(name, _) => name,
            Self::Official => "Bilibili API",
            Self::Website => "YouTube Web",
            Self::Uploads => "YouTube Uploads",
            Self::Yahoo => "Yahoo!",
        }
    }
    async fn get(
        &self,
        client: &reqwest::Client,
        health: &Health,
        s: &Source,
    ) -> Result<FeedResult, String> {
        let endpoint = match self {
            Self::Feed(_, u) => u.origin().ascii_serialization(),
            Self::Official => "Bilibili API".into(),
            Self::Website | Self::Uploads | Self::Yahoo => self.label().to_owned(),
        };
        let key = (endpoint, s.kind.clone());
        if let Some(err) = health.blocked(&key, now()).filter(|_| s.kind != "youtube") {
            return Err(format!("⏸ {err}"));
        }
        let result = match self {
            Self::Yahoo => tokio::time::timeout(
                Duration::from_secs(6),
                crate::yahoo_realtime::fetch(client, s),
            )
            .await
            .unwrap_or_else(|_| Err("连接超时".into())),
            Self::Website => {
                let url = format!("https://www.youtube.com/channel/{}/videos?hl=en", s.account);
                let body = crate::download_body(
                    client
                        .get(url)
                        .header(reqwest::header::USER_AGENT, crate::YOUTUBE_WEB_AGENT)
                        .timeout(Duration::from_secs(6)),
                )
                .await?;
                let profile = provider::youtube_channel_profile(&body)?;
                if profile.id != s.account {
                    return Err("频道与订阅不符".into());
                }
                Ok(FeedResult::default())
            }
            Self::Uploads => {
                let body = crate::download_body(
                    client
                        .get(provider::uploads_url(s)?)
                        .timeout(Duration::from_secs(6)),
                )
                .await?;
                provider::parse_uploads(s, &body, now())
            }
            Self::Official => crate::bili_public::fetch(client, s).await,
            Self::Feed(_, url) => {
                crate::download_body(client.get(url.clone()).timeout(Duration::from_secs(6)))
                    .await
                    .and_then(|body| provider::parse(s, &body, &[], now()))
            }
        };
        if let Err(err) = &result {
            if s.kind != "youtube" {
                health.pause(key, err, now())
            }
        }
        result
    }
}
fn routes(s: &Source, cfg: &Settings) -> Result<Vec<Route>, String> {
    let mut list = vec![Route::Feed(
        if s.kind == "x" && cfg.x_feed != crate::model::DEFAULT_X_FEED {
            "X RSS"
        } else {
            "RSSHub 1"
        },
        provider::feed_url(s, cfg)?,
    )];
    if let Some(url) = alternate(s, cfg) {
        list.push(Route::Feed("RSSHub 2", url))
    }
    if matches!(s.kind.as_str(), "biliLive" | "biliVideo") {
        list.push(Route::Official)
    }
    Ok(list)
}

pub async fn pull(
    client: &reqwest::Client,
    health: &Health,
    s: &Source,
    cfg: &Settings,
) -> Result<FeedResult, String> {
    first_valid(routes(s, cfg)?, |route| async move {
        route.get(client, health, s).await
    })
    .await
}

async fn first_valid<F: std::future::Future<Output = Result<FeedResult, String>> + Send>(
    routes: Vec<Route>,
    mut fetch: impl FnMut(Route) -> F + Send,
) -> Result<FeedResult, String> {
    let mut errors = vec![];
    for route in routes {
        let label = route.label();
        match fetch(route).await {
            Ok(mut feed) => {
                if !errors.is_empty() {
                    feed.via = Some(label.into())
                }
                return Ok(feed);
            }
            Err(err) => errors.push(format!("{label}: {err}")),
        }
    }
    Err(errors.join(" | "))
}

fn fx_route(s: &Source) -> Result<Route, String> {
    let url =
        provider::validated_url(&crate::model::FXTWITTER_FEED.replace("{handle}", &s.account))?;
    Ok(Route::Feed("FxTwitter", url))
}
pub async fn fx(
    client: &reqwest::Client,
    health: &Health,
    s: &Source,
) -> Result<FeedResult, String> {
    fx_route(s)?.get(client, health, s).await
}
pub async fn search_x(
    client: &reqwest::Client,
    health: &Health,
    s: &Source,
) -> Result<FeedResult, String> {
    Route::Yahoo.get(client, health, s).await
}

// Run on the actual collector, using only saved endpoints and fixed public
// examples. Do not mutate subscriptions, last success or notification state.
pub async fn diagnose(app: &App) -> Result<Value, String> {
    let settings = crate::store::settings(&*app.db()?)?;
    crate::validate_settings(&settings)?;
    let client = crate::http_client().map_err(|_| "网络连接失败")?;
    let proxied = app
        .feed_health
        .subscription_client(&client, settings.feed_proxy_port)?;
    let mut checks = vec![];
    let channel = Source::new("youtube", None, "", "UCp6993wxpyDPHUpavwDFqgg", "official");

    checks.push((
        channel.clone(),
        Route::Feed("YouTube RSS", provider::feed_url(&channel, &settings)?),
    ));
    checks.push((channel.clone(), Route::Uploads));
    checks.push((channel, Route::Website));
    for (kind, account) in [
        ("biliLive", "21144047"),
        ("biliVideo", "332704117"),
        ("x", "tokino_sora"),
    ] {
        let source = Source::new(kind, None, "", account, "official");
        for route in routes(&source, &settings)? {
            checks.push((source.clone(), route))
        }
        if kind == "x" && settings.x_feed == crate::model::DEFAULT_X_FEED {
            checks.push((source.clone(), Route::Yahoo));
            checks.push((source.clone(), fx_route(&source)?));
        }
    }
    {
        let mut last = app
            .feed_health
            .last_check
            .lock()
            .map_err(|_| "网络连接失败")?;
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
            return Err("请间隔 30 秒再检测".into());
        }
        *last = Some(Instant::now());
    }
    let results = stream::iter(checks).map(|(s,r)| {
        let client=if uses_proxy(&s,&settings){&proxied}else{&client};
        async move{
            let start=Instant::now();
            let result=r.get(client,&app.feed_health,&s).await;
            json!({"kind":s.kind,"route":r.label(),"ms":start.elapsed().as_millis(),"error":result.err()})
        }
    }).buffered(5).collect::<Vec<_>>().await;
    Ok(json!(results))
}

#[tauri::command]
pub async fn check_sources(app: tauri::State<'_, std::sync::Arc<App>>) -> Result<Value, String> {
    if let Some(service) = &app.collector {
        return service.post("check-sources", json!({})).await.map_err(|e| {
            if e.contains("HTTP 404") {
                "请同步升级共享采集服务".into()
            } else {
                e
            }
        });
    }
    diagnose(&app).await
}

pub fn network_error(error: reqwest::Error) -> String {
    use std::error::Error;
    if error.is_timeout() {
        return "连接超时".into();
    }
    // Classify causes locally. Never log raw URLs, queries or proxy addresses.
    let mut cause = error.source();
    while let Some(e) = cause {
        let line = e.to_string().to_ascii_lowercase();
        if line.contains("dns") || line.contains("lookup address") {
            return "DNS 解析失败".into();
        }
        if line.contains("certificate") || line.contains("tls handshake") {
            return "TLS 证书或握手失败".into();
        }
        if line.contains("proxy") || line.contains("tunnel") {
            return "代理连接失败".into();
        }
        cause = e.source();
    }
    "网络连接失败".into()
}

impl Health {
    pub fn subscription_client(
        &self,
        normal: &reqwest::Client,
        port: u16,
    ) -> Result<reqwest::Client, String> {
        if port == 0 {
            return Ok(normal.clone());
        }
        let mut slot = self.proxy.lock().map_err(|_| "代理连接失败")?;
        if let Some((previous, c)) = slot.as_ref() {
            if *previous == port {
                return Ok(c.clone());
            }
        }
        let proxy = reqwest::Proxy::https(format!("http://127.0.0.1:{port}"))
            .map_err(|_| "代理连接失败")?;
        let client = crate::client_builder()
            .proxy(proxy)
            .build()
            .map_err(|_| "代理连接失败")?;
        *slot = Some((port, client.clone()));
        Ok(client)
    }
}

fn retry_uploads(source: &Source, reason: &str) -> bool {
    source.failures == 0
        && crate::sync_policy::youtube_transient(reason)
        && crate::sync_policy::retry_after(reason) == 0
}
pub async fn youtube(
    client: &reqwest::Client,
    health: &Health,
    source: &Source,
    settings: &Settings,
) -> Result<FeedResult, String> {
    let uploads = crate::sync_policy::try_uploads(source);
    let label = if uploads {
        "YouTube Uploads"
    } else {
        "YouTube RSS"
    };
    let url = provider::feed_url(source, settings)?;
    match crate::fetch_feed(client, url, source, &[]).await {
        Ok(mut feed) => {
            if uploads {
                feed.via = Some(label.into())
            }
            Ok(feed)
        }
        Err(reason) if retry_uploads(source, &reason) => {
            // During a widespread outage avoid doubling requests across the roster.
            if health
                .uploads_failed
                .lock()
                .ok()
                .is_some_and(|t| t.is_some_and(|at| at.elapsed() < Duration::from_secs(120)))
            {
                return Err(format!("{label}: {reason}"));
            }
            let mut feed = Route::Uploads
                .get(client, health, source)
                .await
                .map_err(|e| {
                    if let Ok(mut at) = health.uploads_failed.lock() {
                        *at = Some(Instant::now())
                    }
                    format!("{label}: {reason} | YouTube Uploads: {e}")
                })?;
            feed.via = Some("YouTube Uploads".into());
            Ok(feed)
        }
        Err(reason) => Err(format!("{label}: {reason}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(kind: &str) -> Source {
        Source::new(kind, None, "Test", "21144047", "official")
    }
    #[tokio::test]
    async fn failover_stops_on_success_and_preserves_all_errors() {
        let cfg = Settings::default();
        let s = sample("biliLive");
        for (winner, calls) in [
            ("RSSHub 1", 1),
            ("RSSHub 2", 2),
            ("Bilibili API", 3),
            ("none", 3),
        ] {
            let mut seen = vec![];
            let result = first_valid(routes(&s, &cfg).unwrap(), |route| {
                let label = route.label();
                seen.push(label);
                async move {
                    if label == winner {
                        Ok(FeedResult::default())
                    } else {
                        Err("HTTP 503".into())
                    }
                }
            })
            .await;
            assert_eq!(seen.len(), calls);
            if winner == "none" {
                assert_eq!(
                    result.err().unwrap(),
                    "RSSHub 1: HTTP 503 | RSSHub 2: HTTP 503 | Bilibili API: HTTP 503"
                );
            } else {
                assert_eq!(
                    result.unwrap().via.as_deref(),
                    (calls != 1).then_some(winner)
                );
            }
        }
    }
    #[test]
    fn custom_settings_do_not_leak_to_public_nodes() {
        let mut cfg: Settings = serde_json::from_str("{}").unwrap();
        let x = sample("x");
        assert_eq!(cfg.feed_proxy_port, 0);
        assert_eq!(backup(&cfg), Some(BACKUP));
        assert!(uses_proxy(&x, &cfg));
        assert!(!uses_proxy(&sample("biliLive"), &cfg));
        cfg.x_feed = "https://private.example/{handle}?token=example".into();
        assert!(!uses_proxy(&x, &cfg));
        assert!(alternate(&x, &cfg).is_none());
        cfg.rsshub = "http://localhost:1200".into();
        assert!(backup(&cfg).is_none());
        cfg.rsshub_backup = Some("https://bad.example/?key=private".into());
        assert!(crate::validate_settings(&cfg).is_err());
        cfg.rsshub_backup = Some(String::new());
        assert!(crate::validate_settings(&cfg).is_ok());
        assert!(backup(&cfg).is_none());
    }
    #[test]
    fn pause_is_per_route_and_obeys_retry_after() {
        let h = Health::default();
        let key = (PRIMARY.into(), "biliVideo".into());
        h.pause(key.clone(), "HTTP 503 (Retry-After: 7200)", 10);
        assert!(h
            .blocked(&(PRIMARY.into(), "biliLive".into()), 100)
            .is_none());
        assert_eq!(
            h.blocked(&key, 7100).unwrap(),
            "HTTP 503 (Retry-After: 110)"
        );
        assert!(h.blocked(&key, 7210).is_none());
    }
    #[test]
    fn youtube_no_double_retry_or_rate_limit_bypass() {
        let mut s = sample("youtube");
        assert!(retry_uploads(&s, "HTTP 503"));
        for msg in [
            "HTTP 429",
            "HTTP 503 (Retry-After: 900)",
            "HTTP 403",
            "连接超时",
        ] {
            assert!(!retry_uploads(&s, msg))
        }
        s.failures = 1;
        assert!(!retry_uploads(&s, "HTTP 503"));
        let msg = "YouTube RSS: HTTP 503 | YouTube Uploads: HTTP 429";
        assert!(crate::sync_policy::retry_delay(&s, msg) >= 1800);
        s.error = Some(msg.into());
        assert!(!crate::sync_policy::try_uploads(&s));
    }
    #[test]
    fn offline_requires_an_identifiable_room() {
        let s = sample("biliLive");
        let feed = |room: &str| {
            provider::parse(&s,format!("<rss version=\"2.0\"><channel><title>Test</title><link>https://live.bilibili.com/{room}</link><description>Test</description></channel></rss>").as_bytes(),&[],0)
        };
        assert!(feed("21144047").unwrap().activities.is_empty());
        assert!(feed("123").is_err());
        assert!(provider::parse(&s, b"<html>challenge</html>", &[], 0).is_err());
    }
}
