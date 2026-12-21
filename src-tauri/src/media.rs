use crate::model::Activity;
use crate::workspace::{config, error, set_config};
use crate::App;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use tauri::{Emitter, Manager, State};
mod transfer;

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Serialize)]
#[serde(tag = "platform", content = "id", rename_all = "camelCase")]
pub enum MediaRef { Youtube(String), Bilibili(String), BiliRoom(String) }

impl MediaRef {
    pub fn from_activity(a: &Activity) -> Result<Self> {
        if !matches!(a.kind.as_str(), "video" | "short" | "live") { return Err("请选择视频、录播或直播".into()); }
        if let Some(id) = a.id.strip_prefix("youtube:").filter(|id| crate::extras::valid_youtube_id(id)) {
            return Ok(Self::Youtube(id.into()));
        }
        if let Some(id) = a.id.strip_prefix("bilibili:").filter(|id| {
            id.len() == 12 && id.starts_with("BV") && id.bytes().all(|b| b.is_ascii_alphanumeric())
        }) {
            return Ok(Self::Bilibili(id.into()));
        }
        if let Some(room) = a.room.as_deref().filter(|room| !room.is_empty() && room.len() <= 20 && room.bytes().all(|b| b.is_ascii_digit())) {
            if a.platform == "bilibili" && a.id.starts_with(&format!("bilibili:live:{room}:")) {
                return Ok(Self::BiliRoom(room.into()));
            }
        }
        Err("来源的视频编号无效或暂不支持".into())
    }

    pub fn link(&self, part: u32, milliseconds: Option<i64>) -> String {
        let mut url = match self {
            Self::Youtube(id) => format!("https://www.youtube.com/watch?v={id}"),
            Self::Bilibili(id) => format!("https://www.bilibili.com/video/{id}/?p={}", part.max(1)),
            Self::BiliRoom(id) => return format!("https://live.bilibili.com/{id}"),
        };
        if let Some(ms) = milliseconds {
            url.push_str(&format!("&t={}", ms.max(0) as f64 / 1000.0));
        }
        url
    }
    fn id(&self) -> &str { match self { Self::Youtube(id) | Self::Bilibili(id) | Self::BiliRoom(id) => id } }
}

pub async fn verify_replay(client: &reqwest::Client, a: &Activity) -> bool {
    match MediaRef::from_activity(a) {
        Ok(MediaRef::Youtube(id)) => crate::download_body(crate::youtube_watch(client, &id)).await.ok()
            .and_then(|b| {
                let response = crate::extras::youtube_page_json(std::str::from_utf8(&b).ok()?, "var ytInitialPlayerResponse = ")?;
                let live = &response["microformat"]["playerMicroformatRenderer"]["liveBroadcastDetails"];
                Some(response["videoDetails"]["videoId"] == id && response["videoDetails"]["isLiveContent"] == true
                    && response["playabilityStatus"]["status"] == "OK"
                    && live["endTimestamp"].as_str().is_some() && live["isLiveNow"] != true
                    && response["streamingData"].is_object())
            }).unwrap_or(false),
        Ok(MediaRef::Bilibili(id)) => bili_playurl(client, &id, 1, "16").await.is_ok_and(|data| {
            [&data["dash"]["video"], &data["durl"]].iter().any(|list| list.as_array().is_some_and(|parts| !parts.is_empty()))
        }),
        _ => false,
    }
}

