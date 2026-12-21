use crate::model::{Activity, Source, Translation};
use crate::provider::image_url;
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct BiliResponse<T> {
    code: i32,
    data: Option<T>,
}

fn public_bili_data<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, String> {
    let reply: BiliResponse<T> =
        serde_json::from_slice(body).map_err(|_| "B 站返回了无法读取的数据")?;
    match (reply.code, reply.data) {
        (0, Some(data)) => Ok(data),
        (code, _) => Err(format!("B 站图文接口返回 {code}")),
    }
}

#[derive(Deserialize)]
struct OpusList {
    items: Vec<OpusItem>,
}

#[derive(Deserialize)]
struct OpusCover {
    url: String,
}

#[derive(Deserialize)]
struct OpusItem {
    opus_id: String,
    jump_url: String,
    content: Option<String>,
    cover: Option<OpusCover>,
}

pub fn bili_opus(body: &[u8], source: &Source, now: i64) -> Result<Vec<Activity>, String> {
    let list: OpusList = public_bili_data(body)?;
    Ok(list
        .items
        .into_iter()
        .filter_map(|item| {
            if item.opus_id.is_empty() || !item.opus_id.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let path = format!("/opus/{}", item.opus_id);
            let jump = item
                .jump_url
                .strip_prefix("//")
                .map(|relative| format!("https://{relative}"))
                .unwrap_or(item.jump_url);
            let link = url::Url::parse(&jump).ok()?;
            if link.host_str() != Some("www.bilibili.com") || link.path() != path {
                return None;
            }
            let url = format!("https://www.bilibili.com{path}");
            let thumbnail = item.cover.as_ref().and_then(|cover| image_url(&cover.url));
            let summary = item.content.unwrap_or_default();
            if summary.trim().is_empty() && thumbnail.is_none() {
                return None;
            }
            let title = if summary.trim().is_empty() {
                "图文动态".into()
            } else {
                summary.trim().chars().take(140).collect()
            };
            Some(Activity {
                id: format!("bilibili:dynamic:{}", item.opus_id),
                platform: "bilibili".into(),
                kind: "dynamic".into(),
                member_ids: source.member_id.iter().cloned().collect(),
                title,
                summary,
                linked_youtube_ids: Vec::new(),
                url,
                thumbnail,
                publisher: source.label.clone(),
                role: source.role.clone(),
                published_at: now,
                date_unknown: true,
                youtube_video_verified: false,
                youtube_replay_verified: false,
                received_at: now,
                live_status: None,
                status_at: None,
                room: None,
            })
        })
        .collect())
}

pub fn confirm_opus_date(body: &[u8], activity: &mut Activity, uid: &str, now: i64) {
    let Ok(data) = public_bili_data::<Value>(body) else {
        return;
    };
    set_opus_publication(&data["item"], activity, uid, now);
}

pub fn confirm_opus_page_date(body: &[u8], activity: &mut Activity, uid: &str, now: i64) {
    let Some(state) = std::str::from_utf8(body)
        .ok()
        .and_then(|html| html.split_once("window.__INITIAL_STATE__="))
        .map(|(_, state)| state)
    else {
        return;
    };
    let Some(Ok(data)) = serde_json::Deserializer::from_str(state)
        .into_iter::<Value>()
        .next()
    else {
        return;
    };
    set_opus_publication(&data["detail"], activity, uid, now);
}

fn set_opus_publication(item: &Value, activity: &mut Activity, uid: &str, now: i64) {
    let modules = &item["modules"];
    let author = modules
        .as_array()
        .and_then(|modules| {
            modules
                .iter()
                .find_map(|module| module.get("module_author"))
        })
        .unwrap_or(&modules["module_author"]);
    let mid = author["mid"].as_u64().map(|mid| mid.to_string());
    let Some(id) = item["id_str"].as_str().or_else(|| item["opus_id"].as_str()) else {
        return;
    };
    if mid.as_deref().or_else(|| author["mid"].as_str()) != Some(uid)
        || activity.id.strip_prefix("bilibili:dynamic:") != Some(id)
    {
        return;
    }
    if let Some(time) = author["pub_ts"]
        .as_i64()
        .or_else(|| author["pub_ts"].as_str()?.parse().ok())
        .filter(|time| *time > 0 && *time <= now)
    {
        activity.published_at = time;
        activity.date_unknown = false;
    }
}

