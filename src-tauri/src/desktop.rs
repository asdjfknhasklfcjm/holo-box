use crate::{
    workspace::{config, error, set_config},
    App,
};
use serde_json::{json, Value};
#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::{fs, sync::Arc};
use tauri::State;

type Result<T> = std::result::Result<T, String>;
#[cfg(target_os = "macos")]
fn login_file() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("HOME").ok_or("找不到用户目录")?)
            .join("Library/LaunchAgents/com.holobox.desktop.login.plist"),
    )
}
#[cfg(target_os = "macos")]
fn login(enabled: bool) -> Result<()> {
    let path = login_file()?;
    if !enabled {
        if path.is_file() {
            fs::remove_file(path).map_err(error)?
        }
        return Ok(());
    }
    let bundle = std::env::current_exe().map_err(error)?;
    let dir = bundle
        .ancestors()
        .nth(3)
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("app"))
        .ok_or("请在打包的 Holo Box 中开启")?;
    let name = dir
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    fs::create_dir_all(path.parent().unwrap()).map_err(error)?;
    let temp = path.with_extension("tmp");
    fs::write(&temp,format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>Label</key><string>com.holobox.desktop.login</string>
<key>RunAtLoad</key><true/><key>ProgramArguments</key><array><string>/usr/bin/open</string><string>-g</string><string>{name}</string></array></dict></plist>"#)).map_err(error)?;
    fs::rename(temp, path).map_err(error)
}

fn login_option(gui: &tauri::AppHandle, change: Option<bool>) -> Result<bool> {
    #[cfg(target_os = "macos")]
    {
        let _ = gui;
        if let Some(enabled) = change {
            login(enabled)?;
        }
        Ok(login_file()?.exists())
    }
    #[cfg(target_os = "windows")]
    {
        use tauri_plugin_autostart::ManagerExt;
        let login = gui.autolaunch();
        if let Some(enabled) = change {
            if enabled {
                login.enable()
            } else {
                login.disable()
            }
            .map_err(error)?;
        }
        login.is_enabled().map_err(error)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = gui;
        if change.is_some() {
            return Err("选项无效".into());
        }
        Ok(false)
    }
}

#[tauri::command]
pub async fn desktop_options(
    gui: tauri::AppHandle,
    app: State<'_, Arc<App>>,
    action: String,
    enabled: Option<bool>,
) -> Result<Value> {
    // Network drives and a large art cache can take seconds to enumerate.
    // Never hold the connection while doing file system work.
    let login = login_option(
        &gui,
        if action == "login" {
            Some(enabled.ok_or("请选择登录选项")?)
        } else {
            None
        },
    )?;
    match action.as_str() {
        "login" => {}
        "close" => set_config(
            &*app.db()?,
            "quit_on_close",
            &enabled.ok_or("请选择关闭方式")?,
        )?,
        "status" | "clean" => {}
        _ => return Err("选项无效".into()),
    }
    let dir = app.data_dir.join("art-cache");
    let size = tokio::task::spawn_blocking(move || inspect_cache(&dir, action == "clean"))
        .await
        .map_err(error)??;
    let bytes: u64 = [
        "holo-box.sqlite3",
        "holo-box.sqlite3-wal",
        "holo-box.sqlite3-shm",
    ]
    .iter()
    .filter_map(|name| fs::metadata(app.data_dir.join(name)).ok())
    .map(|file| file.len())
    .sum();
    let db = app.db()?;
    let fresh = config::<bool>(&db, "fresh_profile")?;
    let close = config::<bool>(&db, "quit_on_close")?;
    let submitted = config::<i64>(&db, "last_alert_sent")?;
    Ok(
        json!({"version":env!("CARGO_PKG_VERSION"),"bytes":bytes,"cache":size,"login":login,"close":close,"fresh":fresh,"submitted":submitted}),
    )
}
fn inspect_cache(dir: &std::path::Path, clean: bool) -> Result<u64> {
    if !dir.is_dir() || dir.is_symlink() {
        return Ok(0);
    }
    let mut size = 0u64;
    for file in fs::read_dir(dir).map_err(error)? {
        let path = file.map_err(error)?.path();
        if path.extension().and_then(|s| s.to_str()) != Some("img") {
            continue;
        }
        let meta = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            v => v.map_err(error)?,
        };
        if !meta.is_file() {
            continue;
        }
        if clean {
            match fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(error(e)),
                _ => {}
            }
        } else {
            size = size.saturating_add(meta.len());
        }
    }
    Ok(size)
}

#[tauri::command]
pub async fn test_banner() -> Result<()> {
    if crate::native::notification_permission(false).await? != 2 {
        return Err("请先允许 Holo Box 发送系统通知".into());
    }
    if crate::native::deliver(
        "desktop-test",
        crate::locale::current().pick([
            "Holo Box · 通知测试",
            "Holo Box · 通知測試",
            "Holo Box · Test notification",
            "Holo Box · 通知テスト",
        ]),
        crate::locale::current().pick([
            "点击这里返回通知与提醒设置。",
            "按一下回到通知與提醒設定。",
            "Click to open notification settings.",
            "クリックして通知設定を開きます。",
        ]),
    )
    .await
    {
        Ok(())
    } else {
        Err("系统没有接受本次测试通知".into())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn art_cleanup_does_not_touch_symlinks_directories_or_non_cache_files() {
        let root = std::env::temp_dir().join(format!("hb-cache-check-{}", std::process::id()));
        let cache = root.join("art-cache");
        fs::create_dir_all(cache.join("directory.img")).unwrap();
        let media = root.join("keep.jpg");
        fs::write(&media, b"original").unwrap();
        std::os::unix::fs::symlink(&media, cache.join("alias.img")).unwrap();
        std::os::unix::fs::symlink(&cache, root.join("alias")).unwrap();
        fs::write(cache.join("temp.part"), b"temp").unwrap();
        fs::write(cache.join("cache.img"), b"cache").unwrap();
        assert_eq!(inspect_cache(&root.join("alias"), true), Ok(0));
        assert_eq!(inspect_cache(&cache, false), Ok(5));
        assert_eq!(inspect_cache(&cache, true), Ok(0));
        assert!(!cache.join("cache.img").exists());
        assert!(cache.join("temp.part").is_file() && cache.join("directory.img").is_dir());
        assert_eq!(&fs::read(cache.join("alias.img")).unwrap(), b"original");
        fs::remove_dir_all(&root).unwrap()
    }
}
