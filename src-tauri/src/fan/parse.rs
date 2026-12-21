use super::*;
use regex::Regex;
use std::sync::LazyLock;
use url::Url;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Link {
    pub id: String,
    pub url: String,
    pub part: u32,
    pub at: Option<u32>,
    pub role: String,
}

static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
r"(?i)https?://[a-z0-9.\-_/%?=&+:#~]+|(?P<version>yt\s*本[期篇]|本期\s*(?:yt|youtube)|同[一版]视频|本片\s*(?:youtube|b站)|中文版(?:本)?\s*[:：]|english\s+ver(?:sion)?\s*[:：])|(?P<origin>原直[播撥]|直[播撥][原回]放|直播[来來]源|原[影视視]片?|原配信|本配信|元配信|元[动動]画|切り抜き元|original\s*(?:stream|video)|stream\s*(?:link|source)|sources?\s*[:：])|(?P<next>下期|上期|其他[视視]頻|[相學]关[视視]|[频頻]道|社[交群]|twitter|subscribe|channel|music|[作画繪]者|illustration|discord|bgm|credits|おすすめ|再生リスト)").unwrap()
});
static STAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(\d+)h)?(?:(\d+)m)?(?:(\d+)s?)?$").unwrap());
static UNSAFE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)メンバー限定|メン限|members?[ -]only|会員限定|[会會][员員]限定|付费限定|無断転載禁止動画|顔バレ|中之人|开盒|集资|募金|クラウドファンディング|有偿代购|泄露隐私|资源群|成人向|r[- ]?18|nsfw|🔞|抽奖转发|転売|当選者|フォロー[＆&]リポスト|#pr\b").unwrap()
});

fn seconds(value: &str) -> Option<u32> {
    let c = STAMP.captures(value)?;
    let mut t = 0u32;
    for i in 1..=3 {
        t = t.checked_mul(60)?.checked_add(
            c.get(i)
                .map_or(Some(0), |v| v.as_str().parse::<u32>().ok())?,
        )?
    }
    (t > 0 && t <= 604800).then_some(t)
}
fn link(raw: &str, role: &str) -> Option<Link> {
    let u = Url::parse(raw.trim_end_matches('.')).ok()?;
    if !u.username().is_empty() || u.password().is_some() || u.port().is_some() {
        return None;
    }
    let mut part = 1;
    let at = u
        .query_pairs()
        .find(|(k, _)| k == "t" || k == "start")
        .and_then(|(_, v)| seconds(&v));
    let (id, url) = if let Some(id) = provider::youtube_id(&u) {
        (
            format!("youtube:{id}"),
            format!("https://www.youtube.com/watch?v={id}"),
        )
    } else if matches!(
        u.host_str()?,
        "www.bilibili.com" | "bilibili.com" | "m.bilibili.com"
    ) {
        let id = u.path().strip_prefix("/video/")?.trim_end_matches('/');
        if id.len() != 12 || !id.starts_with("BV") || !id.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return None;
        }
        if let Some((_, v)) = u.query_pairs().find(|(k, _)| k == "p") {
            part = v.parse().ok()?;
            if !(1..=10000).contains(&part) {
                return None;
            }
        }
        (
            format!("bilibili:{id}"),
            format!("https://www.bilibili.com/video/{id}?p={part}"),
        )
    } else if matches!(u.host_str()?, "www.twitch.tv" | "twitch.tv") {
        let id = u.path().strip_prefix("/videos/")?.trim_end_matches('/');
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        (
            format!("twitch:{id}"),
            format!("https://www.twitch.tv/videos/{id}"),
        )
    } else {
        return None;
    };
    let url = match at {
        Some(t) if id.starts_with("twitch:") => format!("{url}?t={t}s"),
        Some(t) => format!("{url}&t={t}"),
        None => url,
    };
    Some(Link {
        id,
        url,
        part,
        at,
        role: role.into(),
    })
}
pub fn links(text: &str, own: &str) -> Vec<Link> {
    let mut role = "hint";
    let mut result = Vec::new();
    for c in TOKEN.captures_iter(text) {
        if c.name("origin").is_some() {
            role = "original";
            continue;
        }
        if c.name("next").is_some() {
            role = "hint";
            continue;
        }
        if c.name("version").is_some() {
            role = "version";
            continue;
        }
        if let Some(mut l) = link(&c[0], role) {
            if l.id != own {
                if l.role == "version" && l.id.starts_with("twitch:") {
                    l.role = "hint".into()
                }
                if !result.contains(&l) {
                    result.push(l)
                }
                if result.len() >= 20 {
                    break;
                }
            }
            if role == "version" {
                role = "hint"
            }
        }
    }
    result
}
pub fn acceptable(title: &str) -> bool {
    !title.is_empty() && !UNSAFE.is_match(title)
}

