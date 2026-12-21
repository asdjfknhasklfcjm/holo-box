use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
pub struct Clip {
    id: String,
    title: String,
    publisher: String,
    #[serde(default)]
    #[cfg_attr(target_os="macos",serde(skip_serializing))]
    activity: Option<crate::model::Activity>,
}

// Localize the fixed template before inserting untrusted playlist text.
#[cfg(target_os="macos")]
fn player_html(lang:crate::locale::Language) -> String {
    let mut page=include_str!("shorts_player.html").replace("zh-CN",lang.code());
    for (slot,choices) in [
("__LANG_0__",["播放器连接较慢。可以切到下一条，或在 YouTube 打开。", "播放器連線緩慢。可切到下一則或在 YouTube 開啟。", "Loading slowly. Try another Short or open YouTube.", "読み込みに時間がかかっています。次へ進むか、YouTube で開いてください。"]),
("__LANG_1__",["这条 Shorts 无法在应用内播放，可以切到下一条。", "這則 Shorts 無法在應用程式內播放，可切到下一則。", "This Short cannot play here. Try the next one.", "アプリ内では再生できません。次の動画をお試しください。"]),
("__LANG_2__",["YouTube Shorts 播放器", "YouTube Shorts 播放器", "YouTube Shorts player", "YouTube ショートプレーヤー"]),
("__LANG_3__",["播放器暂时无法播放，可以切到下一条。", "暫時無法播放，可切到下一則。", "Playback unavailable. Try the next Short.", "再生できません。次の動画をお試しください。"]),
("__LANG_4__",["在 YouTube 查看原评论", "在 YouTube 查看原留言", "View on YouTube", "YouTube でコメントを見る"]),
("__LANG_5__",["点击播放器内的播放按钮继续。", "按下播放按鈕繼續。", "Press play in the player to continue.", "再生ボタンを押して続けてください。"]),
("__LANG_6__",["在 YouTube 打开", "在 YouTube 開啟", "Open on YouTube", "YouTube で開く"]),
("__LANG_7__",["Shorts 播放列表", "Shorts 播放清單", "Shorts playlist", "ショートの再生リスト"]),
("__LANG_8__",["正在保存到素材待办", "正在儲存至素材待辦", "Saving to clip tasks…", "素材に保存中…"]),
("__LANG_9__",["暂时无法读取评论", "暫時無法讀取留言", "Comments unavailable", "コメントを読み込めません"]),
("__LANG_10__",["正在读取评论…", "正在讀取留言…", "Loading comments…", "コメントを読み込み中…"]),
("__LANG_11__",["上下滚动切换", "上下捲動切換", "Scroll to switch", "上下にスクロールして切替"]),
("__LANG_12__",["暂无公开评论", "暫無公開留言", "No public comments", "公開コメントはありません"]),
("__LANG_13__",["记时间点", "記時間點", "Add marker", "マーカー"]),
("__LANG_14__",["高赞评论", "熱門留言", "Top comments", "人気のコメント"]),
("__LANG_15__",["上一条", "上一則", "Previous", "前へ"]),
("__LANG_16__",["下一条", "下一則", "Next", "次へ"]),
("__LANG_17__",[" 赞", " 個讚", " likes", " 件の高評価"]),
    ] { page=page.replace(slot,lang.pick(choices)); }
    page
}

#[cfg(all(test,target_os="macos"))]
#[test]
fn player_has_four_complete_templates(){
    use crate::locale::Language::*;
    for l in [Simplified,Traditional,English,Japanese]{
        let s=player_html(l);
        assert!(!s.contains("__LANG_"));
        assert!(s.contains("__PLAYLIST__") && s.contains("__START__") && s.contains(&format!("hl: '{}'",l.code())));
    }
}

