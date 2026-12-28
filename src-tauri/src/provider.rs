use crate::model::{Activity, Member, Settings, Source};
use chrono::{FixedOffset, NaiveDateTime, TimeZone};
use feed_rs::model::Entry;
use scraper::{Html, Selector};
use serde::Deserialize;
use url::Url;

pub fn uploads_url(source: &Source) -> Result<Url, String> {
    if source.kind != "youtube" || !channel_id(&source.account) {
        return Err("频道与订阅不符".into());
    }
    validated_url(&format!("https://www.youtube.com/feeds/videos.xml?playlist_id=UU{}", &source.account[2..]))
}

pub fn feed_url(source: &Source, settings: &Settings) -> Result<Url, String> {
    let base = settings.rsshub.trim_end_matches('/');
    let url = match source.kind.as_str() {
        "x" => settings.x_feed.replace("{handle}", &source.account),
        "youtube" if crate::sync_policy::try_uploads(source) && channel_id(&source.account) =>
            return uploads_url(source),
        "youtube" => format!(
            "https://www.youtube.com/feeds/videos.xml?channel_id={}",
            source.account
        ),
        "schedule" => "https://schedule.hololive.tv/api/list".into(),
        "biliVideo" => format!("{base}/bilibili/user/video/{}", source.account),
        "biliDynamic" => format!("{base}/bilibili/user/dynamic/{}", source.account),
        "biliLive" => format!("{base}/bilibili/live/room/{}", source.account),
        "biliCollection" => return Ok(crate::bili_collection::CollectionId::from_account(&source.account)?.api_url(1)),
        _ => return Err("未知订阅来源".into()),
    };
    validated_url(&url)
}

pub fn validated_url(input: &str) -> Result<Url, String> {
    let url = Url::parse(input).map_err(|_| "请输入完整的订阅网址")?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if (url.scheme() == "https" || (local && url.scheme() == "http"))
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
    {
        Ok(url)
    } else {
        Err("请使用 HTTPS，或本机 HTTP 地址，并移除网址中的登录凭据".into())
    }
}

fn channel_id(value: &str) -> bool {
    value.starts_with("UC")
        && value.len() == 24
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn youtube_domain(url: &Url) -> bool {
    matches!(
        url.host_str(),
        Some("youtube.com" | "www.youtube.com" | "m.youtube.com")
    )
}

pub fn youtube_channel_url(input: &str) -> Result<Url, String> {
    let input = input.trim();
    let error = "请输入 YouTube 频道链接、@账号或 UC 开头的频道 ID";
    if input.len() > 600 || input.is_empty() {
        return Err(error.into());
    }
    let candidate = if channel_id(input) {
        format!("https://www.youtube.com/channel/{input}")
    } else if input.starts_with('@')
        || input.starts_with("youtube.com/")
        || input.starts_with("www.youtube.com/")
    {
        if input.starts_with('@') {
            format!("https://www.youtube.com/{input}")
        } else {
            format!("https://{input}")
        }
    } else {
        input.to_owned()
    };
    let url = Url::parse(&candidate).map_err(|_| error)?;
    if !matches!(url.scheme(), "http" | "https")
        || !youtube_domain(&url)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err(error.into());
    }
    let mut segments = url
        .path_segments()
        .ok_or(error)?
        .filter(|segment| !segment.is_empty());
    let first = segments.next().ok_or(error)?;
    let channel_path = match first {
        "channel" => {
            let id = segments
                .next()
                .filter(|value| channel_id(value))
                .ok_or(error)?;
            format!("channel/{id}")
        }
        "c" | "user" => format!("{first}/{}", segments.next().ok_or(error)?),
        handle if handle.starts_with('@') && handle.len() > 1 => handle.to_owned(),
        _ => return Err(error.into()),
    };
    if let Some(tab) = segments.next() {
        if !matches!(
            tab,
            "featured"
                | "videos"
                | "shorts"
                | "streams"
                | "playlists"
                | "community"
                | "posts"
                | "about"
        ) || segments.next().is_some()
        {
            return Err(error.into());
        }
    }
    Url::parse(&format!("https://www.youtube.com/{channel_path}")).map_err(|_| error.into())
}

pub struct YouTubeChannel {
    pub id: String,
    pub title: String,
    pub avatar: String,
}

