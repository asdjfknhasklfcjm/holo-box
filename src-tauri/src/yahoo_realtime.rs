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

fn parse(body: &[u8], source: &Source, received_at: i64) -> Result<FeedResult, String> {
    let document = Html::parse_document(&String::from_utf8_lossy(body));
    let selector = Selector::parse("script#__NEXT_DATA__").unwrap();
    let script = document
        .select(&selector)
        .next()
        .ok_or("搜索页缺少结果数据")?;
    let data: Value =
        serde_json::from_str(&script.inner_html()).map_err(|_| "搜索页数据格式异常")?;
    let entries = data
        .pointer("/props/pageProps/pageData/timeline/entry")
        .and_then(Value::as_array)
        .ok_or("搜索页缺少账号时间线")?;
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
}
