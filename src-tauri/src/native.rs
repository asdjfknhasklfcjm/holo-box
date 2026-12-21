use crate::media::{LocalAsset, MediaRef};
use crate::model::Activity;
use crate::workspace::{self, Action, Marker, MaterialChange};
use crate::App;
use serde::Serialize;
#[cfg(target_os = "macos")]
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::Path;
use std::sync::{atomic::Ordering, Arc, Mutex, OnceLock};
use tauri::{Emitter, Manager};
#[cfg(target_os = "macos")]
use tokio::sync::oneshot;

type Result<T> = std::result::Result<T, String>;
#[cfg(target_os = "macos")]
type NumberReply = extern "C" fn(*mut c_void, i32);
#[cfg(target_os = "macos")]
type PathReply = extern "C" fn(*mut c_void, *const c_char);
#[cfg(target_os = "macos")]
type ProgressReply = extern "C" fn(*const c_char, i64, u32);
#[cfg(target_os = "macos")]
type PositionReply = extern "C" fn(*const c_char, i64, i64, u32);
#[cfg(target_os = "macos")]
type ClickReply = extern "C" fn(*const c_char);

#[cfg(target_os = "macos")]
extern "C" {
    fn holo_set_language(index: u8);
    fn holo_recovery_error(reason: *const c_char, kind: u8);
    fn holo_notification_init(callback: ClickReply);
    fn holo_notification_permission(prompt: bool, context: *mut c_void, callback: NumberReply);
    fn holo_notification_send(
        id: *const c_char,
        title: *const c_char,
        body: *const c_char,
        context: *mut c_void,
        callback: NumberReply,
    );
    fn holo_picker(mode: i32, suggested: *const c_char, context: *mut c_void, callback: PathReply);
    fn holo_show_player(
        request: *const c_char,
        callback: PositionReply,
        progress: ProgressReply,
    ) -> bool;
    fn renamex_np(old: *const c_char, new: *const c_char, flags: u32) -> i32;
}

static GUI: OnceLock<tauri::AppHandle> = OnceLock::new();
static CLICKED: Mutex<std::collections::VecDeque<String>> =
    Mutex::new(std::collections::VecDeque::new());
static CLICK_SIGNAL: tokio::sync::Notify = tokio::sync::Notify::const_new();
static WINDOW_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(target_os = "macos")]
static CURRENT: Mutex<Option<PlayerRequest>> = Mutex::new(None);
static EVENT_SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(target_os = "macos")]
pub fn set_language(index: u8) {
    unsafe { holo_set_language(index) }
}

#[cfg(any(target_os = "windows", mobile))]
pub fn handle() -> Result<&'static tauri::AppHandle> {
    GUI.get().ok_or_else(|| "应用还未启动".into())
}

pub fn init(gui: tauri::AppHandle) {
    let _ = GUI.set(gui);
    #[cfg(target_os = "macos")]
    unsafe {
        holo_notification_init(notification_clicked)
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all="camelCase")]
#[repr(u8)]
pub enum StartupProblem {
    Recovery,
    Collector,
    Database,
}

#[cfg(target_os="macos")]
pub fn startup_error(kind: StartupProblem, reason: &str) -> ! {
    #[cfg(target_os = "macos")]
    unsafe {
        holo_recovery_error(input(reason).as_ptr(), kind as u8)
    }
    eprintln!("Holo Box ({kind:?}): {reason}");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
fn input(value: &str) -> CString {
    CString::new(value.replace('\0', " ")).expect("removed nul bytes")
}

#[cfg(target_os = "macos")]
fn reply<T>(value: oneshot::Sender<T>) -> *mut c_void {
    Box::into_raw(Box::new(value)).cast()
}

#[cfg(target_os = "macos")]
extern "C" fn numeric(context: *mut c_void, result: i32) {
    let tx = unsafe { Box::from_raw(context.cast::<oneshot::Sender<i32>>()) };
    let _ = tx.send(result);
}

#[cfg(target_os = "macos")]
extern "C" fn pathname(context: *mut c_void, result: *const c_char) {
    let tx = unsafe { Box::from_raw(context.cast::<oneshot::Sender<Option<String>>>()) };
    let _ = tx.send(read_string(result));
}

#[cfg(target_os = "macos")]
fn read_string(value: *const c_char) -> Option<String> {
    if value.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(value) }
            .to_str()
            .ok()
            .map(str::to_owned)
    }
}