pub struct YoutubeShort {
    pub id: String,
    pub title: String,
    pub thumbnail: Option<String>,
}

pub fn valid_youtube_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub fn youtube_page_json(html: &str, marker: &str) -> Option<Value> {
    let text = html.split_once(marker)?.1.trim_start();
    serde_json::Deserializer::from_str(text)
        .into_iter::<Value>()
        .next()?
        .ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YoutubeWatch {
    Video,
    Short(Option<i64>),
    Upcoming(i64),
    Live(i64),
    Ended(i64),
}

pub fn youtube_watch_type(body: &[u8], id: &str, now: i64) -> Option<YoutubeWatch> {
    let html = std::str::from_utf8(body).ok()?;
    let root = youtube_page_json(html, "var ytInitialPlayerResponse = ")?;
    let video = &root["videoDetails"];
    if video["videoId"].as_str()? != id {
        return None;
    }
    let playability = &root["playabilityStatus"];
    let playable = playability["status"] == "OK";
    let is_live_content = video["isLiveContent"].as_bool()?;
    let metadata = &root["microformat"]["playerMicroformatRenderer"];
    let live = &metadata["liveBroadcastDetails"];
    let parse_time = |value: &Value| {
        chrono::DateTime::parse_from_rfc3339(value.as_str()?).ok().map(|date| date.timestamp())
    };
    let start = parse_time(&live["startTimestamp"]);
    let end = parse_time(&live["endTimestamp"]);
    let finished = start.zip(end).is_some_and(|(start, end)| (start..=now).contains(&end));
    if !is_live_content {
        if !playable || live["isLiveNow"] == true || video["isUpcoming"] == true
            || video["isLive"] == true || (!live.is_null() && !finished) {
            return None;
        }
        // Use the video's own canonical URL. Recommendations and eligibility can mention other Shorts.
        let canonical = html.split_once("<link rel=\"canonical\" href=\"")
            .and_then(|(_, rest)| rest.split_once('"').map(|(url, _)| url));
        if canonical.and_then(|url| url.strip_prefix("https://www.youtube.com/shorts/")) == Some(id) {
            return Some(YoutubeWatch::Short(parse_time(&metadata["publishDate"]).filter(|date| *date <= now)));
        }
        let canonical_video = canonical.and_then(|url| url.strip_prefix("https://www.youtube.com/watch?v=")) == Some(id);
        return (canonical_video || metadata["isShortsEligible"] != true).then_some(YoutubeWatch::Video);
    }
    let slate = &playability["liveStreamability"]["liveStreamabilityRenderer"]["offlineSlate"]
        ["liveStreamOfflineSlateRenderer"];
    let scheduled = slate["scheduledStartTime"].as_str().and_then(|time| time.parse::<i64>().ok())
        .filter(|time| *time > 0);
    let scheduled_at = start.or(scheduled)?;
    if scheduled_at <= now
        && live["isLiveNow"] == true
        && playable
    {
        return Some(YoutubeWatch::Live(scheduled_at));
    }
    if finished {
        return Some(YoutubeWatch::Ended(scheduled_at));
    }
    (live["endTimestamp"].is_null() && live["isLiveNow"] != true
        && (video["isUpcoming"] == true || (playability["status"] == "LIVE_STREAM_OFFLINE" && scheduled.is_some())))
        .then_some(YoutubeWatch::Upcoming(scheduled.unwrap_or(scheduled_at)))
}

fn youtube_channel_grid(body: &[u8], channel: &str, title: &str, path: &str) -> Option<Vec<Value>> {
    let html = std::str::from_utf8(body).ok()?;
    let mut root = youtube_page_json(html, "var ytInitialData = ")?;
    if root["metadata"]["channelMetadataRenderer"]["externalId"].as_str()? != channel {
        return None;
    }
    let tabs = root["contents"]["twoColumnBrowseResultsRenderer"]["tabs"].as_array_mut()?;
    let matches_tab = |entry: &Value| {
        let tab = &entry["tabRenderer"];
        tab["title"].as_str() == Some(title)
            || tab["endpoint"]["commandMetadata"]["webCommandMetadata"]["url"]
                .as_str()
                .and_then(|url| url.split('?').next())
                .is_some_and(|url| url.ends_with(path))
    };
    let Some(tab) = tabs.iter_mut().find(|tab| matches_tab(tab)) else {
        return Some(Vec::new());
    };
    let active = &mut tab["tabRenderer"];
    if active["selected"] != true {
        return None;
    }
    match active["content"]["richGridRenderer"]["contents"].take() {
        Value::Array(items) => Some(items),
        _ => None,
    }
}

pub fn youtube_replays(body: &[u8], channel: &str) -> Option<std::collections::HashSet<String>> {
    let items = youtube_channel_grid(body, channel, "Live", "/streams")?;
    let streamed = |value: &Value| {
        value
            .as_str()
            .is_some_and(|text| text.starts_with("Streamed "))
    };
    Some(
        items
            .iter()
            .filter_map(|item| {
                let result = &item["richItemRenderer"]["content"];
                let lockup = &result["lockupViewModel"];
                let parts = &lockup["metadata"]["lockupMetadataViewModel"]["metadata"]
                    ["contentMetadataViewModel"]["metadataRows"];
                let archived = parts
                    .as_array()
                    .into_iter()
                    .flatten()
                    .flat_map(|row| row["metadataParts"].as_array().into_iter().flatten())
                    .any(|part| {
                        streamed(&part["text"]["content"]) || streamed(&part["accessibilityLabel"])
                    });
                if archived {
                    return lockup["contentId"]
                        .as_str()
                        .filter(|id| valid_youtube_id(id))
                        .map(str::to_owned);
                }
                let video = &result["videoRenderer"];
                let time = &video["publishedTimeText"];
                if streamed(&time["simpleText"])
                    || time["runs"]
                        .as_array()
                        .and_then(|runs| runs.first())
                        .is_some_and(|run| streamed(&run["text"]))
                {
                    return video["videoId"]
                        .as_str()
                        .filter(|id| valid_youtube_id(id))
                        .map(str::to_owned);
                }
                None
            })
            .collect(),
    )
}

pub fn youtube_shorts(body: &[u8], channel: &str) -> Option<Vec<YoutubeShort>> {
    let items = youtube_channel_grid(body, channel, "Shorts", "/shorts")?;
    let shorts: Vec<_> = items
        .iter()
        .filter_map(|item| {
            let content = &item["richItemRenderer"]["content"];
            let lockup = &content["shortsLockupViewModel"];
            let endpoint = &lockup["onTap"]["innertubeCommand"]["reelWatchEndpoint"];
            let id = endpoint["videoId"]
                .as_str()
                .or_else(|| content["reelItemRenderer"]["videoId"].as_str())?;
            let title = lockup["overlayMetadata"]["primaryText"]["content"]
                .as_str()
                .or_else(|| content["reelItemRenderer"]["headline"]["simpleText"].as_str())
                .unwrap_or_default();
            valid_youtube_id(id).then(|| YoutubeShort {
                id: id.into(),
                title: title.into(),
                thumbnail: endpoint["thumbnail"]["thumbnails"]
                    .as_array()
                    .and_then(|images| images.last())
                    .and_then(|image| image["url"].as_str())
                    .and_then(image_url),
            })
        })
        .collect();
    (!shorts.is_empty() || items.is_empty()).then_some(shorts)
}

pub fn tweet_translation(body:&[u8], post:&str, target:crate::locale::Language) -> Result<Translation,String> {
    let reply:Value=serde_json::from_slice(body).map_err(|_|"翻译服务返回了无法读取的数据")?;
    let tweet=&reply["tweet"];
    if reply["code"]!=200 || tweet["id"].as_str()!=Some(post) {
        return Err("这条推文暂时无法翻译".into());
    }
    let translation:Translation=serde_json::from_value(tweet["translation"].clone()).map_err(|_| {
        if tweet["lang"].as_str().is_some_and(|s| target.accepts(s)) {
            "原文已是所选语言"
        } else { "这条推文暂时没有可用译文" }
    })?;
    if translation.text.trim().is_empty() {return Err("这条推文暂时没有可用译文".into());}
    if !target.accepts(&translation.target_lang) {return Err("翻译服务返回的语言与所选语言不符".into());}
    Ok(translation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_grid_only_classifies_finished_broadcasts() {
        let page = br#"<script>var ytInitialData = {
          "metadata":{"channelMetadataRenderer":{"externalId":"UC123"}},
          "contents":{"twoColumnBrowseResultsRenderer":{"tabs":[{
            "tabRenderer":{"selected":true,"title":"Live","content":{"richGridRenderer":{"contents":[
              {"richItemRenderer":{"content":{"lockupViewModel":{"contentId":"Qg0NZOTqZUs","metadata":{
                "lockupMetadataViewModel":{"metadata":{"contentMetadataViewModel":{"metadataRows":[{"metadataParts":[{"text":{"content":"Streamed 1h ago"}}]}]}}}
              }}}}},
              {"richItemRenderer":{"content":{"videoRenderer":{"videoId":"C64cASqFQZo","publishedTimeText":{"simpleText":"Streamed 7 hours ago"}}}}},
              {"richItemRenderer":{"content":{"videoRenderer":{"videoId":"123456789_A","publishedTimeText":{"simpleText":"Scheduled for 8 PM"}}}}},
              {"richItemRenderer":{"content":{"videoRenderer":{"videoId":"123456789_B","publishedTimeText":{"simpleText":"Premiered yesterday"}}}}}
            ]}}}
          }]}}
        };</script>"#;
        let archives = youtube_replays(page, "UC123").unwrap();
        assert_eq!(
            archives,
            ["Qg0NZOTqZUs".into(), "C64cASqFQZo".into()]
                .into_iter()
                .collect()
        );
        assert!(youtube_replays(page, "other-channel").is_none());
    }

    #[test]
    fn opus_keeps_the_image_and_only_trusts_a_matching_publication_date() {
        let source = Source::new(
            "biliDynamic",
            Some("test".into()),
            "测试主播",
            "777",
            "creator",
        );
        let list = br#"{"code":0,"data":{"items":[{"opus_id":"123","jump_url":"//www.bilibili.com/opus/123","content":"hello","cover":{"url":"http://i0.hdslb.com/bfs/new_dyn/test.png"}}]}}"#;
        let mut activity = bili_opus(list, &source, 100).unwrap().pop().unwrap();
        assert!(activity.date_unknown);
        assert_eq!(
            activity.thumbnail.as_deref(),
            Some("https://i0.hdslb.com/bfs/new_dyn/test.png")
        );
        let detail = br#"{"code":0,"data":{"item":{"id_str":"123","modules":{"module_author":{"mid":777,"pub_ts":"90","pub_time":"Edited later"}}}}}"#;
        confirm_opus_date(detail, &mut activity, "778", 100);
        assert!(activity.date_unknown);
        confirm_opus_date(detail, &mut activity, "777", 100);
        assert!(!activity.date_unknown);
        assert_eq!(activity.published_at, 90);
        assert_eq!(activity.received_at, 100);

        let opus = br#"{"code":0,"data":{"item":{"opus_id":"123","modules":[{"module_author":{"mid":"777","pub_ts":89}}]}}}"#;
        confirm_opus_date(opus, &mut activity, "777", 88);
        assert_eq!(activity.published_at, 90);
        confirm_opus_date(opus, &mut activity, "777", 100);
        assert_eq!(activity.published_at, 89);

        let page = br#"<script>window.__INITIAL_STATE__={"detail":{"id_str":"123","modules":{"module_author":{"mid":777,"pub_ts":"91"}}}};</script>"#;
        confirm_opus_page_date(page, &mut activity, "777", 100);
        assert_eq!(activity.published_at, 91);
        assert_eq!(activity.received_at, 100);
    }

    #[test]
    fn extracts_shorts_from_the_selected_channel_tab() {
        let html = br#"<script>var ytInitialData = {
            "metadata":{"channelMetadataRenderer":{"externalId":"UC123"}},
            "contents":{"twoColumnBrowseResultsRenderer":{"tabs":[
                {"tabRenderer":{"title":"Home","content":{"reelWatchEndpoint":{"videoId":"notAShorts0"}}}},
                {"tabRenderer":{"title":"Shorts","selected":true,"content":{"richGridRenderer":{"contents":[
                    {"richItemRenderer":{"content":{"shortsLockupViewModel":{"onTap":{"innertubeCommand":{"reelWatchEndpoint":{"videoId":"kML8gDUwkyI"}}}}}}}
                ]}}}}
            ]}}};</script>"#;
        let entries = youtube_shorts(html, "UC123").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "kML8gDUwkyI");
        assert!(youtube_shorts(html, "UC456").is_none());
    }

    #[test]
    fn accepts_only_actual_translation_text() {
        let response = r#"{"code":200,"tweet":{"id":"123","lang":"ja","translation":{"text":"今天见！","source_lang":"ja","target_lang":"zh-cn"}}}"#;
        use crate::locale::Language;
        let translation = tweet_translation(response.as_bytes(),"123",Language::Simplified).unwrap();
        assert!(tweet_translation(response.as_bytes(),"123",Language::Traditional).is_err());
        assert!(tweet_translation(response.as_bytes(),"321",Language::Simplified).is_err());
        let original=br#"{"code":200,"tweet":{"id":"123","lang":"en","translation":null}}"#;
        assert_eq!(tweet_translation(original,"123",Language::English).unwrap_err(),"原文已是所选语言");
        assert_eq!(translation.text, "今天见！");
        assert_eq!(translation.source_lang, "ja");
        assert!(
            tweet_translation(br#"{"code":200,"tweet":{"id":"123","lang":"ja","translation":null}}"#,"123",Language::Simplified).is_err()
        );
    }

    #[test]
    fn watch_metadata_separates_standby_live_replay_and_completed_premiere() {
        let id = "5nOEEaTp5hA";
        let start = 1_796_497_200;
        let time = chrono::DateTime::from_timestamp(start, 0).unwrap().to_rfc3339();
        let end = chrono::DateTime::from_timestamp(start + 600, 0).unwrap().to_rfc3339();
        let mut page = serde_json::json!({
            "videoDetails": {"videoId": id, "isLiveContent": true, "isUpcoming": true},
            "playabilityStatus": {"status": "LIVE_STREAM_OFFLINE"},
            "microformat": {"playerMicroformatRenderer": {"liveBroadcastDetails": {
                "isLiveNow": false, "startTimestamp": time
            }}}
        });
        let check = |value: &Value, now| {
            youtube_watch_type(format!("var ytInitialPlayerResponse = {value};").as_bytes(), id, now)
        };
        assert_eq!(check(&page, start - 60), Some(YoutubeWatch::Upcoming(start)));
        assert_eq!(check(&page, start + 60), Some(YoutubeWatch::Upcoming(start)));
        page["playabilityStatus"]["status"] = "OK".into();
        page["videoDetails"]["isUpcoming"] = false.into();
        page["microformat"]["playerMicroformatRenderer"]["liveBroadcastDetails"]["isLiveNow"] = true.into();
        assert_eq!(check(&page, start + 60), Some(YoutubeWatch::Live(start)));
        let details = &mut page["microformat"]["playerMicroformatRenderer"]["liveBroadcastDetails"];
        details["isLiveNow"] = false.into();
        details["endTimestamp"] = end.into();
        assert_eq!(check(&page, start + 900), Some(YoutubeWatch::Ended(start)));
        page["videoDetails"]["isLiveContent"] = false.into();
        assert_eq!(check(&page, start + 900), Some(YoutubeWatch::Video));
        assert_eq!(check(&page, start - 60), None);
        page["videoDetails"]["videoId"] = "_OY_yXVkJqI".into();
        assert_eq!(check(&page, start + 900), None);
    }

    #[test]
    fn watch_metadata_requires_the_same_canonical_id_to_confirm_a_short() {
        let id = "RGAVnbf0lOY";
        let page = serde_json::json!({
            "videoDetails": {"videoId": id, "isLiveContent": false},
            "playabilityStatus": {"status": "OK"},
            "microformat": {"playerMicroformatRenderer": {
                "isShortsEligible": true, "publishDate": "2026-12-05T16:00:38-08:00"
            }}
        });
        let check = |path: &str| {
            let html = format!("<link rel=\"canonical\" href=\"https://www.youtube.com/{path}\"><script>var ytInitialPlayerResponse = {page};</script>");
            youtube_watch_type(html.as_bytes(), id, 1_796_530_000)
        };
        let publication = chrono::DateTime::parse_from_rfc3339("2026-12-05T16:00:38-08:00").unwrap().timestamp();
        assert_eq!(check("shorts/RGAVnbf0lOY"), Some(YoutubeWatch::Short(Some(publication))));
        assert_eq!(check("shorts/MizmvE09ETs"), None);
        assert_eq!(check("watch?v=RGAVnbf0lOY"), Some(YoutubeWatch::Video));
    }
}
