import Foundation
import SafariServices
import Tauri
import UIKit
import WebKit

struct InlineVideoArgs: Decodable {
    let op: String
    let token: String
    let rect: [Double]?
    let html: String?
    let shorts: Bool?
    let destination: String?
    let embed: String?
    let identifier: String?
}

/// A separate, unprivileged view for the official iframe API. It never gets
/// Tauri's message handlers, permissions, files, app state, or feed text.
final class InlinePlayer: NSObject, WKNavigationDelegate, UIGestureRecognizerDelegate {
    private var token: String?
    private var surface: WKWebView?
    private var allowedHost = ""
    private var bilibili: URL?
    private var direct: URL?
    private var failed = false
    private var fallback: DispatchWorkItem?
    private var referrer = ""
    private weak var outer: WKWebView?

    // The WKWebView owns playback and receives its own touches. Observe only
    // complete one-finger vertical swipes. Never intercept a tap or scrubbing.
    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer,
                           shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
        true
    }

    @objc private func swiped(_ gesture: UIPanGestureRecognizer) {
        guard gesture.state == .ended, gesture.view === surface, let token = token else { return }
        let offset = gesture.translation(in: surface)
        let velocity = gesture.velocity(in: surface)
        guard abs(offset.y) > 62, abs(offset.y) > 2 * abs(offset.x),
              abs(velocity.y) > 55 || abs(offset.y) > 115 else { return }
        let step = offset.y < 0 ? 1 : -1
        // Parameters are supplied by the app, never by the remote iframe.
        outer?.callAsyncJavaScript(
            "window.dispatchEvent(new CustomEvent('hb-inline-swipe',{detail:{token,step}}));",
            arguments: ["token": token, "step": step], in: nil, in: .page,
            completionHandler: nil
        )
    }

    private func remove() {
        fallback?.cancel()
        fallback = nil
        direct = nil
        bilibili = nil
        failed = false
        surface?.stopLoading()
        surface?.removeFromSuperview()
        surface?.navigationDelegate = nil
        surface = nil
        outer = nil
        token = nil
    }

    func dispatch(_ request: InlineVideoArgs, in root: WKWebView, reply: Invoke) {
        if request.op == "watch" {
            // Open the official page only on demand, with its own browser UI
            // and no injected JavaScript, app credentials or automatic login.
            guard let raw = request.destination, let page = URL(string: raw),
                  page.scheme == "https", page.host == "www.youtube.com",
                  page.user == nil, page.password == nil, page.port == nil,
                  page.path == "/watch" || page.path.hasPrefix("/shorts/"),
                  let presenter = root.window?.rootViewController, presenter.presentedViewController == nil else {
                reply.reject("Cannot open YouTube")
                return
            }
            let browser = SFSafariViewController(url: page)
            browser.dismissButtonStyle = .close
            presenter.present(browser, animated: true)
            reply.resolve(["ms": -1])
            return
        }
        if request.op == "open" {
            guard let id = Bundle.main.bundleIdentifier?.lowercased(),
                  let base = URL(string: "https://" + id + "/") else {
                reply.reject("Invalid player request")
                return
            }
            remove()
            allowedHost = id
            referrer = base.absoluteString
            let config = WKWebViewConfiguration()
            config.allowsInlineMediaPlayback = true
            config.mediaTypesRequiringUserActionForPlayback = []
            config.websiteDataStore = .nonPersistent()
            // Ask WebKit for the ordinary full player. Bilibili can still
            // choose its mobile player, so allow that exact redirect too.
            if request.destination?.hasPrefix("https://player.bilibili.com/player.html?") == true {
                config.defaultWebpagePreferences.preferredContentMode = .desktop
            }
            let child = WKWebView(frame: .zero, configuration: config)
            child.navigationDelegate = self
            child.scrollView.contentInsetAdjustmentBehavior = .never
            child.scrollView.isScrollEnabled = false
            child.isOpaque = false
            child.backgroundColor = .black
            child.scrollView.backgroundColor = .black
            if request.shorts == true {
                let pan = UIPanGestureRecognizer(target: self, action: #selector(swiped(_:)))
                pan.minimumNumberOfTouches = 1
                pan.maximumNumberOfTouches = 1
                pan.cancelsTouchesInView = false
                pan.delaysTouchesBegan = false
                pan.delaysTouchesEnded = false
                pan.delegate = self
                child.addGestureRecognizer(pan)
                outer = root
            }
            // Keep the video outside WKWebView's private scrolling and compositing layers.
            (root.superview ?? root).addSubview(child)
            surface = child
            token = request.token
            if let raw = request.destination, let url = URL(string: raw), url.scheme == "https",
               (url.host == "player.bilibili.com" && url.path == "/player.html") ||
               (url.host == "www.bilibili.com" && url.path == "/blackboard/live/live-activity-player.html") {
                bilibili = url
                child.load(URLRequest(url: url, timeoutInterval: 20))
            } else if let html = request.html, let identifier = request.identifier,
                      let raw = request.embed, let url = URL(string: raw),
                      url.scheme == "https", url.host == "www.youtube.com", url.path.hasPrefix("/embed/") {
                // Sideloading changes the bundle ID. WebKit lowercases the host.
                // The iframe origin, base URL and navigation policy must agree.
                direct = url
                child.loadHTMLString(html.replacingOccurrences(of: "https%3A%2F%2F" + identifier,
                    with: "https%3A%2F%2F" + id).replacingOccurrences(of: "window.hbRetryIdentity", with: "true"), baseURL: base)
            } else {
                remove()
                reply.reject("Invalid video")
                return
            }
            watch(child)
        }
        guard token == request.token, let player = surface else {
            reply.resolve(["ms": -1])
            return
        }
        if request.op == "close" {
            remove()
        } else if request.op == "position" {
            if failed { reply.resolve(["ms": -2]); return }
            player.evaluateJavaScript("window.hbPosition ? window.hbPosition() : -1") { [weak self] raw, _ in
                let value = (raw as? NSNumber)?.intValue ?? -1
                if value == -1153, self?.surface === player, self?.direct != nil {
                    self?.recover(player)
                    reply.resolve(["ms": -1])
                    return
                }
                reply.resolve(["ms": value])
            }
            return
        } else if let rect = request.rect, rect.count == 4 {
            let bounds = root.bounds
            let frame = CGRect(x: CGFloat(rect[0])*bounds.width,
                                  y: CGFloat(rect[1])*bounds.height,
                                  width: CGFloat(rect[2])*bounds.width,
                                  height: CGFloat(rect[3])*bounds.height).integral.intersection(bounds)
            player.frame = root.convert(frame, to: player.superview)
        }
        reply.resolve(["ms": -1])
    }

    private func watch(_ view: WKWebView) {
        fallback?.cancel()
        let check = DispatchWorkItem { [weak self, weak view] in
            guard let self = self, let view = view, view === self.surface else { return }
            view.evaluateJavaScript("""
                typeof window.hbPosition === 'function' ?
                  (!!window.hbReady || window.hbPosition() <= -1000) : !!document.querySelector('video,iframe,canvas,.bpx-player-container')
                """) { [weak self, weak view] result, _ in
                guard let self = self, let view = view, view === self.surface else { return }
                if result as? Bool != true {
                    // A live room can be between broadcasts. Keep the official
                    // standby / status UI available if the player has started.
                    if self.bilibili?.host == "www.bilibili.com" {
                        view.evaluateJavaScript("!!document.body && document.body.innerText.trim().length > 0") { [weak self, weak view] visible, _ in
                            guard let self = self, let view = view, view === self.surface else { return }
                            if visible as? Bool != true { self.recover(view) }
                        }
                    } else {
                        self.recover(view)
                    }
                }
            }
        }
        fallback = check
        DispatchQueue.main.asyncAfter(deadline: .now() + 18, execute: check)
    }

    private func recover(_ view: WKWebView) {
        guard view === surface else { return }
        guard let endpoint = direct else { failed = true; return }
        direct = nil
        allowedHost = "www.youtube.com"
        var request = URLRequest(url: endpoint, timeoutInterval: 18)
        request.setValue(referrer, forHTTPHeaderField: "Referer")
        view.load(request)
        watch(view)
    }

    func webView(_ view: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        if (error as NSError).code != NSURLErrorCancelled { recover(view) }
    }
    func webView(_ view: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        if (error as NSError).code != NSURLErrorCancelled { recover(view) }
    }
    func webViewWebContentProcessDidTerminate(_ view: WKWebView) { recover(view) }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        // The app provides its own button to open the video on YouTube.
        if action.targetFrame?.isMainFrame == false {
            decisionHandler(action.request.url?.scheme == "https" || action.request.url?.scheme == "about" ? .allow : .cancel)
            return
        }
        if action.targetFrame == nil || action.navigationType != .other {
            if action.navigationType == .linkActivated, let url = action.request.url,
               url.scheme == "https", ["youtube.com","www.youtube.com","youtu.be","m.youtube.com"].contains(url.host ?? "") {
                UIApplication.shared.open(url)
            }
            decisionHandler(.cancel)
            return
        }
        let url = action.request.url
        if let initial = bilibili {
            // player.html navigates the main frame to the mobile wplayer on
            // iPhone. A blanket same-host rule silently cancels that handoff.
            guard let page = url, page.scheme == "https", page.user == nil, page.password == nil,
                  page.port == nil || page.port == 443 else {
                decisionHandler(.cancel)
                return
            }
            let same = page.host == initial.host && page.path == initial.path
            let mobile = initial.host == "player.bilibili.com" && page.host == "www.bilibili.com"
                && page.path == "/blackboard/webplayer/mbplayer.html"
            decisionHandler(same || mobile ? .allow : .cancel)
            return
        }
        let ownDocument = url?.scheme == "about" || (url?.scheme == "https" && url?.host?.lowercased() == allowedHost)
        decisionHandler(ownDocument ? .allow : .cancel)
    }
}