async fn json_response(request: reqwest::RequestBuilder) -> Option<serde_json::Value> {
    let response = request.send().await.ok()?.error_for_status().ok()?;
    let bytes = crate::response::limited(response,8_000_000,"响应过大").await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

async fn bili_playurl(client: &reqwest::Client, id: &str, part: u32, quality: &str) -> Result<serde_json::Value> {
    let address = format!("https://www.bilibili.com/video/{id}/");
    let request = |path| client.get(format!("https://api.bilibili.com/x/player/{path}"))
        .header("Referer", &address).header("User-Agent", crate::YOUTUBE_WEB_AGENT)
        .timeout(std::time::Duration::from_secs(8));
    let pages = json_response(request("pagelist").query(&[("bvid", id)])).await.ok_or("暂时无法获取 B 站分 P")?;
    let cid = pages["data"].as_array().and_then(|pages| pages.iter().find(|page| page["page"] == part))
        .and_then(|page| page["cid"].as_u64()).ok_or("B 站未提供所选分 P，或当前稿件需要权限")?;
    let result = json_response(request("playurl").query(&[("bvid", id), ("cid", &cid.to_string()), ("qn", quality), ("fnval", "16")]))
        .await.ok_or("B 站播放器暂不可达")?;
    if result["code"] != 0 { return Err("B 站未提供公开播放流，稿件可能需要登录或授权".into()); }
    Ok(result["data"].clone())
}

#[derive(Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DownloadMode { #[default] Both, Video, Cover }
impl DownloadMode {
    fn assets(self) -> &'static [Asset] {
        match self { Self::Both => &[Asset::Video, Asset::Cover], Self::Video => &[Asset::Video], Self::Cover => &[Asset::Cover] }
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Asset { Video, Cover }

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Phase { Pending, Downloading, Merging, Complete, Failed }

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadJob {
    id: String,
    activity: Activity,
    part: u32,
    asset: Asset,
    folder: PathBuf,
    #[serde(default)]
    grouped: bool,
    state: Phase,
    progress: Option<f64>,
    path: Option<PathBuf>,
    error: Option<String>,
}

#[derive(Clone, Deserialize, Serialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct DownloadSettings { folder: Option<PathBuf>, mode: DownloadMode }

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalAsset { pub id: String, pub part: u32, pub path: PathBuf, pub offset_ms: i64 }

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Downloads {
    settings: DownloadSettings,
    jobs: Vec<DownloadJob>,
    local_files: Vec<LocalAsset>,
}

fn folder_default() -> Result<PathBuf> {
    #[cfg(mobile)]
    { crate::platform::exports(crate::native::handle()?) }
    #[cfg(windows)]
    {
        let dirs = crate::native::handle()?.path();
        dirs.video_dir().or_else(|_|dirs.download_dir()).map(|dir|dir.join("Holo Box")).map_err(error)
    }
    #[cfg(not(any(mobile,windows)))]
    { std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Movies/Holo Box")).ok_or("找不到当前用户的影片目录".into()) }
}

fn rows<T: serde::de::DeserializeOwned>(db: &Connection, sql: &str) -> Result<Vec<T>> {
    let mut stmt = db.prepare(sql).map_err(error)?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0)).map_err(error)?;
    rows.map(|raw| serde_json::from_str(&raw.map_err(error)?).map_err(error)).collect()
}
// A mobile application container path can change after an OS restore/update.
// Only the basename of our own image may move with it, never a user file.
#[cfg(any(mobile,test))]
fn rebase_cover(job: &mut DownloadJob, exports:&Path) {
    if job.asset != Asset::Cover || job.grouped || job.folder == exports { return }
    job.path = job.path.as_deref().and_then(|path| {
        if path.parent() != Some(&job.folder) {return None}
        Some(exports.join(path.file_name()?))
    });
    job.folder = exports.to_owned();
}
fn jobs(db: &Connection) -> Result<Vec<DownloadJob>> {
    let jobs: Vec<DownloadJob> = rows(db, "SELECT data FROM download_jobs ORDER BY rowid DESC")?;
    #[cfg(mobile)]
    let jobs = {
        let mut jobs = jobs;
        if !jobs.is_empty() {
            let exports=folder_default()?;
            for job in &mut jobs { rebase_cover(job,&exports); }
        }
        jobs
    };
    Ok(jobs)
}
fn save_job(db: &Connection, job: &DownloadJob) -> Result<()> {
    db.execute("INSERT INTO download_jobs VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
        params![job.id, serde_json::to_string(job).map_err(error)?]).map_err(error)?;
    Ok(())
}
fn save_local(db: &Connection, file: &LocalAsset) -> Result<()> {
    db.execute("INSERT OR REPLACE INTO local_media VALUES(?1,?2)",
        params![format!("{}:{}",file.id, file.part), serde_json::to_string(file).map_err(error)?]).map_err(error)?;
    Ok(())
}

fn bind_download_if_unlinked(db: &Connection, job: &DownloadJob, path: PathBuf) -> Result<()> {
    let file = LocalAsset { id: job.activity.id.clone(), part: job.part, offset_ms: 0, path };
    db.execute("INSERT INTO local_media VALUES(?1,?2) ON CONFLICT(id) DO NOTHING",
        params![format!("{}:{}", file.id, file.part), serde_json::to_string(&file).map_err(error)?]).map_err(error)?;
    Ok(())
}
fn local(db: &Connection, id: &str, part: u32) -> Result<Option<LocalAsset>> {
    let raw: Option<String> = db.query_row("SELECT data FROM local_media WHERE id=?1",
        [format!("{id}:{part}")], |row| row.get(0)).optional().map_err(error)?;
    raw.map(|v| serde_json::from_str(&v).map_err(error)).transpose()
}

#[tauri::command]
pub fn downloads(app: State<'_, Arc<App>>) -> Result<Downloads> {
    let db = app.db()?;
    let mut settings: DownloadSettings = config(&db, "download_settings")?;
    #[cfg(mobile)]
    { settings.mode=DownloadMode::Cover; settings.folder=Some(folder_default()?); }
    if settings.folder.is_none() { settings.folder = Some(folder_default()?); }
    Ok(Downloads { settings, jobs: jobs(&db)?, local_files: rows(&db, "SELECT data FROM local_media")? })
}

#[tauri::command]
pub fn save_download_settings(app: State<'_, Arc<App>>, settings: DownloadSettings) -> Result<()> {
    if cfg!(mobile) && (settings.mode!=DownloadMode::Cover || settings.folder.is_some()) {return Err("选项无效".into());}
    if let Some(folder) = &settings.folder { require_folder(folder)?; }
    set_config(&*app.db()?, "download_settings", &settings)
}

#[tauri::command]
pub fn queue_download(app: State<'_, Arc<App>>, activity: Activity, part: u32, mode: Option<DownloadMode>, folder: Option<PathBuf>) -> Result<()> {
    let media = MediaRef::from_activity(&activity)?;
    if !(1..=10000).contains(&part) || matches!(media, MediaRef::BiliRoom(_)) || matches!(activity.live_status.as_deref(), Some("upcoming" | "live")) {
        return Err("请等回放可用后再下载".into());
    }
    let mut db = app.db()?;
    let tx = db.transaction().map_err(error)?;
    let settings: DownloadSettings = config(&tx, "download_settings")?;
    if cfg!(mobile) && (folder.is_some() || mode.is_some_and(|v|v!=DownloadMode::Cover)) {
        return Err("当前来源不支持视频下载".into());
    }
    let selected = if cfg!(mobile) {DownloadMode::Cover} else {mode.unwrap_or(settings.mode)};
    let root = match folder.or(if cfg!(mobile) {None} else {settings.folder}) {
        Some(folder) => require_folder(&folder)?,
        None => {
            let path = folder_default()?;
            std::fs::create_dir_all(&path).map_err(error)?;
            require_folder(&path)?
        }
    };
    enqueue_jobs(&tx, activity, &media, part, selected, &root)?;
    tx.commit().map_err(error)?;
    app.download_wake.notify_one();
    Ok(())
}

fn enqueue_jobs(db: &Connection, activity: Activity, media: &MediaRef, part: u32, mode: DownloadMode, root: &Path) -> Result<()> {
    let existing = jobs(db)?;
    let grouped = mode == DownloadMode::Both;
    let folder = if grouped { download_group(root, &activity, media, part, &existing)? } else { root.to_owned() };
    for asset in mode.assets() {
        if let Some(job) = existing.iter().find(|j| j.activity.id == activity.id && j.part == part
            && j.asset == *asset && j.folder == folder)
        {
            if job.state == Phase::Failed || (job.state == Phase::Complete && job.path.as_ref().is_none_or(|p| !p.is_file())) {
                let mut retry = job.clone();
                reset_for_retry(&mut retry);
                save_job(db, &retry)?;
            }
            continue;
        }
        let id = format!("{}-{}-{}", chrono::Utc::now().timestamp_micros(), std::process::id(), UNIQUE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        save_job(db, &DownloadJob { id, activity: activity.clone(), part, asset: *asset, folder: folder.clone(), grouped,
            state: Phase::Pending, progress: None, path: None, error: None })?;
    }
    Ok(())
}

fn download_group(root: &Path, activity: &Activity, media: &MediaRef, part: u32, jobs: &[DownloadJob]) -> Result<PathBuf> {
    let saved = jobs.iter().find(|job| job.grouped && job.activity.id == activity.id && job.part == part
        && job.folder.parent() == Some(root));
    let label = output_stem(activity, media, part);
    for number in 1..=999 {
        let candidate = if number == 1 {
            saved.map_or_else(|| root.join(&label), |job| job.folder.clone())
        } else {
            root.join(format!("{label} ({number})"))
        };
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                if std::fs::symlink_metadata(&candidate).is_ok_and(|entry| entry.is_dir()) { return Ok(candidate); }
            }
            Err(err) => return Err(format!("无法创建视频与封面的文件夹：{err}")),
        }
    }
    Err("同名下载文件夹过多，请选择其他保存目录".into())
}

