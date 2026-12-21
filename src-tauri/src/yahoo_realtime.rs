use crate::model::{now, Activity, Source};
use crate::provider::{image_url, youtube_links, FeedResult};
use scraper::{Html, Selector};
use serde_json::Value;
use url::Url;

pub async fn fetch(client: &reqwest::Client, source: &Source) -> Result<FeedResult, String> {
    let request = client
        .get("https://search.yahoo.co.jp/realtime/search")
        .query(&[("p", format!("id:{}", source.account))]);
    let body = crate::download_body(request).await?;
    parse(&body, source, now())
}

fn data(body: &[u8]) -> Result<Value, String> {
    let document = Html::parse_document(&String::from_utf8_lossy(body));
    let selector = Selector::parse("script#__NEXT_DATA__").unwrap();
    let script = document
        .select(&selector)
        .next()
        .ok_or("搜索页缺少结果数据")?;
    serde_json::from_str(&script.inner_html()).map_err(|_| "搜索页数据格式异常".into())
}

const ZERO: &str = "账号搜索未返回公开推文";

fn parse(body: &[u8], source: &Source, received_at: i64) -> Result<FeedResult, String> {
    let data = data(body)?;
    let entries = data
        .pointer("/props/pageProps/pageData/timeline/entry")
        .and_then(Value::as_array)
        .ok_or("搜索页缺少账号时间线")?;
    if entries.is_empty()
        && data
            .pointer("/props/pageProps/pageData/searchError/errorType")
            .and_then(Value::as_str)
            == Some("zeromatch")
    {
        return Err(ZERO.into());
    }
    let activities: Vec<_> = entries
        .iter()
        .filter_map(|post| activity(post, source, received_at))
        .collect();
    if activities.is_empty() {
        return Err("搜索结果中没有可核对的本人推文".into());
    }
    Ok(FeedResult {
        activities,
        ..Default::default()
    })
}

pub(crate) fn activity(post: &Value, source: &Source, received_at: i64) -> Option<Activity> {
    let author = post["screenName"].as_str()?;
    let id = post["id"].as_str()?;
    let link = Url::parse(post["url"].as_str()?).ok()?;
    if !author.eq_ignore_ascii_case(&source.account)
        || id.is_empty()
        || !id.bytes().all(|b| b.is_ascii_digit())
        || link.scheme() != "https"
        || !matches!(link.host_str(), Some("x.com" | "twitter.com"))
        || !link
            .path()
            .eq_ignore_ascii_case(&format!("/{author}/status/{id}"))
    {
        return None;
    }
    let published_at = post["createdAt"]
        .as_i64()
        .filter(|t| *t > 0 && *t <= received_at + 300)?;
    let mut summary = post["displayText"].as_str()?.trim().to_owned();
    if let Some(urls) = post["urls"].as_array() {
        for url in urls {
            if let (Some(short), Some(full)) = (url["url"].as_str(), url["expandedUrl"].as_str()) {
                if short.starts_with("https://t.co/") {
                    summary = summary.replace(short, full);
                }
            }
        }
    }
    let thumbnail = post["media"].as_array().and_then(|media| {
        media.iter().find_map(|item| {
            item.pointer("/item/thumbnailImageUrl")
                .and_then(Value::as_str)
                .and_then(image_url)
                .or_else(|| item["metaImageUrl"].as_str().and_then(image_url))
        })
    });
    if summary.is_empty() && thumbnail.is_none() {
        return None;
    }
    Some(Activity {
        id: format!("x:{id}"),
        platform: "x".into(),
        kind: "post".into(),
        member_ids: source.member_id.iter().cloned().collect(),
        title: summary.chars().take(120).collect(),
        linked_youtube_ids: youtube_links(&summary),
        summary,
        thumbnail,
        publisher: source.label.clone(),
        role: source.role.clone(),
        url: format!("https://x.com/{author}/status/{id}"),
        published_at,
        received_at,
        date_unknown: false,
        live_status: None,
        status_at: None,
        room: None,
        youtube_video_verified: false,
        youtube_replay_verified: false,
    })
}

// A successful search with no hits and a successful account poll are not
// equivalent. Some posts still have public replies when the posting account
// is temporarily absent from search. A reply is only a pointer, never content.
pub fn can_recover(source: &Source, search_error: &str, reason: &str) -> bool {
    source.kind == "x"
        && source.enabled
        && search_error == ZERO
        && !["HTTP 429", "Retry-After:", "HTTP 403"]
            .iter()
            .any(|p| reason.contains(p))
        && (1..=15).contains(&source.account.len())
        && source
            .account
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && (source.failures < 3 || source.failures.is_multiple_of(3))
}