#[tauri::command]
pub async fn play_shorts(
    app: tauri::AppHandle,
    clips: Vec<Clip>,
    start: usize,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        if start >= clips.len()
            || clips
                .iter()
                .any(|clip| !crate::extras::valid_youtube_id(&clip.id))
        {
            return Err("无法读取 Shorts 播放列表".into());
        }
        let playlist = serde_json::to_string(&clips)
            .map_err(|error| error.to_string())?
            .replace('<', "\\u003c");
        let html = player_html(crate::locale::current())
            .replace("__START__", &start.to_string())
            .replace("__PLAYLIST__", &playlist);
        let origin = format!("https://{}", app.config().identifier);
        let activities = clips.into_iter().filter_map(|clip| {
            let activity = clip.activity?;
            (activity.kind == "short" && activity.id == format!("youtube:{}", clip.id)).then_some((clip.id, activity))
        }).collect();
        let (reply, result) = tokio::sync::oneshot::channel();
        let handle = app.clone();
        app.run_on_main_thread(move || {
            let _ = reply.send(mac::show(&html, &origin, handle, activities));
        })
        .map_err(|error| error.to_string())?;
        result.await.map_err(|_| "无法打开 Shorts 播放器")?
    }
    #[cfg(not(target_os = "macos"))]
    {
        use tauri::Emitter;
        if start >= clips.len() || clips.iter().any(|clip|
            !crate::extras::valid_youtube_id(&clip.id) ||
            clip.activity.as_ref().is_some_and(|a|a.kind!="short" || a.id!=format!("youtube:{}",clip.id))) {
            return Err("无法读取 Shorts 播放列表".into());
        }
        app.emit_to("main","portable-player",serde_json::json!({"clips":clips,"start":start})).map_err(crate::workspace::error)
    }
}