static UNIQUE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const SAVE_ERROR: &str = "无法保存到下载目录：";
const MAX_COVER_SIZE: u64 = 12 * 1024 * 1024;

fn reset_for_retry(job: &mut DownloadJob) {
    job.state = Phase::Pending;
    // A save error means the staged file already passed validation.
    if !job.error.as_deref().is_some_and(|error| error.starts_with(SAVE_ERROR)) {
        job.error = None;
    }
}

fn require_folder(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() || !path.is_dir() { return Err("下载目录不可用，请检查外接盘或重新选择目录".into()); }
    if std::fs::metadata(path).map_err(error)?.permissions().readonly() {
        return Err("下载目录只读，请在设置中更改保存目录".into());
    }
    path.canonicalize().map_err(error)
}

#[cfg(windows)]
fn available_bytes(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let name: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut available = 0;
    let success = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            name.as_ptr(), &mut available, std::ptr::null_mut(), std::ptr::null_mut())
    };
    (success != 0).then_some(available)
}

#[cfg(unix)]
fn available_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // statvfs initializes the struct only on success. Use space available
    // to this process, not the blocks reserved for the system.
    if unsafe { libc::statvfs(path.as_ptr(), info.as_mut_ptr()) } != 0 { return None; }
    let info = unsafe { info.assume_init() };
    u64::try_from(u128::from(info.f_bavail) * u128::from(info.f_frsize)).ok()
}

#[tauri::command]
pub async fn download_space(app: State<'_, Arc<App>>) -> Result<serde_json::Value> {
    let (settings, files) = {
        let db = app.db()?;
        (config::<DownloadSettings>(&db, "download_settings")?, jobs(&db)?)
    };
    tokio::task::spawn_blocking(move || {
        let dir = match settings.folder {
            Some(dir) => dir,
            None => folder_default()?,
        };
        let target = if !dir.exists() && dir == folder_default()? {
            dir.parent().unwrap_or(&dir)
        } else { &dir };
        let issue = require_folder(target).err();
        let free = if issue.is_none() {available_bytes(target)} else {None};
        let mut sizes = std::collections::HashMap::new();
        for job in files {
            if let Some(path) = job.path {
                if let Ok(info) = std::fs::metadata(path) { sizes.insert(job.id, info.len()); }
            }
        }
        Ok(serde_json::json!({"free":free,"issue":issue,"sizes":sizes}))
    }).await.map_err(error)?
}

// Only one worker owns a transfer. Claim and cancel under the same database lock.
fn take_next(db: &Connection, cancel: &AtomicBool) -> Result<Option<DownloadJob>> {
    let row: Option<String> = db.query_row(
        "SELECT data FROM download_jobs WHERE json_extract(data,'$.state')='pending' ORDER BY rowid LIMIT 1",
        [], |r| r.get(0)).optional().map_err(error)?;
    let Some(data) = row else {return Ok(None)};
    let mut job: DownloadJob = serde_json::from_str(&data).map_err(error)?;
    #[cfg(mobile)]
    rebase_cover(&mut job, &folder_default()?);
    cancel.store(false, Ordering::Release);
    job.state = Phase::Downloading;
    save_job(db, &job)?;
    Ok(Some(job))
}

fn control(db: &Connection, id: &str, action: &str, cancel: &AtomicBool) -> Result<()> {
    let mut job = jobs(db)?.into_iter().find(|j| j.id == id).ok_or("下载任务不存在")?;
    match (action, job.state) {
        ("cancel", Phase::Pending) => {
            job.state = Phase::Failed;
            job.error = Some("已取消排队".into());
            save_job(db, &job)
        }
        ("cancel", Phase::Downloading) if job.asset == Asset::Video => {
            cancel.store(true, Ordering::Release);
            Ok(())
        }
        ("forget", Phase::Complete | Phase::Failed) => {
            db.execute("DELETE FROM download_jobs WHERE id=?1", [id]).map_err(error)?;
            Ok(())
        }
        _ => Err("任务状态已变化，请刷新后再试。合并中的文件不能停止。".into()),
    }
}

