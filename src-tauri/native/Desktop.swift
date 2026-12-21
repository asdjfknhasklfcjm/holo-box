import AppKit
import AVKit
import UserNotifications
import WebKit

// All panel and player labels are read on the AppKit thread.
private let languageKey = "HoloBoxUILanguage"
private var uiLanguage: Int = {
    // The recovery panel can appear before SQLite has been opened.
    if let index = UserDefaults.standard.object(forKey: languageKey) as? Int,
       (0...3).contains(index) { return index }
    let locale = Locale.preferredLanguages.first?.lowercased() ?? ""
    if locale.hasPrefix("ja") { return 3 }
    if locale.hasPrefix("en") { return 2 }
    if locale.hasPrefix("zh") && ["hant", "-tw", "-hk", "-mo"].contains(where: { locale.contains($0) }) { return 1 }
    return 0
}()
@_cdecl("holo_set_language")
func holoSetLanguage(_ index: UInt8) {
    let set = {
        uiLanguage = index < 4 ? Int(index) : 0
        if Bundle.main.bundleIdentifier == "com.holobox.desktop" {
            UserDefaults.standard.set(uiLanguage, forKey: languageKey)
        }
    }
    if Thread.isMainThread { set() } else { DispatchQueue.main.async(execute: set) }
}
private func label(_ zh:String, _ tw:String, _ en:String, _ ja:String) -> String {
    [zh, tw, en, ja][uiLanguage]
}

typealias ResultCallback = @convention(c) (UnsafeMutableRawPointer?, Int32) -> Void
typealias PathCallback = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>?) -> Void
typealias ProgressCallback = @convention(c) (UnsafePointer<CChar>?, Int64, UInt32) -> Void
typealias PositionCallback = @convention(c) (UnsafePointer<CChar>?, Int64, Int64, UInt32) -> Void
typealias ClickCallback = @convention(c) (UnsafePointer<CChar>?) -> Void

@_cdecl("holo_recovery_error")
public func showRecoveryError(_ reason: UnsafePointer<CChar>, _ kind: UInt8) {
    let alert = NSAlert()
    alert.alertStyle = .critical
    alert.messageText = label(
        "为保护资料，Holo Box 已暂停启动", "為保護資料，Holo Box 已暫停啟動",
        "Holo Box stopped opening to protect your data", "データを保護するため起動を停止しました")
    let help: String
    switch kind {
    case 1:
        help = label(
            "请检查独立采集服务配置 collector.json 和令牌文件是否仍在原位并可读。",
            "請檢查獨立擷取服務設定 collector.json 和權杖檔案是否仍在原位且可讀取。",
            "Check that collector.json and the collector access token file are in place and readable.",
            "収集サービスの設定ファイル collector.json とアクセストークンのファイルが元の場所にあり、読み取れることを確認してください。")
    case 2:
        help = label(
            "无法打开本地资料库。请检查剩余磁盘空间和资料库读写权限。",
            "無法開啟本機資料庫。請檢查磁碟可用空間與資料庫讀寫權限。",
            "Could not open the local database. Check the available disk space and read/write permissions.",
            "ローカルデータベースを開けません。空き容量と読み書きの権限を確認してください。")
    default:
        help = label(
        "请检查磁盘空间和资料库权限。如果恢复前的备份被移走，请将原文件放回「资料备份」目录后重新打开应用。",
        "請檢查磁碟空間和資料庫權限。如果還原前的備份被移走，請將原檔放回「资料备份」資料夾後重新開啟應用程式。",
        "Check free disk space and database permissions. If you moved the pre-restore backup, return the original files to the “资料备份” folder, then reopen the app.",
        "空き容量とデータベースの権限を確認してください。復元前のバックアップを移動した場合は元のファイルを「资料备份」フォルダに戻してからアプリを開き直してください。")
    }
    alert.informativeText = help + "\n\n" + String(cString: reason)
    alert.addButton(withTitle: label("退出", "結束", "Quit", "終了"))
    alert.runModal()
}

private let notifications = NotificationReceiver()

final class NotificationReceiver: NSObject, UNUserNotificationCenterDelegate {
    var clicked: ClickCallback?
    func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
                                withCompletionHandler completion: @escaping () -> Void) {
        if response.actionIdentifier == UNNotificationDefaultActionIdentifier {
            let id = response.notification.request.identifier
            id.withCString { clicked?($0) }
        }
        completion()
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification,
                                withCompletionHandler completion: @escaping (UNNotificationPresentationOptions) -> Void) {
        completion([.banner, .list, .sound])
    }
}

@_cdecl("holo_notification_init")
func notificationInit(_ callback: ClickCallback?) {
    notifications.clicked = callback
    UNUserNotificationCenter.current().delegate = notifications
}