#[cfg(target_os = "macos")]
#[allow(non_snake_case)] // Objective-C protocol method names.
mod mac {
    use block2::{DynBlock, RcBlock};
    use objc2::rc::{Retained, Weak};
    use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, DefinedClass, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSBackingStoreType, NSEvent, NSEventMask, NSEventPhase, NSEventType, NSWindow,
        NSWindowDelegate, NSWindowStyleMask, NSWorkspace,
    };
    use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize, NSString, NSURL};
    use objc2_web_kit::{
        WKAudiovisualMediaTypes, WKNavigationAction, WKNavigationActionPolicy,
        WKNavigationDelegate, WKNavigationType, WKScriptMessage, WKScriptMessageHandler,
        WKUserContentController, WKWebView, WKWebViewConfiguration,
    };
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    thread_local! {
        static PLAYER: RefCell<Option<Player>> = const { RefCell::new(None) };
        static ACTIVITIES: RefCell<HashMap<String,crate::model::Activity>> = RefCell::new(HashMap::new());
    }

    struct Player {
        window: Retained<NSWindow>,
        view: Retained<WKWebView>,
        _delegate: Retained<PlayerDelegate>,
        _monitor: Retained<AnyObject>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = tauri::AppHandle]
        struct PlayerDelegate;

        unsafe impl NSObjectProtocol for PlayerDelegate {}

        unsafe impl WKScriptMessageHandler for PlayerDelegate {
            #[unsafe(method(userContentController:didReceiveScriptMessage:))]
            unsafe fn userContentController_didReceiveScriptMessage(
                &self,
                _: &WKUserContentController,
                message: &WKScriptMessage,
            ) {
                if !message.frameInfo().isMainFrame() {
                    return;
                }
                let Ok(value) = message.body().downcast::<NSString>() else {
                    return;
                };
                let id = value.to_string();
                if message.name().to_string() == "mark" {
                    let Ok(mark) = serde_json::from_str::<serde_json::Value>(&id) else { return };
                    if let Some(activity) = mark["id"].as_str().and_then(|id| ACTIVITIES.with_borrow(|a|a.get(id).cloned())) {
                        let progress = mark["milliseconds"].as_i64().filter(|p|(0..=604800000).contains(p)).unwrap_or(-1);
                        crate::native::save_position(activity, None, progress, progress, 1);
                    }
                    return;
                }
                if !crate::extras::valid_youtube_id(&id) {
                    return;
                }
                let app = self.ivars().clone();
                tauri::async_runtime::spawn(async move {
                    let response = crate::youtube_comments::top_comments(&id).await;
                    let payload = match response {
                        Ok(comments) => serde_json::json!({ "id": id, "comments": comments }),
                        Err(error) => serde_json::json!({ "id": id, "error": error }),
                    };
                    let _ = app.run_on_main_thread(move || {
                        PLAYER.with_borrow(|player| {
                            if let Some(player) =
                                player.as_ref().filter(|player| player.window.isVisible())
                            {
                                let script = NSString::from_str(&format!(
                                    "window.holoShowComments?.({payload})"
                                ));
                                unsafe {
                                    player
                                        .view
                                        .evaluateJavaScript_completionHandler(&script, None)
                                };
                            }
                        })
                    });
                });
            }
        }

        unsafe impl NSWindowDelegate for PlayerDelegate {
            #[unsafe(method(windowWillClose:))]
            fn windowWillClose(&self, _: &NSNotification) {
                PLAYER.with_borrow(|player| {
                    if let Some(player) = player {
                        unsafe {
                            player.view.stopLoading();
                            player
                                .view
                                .loadHTMLString_baseURL(&NSString::from_str(""), None);
                        }
                    }
                });
            }
        }

        unsafe impl WKNavigationDelegate for PlayerDelegate {
            #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
            unsafe fn webView_decidePolicyForNavigationAction_decisionHandler(
                &self,
                _: &WKWebView,
                action: &WKNavigationAction,
                reply: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
            ) {
                if action
                    .targetFrame()
                    .is_some_and(|frame| !frame.isMainFrame())
                {
                    reply.call((WKNavigationActionPolicy::Allow,));
                    return;
                }
                let url = action.request().URL();
                let address = url
                    .as_ref()
                    .and_then(|url| url.absoluteString())
                    .map(|s| s.to_string());
                if action.navigationType() == WKNavigationType::LinkActivated {
                    if let (Some(url), Some(address)) = (&url, &address) {
                        if address.starts_with("https://www.youtube.com/shorts/")
                            || address.starts_with("https://www.youtube.com/watch?")
                        {
                            NSWorkspace::sharedWorkspace().openURL(url);
                        }
                    }
                    reply.call((WKNavigationActionPolicy::Cancel,));
                    return;
                }
                let local = address.as_deref().is_some_and(|address| {
                    address == "about:blank"
                        || address.starts_with("https://com.holobox.desktop/")
                        || address == "https://com.holobox.desktop"
                });
                reply.call((if local {
                    WKNavigationActionPolicy::Allow
                } else {
                    WKNavigationActionPolicy::Cancel
                },));
            }
        }
    );

    pub fn show(html: &str, origin: &str, app: tauri::AppHandle, activities: HashMap<String,crate::model::Activity>) -> Result<(), String> {
        let main = MainThreadMarker::new().ok_or("无法打开 Shorts 播放窗口")?;
        let base = NSURL::URLWithString(&NSString::from_str(origin)).ok_or("无效的应用标识")?;
        ACTIVITIES.with_borrow_mut(|slot| *slot=activities);
        PLAYER.with_borrow_mut(|slot| {
            if slot.is_none() {
                *slot = Some(create_player(main, app)?);
            }
            let player = slot.as_ref().unwrap();
            player.window.makeKeyAndOrderFront(None);
            unsafe {
                player
                    .view
                    .loadHTMLString_baseURL(&NSString::from_str(html), Some(&base))
            };
            Ok(())
        })
    }

    fn create_player(main: MainThreadMarker, app: tauri::AppHandle) -> Result<Player, String> {
        let frame = NSRect::new(NSPoint::new(0., 0.), NSSize::new(900., 720.));
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                frame,
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        window.setTitle(&NSString::from_str("Holo Box · Shorts"));
        window.setContentMinSize(NSSize::new(510., 452.));
        window.center();
        unsafe { window.setReleasedWhenClosed(false) };

        let delegate = PlayerDelegate::alloc(main).set_ivars(app);
        let delegate: Retained<PlayerDelegate> = unsafe { objc2::msg_send![super(delegate), init] };
        let config = unsafe { WKWebViewConfiguration::new(main) };
        unsafe {
            config.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::None);
            config.userContentController().addScriptMessageHandler_name(
                ProtocolObject::from_ref(&*delegate),
                &NSString::from_str("comments"),
            );
            config.userContentController().addScriptMessageHandler_name(
                ProtocolObject::from_ref(&*delegate), &NSString::from_str("mark"),
            );
        };
        let view = unsafe {
            WKWebView::initWithFrame_configuration(WKWebView::alloc(main), frame, &config)
        };
        window.setContentView(Some(&view));

        window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        unsafe { view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
        let monitor = install_wheel_monitor(&window, &view).ok_or("无法监听 Shorts 滚轮操作")?;
        Ok(Player {
            window,
            view,
            _delegate: delegate,
            _monitor: monitor,
        })
    }

    fn install_wheel_monitor(window: &NSWindow, view: &WKWebView) -> Option<Retained<AnyObject>> {
        // The YouTube iframe receives its own wheel events. Handle only this
        // window's scrolling in AppKit so the player controls stay clickable.
        let window = Weak::from(window);
        let view = Weak::from(view);
        let last_step = Cell::new(None::<Instant>);
        let gesture_step = Cell::new(false);
        let accumulated = Cell::new(0.0_f64);
        let handler = RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| {
            let native = unsafe { event.as_ref() };
            let Some(window) = window.load() else {
                return event.as_ptr();
            };
            if !window.isVisible() || window.windowNumber() != native.windowNumber() {
                return event.as_ptr();
            }
            if native.r#type() == NSEventType::KeyDown {
                if native.keyCode() == 53 {
                    window.close();
                    return std::ptr::null_mut();
                }
                if !native.isARepeat() && native.charactersIgnoringModifiers().is_some_and(|key| key.to_string().eq_ignore_ascii_case("m")) {
                    if let Some(view) = view.load() {
                        unsafe { view.evaluateJavaScript_completionHandler(&NSString::from_str("window.holoMark?.()"), None) };
                    }
                    return std::ptr::null_mut();
                }
                return event.as_ptr();
            }
            if native.locationInWindow().x > window.contentLayoutRect().size.width * 0.53 {
                return event.as_ptr();
            }
            let phase = native.phase();
            if phase.intersects(NSEventPhase::Began | NSEventPhase::Ended | NSEventPhase::Cancelled)
            {
                accumulated.set(0.);
                gesture_step.set(false);
            }
            let delta = native.scrollingDeltaY();
            if !native.momentumPhase().is_empty()
                || gesture_step.get()
                || delta.abs() <= native.scrollingDeltaX().abs()
            {
                return std::ptr::null_mut();
            }
            let precise = native.hasPreciseScrollingDeltas();
            accumulated.set(accumulated.get() + delta);
            let threshold = if precise { 28. } else { 1. };
            if accumulated.get().abs() >= threshold
                && last_step
                    .get()
                    .is_none_or(|last| last.elapsed() >= Duration::from_millis(220))
            {
                let step = if accumulated.get() < 0. {
                    "window.holoStep?.(1)"
                } else {
                    "window.holoStep?.(-1)"
                };
                if let Some(view) = view.load() {
                    unsafe {
                        view.evaluateJavaScript_completionHandler(&NSString::from_str(step), None)
                    };
                }
                accumulated.set(0.);
                gesture_step.set(!phase.is_empty());
                last_step.set(Some(Instant::now()));
            }
            std::ptr::null_mut()
        });
        unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::ScrollWheel | NSEventMask::KeyDown,
                &handler,
            )
        }
    }
}