#[tauri::command]
pub fn control_download(app: State<'_, Arc<App>>, id: String, action: String) -> Result<()> {
    control(&*app.db()?, &id, &action, &app.cancel_video)
}

fn check_stop(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) { Err("已停止下载，重试时将尝试续传".into()) } else { Ok(()) }
}

#[tauri::command]
pub fn retry_download(app: State<'_, Arc<App>>, id: String) -> Result<()> {
    let db = app.db()?;
    let mut job = jobs(&db)?.into_iter().find(|j| j.id == id).ok_or("下载任务不存在")?;
    if job.state == Phase::Failed {
        reset_for_retry(&mut job);
        save_job(&db, &job)?;
        app.download_wake.notify_one();
    }
    Ok(())
}

#[tauri::command]
pub fn link_local_media(app: State<'_, Arc<App>>, entry: LocalAsset) -> Result<()> {
    if entry.part == 0 || !entry.path.is_absolute() || !entry.path.is_file() || !(-604800000..=604800000).contains(&entry.offset_ms) {
        return Err("请选择可读取的本地视频和有效的偏移".into());
    }
    save_local(&*app.db()?, &entry)
}

fn tool_path(root:&Path, name:&str) -> PathBuf {
    root.join(format!("{name}{}",std::env::consts::EXE_SUFFIX))
}

fn tool_command(root:&Path, name:&str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd=Command::new(tool_path(root,name));
        cmd.creation_flags(0x08000000).env("PYTHONUTF8","1");
        cmd
    }
    #[cfg(not(windows))]
    { Command::new(tool_path(root,name)) }
}

fn tools_path(handle: &tauri::AppHandle) -> Result<PathBuf> {
    let path = handle.path().resource_dir().map_err(error)?.join("media-tools");
    Ok(path)
}

pub async fn run_downloads(handle: tauri::AppHandle, app: Arc<App>) {
    if let Ok(db) = app.db() {
        for mut job in jobs(&db).unwrap_or_default().into_iter().filter(|job| {
            matches!(job.state, Phase::Downloading | Phase::Merging) || (job.state == Phase::Failed
                && job.error.as_deref() == Some("无法保存到下载目录：Operation not supported (os error 45)")
                && staged_outputs(job).iter().any(|name| staging_path(job).join(name).is_file()))
        }) {
            reset_for_retry(&mut job);
            let _ = save_job(&db, &job);
        }
    }
    let client = match crate::http_client() { Ok(client) => client, Err(_) => return };
    loop {
        // One worker, and both enqueue and retry call notify_one after
        // committing. A permit survives the interval between query and await.
        let mut job = match app.db().and_then(|db| take_next(&db, &app.cancel_video)) {
            Ok(Some(job)) => job,
            Ok(None) => { app.download_wake.notified().await; continue; }
            Err(_) => {
                tokio::select! {
                    _ = app.download_wake.notified() => {},
                    _ = tokio::time::sleep(std::time::Duration::from_secs(5)) => {},
                }
                continue;
            }
        };
        let _ = handle.emit("download-changed", ());
        let recovered = if job.error.as_deref().is_some_and(|error| error.starts_with(SAVE_ERROR)) {
            let job = job.clone();
            match tools_path(&handle) {
                Ok(tools) => tokio::task::spawn_blocking(move || recover_staged(&job, &tools)).await.map_err(error).and_then(|result| result),
                Err(err) => Err(err),
            }
        } else {
            Ok(None)
        };
        let outcome = if let Err(reason) = require_folder(&job.folder) {
            Err(reason)
        } else if let Some(result) = recovered.transpose() {
            result
        } else if job.asset == Asset::Cover {
            download_cover(&client, &job).await
        } else if cfg!(mobile) {
            Err("当前来源不支持视频下载".into())
        } else {
            let job = job.clone();
            let state = app.clone();
            let gui = handle.clone();
            match tools_path(&handle) {
                Ok(tools) => match MediaRef::from_activity(&job.activity) {
                    Ok(MediaRef::Bilibili(id)) => download_bili(&client, tools, &job, &id, &state, &gui).await,
                    Ok(MediaRef::Youtube(_)) => tokio::task::spawn_blocking(move || download_video(&tools, &job, &state, &gui)).await.map_err(error).and_then(|value| value),
                    _ => Err("当前来源不支持视频下载".into()),
                },
                Err(err) => Err(err),
            }
        };
        if let Err(err) = app.db().and_then(|mut db| finish_job(&mut db, &mut job, outcome)) {
            eprintln!("保存下载任务状态失败：{err}");
        }
        let _ = handle.emit("download-changed", ());
    }
}

fn finish_job(db: &mut Connection, job: &mut DownloadJob, outcome: Result<PathBuf>) -> Result<()> {
    let tx = db.transaction().map_err(error)?;
    match outcome {
        Ok(path) => {
            job.state = Phase::Complete;
            job.progress = Some(100.);
            job.error = None;
            if job.asset == Asset::Video { bind_download_if_unlinked(&tx, job, path.clone())?; }
            job.path = Some(path);
        }
        Err(err) => { job.state = Phase::Failed; job.error = Some(err); }
    }
    save_job(&tx, job)?;
    tx.commit().map_err(error)
}

fn output_stem(activity: &Activity, media: &MediaRef, part: u32) -> String {
    let title: String = activity.title.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).take(42).collect();
    format!("{} [{}-P{part}]", title.trim_matches([' ', '.']), media.id())
}

fn output_name(job: &DownloadJob, media: &MediaRef, ext: &str) -> String {
    format!("{}.{ext}", output_stem(&job.activity, media, job.part))
}

