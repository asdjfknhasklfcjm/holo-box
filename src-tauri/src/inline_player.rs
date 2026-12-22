//! The native YouTube surface is independent of the webview that holds the
//! application. This module never accepts markup, navigation URLs or JS.
use serde::Deserialize;
use serde_json::{json, Value};

type Result<T> = std::result::Result<T, String>;

#[derive(Deserialize, Debug)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Operation {
    Open {
        video: String,
        seconds: u32,
        autoplay: bool,
        rect: [f64; 4],
    },
    Watch {
        video: String,
        seconds: u32,
        shorts: bool,
    },
    Bili {
        video: String,
        room: bool,
        part: u32,
        seconds: u32,
        rect: [f64; 4],
    },
    Resize {
        rect: [f64; 4],
    },
    Position {},
    Close {},
}

fn valid_rect(rect: [f64; 4]) -> Result<[f64; 4]> {
    let [x, y, w, h] = rect;
    if rect
        .iter()
        .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
        && w > 0.0
        && h > 0.0
        && x + w <= 1.001
        && y + h <= 1.001
    {
        Ok(rect)
    } else {
        Err("无效的播放区域".into())
    }
}

fn payload(identifier: &str, token: &str, op: Operation) -> Result<Value> {
    if token.is_empty()
        || token.len() > 48
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("无效的播放区域".into());
    }
    Ok(match op {
        Operation::Close {} => json!({"op":"close","token":token}),
        Operation::Position {} => json!({"op":"position","token":token}),
        Operation::Resize { rect } => json!({"op":"resize","token":token,"rect":valid_rect(rect)?}),
        Operation::Watch {
            video,
            seconds,
            shorts,
        } => {
            if !crate::extras::valid_youtube_id(&video) || seconds > 604800 {
                return Err("来源的视频编号无效或暂不支持".into());
            }
            let destination = if shorts {
                format!("https://www.youtube.com/shorts/{video}")
            } else {
                format!("https://www.youtube.com/watch?v={video}&t={seconds}s")
            };
            json!({"op":"watch","token":token,"destination":destination})
        }
        Operation::Bili {
            video,
            room,
            part,
            seconds,
            rect,
        } => {
            let valid = if room {
                (1..=20).contains(&video.len()) && video.bytes().all(|b| b.is_ascii_digit())
            } else {
                video.starts_with("BV")
                    && video.len() == 12
                    && video.bytes().all(|b| b.is_ascii_alphanumeric())
            };
            if !valid || seconds > 604800 || !(1..=10000).contains(&part) {
                return Err("无效的播放区域".into());
            }
            let url = if room {
                format!("https://www.bilibili.com/blackboard/live/live-activity-player.html?cid={video}")
            } else {
                format!("https://player.bilibili.com/player.html?bvid={video}&p={part}&t={seconds}&autoplay=0")
            };
            json!({"op":"open","token":token,"rect":valid_rect(rect)?,"destination":url})
        }
        Operation::Open {
            video,
            seconds,
            autoplay,
            rect,
        } => {
            if !crate::extras::valid_youtube_id(&video)
                || seconds > 604800
                || identifier.is_empty()
                || !identifier
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            {
                return Err("来源的视频编号无效或暂不支持".into());
            }
            let html = include_str!("inline_youtube.html")
                .replace("__APP__", identifier)
                .replace("__LANG__", crate::locale::current().code())
                .replace("__START__", &seconds.to_string())
                .replace("__PLAY__", if autoplay { "1" } else { "0" })
                .replace("__ID__", &video);
            json!({"op":"open","token":token,"rect":valid_rect(rect)?,"html":html,"shorts":autoplay,
                "identifier":identifier, "embed":format!("https://www.youtube.com/embed/{video}?playsinline=1&start={seconds}&autoplay={}",u8::from(autoplay))})
        }
    })
}

#[tauri::command]
pub async fn inline_video(gui: tauri::AppHandle, token: String, op: Operation) -> Result<i64> {
    let request = payload(&gui.config().identifier, &token, op)?;
    #[cfg(mobile)]
    {
        let res = tauri_plugin_holo_portable::call(&gui, "inlineVideo", request).await?;
        Ok(res["ms"]
            .as_i64()
            .filter(|ms| {
                (-2..=604_800_000).contains(ms)
                    || matches!(ms, -1002 | -1005 | -1100 | -1101 | -1150 | -1153)
            })
            .unwrap_or(-1))
    }
    #[cfg(not(mobile))]
    {
        let _ = request;
        Err("选项无效".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn primary_site_uses_a_fixed_host_and_a_valid_id() {
        let watch = |id: &str, shorts| {
            payload(
                "com.holobox.mobile",
                "watch",
                Operation::Watch {
                    video: id.into(),
                    seconds: 13,
                    shorts,
                },
            )
        };
        assert!(watch("https://example.org", true).is_err());
        assert!(watch("abcdefghij?", false).is_err());
        assert_eq!(
            watch("abcdefghijk", false).unwrap()["destination"],
            "https://www.youtube.com/watch?v=abcdefghijk&t=13s"
        );
        assert_eq!(
            watch("abcdefghijk", true).unwrap()["destination"],
            "https://www.youtube.com/shorts/abcdefghijk"
        );
    }
    #[test]
    fn bilibili_player_uses_only_the_two_official_endpoints() {
        let op = |video: &str, room| {
            payload(
                "com.holobox.mobile",
                "session",
                Operation::Bili {
                    video: video.into(),
                    room,
                    part: 2,
                    seconds: 12,
                    rect: [0., 0., 1., 1.],
                },
            )
        };
        assert!(op("123&url=abc", true).is_err());
        assert!(op("BV12345678/9", false).is_err());
        assert_eq!(
            op("123", true).unwrap()["destination"],
            "https://www.bilibili.com/blackboard/live/live-activity-player.html?cid=123"
        );
        assert_eq!(
            op("BV1234567890", false).unwrap()["destination"],
            "https://player.bilibili.com/player.html?bvid=BV1234567890&p=2&t=12&autoplay=0"
        );
    }
    #[test]
    fn embedded_surface_accepts_no_user_urls_or_script() {
        let open = |v: &str| Operation::Open {
            video: v.into(),
            seconds: 12,
            autoplay: true,
            rect: [0.1, 0.2, 0.8, 0.5],
        };
        assert!(payload("com.holobox.mobile", "session", open("<script>123")).is_err());
        assert!(payload(
            "com.holobox.mobile",
            "session",
            Operation::Resize {
                rect: [0.3, 0.1, 1.0, 0.5]
            }
        )
        .is_err());
        assert!(serde_json::from_value::<Operation>(
            json!({"action":"close","url":"https://other.invalid"})
        )
        .is_err());
        let config = payload("com.holobox.mobile", "hb-1", open("abcdefghijk")).unwrap();
        let html = config["html"].as_str().unwrap();
        assert!(html.contains("embed/abcdefghijk?enablejsapi=1"));
        assert!(
            html.contains("start=12") && html.contains("origin=https%3A%2F%2Fcom.holobox.mobile")
        );
        assert!(!html.contains("__ID__") && !html.contains("__TAURI"));
    }
}
