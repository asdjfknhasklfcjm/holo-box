use crate::{
    download_body, extras::youtube_page_json, http_client, youtube_watch, YOUTUBE_WEB_AGENT,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{collections::HashSet, time::Duration};

#[derive(Serialize)]
pub struct Comment {
    id: String,
    author: String,
    text: String,
    likes: u64,
}

pub async fn top_comments(id: &str) -> Result<Vec<Comment>, String> {
    let client = http_client().map_err(|_| "评论连接暂不可用")?;
    let body = download_body(youtube_watch(&client, id)).await?;
    let html = std::str::from_utf8(&body).map_err(|_| "无法读取评论页面")?;
    let page = youtube_page_json(html, "var ytInitialData = ").ok_or("无法读取评论页面")?;
    let panel = page["engagementPanels"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|panel| &panel["engagementPanelSectionListRenderer"])
        .find(|panel| {
            panel["panelIdentifier"] == "engagement-panel-comments-section"
                || panel["targetId"] == "engagement-panel-comments-section"
        });
    let Some(panel) = panel else {
        return Ok(Vec::new());
    };
    let menu =
        &panel["header"]["engagementPanelTitleHeaderRenderer"]["menu"]["sortFilterSubMenuRenderer"];
    let Some(mut token) = menu["subMenuItems"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|item| item["title"] == "Top comments" || item["selected"] == true)
        .and_then(|item| item["serviceEndpoint"]["continuationCommand"]["token"].as_str())
        .map(str::to_owned)
    else {
        return Ok(Vec::new());
    };
    let context = youtube_page_json(html, "\"INNERTUBE_CONTEXT\":").ok_or("无法读取评论列表")?;
    let web = &context["client"];
    let context = json!({ "client": {
        "clientName": web["clientName"], "clientVersion": web["clientVersion"],
        "hl": web["hl"], "gl": web["gl"],
    }});
    let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    let mut seen_tokens = HashSet::new();
    let mut seen_comments = HashSet::new();
    let mut comments = Vec::new();
    for page_index in 0..10 {
        if !seen_tokens.insert(token.clone()) {
            break;
        }
        let request = client
            .post("https://www.youtube.com/youtubei/v1/next?prettyPrint=false")
            .header(reqwest::header::USER_AGENT, YOUTUBE_WEB_AGENT)
            .header(reqwest::header::ORIGIN, "https://www.youtube.com")
            .json(&json!({"context": context, "continuation": token}));
        let response = match tokio::time::timeout_at(deadline, download_body(request)).await {
            Ok(Ok(body)) => {
                serde_json::from_slice::<Value>(&body).map_err(|_| "无法读取评论列表")?
            }
            _ if page_index > 0 => break,
            _ => return Err("评论连接暂不可用".into()),
        };
        let (entries, next) = comment_page(&response);
        if entries.is_empty()
            && page_index == 0
            && response["onResponseReceivedEndpoints"].is_null()
        {
            return Err("暂未收到该视频的评论列表".into());
        }
        comments.extend(
            entries
                .into_iter()
                .filter(|comment| seen_comments.insert(comment.id.clone())),
        );
        let Some(next) = next else { break };
        token = next.into();
    }
    comments.sort_by_key(|c| std::cmp::Reverse(c.likes));
    comments.truncate(3);
    Ok(comments)
}

fn comment_page(response: &Value) -> (Vec<Comment>, Option<&str>) {
    let comments = response["frameworkUpdates"]["entityBatchUpdate"]["mutations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|mutation| {
            let entry = &mutation["payload"]["commentEntityPayload"];
            let fields = &entry["properties"];
            if fields["replyLevel"].as_u64().is_some_and(|level| level > 0) {
                return None;
            }
            let id = fields["commentId"].as_str()?;
            let author = entry["author"]["displayName"].as_str()?;
            let text = fields["content"]["content"].as_str()?;
            let likes = &entry["toolbar"];
            let count = likes["likeCountNotliked"].as_str().unwrap_or_default();
            let exact = likes["likeCountA11y"]
                .as_str()
                .and_then(|label| label.split_whitespace().next())
                .unwrap_or_default();
            Some(Comment {
                id: id.into(),
                author: author.into(),
                text: text.into(),
                likes: like_count(exact, count),
            })
        })
        .collect();
    let more = response["onResponseReceivedEndpoints"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|endpoint| {
            [
                &endpoint["reloadContinuationItemsCommand"],
                &endpoint["appendContinuationItemsAction"],
            ]
        })
        .filter(|command| {
            command["targetId"] == "engagement-panel-comments-section"
                || command["targetId"] == "comments-section"
        })
        .flat_map(|command| {
            command["continuationItems"]
                .as_array()
                .into_iter()
                .flatten()
        })
        .find_map(|item| {
            item["continuationItemRenderer"]["continuationEndpoint"]["continuationCommand"]["token"]
                .as_str()
        });
    (comments, more)
}

fn like_count(exact: &str, compact: &str) -> u64 {
    if let Ok(value) = exact.replace(',', "").parse() {
        return value;
    }
    let compact = compact.replace(',', "");
    for (suffix, multiplier) in [('K', 1_000.), ('M', 1_000_000.)] {
        if let Some(value) = compact
            .strip_suffix(suffix)
            .and_then(|value| value.trim().parse::<f64>().ok())
        {
            return (value * multiplier).round() as u64;
        }
    }
    compact.parse().unwrap_or(0)
}