fn place(temporary: &Path, destination: &Path) -> Result<PathBuf> {
    let parent = destination.parent().ok_or("下载目录不可用")?;
    let stem = destination.file_stem().and_then(|stem|stem.to_str()).ok_or("无效的文件名")?;
    let ext = destination.extension().and_then(|ext|ext.to_str()).ok_or("无效的扩展名")?;
    for count in 1..=999 {
        let candidate = if count == 1 { destination.to_owned() } else { parent.join(format!("{stem} ({count}).{ext}")) };
        match crate::native::move_exclusive(temporary, &candidate) {
            Ok(()) => return Ok(candidate),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(err) if err.kind() == std::io::ErrorKind::Unsupported => return Err(format!("{SAVE_ERROR}此卷无法完成文件移动")),
            Err(err) => return Err(format!("{SAVE_ERROR}{err}")),
        }
    }
    Err("同名文件过多，请选择其他目录".into())
}

fn staging_path(job: &DownloadJob) -> PathBuf {
    job.folder.join(".holobox-part").join(&job.id)
}

fn staging(job: &DownloadJob) -> Result<PathBuf> {
    require_folder(&job.folder)?;
    let path = staging_path(job);
    std::fs::create_dir_all(&path).map_err(|e| format!("无法写入下载目录：{e}"))?;
    Ok(path)
}

fn staged_outputs(job: &DownloadJob) -> &'static [&'static str] {
    match job.asset {
        Asset::Cover => &["cover"],
        Asset::Video => &["editing.mp4", "media.mp4"],
    }
}

fn recover_staged(job: &DownloadJob, tools: &Path) -> Result<Option<PathBuf>> {
    require_folder(&job.folder)?;
    let directory = staging_path(job);
    for name in staged_outputs(job) {
        let path = directory.join(name);
        let extension = match job.asset {
            Asset::Video if path.is_file() && probe(tools, &path).is_ok_and(|(video, audio)| video == "h264" && audio == "aac") => Some("mp4"),
            Asset::Cover if path.metadata().is_ok_and(|info| info.is_file() && info.len() <= MAX_COVER_SIZE) => {
                let bytes = std::fs::read(&path).map_err(error)?;
                image_format(&bytes)
            }
            _ => None,
        };
        if let Some(extension) = extension {
            let media = MediaRef::from_activity(&job.activity)?;
            let final_path = place(&path, &job.folder.join(output_name(job, &media, extension)))?;
            let _ = std::fs::remove_dir_all(&directory);
            return Ok(Some(final_path));
        }
    }
    Ok(None)
}

fn cover_link(a: &Activity, media: &MediaRef) -> Result<url::Url> {
    let fallback = match media {
        MediaRef::Youtube(id) => Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")),
        _ => None,
    };
    let image = a.thumbnail.as_deref().and_then(|url| url::Url::parse(url).ok()).filter(is_image_host);
    image.or_else(|| fallback.and_then(|url| url::Url::parse(&url).ok())).ok_or("原站未提供可下载的封面".into())
}

fn is_image_host(url: &url::Url) -> bool {
    url.scheme() == "https" && url.username().is_empty() && url.password().is_none()
        && url.host_str().is_some_and(|host|
            [".ytimg.com", ".hdslb.com", ".biliimg.com", ".googleusercontent.com"].iter().any(|suffix| host.ends_with(suffix)))
}

async fn download_cover(client: &reqwest::Client, job: &DownloadJob) -> Result<PathBuf> {
    let media = MediaRef::from_activity(&job.activity)?;
    let folder = staging(job)?;
    let cover = cover_link(&job.activity, &media)?;
    let response = client.get(cover).send().await.map_err(|_| "封面服务器暂不可达")?;
    if !response.status().is_success() || !is_image_host(response.url()) {
        return Err(format!("封面暂不可用（HTTP {}）", response.status()));
    }
    let mut response = response;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "封面服务器暂不可达")? {
        if (bytes.len() + chunk.len()) as u64 > MAX_COVER_SIZE { return Err("封面文件过大".into()); }
        bytes.extend_from_slice(&chunk);
    }
    let extension = image_format(&bytes).ok_or("原站没有返回可识别的封面图片")?;
    let temp = folder.join("cover");
    std::fs::write(&temp, &bytes).map_err(error)?;
    let final_path = place(&temp, &job.folder.join(output_name(job, &media, extension)))?;
    let _ = std::fs::remove_dir_all(&folder);
    Ok(final_path)
}

pub(crate) fn image_format(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xff,0xd8,0xff]) { Some("jpg") }
    else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { Some("png") }
    else if bytes.starts_with(b"RIFF") && bytes.get(8..12)==Some(b"WEBP") { Some("webp") }
    else if matches!(bytes.get(4..12), Some(b"ftypavif" | b"ftypavis")) { Some("avif") }
    else { None }
}

