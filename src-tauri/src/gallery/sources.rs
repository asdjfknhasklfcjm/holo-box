use super::*;
use chrono::DateTime;
use scraper::{Html, Selector};
use serde_json::{json, Value};
use url::Url;

pub(super) const PLATFORMS: [&str; 3] = ["pixiv", "x", "misskey"];
const REFERER: &str = "https://www.pixiv.net/";

pub(super) fn valid_image(link: &str) -> bool {
    Url::parse(link).is_ok_and(|u| {
        u.scheme() == "https"
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
            && matches!(
                u.host_str(),
                Some(
                    "i.pximg.net"
                        | "pbs.twimg.com"
                        | "rts-pctr.c.yimg.jp"
                        | "media.misskeyusercontent.jp"
                        | "proxy.misskeyusercontent.jp"
                )
            )
    })
}
fn safe_tag(s: &str) -> bool {
    let s = s.to_lowercase().replace(['-', '_', ' '], "");
    ![
        "r18",
        "nsfw",
        "lewd",
        "explicit",
        "adultonly",
        "aigenerated",
        "aiart",
        "aiイラスト",
        "ai生成",
        "aiフィギュア",
        "aiで",
        "aiを使用",
        "生成ai",
        "ai绘画",
        "madebyai",
        "madewithai",
        "無断転載",
        "転載禁止画像",
        "コスプレ",
        "cosplay",
        "commissionopen",
        "切り抜き",
        "グッズ販売",
        "🔞",
    ]
    .iter()
    .any(|term| s.contains(term))
}
fn digits(s: &str) -> bool {
    !s.is_empty() && s.len() <= 22 && s.bytes().all(|b| b.is_ascii_digit())
}
fn present(s: &Value) -> Option<&str> {
    s.as_str().map(str::trim).filter(|s| !s.is_empty())
}
fn timestamp(v: &Value) -> Option<i64> {
    Some(DateTime::parse_from_rfc3339(v.as_str()?).ok()?.timestamp())
}
fn art(
    (source, id): (&str, &str),
    url: String,
    author: &str,
    title: &str,
    published: i64,
    images: Vec<String>,
    pages: usize,
) -> Option<Work> {
    if published < 1
        || published > now() + 300
        || images.is_empty()
        || !images.iter().all(|s| valid_image(s))
        || !safe_tag(title)
        || !safe_tag(author)
    {
        return None;
    }
    let title = title
        .split_whitespace()
        .filter(|s| !s.starts_with("https://"))
        .collect::<Vec<_>>()
        .join(" ");
    Some(Work {
        id: format!("{source}:{id}"),
        source: source.into(),
        url,
        author: author.chars().take(60).collect(),
        title: title.chars().take(150).collect(),
        published,
        images,
        pages,
        matches: vec![],
        saved_at: 0,
    })
}
fn pixiv(v: &Value, tag: &str) -> Option<Work> {
    if v["illustType"] != 0
        || v["xRestrict"] != 0
        || v["restrict"] != 0
        || v["sl"].as_u64()? > 2
        || v["aiType"] == 2
        || v["isMasked"] == true
        || v["isUnlisted"] == true
        || v["isAdContainer"] == true
    {
        return None;
    }
    let tags = v["tags"].as_array()?;
    if !tags
        .iter()
        .any(|t| t.as_str().is_some_and(|s| s.eq_ignore_ascii_case(tag)))
        || tags.iter().any(|t| !safe_tag(t.as_str().unwrap_or("")))
    {
        return None;
    }
    let id = present(&v["id"])?;
    let image = present(&v["url"])?;
    if !digits(id)
        || !image.starts_with("https://i.pximg.net/")
        || !image.contains(&format!("/{id}_p0_"))
    {
        return None;
    }
    art(
        ("pixiv", id),
        format!("https://www.pixiv.net/artworks/{id}"),
        present(&v["userName"])?,
        present(&v["title"])?,
        timestamp(&v["createDate"])?,
        vec![image.into()],
        v["pageCount"].as_u64()?.clamp(1, 200) as usize,
    )
}
fn tweet(v: &Value, tag: &str) -> Option<Work> {
    let tags = v["hashtags"].as_array()?;
    if v["possiblySensitive"] != false
        || !tags.iter().any(|s| {
            s["text"]
                .as_str()
                .is_some_and(|t| t.eq_ignore_ascii_case(tag))
        })
    {
        return None;
    }
    let id = present(&v["id"])?;
    let handle = present(&v["screenName"])?;
    let u = Url::parse(present(&v["url"])?).ok()?;
    if !digits(id)
        || !handle
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || !matches!(u.host_str(), Some("x.com" | "twitter.com"))
        || u.scheme() != "https"
        || !u
            .path()
            .eq_ignore_ascii_case(&format!("/{handle}/status/{id}"))
    {
        return None;
    }
    let images: Vec<_> = v["media"]
        .as_array()?
        .iter()
        .filter(|m| m["type"] == "image")
        .filter_map(|m| present(&m["item"]["mediaUrl"]))
        .take(4)
        .map(str::to_owned)
        .collect();
    let count = images.len();
    art(
        ("x", id),
        format!("https://x.com/{handle}/status/{id}"),
        &format!("@{handle}"),
        present(&v["displayText"])?,
        v["createdAt"].as_i64()?,
        images,
        count,
    )
}
fn misskey(v: &Value, tag: &str) -> Option<Work> {
    if v["visibility"] != "public"
        || !v["user"]["host"].is_null()
        || !v["cw"].is_null()
        || !v["renoteId"].is_null()
        || !v["tags"]
            .as_array()?
            .iter()
            .any(|s| s.as_str().is_some_and(|t| t.eq_ignore_ascii_case(tag)))
    {
        return None;
    }
    let id = present(&v["id"])?;
    if !id.bytes().all(|b| b.is_ascii_alphanumeric()) || id.len() > 32 {
        return None;
    }
    let mut images = vec![];
    for f in v["files"].as_array()? {
        if f["isSensitive"] != false
            || !matches!(
                f["type"].as_str(),
                Some("image/png" | "image/webp" | "image/jpeg")
            )
        {
            return None;
        }
        images.push(present(&f["url"])?.to_owned());
    }
    let count = images.len();
    art(
        ("misskey", id),
        format!("https://misskey.io/notes/{id}"),
        &format!("@{}", present(&v["user"]["username"])?),
        present(&v["text"])?,
        timestamp(&v["createdAt"])?,
        images,
        count,
    )
}
fn parse(platform: &str, bytes: &[u8], tag: &str) -> Result<Vec<Work>> {
    let data: Value = if platform == "x" {
        let html = Html::parse_document(&String::from_utf8_lossy(bytes));
        let node = html
            .select(&Selector::parse("script#__NEXT_DATA__").unwrap())
            .next()
            .ok_or("X 公开检索暂不可用")?;
        serde_json::from_str(&node.inner_html()).map_err(|_| "X 检索格式变化")?
    } else {
        serde_json::from_slice(bytes).map_err(|_| "来源暂不可用")?
    };
    type ReadWork = fn(&Value, &str) -> Option<Work>;
    let (path, read): (&str, ReadWork) = match platform {
        "x" => ("/props/pageProps/pageData/timeline/entry", tweet),
        "pixiv" => ("/body/illustManga/data", pixiv),
        "misskey" => ("", misskey),
        _ => return Err("不支持的画作来源".into()),
    };
    let entries = data
        .pointer(path)
        .and_then(Value::as_array)
        .ok_or("未读到作品列表")?;
    Ok(entries.iter().filter_map(|v| read(v, tag)).collect())
}
pub(super) async fn search(
    client: &reqwest::Client,
    platform: &str,
    tag: &str,
    page: i64,
) -> Result<Vec<Work>> {
    let request = match platform {
        "pixiv" => {
            let mut url = Url::parse("https://www.pixiv.net/ajax/search/artworks/").unwrap();
            url.path_segments_mut().unwrap().pop_if_empty().push(tag);
            client.get(url).header("Referer", REFERER).query(&[
                ("word", tag),
                ("mode", "safe"),
                ("p", &page.to_string()),
                ("s_mode", "s_tag_full"),
                ("type", "illust_and_ugoira"),
            ])
        }
        "x" => client
            .get("https://search.yahoo.co.jp/realtime/search")
            .query(&[("p", format!("#{tag}"))]),
        "misskey" => client
            .post("https://misskey.io/api/notes/search-by-tag")
            .json(&json!({"tag":tag,"withFiles":true,"limit":25})),
        _ => return Err("不支持的来源".into()),
    };
    let bytes = crate::download_body(request.timeout(std::time::Duration::from_secs(12))).await?;
    parse(platform, &bytes, tag)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_exact_tags_creator_and_safe_image() {
        let mut x = json!({"id":"123","screenName":"artist","url":"https://x.com/artist/status/123","createdAt":1234567,"hashtags":[{"text":"すくすく枢"}],
          "media":[{"type":"image","item":{"mediaUrl":"https://pbs.twimg.com/media/work.jpg"}}],"displayText":"#すくすく枢","possiblySensitive":false});
        assert!(tweet(&x, "すくすく枢").is_some());
        assert!(tweet(&x, "すくすく").is_none());
        x["possiblySensitive"] = json!(true);
        assert!(tweet(&x, "すくすく枢").is_none());
        x["possiblySensitive"] = json!(false);
        x["screenName"] = json!("other");
        assert!(tweet(&x, "すくすく枢").is_none());
        assert!(!valid_image("https://i.pximg.net.bad.example/a"));
        assert!(!valid_image("https://localhost/image"));
    }
    #[test]
    fn pixiv_is_exact_and_all_ages() {
        let mut p = json!({"id":"45","illustType":0,"aiType":1,"sl":2,"tags":["白上フブキ"],"xRestrict":0,"restrict":0,"userName":"a","title":"x","pageCount":2,"url":"https://i.pximg.net/c/img-master/img/45_p0_square1200.jpg","createDate":"2026-01-01T00:00:00+09:00"});
        assert_eq!(pixiv(&p, "白上フブキ").unwrap().pages, 2);
        assert!(pixiv(&p, "フブキ").is_none());
        p["xRestrict"] = json!(1);
        assert!(pixiv(&p, "白上フブキ").is_none());
        p["xRestrict"] = json!(0);
        p["aiType"] = json!(2);
        assert!(pixiv(&p, "白上フブキ").is_none());
    }
}