fn parents(search: &Value, account: &str) -> Vec<String> {
    let mut ids = Vec::new();
    if let Some(posts) = search
        .pointer("/props/pageProps/pageData/timeline/entry")
        .and_then(Value::as_array)
    {
        for post in posts.iter().take(50) {
            if !post["replyMentionUrls"]
                .as_object()
                .is_some_and(|mentions| mentions.keys().any(|s| s.eq_ignore_ascii_case(account)))
            {
                continue;
            }
            let Some(parent) = post["inReplyTo"].as_str() else {
                continue;
            };
            if (15..=20).contains(&parent.len())
                && !parent.starts_with('0')
                && parent.bytes().all(|b| b.is_ascii_digit())
                && parent.parse::<u64>().is_ok()
            {
                ids.push(parent.to_owned())
            }
        }
    }
    ids.sort_unstable_by_key(|v| std::cmp::Reverse(v.parse::<u64>().unwrap_or_default()));
    ids.dedup();
    ids
}

fn verified(body: &Value, expected: &str, source: &Source, stamp: i64) -> Option<Activity> {
    let post = &body["tweet"];
    let at = post["created_timestamp"].as_i64()?;
    if body["code"] != 200
        || post["id"] != expected
        || !post["reposted_by"].is_null()
        || at <= stamp - 7 * 86400
        || at > stamp + 300
        || post["possibly_sensitive"] == true
        || post["author"]["protected"] == true
    {
        return None;
    }
    let picture = post
        .pointer("/media/photos/0/url")
        .or_else(|| post.pointer("/media/videos/0/thumbnail_url"))
        .and_then(Value::as_str)
        .filter(|url| {
            Url::parse(url)
                .is_ok_and(|u| u.scheme() == "https" && u.host_str() == Some("pbs.twimg.com"))
        });
    // Re-use the exact author + original URL + post ID checks of the normal
    // path. Do not read text, timestamps or links from replies or quoted posts.
    let original = serde_json::json!({
        "id":post["id"],"screenName":post["author"]["screen_name"],
        "createdAt":at,"url":post["url"],"displayText":post["text"],
        "media":[{"metaImageUrl":picture}]
    });
    activity(&original, source, stamp)
}