#[cfg(target_os = "macos")]
extern "C" fn notification_clicked(id: *const c_char) {
    if let Some(key) = read_string(id) {
        queue_notification(key);
    }
}
pub fn queue_notification(key: String) {
    if let Ok(mut inbox) = CLICKED.lock() {
        inbox.push_back(key);
        CLICK_SIGNAL.notify_one();
    }
}
#[tauri::command]
pub fn notification_window_ready() {
    WINDOW_READY.store(true, Ordering::Release);
    CLICK_SIGNAL.notify_one();
}
pub async fn next_notification_click() -> String {
    loop {
        if WINDOW_READY.load(Ordering::Acquire) {
            if let Some(id) = CLICKED.lock().ok().and_then(|mut q| q.pop_front()) {
                return id;
            }
        }
        CLICK_SIGNAL.notified().await;
    }
}

pub async fn notification_permission(prompt: bool) -> Result<i32> {
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = oneshot::channel();
        if prompt {
            let gui = GUI.get().ok_or("应用还未启动")?;
            gui.run_on_main_thread(move || unsafe {
                holo_notification_permission(true, reply(tx), numeric)
            })
            .map_err(workspace::error)?;
        } else {
            unsafe { holo_notification_permission(false, reply(tx), numeric) };
        }
        rx.await.map_err(workspace::error)
    }
    #[cfg(mobile)]
    {
        let gui = GUI.get().ok_or("应用还未启动")?;
        let data = tauri_plugin_holo_portable::call(
            gui,
            "permission",
            serde_json::json!({"request":prompt}),
        )
        .await?;
        match data["state"].as_i64() {
            Some(value @ 0..=2) => Ok(value as i32),
            _ => Err("无法读取通知权限".into()),
        }
    }
    #[cfg(target_os = "windows")]
    {
        let _ = prompt;
        crate::platform::windows_permission(GUI.get().ok_or("应用还未启动")?)
    }
    #[cfg(not(any(mobile, target_os = "macos", target_os = "windows")))]
    {
        let _ = prompt;
        Ok(1)
    }
}

#[tauri::command]
pub async fn notification_access(request: bool) -> Result<i32> {
    notification_permission(request).await
}

pub async fn deliver(id: &str, title: &str, body: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = oneshot::channel();
        unsafe {
            holo_notification_send(
                input(id).as_ptr(),
                input(title).as_ptr(),
                input(body).as_ptr(),
                reply(tx),
                numeric,
            )
        };
        rx.await == Ok(1)
    }
    #[cfg(mobile)]
    {
        let Some(gui) = GUI.get() else { return false };
        let data = serde_json::json!({"key":id,"title":title,"body":body});
        tauri_plugin_holo_portable::call(gui, "deliver", data)
            .await
            .is_ok_and(|v| v["ok"] == true)
    }
    #[cfg(target_os = "windows")]
    {
        use tauri_plugin_notification::NotificationExt;
        let Some(gui) = GUI.get() else { return false };
        gui.notification()
            .builder()
            .title(title)
            .body(body)
            .extra("holoKey", id)
            .show()
            .is_ok()
    }
    #[cfg(not(any(mobile, target_os = "macos", target_os = "windows")))]
    {
        let _ = (id, title, body);
        false
    }
}