async fn download_bili(client: &reqwest::Client, tools: PathBuf, job: &DownloadJob, id: &str, app: &App, handle: &tauri::AppHandle) -> Result<PathBuf> {
    use std::time::Duration;
    let data = bili_playurl(client, id, job.part, "80").await?;
    let track = |key, codec: &str| {
        data["dash"][key].as_array()?.iter()
            .filter(|item| item["codecs"].as_str().is_some_and(|value| value.starts_with(codec)))
            .max_by_key(|item| (item["id"].as_u64(), item["bandwidth"].as_u64()))
    };
    let video = track("video", "avc1").ok_or("B 站未提供可下载的 H.264 分轨")?;
    let audio = track("audio", "mp4a").ok_or("B 站未提供可下载的 AAC 音轨")?;
    let directory = staging(job)?;
    let resource_client = reqwest::Client::builder().connect_timeout(Duration::from_secs(12))
        .read_timeout(Duration::from_secs(30)).redirect(reqwest::redirect::Policy::none())
        .user_agent(crate::YOUTUBE_WEB_AGENT).build().map_err(error)?;
    let mut state = job.clone();
    let mut progress = |value| {
        if state.progress.is_none_or(|previous| value - previous >= 2.) {
            state.progress = Some(value);
            report_progress(app, handle, &state);
        }
    };
    let referer = format!("https://www.bilibili.com/video/{id}/");
    let video_file = download_bili_track(&resource_client, video, &referer, &directory, "video", &app.cancel_video, |v| progress(v * 85.)).await?;
    let audio_file = download_bili_track(&resource_client, audio, &referer, &directory, "audio", &app.cancel_video, |v| progress(85. + v * 15.)).await?;
    check_stop(&app.cancel_video)?;
    state.state = Phase::Merging;
    report_progress(app, handle, &state);
    let destination = job.folder.join(output_name(job, &MediaRef::Bilibili(id.into()), "mp4"));
    tokio::task::spawn_blocking(move || {
        let output = directory.join("editing.mp4");
        let status = tool_command(&tools,"ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"]).arg(video_file)
            .arg("-i").arg(audio_file).args(["-map", "0:v:0", "-map", "1:a:0", "-c", "copy", "-movflags", "+faststart"])
            .arg(&output).output().map_err(error)?.status;
        if !status.success() { return Err("B 站音视频合并失败".into()); }
        probe(&tools, &output)?;
        let result = place(&output, &destination)?;
        let _ = std::fs::remove_dir_all(&directory);
        Ok(result)
    }).await.map_err(error)?
}

fn bili_media_host(url: &url::Url) -> bool {
    url.scheme() == "https" && url.username().is_empty() && url.password().is_none() && url.port().is_none()
        && url.host_str().is_some_and(|host| {
            host.ends_with(".bilivideo.com") || host.ends_with(".bilivideo.cn") || host == "upos-hz-mirrorakam.akamaized.net"
        })
}

async fn download_bili_track(client: &reqwest::Client, track: &serde_json::Value, referer: &str, directory: &Path, label: &str, cancel: &AtomicBool, mut progress: impl FnMut(f64)) -> Result<PathBuf> {
    check_stop(cancel)?;
    let key = track["id"].as_u64().ok_or("B 站未提供格式编号")?;
    let length_hint = track["bandwidth"].as_u64().unwrap_or(0);
    let completed = directory.join(format!("{label}-{key}-{length_hint}.m4s"));
    if completed.is_file() { progress(1.); return Ok(completed); }
    let urls = track["baseUrl"].as_str().into_iter().chain(track["backupUrl"].as_array().into_iter().flatten().filter_map(|url| url.as_str()));
    let addresses = urls.filter_map(|address| {
        let mut url = url::Url::parse(address).ok()?;
        if url.scheme() == "http" { url.set_scheme("https").ok()?; }
        bili_media_host(&url).then_some(url)
    });
    transfer::receive(client, addresses.take(3).collect(), referer, completed, cancel, progress).await
}

fn report_progress(app: &App, handle: &tauri::AppHandle, state: &DownloadJob) {
    let _ = app.db().and_then(|db| save_job(&db, state));
    let _ = handle.emit("download-changed", ());
}

fn download_video(tools: &Path, job: &DownloadJob, app: &App, handle: &tauri::AppHandle) -> Result<PathBuf> {
    let media = MediaRef::from_activity(&job.activity)?;
    let directory = staging(job)?;
    for tool in ["yt-dlp", "ffmpeg", "ffprobe", "deno"] {
        if !tool_path(tools,tool).is_file() { return Err(format!("下载组件缺少 {tool}，需要重新安装 Holo Box")); }
    }
    let link = media.link(job.part, None);
    let runtime = format!("deno:{}", tool_path(tools,"deno").display());
    let mut command = tool_command(tools,"yt-dlp");
    command.current_dir(&directory).arg("--ignore-config").args(["--no-playlist","--continue","--no-overwrites","--no-mtime",
        "--no-update","--socket-timeout","15","--retries","2","--fragment-retries","2","--newline",
        "--progress-template","download:HOLO_PROGRESS %(progress._percent_str)s",
        "--progress-template","postprocess:HOLO_MERGE",
        "--format-sort","res:1080,vcodec:h264,acodec:aac","--merge-output-format","mp4/mkv",
        "--output","media.%(ext)s","--print","after_move:HOLO_FILE %(filepath)s","--progress"]);
    command.arg("--ffmpeg-location").arg(tools).args(["--js-runtimes", &runtime]);
    command.arg("--").arg(&link).stdout(Stdio::piped()).stderr(Stdio::piped());
    check_stop(&app.cancel_video)?;
    let mut child = command.spawn().map_err(error)?;
    let stderr = child.stderr.take().ok_or("无法读取下载日志")?;
    let errors = std::thread::spawn(move || BufReader::new(stderr).lines().map_while(std::result::Result::ok).last());
    let mut state = job.clone();
    let mut reported_file = None;
    for line in BufReader::new(child.stdout.take().ok_or("无法读取下载进度")?).lines().map_while(std::result::Result::ok) {
        if state.state == Phase::Downloading && !line.starts_with("HOLO_MERGE") && !line.starts_with("HOLO_FILE") {
            if let Err(reason) = check_stop(&app.cancel_video) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = errors.join();
                return Err(reason);
            }
        }
        let mut changed = false;
        if let Some(value) = line.strip_prefix("HOLO_PROGRESS ") {
            if let Ok(value) = value.trim().trim_end_matches('%').parse::<f64>() {
                if value.is_finite() && state.progress.is_none_or(|p| (value - p).abs() >= 2.) {
                    state.progress = Some(value.clamp(0.,100.));
                    changed = true;
                }
            }
        } else if line.starts_with("HOLO_MERGE") && state.state != Phase::Merging {
            state.state = Phase::Merging;
            changed = true;
        } else if let Some(path) = line.strip_prefix("HOLO_FILE ") {
            reported_file = Some(directory.join(path));
        }
        if changed {
            report_progress(app, handle, &state);
        }
    }
    let ok = child.wait().map_err(error)?.success();
    let message = errors.join().ok().flatten().unwrap_or_default();
    if !ok { return Err(download_error(&message)); }
    let path = reported_file.filter(|path| path.is_file() && path.parent() == Some(directory.as_path()))
        .ok_or("下载器未返回完整的视频文件")?;
    let original = probe(tools, &path)?;
    let output = if path.extension().is_some_and(|ext| ext == "mp4") && original == ("h264".into(),"aac".into()) {
        path
    } else {
        state.state = Phase::Merging;
        report_progress(app, handle, &state);
        let output = directory.join("editing.mp4");
        let status = tool_command(tools,"ffmpeg")
            .args(["-hide_banner","-loglevel","error","-nostdin","-y","-i"]).arg(&path)
            .args(["-map","0:v:0","-map","0:a:0","-c:v",if original.0=="h264"{"copy"}else if cfg!(target_os="macos"){"h264_videotoolbox"}else{"libx264"},
                "-c:a",if original.1=="aac"{"copy"}else{"aac"},"-movflags","+faststart"])
            .arg(&output).stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(error)?;
        if !status.success() { return Err("音视频已下载，但转换为剪辑用 MP4 失败".into()); }
        probe(tools, &output)?;
        output
    };
    let path = place(&output, &job.folder.join(output_name(job, &media, "mp4")))?;
    let _ = std::fs::remove_dir_all(&directory);
    Ok(path)
}

