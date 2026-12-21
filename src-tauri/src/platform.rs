//! Device-specific surface. Desktop storage, catalogs and activity IDs stay shared.
use crate::{media::MediaRef, model::Activity, native};
#[cfg(mobile)]
use serde_json::json;
#[cfg(any(mobile, test))]
use std::path::{Path, PathBuf};
use tauri::Emitter;
#[cfg(mobile)]
use tauri::Manager;

type Result<T> = std::result::Result<T, String>;

#[tauri::command]
pub fn device() -> &'static str {
    std::env::consts::OS
}

#[tauri::command]
pub async fn short_comments(id: String) -> Result<Vec<crate::youtube_comments::Comment>> {
    if !crate::extras::valid_youtube_id(&id) {
        return Err("来源的视频编号无效或暂不支持".into());
    }
    crate::youtube_comments::top_comments(&id).await
}

fn validate_part(part: u32, position: Option<i64>) -> Result<()> {
    if !(1..=10_000).contains(&part) || position.is_some_and(|ms| !(0..=604_800_000).contains(&ms))
    {
        return Err("无效的时间点".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn player_marker(
    activity: Activity,
    material_id: Option<String>,
    part: u32,
    ms: Option<i64>,
) -> Result<()> {
    MediaRef::from_activity(&activity)?;
    validate_part(part, ms)?;
    let time = ms.unwrap_or(-1);
    let live = activity.kind == "live" && activity.live_status.as_deref() != Some("ended");
    native::record_position(
        activity,
        material_id,
        time,
        if live { -1 } else { time },
        part,
    )
    .await
}

#[tauri::command]
pub fn player_progress(gui: tauri::AppHandle, id: String, part: u32, ms: i64) -> Result<()> {
    validate_part(part, Some(ms))?;
    if id.len() > 200 || !id.starts_with("youtube:") && !id.starts_with("bilibili:") {
        return Err("来源的视频编号无效或暂不支持".into());
    }
    gui.emit_to(
        "main",
        "playback-progress",
        serde_json::json!({"id":id,"part":part,"ms":ms}),
    )
    .map_err(crate::workspace::error)
}

#[tauri::command]
pub fn notification_tap(key: String) {
    if !key.is_empty() && key.len() <= 1024 && !key.chars().any(char::is_control) {
        native::queue_notification(key);
    }
}

#[cfg(mobile)]
pub async fn listen_mobile(gui: tauri::AppHandle) {
    use tauri_plugin_holo_portable::call;
    loop {
        // The native command is held until a tap. No background polling.
        if let Ok(data) = call(&gui, "takeAction", json!({})).await {
            if let Some(key) = data["key"].as_str().filter(|k| !k.is_empty()) {
                notification_tap(key.into());
                continue;
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    }
}

#[cfg(mobile)]
pub fn exports(gui: &tauri::AppHandle) -> Result<PathBuf> {
    let dir = gui
        .path()
        .app_data_dir()
        .map_err(crate::workspace::error)?
        .join("Exports");
    std::fs::create_dir_all(&dir).map_err(crate::workspace::error)?;
    if dir.is_symlink() {
        return Err("无效的文件名".into());
    }
    dir.canonicalize().map_err(crate::workspace::error)
}

// Shared copies are temporary. Cover jobs stay reusable directly in Exports.
#[cfg(mobile)]
pub fn handoff(gui: &tauri::AppHandle) -> Result<PathBuf> {
    let dir=exports(gui)?.join("Share");
    std::fs::create_dir_all(&dir).map_err(crate::workspace::error)?;
    if dir.is_symlink() || dir.canonicalize().map_err(crate::workspace::error)? != dir {
        return Err("无效的文件名".into());
    }
    Ok(dir)
}

#[cfg(any(mobile, test))]
fn finish_share(root:&Path,path:&Path) {
    if path.parent() == Some(root.join("Share").as_path()) && authorized_file(root,path).is_ok() {
        let _=std::fs::remove_file(path);
    }
}

#[cfg(any(mobile, test))]
fn authorized_file(root: &Path, path: &Path) -> Result<PathBuf> {
    let actual = path.canonicalize().map_err(crate::workspace::error)?;
    let ext = actual.extension().and_then(|e| e.to_str());
    if !actual.starts_with(root)
        || !actual.is_file()
        || path.is_symlink()
        || !matches!(ext, Some("jpg" | "jpeg" | "webp" | "png" | "gif" | "avif" | "csv"))
    {
        return Err("无效的文件名".into());
    }
    Ok(actual)
}

#[tauri::command]
pub async fn export_file(gui: tauri::AppHandle, path: String) -> Result<bool> {
    #[cfg(mobile)]
    {
        let root = exports(&gui)?;
        let safe = authorized_file(&root, Path::new(&path))?;
        let outcome =
            tauri_plugin_holo_portable::call(&gui, "exportFile", json!({"path":safe})).await;
        // The picker finished copying or was dismissed. The user's actual
        // destination is never given to Rust.
        finish_share(&root,&safe);
        let res=outcome.map_err(|_|"文件导出失败，请重试或更换保存位置")?;
        res["ok"].as_bool().ok_or_else(||"文件导出失败，请重试或更换保存位置".into())
    }
    #[cfg(not(mobile))]
    {
        let _ = (gui, path);
        Err("选项无效".into())
    }
}

#[tauri::command]
pub async fn open_notification_settings(gui: tauri::AppHandle) -> Result<()> {
    #[cfg(mobile)]
    {
        if tauri_plugin_holo_portable::call(&gui, "notificationSettings", json!({})).await?["ok"]
            == true
        {
            return Ok(());
        }
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        use tauri_plugin_opener::OpenerExt;
        #[cfg(target_os = "windows")]
        let uri = "ms-settings:notifications";
        #[cfg(target_os = "macos")]
        let uri = "x-apple.systempreferences:com.apple.preference.notifications";
        if gui.opener().open_url(uri, None::<&str>).is_ok() {
            return Ok(());
        }
    }
    Err("无法打开通知设置".into())
}

#[cfg(target_os = "windows")]
pub fn windows_permission(gui: &tauri::AppHandle) -> Result<i32> {
    use windows::{
        core::HSTRING,
        UI::Notifications::{NotificationSetting, ToastNotificationManager},
    };
    // The general desktop notification plug-in treats all desktop users as
    // authorized. Windows can disable notifications for this application.
    let app_id = HSTRING::from(gui.config().identifier.as_str());
    let setting = ToastNotificationManager::CreateToastNotifierWithId(&app_id)
        .and_then(|notifier| notifier.Setting())
        .map_err(crate::workspace::error)?;
    Ok(if setting == NotificationSetting::Enabled {
        2
    } else {
        1
    })
}

#[cfg(target_os = "windows")]
pub async fn windows_path(gui: tauri::AppHandle, kind: String) -> Result<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let name = crate::locale::current().pick([
        "Holo Box 剪辑清单.csv",
        "Holo Box 剪輯清單.csv",
        "Holo Box Clips.csv",
        "Holo Box クリップ一覧.csv",
    ]);
    tokio::task::spawn_blocking(move || {
        let file = gui.dialog().file();
        let chosen = match kind.as_str() {
            "folder" => file.blocking_pick_folder(),
            "media" => file
                .add_filter("Video", &["mp4", "webm", "mov", "m4v", "mkv", "avi"])
                .blocking_pick_file(),
            "csv" => file
                .add_filter("CSV", &["csv"])
                .set_file_name(name)
                .blocking_save_file(),
            _ => return Err("无效的文件选择操作".into()),
        };
        chosen
            .map(|file| {
                file.into_path()
                    .map(|p| p.to_string_lossy().into_owned())
                    .map_err(crate::workspace::error)
            })
            .transpose()
    })
    .await
    .map_err(crate::workspace::error)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_never_shares_db_or_an_external_file() {
        let root = std::env::temp_dir().join(format!("holo-share-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Exports")).unwrap();
        let root = root.canonicalize().unwrap();
        let dir = root.join("Exports");
        for name in [
            "Exports/ok.png",
            "Exports/list.csv",
            "Exports/art.avif",
            "Exports/data.sqlite3",
            "data.jpg",
        ] {
            std::fs::write(root.join(name), b"test").unwrap();
        }
        assert!(authorized_file(&dir, &dir.join("ok.png")).is_ok());
        assert_eq!(crate::media::image_format(b"1234ftypavif"),Some("avif"));
        assert!(authorized_file(&dir, &dir.join("art.avif")).is_ok());
        assert!(authorized_file(&dir, &dir.join("list.csv")).is_ok());
        assert!(authorized_file(&dir, &dir.join("data.sqlite3")).is_err());
        std::fs::create_dir_all(dir.join("Share")).unwrap();
        let share=dir.join("Share/list.csv");
        let cover=dir.join("ok.png");
        let other=root.join("data.jpg");
        std::fs::write(&share,b"ok").unwrap();
        for file in [&share,&cover,&other] {finish_share(&dir,file)}
        assert!(!share.exists());
        assert!(cover.is_file() && other.is_file());
        assert!(authorized_file(&dir, &dir.join("../data.jpg")).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("data.jpg"), dir.join("alias.jpg")).unwrap();
            assert!(authorized_file(&dir, &dir.join("alias.jpg")).is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn position_checks_include_zero_but_not_corrupt_parts() {
        assert!(validate_part(1, Some(0)).is_ok());
        assert!(validate_part(1, None).is_ok());
        assert!(validate_part(0, Some(3)).is_err());
        assert!(validate_part(10001, None).is_err());
        assert!(validate_part(1, Some(-1)).is_err());
    }
}
