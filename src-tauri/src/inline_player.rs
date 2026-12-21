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
            json!({"op":"open","token":token,"rect":valid_rect(rect)?,"html":html,"shorts":autoplay})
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
            .filter(|ms| (-2..=604_800_000).contains(ms))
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
