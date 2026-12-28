//! Public Bilibili web responses. Preserve the same IDs as RSS so changing
//! transports does not create a second notification for the same post.
use crate::model::{now, Activity, Source};
use crate::provider::{image_url, FeedResult};
use chrono::{FixedOffset, NaiveDateTime, TimeZone};
use serde_json::Value;

const INVALID: &str = "B 站响应不完整或账号不符";

pub async fn fetch(client: &reqwest::Client, source: &Source) -> Result<FeedResult, String> {
    let id = number(&Value::String(source.account.clone())).ok_or(INVALID)?;
    let url = match source.kind.as_str() {
        "biliLive" => format!("https://api.live.bilibili.com/room/v1/Room/get_info?room_id={id}"),
        "biliVideo" => format!(
            "https://api.bilibili.com/x/polymer/web-dynamic/v1/feed/space?host_mid={id}&type=video"
        ),
        _ => return Err(INVALID.into()),
    };
    let body = crate::download_body(
        client
            .get(url)
            .header(reqwest::header::REFERER, "https://www.bilibili.com/")
            .timeout(std::time::Duration::from_secs(6)),
    )
    .await?;
    parse(&body, source, now())
}

fn number(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| *n > 0)
}
fn text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}
fn parse(body: &[u8], source: &Source, received: i64) -> Result<FeedResult, String> {
    let json: Value = serde_json::from_slice(body).map_err(|_| INVALID)?;
    let code = json["code"].as_i64().ok_or(INVALID)?;
    if code != 0 {
        return Err(format!("B 站接口返回 {code}"));
    }
    let d = &json["data"];
    let account = number(&Value::String(source.account.clone())).ok_or(INVALID)?;
    let mut feed = FeedResult::default();
    let make =
        |id: String, url: String, title: &str, published_at: i64, thumb: &Value, live: bool| {
            Activity {
                id,
                url,
                platform: "bilibili".into(),
                kind: if live { "live" } else { "video" }.into(),
                member_ids: source.member_id.iter().cloned().collect(),
                title: title.to_string(),
                summary: String::new(),
                linked_youtube_ids: vec![],
                thumbnail: text(thumb).and_then(image_url),
                publisher: source.label.clone(),
                role: source.role.clone(),
                published_at,
                date_unknown: false,
                youtube_video_verified: false,
                youtube_replay_verified: false,
                received_at: received,
                status_at: live.then_some(received),
                live_status: live.then(|| "live".into()),
                room: live.then(|| source.account.clone()),
            }
        };
    if source.kind == "biliLive" {
        // A malformed/foreign reply must never end an ongoing stream.
        let room = number(&d["room_id"]).ok_or(INVALID)?;
        if room != account && number(&d["short_id"]) != Some(account) {
            return Err(INVALID.into());
        }
        match d["live_status"].as_i64() {
            Some(0 | 2) => return Ok(feed),
            Some(1) => {}
            _ => return Err(INVALID.into()),
        }
        let time = NaiveDateTime::parse_from_str(
            text(&d["live_time"]).ok_or(INVALID)?,
            "%Y-%m-%d %H:%M:%S",
        )
        .map_err(|_| INVALID)?;
        let start = FixedOffset::east_opt(8 * 3600)
            .unwrap()
            .from_local_datetime(&time)
            .single()
            .ok_or(INVALID)?
            .timestamp();
        if start <= 0 || start > received + 300 {
            return Err(INVALID.into());
        }
        feed.activities.push(make(
            format!("bilibili:live:{room}:{start}"),
            format!("https://live.bilibili.com/{room}"),
            text(&d["title"]).unwrap_or(&source.label),
            start,
            &d["user_cover"],
            true,
        ));
    } else {
        let items = d["items"].as_array().ok_or(INVALID)?;
        let mut seen = std::collections::HashSet::new();
        for item in items {
            if item["type"] != "DYNAMIC_TYPE_AV" || item["visible"] == false {
                continue;
            }
            let author = &item["modules"]["module_author"];
            if number(&author["mid"]) != Some(account) {
                return Err(INVALID.into());
            }
            let video = &item["modules"]["module_dynamic"]["major"]["archive"];
            let Some(bv) = text(&video["bvid"]).filter(|v| {
                v.len() == 12 && v.starts_with("BV") && v.bytes().all(|c| c.is_ascii_alphanumeric())
            }) else {
                continue;
            };
            let Some(published) =
                number(&author["pub_ts"]).filter(|n| *n <= (received + 300) as u64)
            else {
                continue;
            };
            let Some(title) = text(&video["title"]) else {
                continue;
            };
            if !seen.insert(bv) {
                continue;
            }
            let mut post = make(
                format!("bilibili:{bv}"),
                format!("https://www.bilibili.com/video/{bv}"),
                title,
                published as i64,
                &video["cover"],
                false,
            );
            post.summary = text(&video["desc"]).unwrap_or_default().into();
            if source.role != "official" {
                if let Some(name) = text(&author["name"]) {
                    post.publisher = name.into();
                    feed.publisher = Some(name.into());
                }
            }
            feed.activities.push(post);
        }
        if feed.activities.is_empty() {
            return Err(INVALID.into());
        }
    }
    Ok(feed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn source(kind: &str) -> Source {
        Source::new(kind, Some("member".into()), "name", "123", "official")
    }
    #[test]
    fn live_identity_offline_and_replay() {
        let s = source("biliLive");
        let check = |d: Value| {
            parse(
                &serde_json::to_vec(&json!({"code":0,"data":d})).unwrap(),
                &s,
                1800000000,
            )
        };
        for status in [0, 2] {
            assert!(check(json!({"room_id":123,"live_status":status}))
                .unwrap()
                .activities
                .is_empty());
        }
        for bad in [
            json!({"room_id":124,"live_status":0}),
            json!({"room_id":123}),
            json!({"room_id":123,"live_status":1,"live_time":"0000-00-00 00:00:00"}),
        ] {
            assert!(check(bad).is_err())
        }
        let feed = check(
            json!({"room_id":123,"live_status":1,"live_time":"2024-01-01 08:00:00","title":"abc"}),
        )
        .unwrap();
        let a = &feed.activities[0];
        assert_eq!(a.id, "bilibili:live:123:1704067200");
        assert_eq!(a.room.as_deref(), Some("123"));
        assert_eq!(a.live_status.as_deref(), Some("live"));
    }
    #[test]
    fn only_verified_original_uploads() {
        let s = source("biliVideo");
        let mut item = json!({"type":"DYNAMIC_TYPE_AV","modules":{"module_author":{"mid":123,"pub_ts":"1704067200"},"module_dynamic":{"major":{"archive":{"title":"t","bvid":"BV1MYCQz9E22","cover":"http://i0.hdslb.com/t.jpg"}}}}});
        let check = |v: &Value| {
            parse(
                &serde_json::to_vec(
                    &json!({"code":0,"data":{"items":[v,v,{"type":"DYNAMIC_TYPE_FORWARD"}]}}),
                )
                .unwrap(),
                &s,
                1800000000,
            )
        };
        let result = check(&item).unwrap();
        assert_eq!(result.activities.len(), 1);
        assert_eq!(result.activities[0].id, "bilibili:BV1MYCQz9E22");
        assert_eq!(result.activities[0].published_at, 1704067200);
        assert_eq!(
            result.activities[0].thumbnail.as_deref(),
            Some("https://i0.hdslb.com/t.jpg")
        );
        item["modules"]["module_author"]["mid"] = json!(456);
        assert!(check(&item).is_err());
        assert!(parse(br#"{"code":-352}"#, &s, 0)
            .err()
            .unwrap()
            .contains("-352"));
        assert!(parse(b"<html>", &s, 0).is_err());
    }
}