pub fn from_feed(job: &Job, raw: &[u8], members: &[Member]) -> Result<Vec<Entry>> {
    let account = job.id.split_once(':').ok_or("无效账号")?.1;
    let youtube = job.id.starts_with("youtube:");
    let src = Source::new(
        if youtube { "youtube" } else { "biliVideo" },
        None,
        &job.name,
        account,
        "fan",
    );
    let rss = feed_rs::parser::parse(raw).map_err(|_| "未读到公开订阅")?;
    if youtube
        && rss
            .id
            .strip_prefix("yt:channel:")
            .is_some_and(|s| s != account && Some(s) != account.strip_prefix("UC"))
    {
        return Err("频道与订阅不符".into());
    }
    let items = provider::parse(&src, raw, members, now())?;
    if items.activities.is_empty() {
        return Err("未返回有效作品，已保留缓存".into());
    }
    let mut out = Vec::new();
    for mut a in items.activities {
        if a.date_unknown || !acceptable(&a.title) || a.published_at > now() + 300 {
            continue;
        }
        if youtube {
            if let Some(entry) = rss
                .entries
                .iter()
                .find(|e| e.id.strip_prefix("yt:video:") == a.id.strip_prefix("youtube:"))
            {
                if let Some(t) = entry.media.iter().find_map(|m| m.description.as_ref()) {
                    a.summary = t.content.chars().take(4000).collect()
                }
            }
            if let Some(t) = rss.title.as_ref() {
                a.publisher = t.content.clone()
            }
        }
        if !acceptable(&a.title) || UNSAFE.is_match(&a.summary) {
            continue;
        }
        a.summary = a.summary.chars().take(4000).collect();
        out.push(Entry::new(a, job.id.clone(), false))
    }
    Ok(out)
}

pub fn tweets(job: &Job, raw: &[u8], members: &[Member]) -> Result<Batch> {
    use scraper::{Html, Selector};
    let doc = Html::parse_document(&String::from_utf8_lossy(raw));
    let node = doc
        .select(&Selector::parse("script#__NEXT_DATA__").unwrap())
        .next()
        .ok_or("公开话题暂不可用")?;
    let data: Value = serde_json::from_str(&node.inner_html()).map_err(|_| "公开话题格式变化")?;
    let items = data
        .pointer("/props/pageProps/pageData/timeline/entry")
        .and_then(Value::as_array)
        .ok_or("暂无公开话题结果")?;
    if items.is_empty() {
        return Err("本次检索为空，未清除原有数据".into());
    }
    let mut out = Batch::default();
    for t in items {
        if t["deleted"] == true || t["possiblySensitive"] == true {
            if let Some(id) = t["id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit()))
            {
                out.removed.insert(format!("x:{id}"));
            }
            continue;
        }
        let Some(name) = t["screenName"].as_str().filter(|s| valid_handle(s)) else {
            continue;
        };
        if members
            .iter()
            .any(|m| m.x.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(name)))
            || t["possiblySensitive"] != false
            || t["isRetweet"] == true
            || t["inReplyTo"].as_str().is_some_and(|s| !s.is_empty())
        {
            continue;
        }
        if let Some(handle) = job.id.strip_prefix("x:") {
            if !handle.eq_ignore_ascii_case(name) {
                continue;
            }
        } else if !t["hashtags"].as_array().is_some_and(|tags| {
            tags.iter().any(|v| {
                v["text"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&job.name))
            })
        }) {
            continue;
        }
        let src = Source::new("x", job.member.clone(), &format!("@{name}"), name, "fan");
        if let Some(mut a) = crate::yahoo_realtime::activity(t, &src, now()) {
            if a.summary.starts_with("RT @")
                || a.summary.chars().count() < 10
                || !acceptable(&a.summary)
                || a.summary.matches('#').count() > 6
            {
                continue;
            }
            if a.thumbnail.is_none() {
                a.thumbnail = t["media"].as_array().and_then(|ms| {
                    ms.iter().find_map(|m| {
                        m.pointer("/item/mediaUrl")?
                            .as_str()
                            .and_then(provider::image_url)
                    })
                })
            }
            let mut entry = Entry::new(a, format!("x:{}", name.to_ascii_lowercase()), false);
            entry.hashtags = t["hashtags"].as_array().map(|tags| {
                tags.iter()
                    .filter_map(|v| v["text"].as_str().map(str::to_owned))
                    .collect()
            });
            out.items.push(entry)
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_crosspost_and_originals() {
        let result=links("YT本期：https://youtu.be/xmDStJljHNg 原直播：【幸 運】 https://www.youtube.com/watch?v=dabPXAppHa8 https://www.youtube.com/live/ykQg3EKKTaA?t=1h2m3s BGM https://youtu.be/aaaaaaaaaaa","");
        assert_eq!(result.len(), 4);
        assert_eq!(
            result.iter().map(|r| r.role.as_str()).collect::<Vec<_>>(),
            ["version", "original", "original", "hint"]
        );
        assert_eq!(result[2].at, Some(3723));
        assert_eq!(result[1].at, None);
    }
    #[test]
    fn invalid_and_external() {
        let items=links("YT本期：https://youtu.be/TFyYywTDLuk 原直播：https://www.twitch.tv/videos/2961240680 https://youtu.be/UyMOudlix https://evil.local/watch?v=xxxxxxxxxxx","");
        assert_eq!(items.len(), 2);
        assert_eq!(items[1].id, "twitch:2961240680");
        assert_eq!(
            links(
                "原直播：https://www.bilibili.com/video/BV1VbUnz9EZZ?p=2&t=60",
                ""
            )[0]
            .part,
            2
        );
        assert!(links("原直播：マリオカート 00:02:00", "").is_empty());
        assert!(!acceptable("メン限切り抜き"));
    }
}