#[tauri::command]
pub async fn pick_workbench_path(gui: tauri::AppHandle, kind: String) -> Result<Option<String>> {
    #[cfg(target_os = "macos")]
    {
        let mode = match kind.as_str() {
            "folder" => 0,
            "media" => 1,
            "csv" => 2,
            _ => return Err("无效的文件选择操作".into()),
        };
        let (tx, rx) = oneshot::channel();
        gui.run_on_main_thread(move || unsafe {
            holo_picker(
                mode,
                input(crate::locale::current().pick([
                    "Holo Box 剪辑清单.csv",
                    "Holo Box 剪輯清單.csv",
                    "Holo Box Clips.csv",
                    "Holo Box クリップ一覧.csv",
                ]))
                .as_ptr(),
                reply(tx),
                pathname,
            )
        })
        .map_err(workspace::error)?;
        rx.await.map_err(workspace::error)
    }
    #[cfg(target_os = "windows")]
    {
        crate::platform::windows_path(gui, kind).await
    }
    #[cfg(mobile)]
    {
        if kind != "csv" {
            return Err("无效的文件选择操作".into());
        }
        let dir = crate::platform::handoff(&gui)?;
        let file = dir.join(format!(
            "Holo Box - {}.csv",
            chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")
        ));
        Ok(Some(file.to_string_lossy().into_owned()))
    }
    #[cfg(not(any(mobile, target_os = "macos", target_os = "windows")))]
    {
        let _ = (gui, kind);
        Err("当前系统暂不支持此文件选择入口".into())
    }
}

pub fn move_exclusive(old: &Path, new: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let from = CString::new(old.as_os_str().as_bytes())?;
        let to = CString::new(new.as_os_str().as_bytes())?;
        // Darwin RENAME_EXCL.
        if unsafe { renamex_np(from.as_ptr(), to.as_ptr(), 4) } == 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        if err.kind() == std::io::ErrorKind::Unsupported {
            return rename_to_reserved_path(old, new);
        }
        Err(err)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let source: Vec<_> = old.as_os_str().encode_wide().chain(Some(0)).collect();
        let dest: Vec<_> = new.as_os_str().encode_wide().chain(Some(0)).collect();
        // MoveFileW, unlike std::fs::rename, never replaces the destination.
        if unsafe {
            windows_sys::Win32::Storage::FileSystem::MoveFileW(source.as_ptr(), dest.as_ptr())
        } == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        rename_to_reserved_path(old, new)
    }
}