@_cdecl("holo_notification_permission")
func notificationPermission(_ prompt: Bool, _ context: UnsafeMutableRawPointer?, _ callback: ResultCallback) {
    let center = UNUserNotificationCenter.current()
    if prompt {
        center.requestAuthorization(options: [.alert, .sound, .badge]) { allowed, _ in
            callback(context, allowed ? 2 : 1)
        }
    } else {
        center.getNotificationSettings { settings in
            switch settings.authorizationStatus {
            case .authorized, .provisional, .ephemeral: callback(context, 2)
            case .denied: callback(context, 1)
            default: callback(context, 0)
            }
        }
    }
}

@_cdecl("holo_notification_send")
func notificationSend(_ id: UnsafePointer<CChar>, _ title: UnsafePointer<CChar>, _ body: UnsafePointer<CChar>,
                      _ context: UnsafeMutableRawPointer?, _ callback: ResultCallback) {
    let content = UNMutableNotificationContent()
    content.title = String(cString: title)
    content.body = String(cString: body)
    content.sound = .default
    let request = UNNotificationRequest(identifier: String(cString: id), content: content, trigger: nil)
    UNUserNotificationCenter.current().add(request) { error in callback(context, error == nil ? 1 : 0) }
}

@_cdecl("holo_picker")
func pick(_ mode: Int32, _ suggested: UnsafePointer<CChar>, _ context: UnsafeMutableRawPointer?, _ callback: PathCallback) {
    let name = String(cString: suggested)
    let receive: (URL?) -> Void = { url in
        if let url { url.path.withCString { callback(context, $0) } }
        else { callback(context, nil) }
    }
    if mode == 2 {
        let dialog = NSSavePanel()
        dialog.title = label("导出剪辑清单", "匯出剪輯清單", "Export clips", "クリップ一覧を書き出す")
        dialog.nameFieldStringValue = name
        dialog.begin { response in receive(response == .OK ? dialog.url : nil) }
    } else {
        let dialog = NSOpenPanel()
        dialog.title = mode == 0 ? label("选择下载目录", "選擇下載資料夾", "Choose download folder", "ダウンロード先を選択") : label("关联本地视频", "連結本機影片", "Link local video", "ローカル動画を関連付ける")
        dialog.canChooseDirectories = mode == 0
        dialog.canChooseFiles = mode == 1
        dialog.canCreateDirectories = mode == 0
        dialog.allowsMultipleSelection = false
        dialog.begin { response in receive(response == .OK ? dialog.url : nil) }
    }
}

struct PlayerRequest: Decodable {
    struct Source: Decodable { let platform: String; let id: String }
    struct Activity: Decodable { let id: String; let title: String; let kind: String; let liveStatus: String? }
    struct Local: Decodable { let path: String; let offsetMs: Int64 }
    let activity: Activity
    let source: Source
    let part: UInt32
    let startMs: Int64?
    let link: String
    let local: Local?
}

private var player: MediaWindow?

@_cdecl("holo_show_player")
func showPlayer(_ json: UnsafePointer<CChar>, _ marked: PositionCallback?, _ progress: ProgressCallback?) -> Bool {
    let data = Data(String(cString: json).utf8)
    guard let request = try? JSONDecoder().decode(PlayerRequest.self, from: data) else { return false }
    player?.window?.close()
    let newPlayer = MediaWindow(request, marked: marked, progress: progress)
    player = newPlayer
    newPlayer.showWindow(nil)
    return true
}

private final class MediaWindow: NSWindowController, NSWindowDelegate, WKNavigationDelegate, WKScriptMessageHandler {
    let request: PlayerRequest
    let marked: PositionCallback?
    let progress: ProgressCallback?
    var progressTimer: Timer?
    var lastMs: Int64 = -1
    var player: AVPlayer?
    weak var web: WKWebView?
    var shortcut: Any?
    var latestBili: (Double, Date)?
    var playbackStatus = NSTextField(labelWithString: "")
    let surface = NSView()