pub async fn recover(
    client: &reqwest::Client,
    source: &Source,
    app: &crate::App,
    reason: &str,
) -> Option<FeedResult> {
    use std::time::Duration;
    let body = crate::download_body(
        client
            .get("https://search.yahoo.co.jp/realtime/search")
            .query(&[("p", format!("@{}", source.account))])
            .timeout(Duration::from_secs(3)),
    )
    .await
    .ok()?;
    let ids = parents(&data(&body).ok()?, &source.account);
    let missing: Vec<String> = {
        let db = app.db().ok()?;
        ids.into_iter()
            .filter(|id| {
                matches!(
                    crate::store::has_activity(&db, &format!("x:{id}")),
                    Ok(false)
                )
            })
            .take(2)
            .collect()
    };
    let mut activities = vec![];
    for id in missing {
        let Ok(body) = crate::download_body(
            client
                .get(format!("https://api.fxtwitter.com/status/{id}"))
                .timeout(Duration::from_secs(3)),
        )
        .await
        else {
            break;
        };
        let Ok(original) = serde_json::from_slice::<Value>(&body) else {
            continue;
        };
        if let Some(item) = verified(&original, &id, source, now()) {
            activities.push(item)
        }
    }
    (!activities.is_empty()).then(|| FeedResult {
        activities,
        incomplete: Some(format!("已补收部分原帖，账号时间线仍不可用：{reason}")),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn imports_only_verified_account_results_and_rejects_recommendations() {
        let source = Source::new("x", Some("member".into()), "Member", "Member", "official");
        let post = json!({"screenName":"member","id":"123","url":"https://x.com/Member/status/123?tracking=1",
            "createdAt":100,"displayText":"Live https://t.co/example",
            "urls":[{"url":"https://t.co/example","expandedUrl":"https://youtu.be/123456789_A"}]});
        let mut other = post.clone();
        other["screenName"] = json!("other");
        let mut mismatch = post.clone();
        mismatch["url"] = json!("https://x.com/member/status/456");
        let html = |entries: Value| {
            format!(
                "<script id='__NEXT_DATA__' type='application/json'>{}</script>",
                json!({"props":{"pageProps":{"pageData":{"timeline":{"entry":entries},"bestTweet":post}}}})
            )
        };
        let feed = parse(
            html(json!([other, mismatch, post])).as_bytes(),
            &source,
            200,
        )
        .unwrap();
        assert_eq!(feed.activities.len(), 1);
        assert_eq!(feed.activities[0].url, "https://x.com/member/status/123");
        assert_eq!(feed.activities[0].linked_youtube_ids, ["123456789_A"]);
        assert_eq!(feed.activities[0].published_at, 100);
        assert!(parse(html(json!([])).as_bytes(), &source, 200).is_err());
    }

    #[test]
    fn replies_are_only_hints_and_must_not_become_the_original() {
        let source = Source::new("x", Some("member".into()), "Aki", "Owner", "official");
        let id = "2135033970895319121";
        let search = json!({"props":{"pageProps":{"pageData":{"timeline":{"entry":[
            {"inReplyTo":id, "replyMentionUrls":{"owner":"test"}},
            {"inReplyTo":id, "replyMentionUrls":{"OWNER":"test"}},
            {"inReplyTo":"2135033970895319129", "replyMentionUrls":{"another":"test"}},
            {"inReplyTo":"./2135033970895319120", "replyMentionUrls":{"owner":"test"}}
        ]}}}}});
        assert_eq!(parents(&search, "Owner"), vec![id]);
        let data = json!({"code":200,"tweet":{
            "id":id,"author":{"screen_name":"OWNER"},"text":"announcement https://youtu.be/123456789_A",
            "url":format!("https://x.com/owner/status/{id}"),"created_timestamp":900000
        }});
        let item = verified(&data, id, &source, 900001).unwrap();
        assert_eq!(item.id, format!("x:{id}"));
        assert_eq!(item.linked_youtube_ids, ["123456789_A"]);
        assert_eq!(item.member_ids, ["member"]);
        assert!(verified(&data, id, &source, 900000 + 86400 * 7).is_none());
        assert!(verified(&data, "2135033970895319129", &source, 900001).is_none());
        for path in ["/tweet/author/screen_name", "/tweet/url", "/tweet/id"] {
            let mut bad = data.clone();
            *bad.pointer_mut(path).unwrap() = json!("someone_else");
            assert!(verified(&bad, id, &source, 900001).is_none())
        }
        let mut sensitive = data;
        sensitive["tweet"]["possibly_sensitive"] = json!(true);
        assert!(verified(&sensitive, id, &source, 900001).is_none());
        assert!(can_recover(&source, ZERO, "HTTP 503"));
        assert!(!can_recover(&source, ZERO, "HTTP 429"));
        assert!(!can_recover(&source, "搜索页缺少账号时间线", "HTTP 503"));
    }

    #[test]
    fn partial_timeline_preserves_failure_and_full_sync_timestamp() {
        use crate::{model::Settings, store};
        let mut db = store::open(std::path::Path::new(":memory:"), &[]).unwrap();
        let mut source = Source::new("x", Some("member".into()), "Member", "Owner", "official");
        source.last_success = Some(1234);
        let post = json!({"id":"182","screenName":"owner","displayText":"only confirmed posts",
            "createdAt":1500,"url":"https://x.com/owner/status/182"});
        let item = activity(&post, &source, 1502).unwrap();
        store::add_sources(&mut db, std::iter::once(source.clone())).unwrap();
        for _ in 0..2 {
            let feed = FeedResult {
                activities: vec![item.clone()],
                incomplete: Some("timeline unavailable".into()),
                ..Default::default()
            };
            store::record(&mut db, &source, &Settings::default(), Ok(feed)).unwrap();
        }
        let back = store::sources(&db)
            .unwrap()
            .into_iter()
            .find(|s| s.id == source.id)
            .unwrap();
        assert_eq!(back.last_success, Some(1234));
        assert_eq!(back.failures, 2);
        assert!(back.error.is_some());
        let (successes, new): (i64, i64) = db
            .query_row(
                "select sum(ok),sum(added) from sync_runs where source_id=?",
                [&source.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((successes, new), (0, 1));
    }

    #[tokio::test]
    #[ignore = "requires public Aki Rosenthal post on FxTwitter"]
    async fn real_reply_parent_is_her_original_post() {
        let id = "2135033970895319121";
        let source = Source::new(
            "x",
            Some("aki-rosenthal".into()),
            "Aki",
            "akirosenthal",
            "official",
        );
        let body = crate::download_body(
            crate::http_client()
                .unwrap()
                .get(format!("https://api.fxtwitter.com/status/{id}")),
        )
        .await
        .unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        let item = verified(&body, id, &source, 1797866740 + 600).unwrap();
        assert_eq!(item.published_at, 1797866740);
        assert_eq!(item.member_ids, ["aki-rosenthal"]);
        assert_eq!(item.url, format!("https://x.com/akirosenthal/status/{id}"));
    }
}
