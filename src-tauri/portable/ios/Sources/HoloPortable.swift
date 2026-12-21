import Foundation
import SwiftRs
import Tauri
import UIKit
import UserNotifications
import WebKit

private struct PermissionArgs: Decodable { let request: Bool }
private struct MessageArgs: Decodable { let key: String; let title: String; let body: String }
private struct ExportArgs: Decodable { let path: String }

// Keep taps until the main webview has subscribed, including cold launches.
final class HoloPortablePlugin: Plugin, UNUserNotificationCenterDelegate {
    private weak var web: WKWebView?
    private let inlinePlayer = InlinePlayer()

    @objc public func inlineVideo(_ invoke: Invoke) throws {
        let request = try invoke.parseArgs(InlineVideoArgs.self)
        DispatchQueue.main.async {
            guard let root = self.web else { invoke.reject("No view"); return }
            self.inlinePlayer.dispatch(request, in: root, reply: invoke)
        }
    }
    private var pending: [String] = []
    private var receiver: Invoke?

    override init() {
        super.init()
        UNUserNotificationCenter.current().delegate = self
    }

    override func load(webview: WKWebView) {
        web = webview
        webview.scrollView.contentInsetAdjustmentBehavior = .never
        webview.scrollView.bounces = false
        UNUserNotificationCenter.current().delegate = self
    }

    @objc public func permission(_ invoke: Invoke) throws {
        let prompt = try invoke.parseArgs(PermissionArgs.self).request
        let center = UNUserNotificationCenter.current()
        center.getNotificationSettings { settings in
            switch settings.authorizationStatus {
            case .authorized, .provisional, .ephemeral:
                invoke.resolve(["state": 2])
            case .notDetermined where prompt:
                center.requestAuthorization(options: [.alert, .badge, .sound]) { granted, error in
                    if error != nil { invoke.reject("Notification permission unavailable"); return }
                    invoke.resolve(["state": granted ? 2 : 1])
                }
            case .notDetermined:
                invoke.resolve(["state": 0])
            default:
                invoke.resolve(["state": 1])
            }
        }
    }

    @objc public func deliver(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(MessageArgs.self)
        let content = UNMutableNotificationContent()
        content.title = args.title
        content.body = args.body
        content.sound = .default
        content.userInfo = ["holo_key": args.key]
        let request = UNNotificationRequest(identifier: "hb." + args.key, content: content, trigger: nil)
        UNUserNotificationCenter.current().add(request) { error in
            invoke.resolve(["ok": error == nil])
        }
    }

    @objc public func takeAction(_ invoke: Invoke) {
        DispatchQueue.main.async {
            self.receiver?.resolve(["key": ""])
            self.receiver = invoke
            self.flush()
        }
    }

    private func flush() {
        if let target = receiver, !pending.isEmpty {
            receiver = nil
            target.resolve(["key": pending.removeFirst()])
        }
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter,
                                willPresent notification: UNNotification,
                                withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void) {
        completionHandler([.banner, .list, .sound])
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter,
                                didReceive response: UNNotificationResponse,
                                withCompletionHandler completionHandler: @escaping () -> Void) {
        if response.actionIdentifier == UNNotificationDefaultActionIdentifier,
           let key = response.notification.request.content.userInfo["holo_key"] as? String {
            DispatchQueue.main.async {
                self.pending.append(key)
                self.flush()
            }
        }
        completionHandler()
    }

    @objc public func notificationSettings(_ invoke: Invoke) {
        DispatchQueue.main.async {
            let value: String
            if #available(iOS 16.0, *) { value = UIApplication.openNotificationSettingsURLString }
            else { value = UIApplication.openSettingsURLString }
            guard let url = URL(string: value) else { invoke.resolve(["ok": false]); return }
            UIApplication.shared.open(url, options: [:]) { ok in invoke.resolve(["ok": ok]) }
        }
    }

    @objc public func exportFile(_ invoke: Invoke) throws {
        let url = URL(fileURLWithPath: try invoke.parseArgs(ExportArgs.self).path)
        DispatchQueue.main.async {
            guard let root = self.web?.window?.rootViewController, root.presentedViewController == nil,
                  FileManager.default.isReadableFile(atPath: url.path) else {
                invoke.reject("Unable to share this file")
                return
            }
            let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
            if let popover = sheet.popoverPresentationController {
                popover.sourceView = root.view
                let bounds = root.view.bounds
                popover.sourceRect = CGRect(x: bounds.midX, y: bounds.maxY - 48, width: 1, height: 1)
            }
            sheet.completionWithItemsHandler = { _, ok, _, error in
                if error != nil { invoke.reject("Unable to share this file"); return }
                invoke.resolve(["ok": ok])
            }
            root.present(sheet, animated: true)
        }
    }
}

@_cdecl("init_plugin_holo_portable")
public func initPlugin() -> Plugin { HoloPortablePlugin() }
