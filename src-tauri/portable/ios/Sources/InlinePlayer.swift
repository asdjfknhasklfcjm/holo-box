import Foundation
import Tauri
import UIKit
import WebKit

struct InlineVideoArgs: Decodable {
    let op: String
    let token: String
    let rect: [Double]?
    let html: String?
}

/// A separate, unprivileged view for the official iframe API. It never gets
/// Tauri's message handlers, permissions, files, app state, or feed text.
final class InlinePlayer: NSObject, WKNavigationDelegate {
    private var token: String?
    private var surface: WKWebView?

    private func remove() {
        surface?.stopLoading()
        surface?.removeFromSuperview()
        surface?.navigationDelegate = nil
        surface = nil
        token = nil
    }

    func dispatch(_ request: InlineVideoArgs, in root: WKWebView, reply: Invoke) {
        if request.op == "open" {
            guard let html = request.html, let id = Bundle.main.bundleIdentifier,
                  let base = URL(string: "https://" + id + "/") else {
                reply.reject("Invalid player request")
                return
            }
            remove()
            let config = WKWebViewConfiguration()
            config.allowsInlineMediaPlayback = true
            config.mediaTypesRequiringUserActionForPlayback = []
            config.websiteDataStore = .nonPersistent()
            let child = WKWebView(frame: .zero, configuration: config)
            child.navigationDelegate = self
            child.scrollView.contentInsetAdjustmentBehavior = .never
            child.scrollView.isScrollEnabled = false
            child.isOpaque = false
            child.backgroundColor = .black
            child.scrollView.backgroundColor = .black
            root.addSubview(child)
            surface = child
            token = request.token
            child.loadHTMLString(html, baseURL: base)
        }
        guard token == request.token, let player = surface else {
            reply.resolve(["ms": -1])
            return
        }
        if request.op == "close" {
            remove()
        } else if request.op == "position" {
            player.evaluateJavaScript("window.hbPosition ? window.hbPosition() : -1") { raw, _ in
                reply.resolve(["ms": (raw as? NSNumber)?.intValue ?? -1])
            }
            return
        } else if let rect = request.rect, rect.count == 4 {
            let bounds = root.bounds
            player.frame = CGRect(x: CGFloat(rect[0])*bounds.width,
                                  y: CGFloat(rect[1])*bounds.height,
                                  width: CGFloat(rect[2])*bounds.width,
                                  height: CGFloat(rect[3])*bounds.height).integral.intersection(bounds)
        }
        reply.resolve(["ms": -1])
    }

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
        let ownDocument = url?.scheme == "about" || url?.host == Bundle.main.bundleIdentifier
        decisionHandler(ownDocument ? .allow : .cancel)
    }
}