pub fn youtube_channel_profile(body: &[u8]) -> Result<YouTubeChannel, String> {
    let source = String::from_utf8_lossy(body);
    let document = Html::parse_document(&source);
    let attribute = |selector: &str, key: &str| {
        document
            .select(&Selector::parse(selector).ok()?)
            .next()?
            .value()
            .attr(key)
            .map(str::to_owned)
    };
    let canonical = attribute("link[rel=canonical]", "href")
        .and_then(|value| Url::parse(&value).ok())
        .filter(youtube_domain);
    let id = canonical
        .as_ref()
        .and_then(|url| url.path().strip_prefix("/channel/"))
        .map(|value| value.trim_end_matches('/'))
        .filter(|value| channel_id(value))
        .map(str::to_owned)
        .or_else(|| {
            attribute("meta[itemprop=channelId]", "content").filter(|value| channel_id(value))
        })
        .ok_or("未找到 YouTube 频道 ID，请使用频道主页链接")?;
    let title = attribute("meta[property='og:title']", "content")
        .or_else(|| attribute("meta[name=title]", "content"))
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| id.clone());
    let avatar = attribute("meta[property='og:image']", "content")
        .as_deref()
        .and_then(image_url)
        .unwrap_or_default();
    Ok(YouTubeChannel { id, title, avatar })
}

#[derive(Default)]
pub struct FeedResult {
    pub via: Option<String>,
    /// Independently verified posts can be saved even when the full timeline
    /// is unavailable. Do not count that as a successful source sync.
    pub incomplete: Option<String>,
    pub activities: Vec<Activity>,
    pub publisher: Option<String>,
    pub avatar: Option<String>,
    pub shorts: Option<Vec<crate::extras::YoutubeShort>>,
    pub replays: Option<std::collections::HashSet<String>>,
}

pub fn parse(
    source: &Source,
    body: &[u8],
    members: &[Member],
    now: i64,
) -> Result<FeedResult, String> {
    parse_mode(source, body, members, now, crate::sync_policy::try_uploads(source) && channel_id(&source.account))
}

pub fn parse_uploads(source: &Source, body: &[u8], now: i64) -> Result<FeedResult, String> {
    parse_mode(source, body, &[], now, true)
}

fn parse_mode(source: &Source, body: &[u8], members: &[Member], now: i64, uploads: bool) -> Result<FeedResult, String> {
    if source.kind == "schedule" {
        return parse_schedule(body, members, now).map(|activities| FeedResult {
            activities,
            ..Default::default()
        });
    }
    let feed =
        feed_rs::parser::parse(body).map_err(|_| "来源没有返回有效的 RSS / Atom".to_string())?;
    if source.kind == "youtube" {
        let account = source.account.as_str();
        let suffix = account.strip_prefix("UC").unwrap_or(account);
        // Atom channel IDs sometimes omit the leading UC. An uploads
        // playlist must match the full playlist AND each author URI.
        if (uploads && (feed.id != format!("yt:playlist:UU{suffix}") || feed.entries.is_empty()))
            || (!uploads && !feed.id.starts_with("yt:channel:"))
            || feed.id.strip_prefix("yt:channel:").is_some_and(|id| id != account && id != suffix)
            || feed.entries.iter().any(|entry| {
                let mut known = false;
                for author in &entry.authors {
                    if let Some(url) = author.uri.as_deref().and_then(|s| Url::parse(s).ok()).filter(youtube_domain) {
                        if let Some(id) = url.path().trim_end_matches('/').strip_prefix("/channel/") {
                            if id != account { return true; }
                            known = true;
                        }
                    }
                }
                uploads && !known
            })
        {
            return Err("频道与订阅不符".into());
        }
    }
    if matches!(source.kind.as_str(), "biliLive" | "biliVideo") {
        let host = if source.kind == "biliLive" { "live.bilibili.com" } else { "space.bilibili.com" };
        let mut matched = false;
        for url in feed.links.iter().filter_map(|l| Url::parse(&l.href).ok()) {
            if url.host_str() == Some(host) {
                if url.path().trim_matches('/').split('/').next() != Some(source.account.as_str()) {
                    return Err("B 站响应不完整或账号不符".into());
                }
                matched = true;
            }
        }
        if !matched && (source.kind == "biliVideo" || feed.entries.is_empty()) {
            return Err("B 站响应不完整或账号不符".into());
        }
    }
    let publisher = feed
        .title
        .as_ref()
        .map(|title| publisher_name(&title.content, source));
    let mut activities = Vec::new();
    for entry in &feed.entries {
        let member_ids = source.member_id.iter().cloned().collect::<Vec<_>>();
        if let Some(activity) = parse_entry(source, entry, member_ids, publisher.as_deref(), now) {
            activities.push(activity);
        }
    }
    if !feed.entries.is_empty() && activities.is_empty() {
        return Err("订阅条目缺少可核对的发布链接或时间".into());
    }
    let avatar = (source.kind == "biliVideo")
        .then(|| {
            feed.logo
                .as_ref()
                .or(feed.icon.as_ref())
                .and_then(|image| image_url(&image.uri))
                .filter(|image| {
                    Url::parse(image)
                        .ok()
                        .and_then(|url| url.host_str().map(str::to_owned))
                        .is_some_and(|host| {
                            host.ends_with(".hdslb.com") || host.ends_with(".biliimg.com")
                        })
                })
        })
        .flatten();
    Ok(FeedResult {
        via: None,
        activities,
        publisher,
        avatar,
        ..Default::default()
    })
}