#[cfg(unix)]
fn rename_to_reserved_path(old: &Path, new: &Path) -> std::io::Result<()> {
    use std::fs::{self, OpenOptions};
    use std::os::unix::fs::MetadataExt;

    // Some volumes provide ordinary rename but no RENAME_EXCL. Reserve the
    // final name exclusively, then replace only that placeholder on this volume.
    let slot = OpenOptions::new().write(true).create_new(true).open(new)?;
    let result = fs::rename(old, new);
    if result.is_err() {
        if let (Ok(reserved), Ok(current)) = (slot.metadata(), fs::symlink_metadata(new)) {
            if reserved.dev() == current.dev() && reserved.ino() == current.ino() {
                let _ = fs::remove_file(new);
            }
        }
    }
    result
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::rename_to_reserved_path;
    use std::fs;
    use std::io::ErrorKind;

    #[test]
    fn fallback_respects_existing_files_and_cleans_up_an_unsuccessful_reservation() {
        let directory = std::env::temp_dir().join(format!("holo-save-test-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let source = directory.join("source");
        let destination = directory.join("destination");
        fs::write(&source, b"download").unwrap();
        fs::write(&destination, b"existing").unwrap();
        assert_eq!(
            rename_to_reserved_path(&source, &destination)
                .unwrap_err()
                .kind(),
            ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&destination).unwrap(), b"existing");
        let next = directory.join("destination (2)");
        rename_to_reserved_path(&source, &next).unwrap();
        assert_eq!(fs::read(&next).unwrap(), b"download");
        assert!(!source.exists());
        let missing = directory.join("unused destination");
        assert_eq!(
            rename_to_reserved_path(&source, &missing)
                .unwrap_err()
                .kind(),
            ErrorKind::NotFound
        );
        assert!(!missing.exists());
        fs::remove_dir_all(directory).unwrap();
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerRequest {
    pub activity: Activity,
    pub source: MediaRef,
    pub material_id: Option<String>,
    pub part: u32,
    pub start_ms: Option<i64>,
    pub link: String,
    pub local: Option<LocalAsset>,
}

pub async fn show_player(gui: tauri::AppHandle, request: PlayerRequest) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let json = input(&serde_json::to_string(&request).map_err(workspace::error)?);
        let (tx, rx) = oneshot::channel();
        gui.run_on_main_thread(move || {
            if let Ok(mut slot) = CURRENT.lock() {
                *slot = Some(request);
            }
            let ok = unsafe { holo_show_player(json.as_ptr(), mark, playback_progress) };
            let _ = tx.send(ok);
        })
        .map_err(workspace::error)?;
        if rx.await.map_err(workspace::error)? {
            Ok(())
        } else {
            Err("无法打开播放器".into())
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(target_os = "windows")]
        if let Some(file) = &request.local {
            let ext = file
                .path
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !matches!(ext.as_str(), "mp4" | "mov" | "m4v" | "webm" | "mkv" | "avi") {
                return Err("无效的扩展名".into());
            }
            gui.asset_protocol_scope()
                .allow_file(&file.path)
                .map_err(workspace::error)?;
        }
        gui.emit_to("main", "portable-player", &request)
            .map_err(workspace::error)
    }
}

// Resume positions are independent of deliberate M-key edits.
#[cfg(target_os = "macos")]
extern "C" fn playback_progress(id: *const c_char, ms: i64, part: u32) {
    if let (Some(gui), Some(id)) = (GUI.get(), read_string(id)) {
        let _ = gui.emit(
            "playback-progress",
            serde_json::json!({"id":id, "ms":ms, "part":part}),
        );
    }
}

#[cfg(target_os = "macos")]
extern "C" fn mark(id: *const c_char, observed: i64, confirmed: i64, part: u32) {
    let Some(id) = read_string(id) else { return };
    let request = CURRENT.lock().ok().and_then(|slot| slot.clone());
    if let Some(request) = request.filter(|request| request.activity.id == id) {
        save_position(
            request.activity,
            request.material_id,
            observed,
            confirmed,
            part,
        );
    }
}

#[cfg(target_os = "macos")]
pub fn save_position(
    activity: Activity,
    material_id: Option<String>,
    observed: i64,
    confirmed: i64,
    part: u32,
) {
    tauri::async_runtime::spawn(async move {
        if let Err(error) = record_position(activity, material_id, observed, confirmed, part).await
        {
            if let Some(gui) = GUI.get() {
                let _ = gui.emit("workbench-error", error);
            }
        }
    });
}

pub async fn record_position(
    activity: Activity,
    material_id: Option<String>,
    observed: i64,
    confirmed: i64,
    part: u32,
) -> Result<()> {
    let gui = GUI.get().ok_or("应用还未启动")?;
    let app = gui
        .try_state::<Arc<App>>()
        .map(|state| state.inner().clone())
        .ok_or("应用还未启动")?;
    let stamp = chrono::Utc::now().timestamp_millis();
    let token = format!(
        "native-{stamp}-{}-{}",
        std::process::id(),
        EVENT_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    workspace::submit(
        &app,
        MaterialChange {
            operation_id: token.clone(),
            action: Action::RecordMarker {
                source: activity,
                material_id,
                marker: Marker {
                    id: token,
                    marked_at: stamp / 1000,
                    observed_ms: (observed >= 0).then_some(observed),
                    start_ms: (confirmed >= 0).then_some(confirmed),
                    end_ms: None,
                    part,
                    note: String::new(),
                    selected: false,
                },
            },
        },
    )
    .await?;
    let _ = gui.emit("workbench-changed", ());
    Ok(())
}