    init(_ request: PlayerRequest, marked: PositionCallback?, progress: ProgressCallback?) {
        self.progress = progress
        self.request = request
        self.marked = marked
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 920, height: 635),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        super.init(window: window)
        window.title = request.activity.title
        window.isReleasedWhenClosed = false
        window.minSize = NSSize(width: 540, height: 360)
        window.delegate = self
        window.center()
        let root = NSView()
        window.contentView = root
        let mark = NSButton(title: label("记时间点", "記時間點", "Add marker", "マーカーを追加"), target: self, action: #selector(markPosition))
        let original = NSButton(title: label("在原站打开", "在原始網站開啟", "Open original", "元のサイトで開く"), target: self, action: #selector(openOriginal))
        playbackStatus.maximumNumberOfLines = 2
        playbackStatus.lineBreakMode = .byTruncatingTail
        let tools = NSStackView(views: [mark, original, playbackStatus])
        tools.orientation = .horizontal
        tools.spacing = 12
        tools.alignment = .centerY
        tools.translatesAutoresizingMaskIntoConstraints = false
        surface.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(tools)
        root.addSubview(surface)
        NSLayoutConstraint.activate([
            tools.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 12),
            tools.trailingAnchor.constraint(lessThanOrEqualTo: root.trailingAnchor, constant: -12),
            tools.topAnchor.constraint(equalTo: root.topAnchor, constant: 8),
            tools.heightAnchor.constraint(greaterThanOrEqualToConstant: 32),
            surface.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            surface.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            surface.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            surface.topAnchor.constraint(equalTo: tools.bottomAnchor, constant: 8),
        ])
        shortcut = NSEvent.addLocalMonitorForEvents(matching: [.keyDown]) { [weak self] event in
            guard let self, event.window === self.window, !event.isARepeat,
                  event.modifierFlags.intersection([.command, .control, .option]).isEmpty,
                  event.charactersIgnoringModifiers?.lowercased() == "m",
                  !(self.window?.firstResponder is NSTextView) else { return event }
            self.markPosition()
            return nil
        }
        if let file = request.local {
            let view = AVPlayerView()
            let player = AVPlayer(url: URL(fileURLWithPath: file.path))
            view.player = player
            self.player = player
            install(view)
            if let start = request.startMs { player.seek(to: CMTime(value: max(0,start - file.offsetMs), timescale: 1000), toleranceBefore: .zero, toleranceAfter: .zero) }
        } else {
            openWeb()
        }
        if !isLive {
            progressTimer = Timer.scheduledTimer(withTimeInterval: 5, repeats: true) { [weak self] _ in
                self?.sampleProgress()
            }
        }
    }

    private func sampleProgress() {
        guard !isLive else { return }
        if let player {
            reportProgress(CMTimeGetSeconds(player.currentTime()))
        } else if request.source.platform == "youtube" {
            web?.evaluateJavaScript("window.holoReady && window.holoPlayer.getPlayerState() > 0 ? window.holoPlayer.getCurrentTime() : null") { [weak self] value, _ in
                if let number = value as? NSNumber { self?.reportProgress(number.doubleValue) }
            }
        } else if let sample = latestBili {
            reportProgress(sample.0)
        }
    }

    private func reportProgress(_ seconds: Double) {
        guard seconds.isFinite, seconds > 0, seconds < 3600000 else { return }
        let ms = max(0, Int64((seconds * 1000).rounded()) + (request.local?.offsetMs ?? 0))
        guard ms != lastMs else { return }
        lastMs = ms
        request.activity.id.withCString { progress?($0, ms, request.part) }
    }

    required init?(coder: NSCoder) { nil }

    func windowWillClose(_ notification: Notification) {
        progressTimer?.invalidate()
        sampleProgress()
        if let shortcut { NSEvent.removeMonitor(shortcut) }
        shortcut = nil
        player?.pause()
        web?.stopLoading()
        web?.loadHTMLString("", baseURL: nil)
        web?.configuration.userContentController.removeScriptMessageHandler(forName: "holo")
    }

    private var isLive: Bool {
        request.activity.kind == "live" && request.activity.liveStatus != "ended" && request.local == nil
    }

    private func install(_ view: NSView) {
        view.translatesAutoresizingMaskIntoConstraints = false
        surface.addSubview(view)
        NSLayoutConstraint.activate([
            view.leadingAnchor.constraint(equalTo: surface.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: surface.trailingAnchor),
            view.topAnchor.constraint(equalTo: surface.topAnchor),
            view.bottomAnchor.constraint(equalTo: surface.bottomAnchor),
        ])
    }