fn publisher_name(title: &str, source: &Source) -> String {
    if source.platform() != "bilibili" || source.role == "official" {
        return source.label.clone();
    }
    let title = title.split(" 的 bilibili").next().unwrap_or(title);
    let title = title.trim_end_matches(" 直播间开播状态").trim();
    if title.is_empty() {
        source.label.clone()
    } else {
        title.into()
    }
}

fn parse_entry(
    source: &Source,
    entry: &Entry,
    member_ids: Vec<String>,
    publisher: Option<&str>,
    now: i64,
) -> Option<Activity> {
    let published_at = entry.published.or(entry.updated)?.timestamp();
    let link = entry
        .links
        .iter()
        .filter_map(|link| Url::parse(&link.href).ok())
        .next()?;
    let host = link.host_str()?;
    let path = link
        .path_segments()?
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    let (id, url, kind, live_status, room) = match source.kind.as_str() {
        "x" => {
            let position = path.iter().position(|part| *part == "status")?;
            let post = path
                .get(position + 1)
                .filter(|id| id.chars().all(|c| c.is_ascii_digit()))?;
            let author = *path.get(position.checked_sub(1)?)?;
            if !author.eq_ignore_ascii_case(&source.account) {
                return None;
            }
            (
                format!("x:{post}"),
                format!("https://x.com/{author}/status/{post}"),
                "post",
                None,
                None,
            )
        }
        "youtube" => {
            let id = youtube_id(&link)?;
            let short = youtube_domain(&link) && link.path().starts_with("/shorts/");
            (
                format!("youtube:{id}"),
                if short {
                    format!("https://www.youtube.com/shorts/{id}")
                } else {
                    format!("https://www.youtube.com/watch?v={id}")
                },
                if short { "short" } else { "video" },
                None,
                None,
            )
        }
        "biliVideo" if host == "www.bilibili.com" || host == "bilibili.com" => {
            if path.first() != Some(&"video") {
                return None;
            }
            let id = path.get(1)?;
            (
                format!("bilibili:{id}"),
                format!("https://www.bilibili.com/video/{id}"),
                "video",
                None,
                None,
            )
        }
        "biliDynamic" if host == "www.bilibili.com" || host == "t.bilibili.com" => {
            if let ["video", id] = path.as_slice() {
                (
                    format!("bilibili:{id}"),
                    format!("https://www.bilibili.com/video/{id}"),
                    "video",
                    None,
                    None,
                )
            } else {
                let id = match path.as_slice() {
                    ["opus", id] => id,
                    [id] if host == "t.bilibili.com" => id,
                    _ => return None,
                };
                (
                    format!("bilibili:dynamic:{id}"),
                    format!("https://www.bilibili.com/opus/{id}"),
                    "dynamic",
                    None,
                    None,
                )
            }
        }
        "biliLive" if host == "live.bilibili.com" => {
            let room = path.first().filter(|room| **room == source.account)?;
            (
                format!("bilibili:live:{room}:{published_at}"),
                format!("https://live.bilibili.com/{room}"),
                "live",
                Some("live".to_string()),
                Some(source.account.clone()),
            )
        }
        _ => return None,
    };
    let body = entry
        .content
        .as_ref()
        .and_then(|c| c.body.as_deref())
        .or_else(|| entry.summary.as_ref().map(|s| s.content.as_str()));
    let title = entry
        .title
        .as_ref()
        .map(|t| clean_text(&t.content))
        .unwrap_or_default();
    let summary = body.map(clean_text).unwrap_or_default();
    let thumbnail = if source.kind == "youtube" {
        youtube_id(&link).map(|id| format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
    } else {
        entry
            .media
            .iter()
            .flat_map(|media| &media.thumbnails)
            .find_map(|media| image_url(media.image.uri.as_str()))
            .or_else(|| {
                entry
                    .links
                    .iter()
                    .find(|l| {
                        l.media_type
                            .as_deref()
                            .is_some_and(|t| t.starts_with("image/"))
                    })
                    .and_then(|l| image_url(&l.href))
            })
            .or_else(|| body.and_then(first_image))
    };
    let title = if title.is_empty() {
        summary.chars().take(120).collect()
    } else {
        title
    };
    if title.is_empty() && thumbnail.is_none() {
        return None;
    }
    let linked_youtube_ids = if source.kind == "x" {
        youtube_links(body.unwrap_or(&title))
    } else {
        Vec::new()
    };
    Some(Activity {
        id,
        platform: source.platform().into(),
        kind: kind.into(),
        member_ids,
        title,
        summary,
        linked_youtube_ids,
        url,
        thumbnail,
        publisher: publisher.unwrap_or(&source.label).into(),
        role: source.role.clone(),
        published_at,
        date_unknown: false,
        youtube_video_verified: false,
        youtube_replay_verified: false,
        received_at: now,
        status_at: live_status.as_ref().map(|_| now),
        live_status,
        room,
    })
}

fn clean_text(body: &str) -> String {
    Html::parse_fragment(body)
        .root_element()
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

fn first_image(body: &str) -> Option<String> {
    let selector = Selector::parse("img[src], video[poster]").ok()?;
    Html::parse_fragment(body)
        .select(&selector)
        .find_map(|element| {
            let media = element.value();
            let attribute = if media.name() == "video" { "poster" } else { "src" };
            media.attr(attribute).and_then(image_url)
        })
}

pub(crate) fn youtube_links(body: &str) -> Vec<String> {
    let html = Html::parse_fragment(body);
    let anchors = Selector::parse("a[href]").expect("valid anchor selector");
    let targets = html.select(&anchors).filter_map(|a| a.value().attr("href"));
    let text = html.root_element().text().flat_map(|text| {
        text.split(|c: char| c.is_whitespace() || "<>()[]{}\"'，。！？、：；（）「」『』".contains(c))
    });
    let mut ids = Vec::new();
    for link in targets.chain(text) {
        let link = link.trim_end_matches([',', '.', ';', '!', '…']);
        let Ok(url) = Url::parse(link) else { continue };
        if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
            continue;
        }
        if let Some(id) = youtube_id(&url).filter(|id| !ids.contains(id)) {
            ids.push(id);
            if ids.len() == 12 { break; }
        }
    }
    ids
}

pub fn image_url(input: &str) -> Option<String> {
    let input = input
        .strip_prefix("//")
        .map(|rest| format!("https://{rest}"))
        .unwrap_or_else(|| input.into());
    let mut url = Url::parse(&input).ok()?;
    if url.scheme() == "http" {
        url.set_scheme("https").ok()?;
    }
    (url.scheme() == "https" && url.username().is_empty() && url.password().is_none())
        .then(|| url.to_string())
}

pub(crate) fn youtube_id(url: &Url) -> Option<String> {
    let id = match url.host_str()? {
        "www.youtube.com" | "youtube.com" | "m.youtube.com" => {
            if url.path() == "/watch" {
                url.query_pairs()
                    .find(|(key, _)| key == "v")?
                    .1
                    .into_owned()
            } else {
                let mut path = url.path_segments()?;
                if !matches!(path.next()?, "live" | "shorts" | "embed") {
                    return None;
                }
                path.next()?.into()
            }
        }
        "youtu.be" => url.path_segments()?.next()?.into(),
        _ => return None,
    };
    (id.len() == 11
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'))
    .then_some(id)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Schedule {
    date_group_list: Vec<ScheduleDay>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScheduleDay {
    video_list: Vec<ScheduledVideo>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScheduledVideo {
    datetime: String,
    status: u8,
    is_live: bool,
    url: String,
    thumbnail: Option<String>,
    title: String,
    name: String,
    talent: Option<ScheduleTalent>,
    #[serde(default)]
    collabo_talents: Option<Vec<ScheduleTalent>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScheduleTalent {
    name: String,
}

fn parse_schedule(body: &[u8], members: &[Member], now: i64) -> Result<Vec<Activity>, String> {
    let schedule: Schedule = serde_json::from_slice(body).map_err(|_| "官方节目表格式发生变化")?;
    let tokyo = FixedOffset::east_opt(9 * 3600).unwrap();
    let mut activities = Vec::new();
    for video in schedule
        .date_group_list
        .into_iter()
        .flat_map(|day| day.video_list)
    {
        let Ok(url) = Url::parse(&video.url) else { continue };
        let Some(id) = youtube_id(&url) else {
            continue;
        };
        let lead = video
            .talent
            .as_ref()
            .map(|talent| talent.name.as_str())
            .unwrap_or(&video.name);
        let mut linked = members
            .iter()
            .filter(|member| member.matches_schedule_name(lead));
        let Some(host) = linked.next() else { continue };
        let mut member_ids = vec![host.id.clone()];
        member_ids.extend(linked.map(|member| member.id.clone()));
        for member in members {
            if !member_ids.contains(&member.id)
                && video
                    .collabo_talents
                    .iter()
                    .flatten()
                    .any(|talent| member.matches_schedule_name(&talent.name))
            {
                member_ids.push(member.id.clone());
            }
        }
        let Ok(datetime) = NaiveDateTime::parse_from_str(&video.datetime, "%Y/%m/%d %H:%M:%S")
        else {
            continue;
        };
        let Some(published_at) = tokyo
            .from_local_datetime(&datetime)
            .single()
            .map(|value| value.timestamp())
        else {
            continue;
        };
        let short = youtube_domain(&url) && url.path() == format!("/shorts/{id}");
        let status = if short { None } else {
            Some(match video.status {
                2 if video.is_live => "live",
                3 => "upcoming",
                1 => "ended",
                _ => continue,
            })
        };
        activities.push(Activity {
            id: format!("youtube:{id}"),
            platform: "youtube".into(),
            kind: if short { "short" } else { "live" }.into(),
            member_ids,
            title: clean_text(&video.title),
            summary: String::new(),
            linked_youtube_ids: Vec::new(),
            url: if short { format!("https://www.youtube.com/shorts/{id}") } else { format!("https://www.youtube.com/watch?v={id}") },
            thumbnail: video.thumbnail.as_deref().and_then(image_url),
            publisher: host.name.clone(),
            role: "official".into(),
            published_at,
            date_unknown: false,
            youtube_video_verified: false,
            youtube_replay_verified: false,
            received_at: now,
            live_status: status.map(str::to_owned),
            status_at: status.map(|_| now),
            room: None,
        });
    }
    if activities.is_empty() {
        return Err("节目表没有可识别的 Hololive 直播条目".into());
    }
    Ok(activities)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_uploads_never_cross_channel_boundaries() {
        let mut s = Source::new("youtube",None,"demo","UCdn5BQ06XqgXoAxIhbqw5Rg","official");
        let normal = feed_url(&s,&Settings::default()).unwrap();
        s.error = Some("来源返回 HTTP 503".into());
        s.failures = 1;
        assert_ne!(feed_url(&s,&Settings::default()).unwrap(),normal);
        let body = r#"<feed xmlns="http://www.w3.org/2005/Atom"><id>yt:playlist:UUdn5BQ06XqgXoAxIhbqw5Rg</id>
          <title>Uploads</title><entry><id>yt:video:abc1234DEF0</id><title>Example</title>
          <author><name>Example</name><uri>https://www.youtube.com/channel/UCdn5BQ06XqgXoAxIhbqw5Rg</uri></author>
          <published>2026-12-15T12:00:00Z</published>
          <link rel="alternate" href="https://www.youtube.com/watch?v=abc1234DEF0"/></entry></feed>"#;
        assert_eq!(parse(&s,body.as_bytes(),&[],1).unwrap().activities.len(),1);
        for other in [body.replace("UCdn", "UC11"), body.replace("UUdn","UU11"),body.replace("/channel/","/user/")] {
            assert!(parse(&s,other.as_bytes(),&[],1).is_err());
        }
        s.failures=0;
        assert_eq!(feed_url(&s,&Settings::default()).unwrap(),normal);
        assert!(parse(&s,body.as_bytes(),&[],1).is_err());
    }

    #[test]
    #[ignore = "requires matching captured public feeds in HB_YOUTUBE_PAIR"]
    fn verify_public_youtube_uploads() {
        let root = std::path::PathBuf::from(std::env::var_os("HB_YOUTUBE_PAIR").unwrap());
        for id in ["UCdn5BQ06XqgXoAxIhbqw5Rg","UC-hM6YJuNYVAmUWxeIr9FeA","UCENwRMx5Yh42zWpzURebzTw"] {
            let mut s = Source::new("youtube",None,"Example",id,"official");
            let load=|src:&Source| {
                let url=feed_url(src,&Settings::default()).unwrap();
                let body=std::fs::read(root.join(format!("{}.feed",url.query().unwrap()))).unwrap();
                let res=parse(src,&body,&[],1).unwrap();
                assert!(!res.activities.is_empty());
                res.activities.into_iter().map(|a|(a.id,a.published_at,a.kind)).collect::<Vec<_>>()
            };
            let original=load(&s);
            s.failures=1;
            s.error=Some("来源返回 HTTP 503".into());
            assert_eq!(original,load(&s));
        }
    }

    #[test]
    fn x_rsshub_feed_uses_the_video_poster_as_the_thumbnail() {
        let source = Source::new("x", Some("example".into()), "Example", "Example", "official");
        let body = br#"<rss version="2.0"><channel>
            <title>Example - X</title><link>https://x.com/Example</link>
            <description>Example's posts</description>
            <item>
                <title>New video</title>
                <link>https://x.com/example/status/123456789</link>
                <pubDate>Fri, 11 Dec 2026 10:17:57 GMT</pubDate>
                <description><![CDATA[New video<br><video src="https://video.twimg.com/video.mp4"
                  poster="https://pbs.twimg.com/media/poster.jpg"></video>]]></description>
            </item>
        </channel></rss>"#;
        let feed = parse(&source, body, &[], 0).unwrap();
        assert_eq!(feed.activities.len(), 1);
        let activity = &feed.activities[0];
        assert_eq!(activity.id, "x:123456789");
        assert_eq!(activity.summary, "New video");
        assert_eq!(activity.thumbnail.as_deref(), Some("https://pbs.twimg.com/media/poster.jpg"));
    }

    #[test]
    fn x_announcements_keep_distinct_youtube_ids_from_bare_urls_and_anchors() {
        let sample = r#"<p>12 PM WIB — https://youtube.com/live/VNAI94rxz-U?feature=share<br />
          <a href="https://youtu.be/VNAI94rxz-U?si=tracking">Waiting room</a></p>
          <p>8 PM WIB — https://youtube.com/live/I9auhll9ylU?feature=share</p>
          <p>https://www.youtube.com/watch?v=I9auhll9ylU&amp;t=10</p>
          <p>https://youtube.com.example.net/live/ABCdefGHIjk</p>"#;
        assert_eq!(youtube_links(sample), ["VNAI94rxz-U", "I9auhll9ylU"]);
    }

    #[test]
    fn normalizes_youtube_channel_ids_handles_and_homepage_links() {
        for (input, expected_path) in [
            (
                "UCp6993wxpyDPHUpavwDFqgg",
                "/channel/UCp6993wxpyDPHUpavwDFqgg",
            ),
            ("@TokinoSora", "/@TokinoSora"),
            (
                "https://m.youtube.com/@TokinoSora/streams?si=value",
                "/@TokinoSora",
            ),
            ("youtube.com/user/YouTube", "/user/YouTube"),
        ] {
            let url = youtube_channel_url(input).unwrap();
            assert_eq!(url.host_str(), Some("www.youtube.com"));
            assert_eq!(url.path(), expected_path);
            assert!(url.query().is_none());
        }
        for invalid in [
            "https://youtu.be/123",
            "https://www.youtube.com/watch?v=123",
            "https://example.com/@TokinoSora",
        ] {
            assert!(youtube_channel_url(invalid).is_err());
        }
    }

    #[test]
    fn youtube_channel_profile_uses_canonical_channel_identity() {
        let page = r#"<link rel="canonical" href="https://www.youtube.com/channel/UCp6993wxpyDPHUpavwDFqgg">
            <meta property="og:title" content="SoraCh. ときのそらチャンネル">
            <meta property="og:image" content="https://yt3.googleusercontent.com/example">
            <script>{"channelId":"UCDqI2jOz0weumE8s7paEk6g"}</script>"#;
        let profile = youtube_channel_profile(page.as_bytes()).unwrap();
        assert_eq!(profile.id, "UCp6993wxpyDPHUpavwDFqgg");
        assert_eq!(profile.title, "SoraCh. ときのそらチャンネル");
        assert!(youtube_channel_profile(
            br#"<link rel="canonical" href="https://www.youtube.com/watch?v=123">"#
        )
        .is_err());
    }
}