fn probe(tools: &Path, file: &Path) -> Result<(String, String)> {
    let output = tool_command(tools,"ffprobe").args(["-v","error","-show_entries",
        "stream=codec_type,codec_name:format=duration","-of","json"]).arg(file).output().map_err(error)?;
    let info: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    let streams = info["streams"].as_array();
    let codec = |kind: &str| streams.and_then(|streams| streams.iter().find(|s|s["codec_type"] == kind))
        .and_then(|stream| stream["codec_name"].as_str());
    if !output.status.success() || info["format"]["duration"].as_str().and_then(|d|d.parse::<f64>().ok()).is_none_or(|d| !d.is_finite() || d <= 0.) {
        return Err("视频文件不完整或无法读取".into());
    }
    Ok((codec("video").ok_or("视频文件缺少画面")?.into(), codec("audio").ok_or("视频文件缺少音轨")?.into()))
}

fn download_error(message: &str) -> String {
    let text = message.to_lowercase();
    if text.contains("sign in") || text.contains("login") || text.contains("private") || text.contains("rights") {
        "当前来源需要登录、授权或已不可下载。可以打开原站或关联已有文件。".into()
    } else if text.contains("no space") || text.contains("disk full") {
        "下载目录空间不足".into()
    } else if text.contains("http error") || text.contains("timed out") || text.contains("network") {
        "视频来源暂不可达，可以检查连接后重试。".into()
    } else if text.contains("permission denied") || text.contains("read-only file") {
        "无法写入下载目录。请检查文件夹权限或更换目录。".into()
    } else if text.contains("format is not available") || text.contains("unsupported url") {
        "来源没有可用的视频格式，请在原站查看。".into()
    } else {
        // stderr may contain temporary signed URLs, auth headers and local paths.
        "视频下载未完成。请重试或在原站检查视频是否可以播放。".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_space_and_native_tool_suffix() {
        let dir = std::env::temp_dir();
        assert!(available_bytes(&dir).is_some());
        assert!(tool_path(&dir,"ffprobe").ends_with(if cfg!(windows) {"ffprobe.exe"} else {"ffprobe"}));
    }

    #[test]
    fn download_failures_never_persist_external_process_output() {
        for note in ["error", "permission denied", "HTTP Error 429", "login", "no space", "unsupported URL"] {
            let msg = download_error(&format!("{note} /Users/test/movie https://example.org/file?session=secret Cookie: test"));
            assert!(!msg.contains("example.org") && !msg.contains("Users") && !msg.contains("secret") && !msg.contains("Cookie"));
        }
        assert_eq!(download_error("no space left on device"),"下载目录空间不足");
        assert!(download_error("Permission denied").contains("权限"));
    }

    #[test]
    fn art_export_keeps_a_safe_filename_with_long_unicode_names() {
        let name=art_stem(&"🌟あ!".repeat(99));
        assert!(!name.is_empty() && name.len()<=230);
        assert_eq!(art_stem("../..///"),"Holo Box");
        assert_eq!(art_stem("..a/b:1"),"ab1");
    }

    #[test]
    fn paired_downloads_share_a_folder_and_completion_preserves_existing_local_associations() {
        let root = std::env::temp_dir().join(format!("holo-paired-download-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut db = crate::store::open(Path::new(":memory:"), &[]).unwrap();
        let mut activity: Activity = serde_json::from_value(serde_json::json!({
            "id":"bilibili:BV1bGC8zZEXs", "platform":"bilibili", "kind":"live", "memberIds":[],
            "title":"录播验收", "summary":"", "url":"https://www.bilibili.com/video/BV1bGC8zZEXs/", "thumbnail":null,
            "publisher":"验收主播", "role":"official", "publishedAt":1,"receivedAt":2,"liveStatus":"ended","statusAt":2,"room":null
        })).unwrap();
        let media = MediaRef::from_activity(&activity).unwrap();
        enqueue_jobs(&db, activity.clone(), &media, 1, DownloadMode::Both, &root).unwrap();
        let paired = jobs(&db).unwrap();
        assert_eq!(paired.len(), 2);
        assert_eq!(paired[0].folder, paired[1].folder);
        assert_eq!(paired[0].folder.parent(), Some(root.as_path()));
        assert!(paired[0].folder.is_dir());

        let mut cover = paired.iter().find(|job| job.asset == Asset::Cover).unwrap().clone();
        let fresh=root.join("current/Exports");
        let old=root.join("previous/Exports");
        let pair_folder=cover.folder.clone();
        rebase_cover(&mut cover,&fresh);
        assert_eq!(cover.folder,pair_folder);
        cover.grouped=false;
        cover.folder=old.clone();
        cover.path=Some(old.join("cover.avif"));
        rebase_cover(&mut cover,&fresh);
        assert_eq!(cover.path,Some(fresh.join("cover.avif")));
        cover.path=Some(root.join("outside.png"));
        rebase_cover(&mut cover,&old);
        assert!(cover.path.is_none());

        activity.title = "变更后的标题".into();
        enqueue_jobs(&db, activity.clone(), &media, 1, DownloadMode::Both, &root).unwrap();
        assert_eq!(jobs(&db).unwrap().len(), 2);
        enqueue_jobs(&db, activity.clone(), &media, 2, DownloadMode::Video, &root).unwrap();
        let mut single = jobs(&db).unwrap().into_iter().find(|job| job.part == 2).unwrap();
        assert_eq!(single.folder, root);

        let original = LocalAsset { id: activity.id.clone(), part: 1, path: root.join("existing.mp4"), offset_ms: 30_000 };
        save_local(&db, &original).unwrap();
        let mut video = paired.into_iter().find(|job| job.asset == Asset::Video).unwrap();
        let downloaded = video.folder.join("downloaded.mp4");
        finish_job(&mut db, &mut video, Ok(downloaded.clone())).unwrap();
        let actual = local(&db, &activity.id, 1).unwrap().unwrap();
        assert_eq!((actual.path, actual.offset_ms), (original.path, 30_000));
        assert_eq!(jobs(&db).unwrap().into_iter().find(|job| job.id == video.id).unwrap().path, Some(downloaded));

        let second = root.join("second.mp4");
        finish_job(&mut db, &mut single, Ok(second.clone())).unwrap();
        let actual = local(&db, &activity.id, 2).unwrap().unwrap();
        assert_eq!((actual.path, actual.offset_ms), (second, 0));
        let cancel = AtomicBool::new(false);
        let cover=jobs(&db).unwrap().into_iter().find(|j| j.asset==Asset::Cover).unwrap();
        control(&db,&cover.id,"cancel",&cancel).unwrap();
        assert!(take_next(&db,&cancel).unwrap().is_none());
        assert!(check_stop(&cancel).is_ok());
        control(&db,&video.id,"forget",&cancel).unwrap();
        assert!(local(&db,&activity.id,1).unwrap().is_some());
        assert_eq!(jobs(&db).unwrap().len(),2);
        enqueue_jobs(&db,activity,&media,3,DownloadMode::Video,&root).unwrap();
        let next=take_next(&db,&cancel).unwrap().unwrap();
        assert!(control(&db,&next.id,"forget",&cancel).is_err());
        control(&db,&next.id,"cancel",&cancel).unwrap();
        assert!(check_stop(&cancel).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[tauri::command]
pub async fn open_material_player(
    app: State<'_, Arc<App>>, gui: tauri::AppHandle, activity: Activity,
    material_id: Option<String>, part: u32, start_ms: Option<i64>, local_file: bool,
) -> Result<()> {
    let source = MediaRef::from_activity(&activity)?;
    let path = if local_file { local(&*app.db()?, &activity.id, part)? } else { None };
    if local_file && path.as_ref().is_none_or(|p| !p.path.is_file()) { return Err("找不到本地视频，请重新关联".into()); }
    let link = source.link(part, start_ms);
    crate::native::show_player(gui, crate::native::PlayerRequest {
        activity, source, material_id, part, start_ms, link, local: path,
    }).await
}

/// Reuse the selected download root and exclusive move semantics on external volumes.
fn art_stem(stem: &str) -> String {
    // Leave space for suffix and extension with a 255-byte component limit.
    let mut clean=String::new();
    for c in stem.chars().filter(|c|!c.is_control() && !r#"\/:*?"<>|"#.contains(*c)).take(90) {
        if clean.len()+c.len_utf8()>230 {break}
        clean.push(c);
    }
    let clean=clean.trim_matches([' ','.']);
    if clean.is_empty() {"Holo Box".into()} else {clean.to_owned()}
}

pub(crate) fn save_artwork(db:&Connection,stem:&str,bytes:&[u8])->Result<PathBuf>{
    #[cfg(mobile)]
    let folder = {
        let _=db;
        crate::platform::handoff(crate::native::handle()?)?
    };
    #[cfg(not(mobile))]
    let folder = {
        let settings:DownloadSettings=config(db,"download_settings")?;
        let root=if let Some(p)=settings.folder{require_folder(&p)?}else{
            let folder=folder_default()?;
            std::fs::create_dir_all(&folder).map_err(error)?;require_folder(&folder)?
        };
        let folder=root.join(crate::locale::current().pick(["画册","畫冊","Gallery","画集"]));
        std::fs::create_dir_all(&folder).map_err(error)?;
        require_folder(&folder)?
    };
    let ext=image_format(bytes).ok_or("未收到可保存的图片")?;
    let clean=art_stem(stem);
    let temporary=folder.join(format!(".holo-art-{}-{}.part",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(error)?.as_nanos()));
    let mut file=std::fs::File::create_new(&temporary).map_err(error)?;
    let result=std::io::Write::write_all(&mut file,bytes).and_then(|_|file.sync_all()).map_err(error);
    drop(file);
    let placed=result.and_then(|_|place(&temporary,&folder.join(format!("{clean}.{ext}"))));
    if placed.is_err(){let _=std::fs::remove_file(&temporary);}
    placed
}