    private func openWeb() {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.mediaTypesRequiringUserActionForPlayback = .all
        config.userContentController.add(WeakHandler(self), name: "holo")
        let youtube = request.source.platform == "youtube"
        if !youtube {
            let script = """
            if (location.host === 'player.bilibili.com' ||
                (location.host === 'www.bilibili.com' && location.pathname === '/blackboard/live/live-activity-player.html')) {
              let last = 0;
              function report() {
                const video = document.querySelector('video');
                if (video && video.readyState >= 2 && Number.isFinite(video.currentTime) && Date.now() - last > 350) {
                  last = Date.now();
                  window.webkit.messageHandlers.holo.postMessage(video.currentTime);
                }
              }
              document.addEventListener('timeupdate', report, true);
              document.addEventListener('seeked', report, true);
              document.addEventListener('loadeddata', report, true);
            }
            """
            config.userContentController.addUserScript(WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: false))
        }
        let view = WKWebView(frame: .zero, configuration: config)
        view.navigationDelegate = self
        web = view
        install(view)
        let id = request.source.id
        let start = max(0, (request.startMs ?? 0) / 1000)
        let frame = youtube
            ? "https://www.youtube.com/embed/\(id)?enablejsapi=1&origin=https%3A%2F%2Fcom.holobox.desktop&start=\(start)"
            : request.source.platform == "biliRoom"
                ? "https://www.bilibili.com/blackboard/live/live-activity-player.html?cid=\(id)"
                : "https://player.bilibili.com/player.html?bvid=\(id)&p=\(request.part)&t=\(start)&autoplay=0"
        let script = youtube ? """
        <script>
        window.onYouTubeIframeAPIReady = () => {
          window.holoPlayer = new YT.Player('player', {events: {
            onReady: () => { window.holoReady = true; },
            onError: () => window.webkit.messageHandlers.holo.postMessage('unavailable')
          }});
        };
        </script><script src="https://www.youtube.com/iframe_api"></script>
        """ : ""
        let html = """
        <!doctype html><html><head><meta charset="utf-8">
        <meta name="viewport" content="width=device-width, initial-scale=1"><meta name="referrer" content="origin">
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline' https://www.youtube.com https://s.ytimg.com; frame-src https://www.youtube.com https://player.bilibili.com https://www.bilibili.com">
        <style>body{margin:0;background:#151321}iframe{width:100vw;height:100vh;border:0;display:block}</style></head>
        <body><iframe src="\(frame)" id="player" allow="autoplay; encrypted-media; picture-in-picture; fullscreen" allowfullscreen></iframe>\(script)</body></html>
        """
        view.loadHTMLString(html, baseURL: URL(string: "https://com.holobox.desktop/"))
    }

    @objc private func openOriginal() {
        if let url = URL(string: request.link) { NSWorkspace.shared.open(url) }
    }

    @objc private func markPosition() {
        if let player {
            let seconds = player.currentTime().seconds
            if seconds.isFinite, seconds >= 0, player.currentItem?.status == .readyToPlay {
                let confirmed = Int64((seconds * 1000).rounded()) + (request.local?.offsetMs ?? 0)
                save(seconds, confirmed: max(0, confirmed))
            } else { save(nil) }
        } else if request.source.platform == "youtube" {
            web?.evaluateJavaScript("window.holoReady && window.holoPlayer.getPlayerState() > 0 ? window.holoPlayer.getCurrentTime() : null") { [weak self] result, _ in
                self?.save((result as? NSNumber)?.doubleValue)
            }
        } else {
            let position = latestBili.flatMap { Date().timeIntervalSince($0.1) < 3 ? $0.0 : nil }
            save(position)
        }
    }

    private func save(_ seconds: Double?, confirmed: Int64? = nil) {
        let observed = seconds.flatMap { $0.isFinite && $0 >= 0 && $0 <= 604800 ? Int64(($0 * 1000).rounded()) : nil }
        let exact = confirmed ?? (isLive ? nil : observed)
        request.activity.id.withCString { marked?($0, observed ?? -1, exact ?? -1, request.part) }
        playbackStatus.stringValue = exact == nil ? label("正在保存记点，回放中可核对", "正在儲存時間點，可在回放中核對", "Saving marker. Check the time in the replay.", "マーカーを保存中。アーカイブで時刻を確認できます") : label("正在保存当前播放位置", "正在儲存目前播放位置", "Saving playback position", "再生位置を保存中")
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        let host = message.frameInfo.securityOrigin.host
        if message.frameInfo.isMainFrame && host == "com.holobox.desktop", message.body as? String == "unavailable" {
            playbackStatus.stringValue = label("此内容暂无法内嵌，请在原站打开", "暫時無法嵌入播放，請在原始網站開啟", "Playback unavailable here. Open the original.", "埋め込み再生ができません。元のサイトで開いてください")
        }
        if !message.frameInfo.isMainFrame && ["player.bilibili.com", "www.bilibili.com"].contains(host),
           let number = message.body as? NSNumber {
            latestBili = (number.doubleValue, Date())
        }
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let url = action.request.url
        let host = url?.host
        if action.targetFrame?.isMainFrame == true {
            decisionHandler(host == "com.holobox.desktop" || url?.absoluteString == "about:blank" ? .allow : .cancel)
        } else {
            decisionHandler(["www.youtube.com", "www.bilibili.com", "player.bilibili.com"].contains(host) ||
                            url?.absoluteString == "about:blank" ? .allow : .cancel)
        }
    }
}

private final class WeakHandler: NSObject, WKScriptMessageHandler {
    weak var receiver: WKScriptMessageHandler?
    init(_ receiver: WKScriptMessageHandler) { self.receiver = receiver }
    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        receiver?.userContentController(userContentController, didReceive: message)
    }
}
