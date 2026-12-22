import Foundation
import SwiftRs
import Tauri
import UIKit
import Network
import UserNotifications
import WebKit

private struct PermissionArgs: Decodable { let request: Bool }
private struct MessageArgs: Decodable { let key: String; let title: String; let body: String }
private struct ExportArgs: Decodable { let path: String }

private struct Reminder: Decodable {
    let key, title, body: String
    let at, expires: Int64
}
private struct Planned: Decodable { let rows: [Reminder] }

// Retain only opaque keys and times for deduplication after a cold launch,
// even when a user has already cleared the delivered notification.
private enum ReminderCenter {
    private static let slot = "holo.local.schedule.v1"
    private static let prefix = "hb.plan."
    private static var ledger: [String: [Int64]] {
        (UserDefaults.standard.dictionary(forKey: slot) as? [String: [Int64]]) ?? [:]
    }

    static func reached(_ key: String) -> Bool {
        guard key.hasPrefix("project:"), let pair = ledger[key], pair.count == 2 else { return false }
        let now = Int64(Date().timeIntervalSince1970)
        return pair[0] <= now && now < pair[1]
    }

    // Rust serializes updates. A repeated reconciliation leaves unchanged
    // timers alone, and removes cancelled or superseded requests by ID.
    @MainActor static func apply(_ rows: [Reminder]) async -> Bool {
        let center = UNUserNotificationCenter.current()
        let requests = await center.pendingNotificationRequests()
        let now = Int64(Date().timeIntervalSince1970)
        let previous = ledger
        var receipts = previous.filter { $0.value.count == 2 && $0.value[0] <= now && $0.value[1] > now }
        let ids = Set(rows.map { prefix + $0.key })
        var keep = [String: UNNotificationRequest]()
        var remove = [String]()
        for request in requests where request.identifier.hasPrefix(prefix) {
            if !ids.contains(request.identifier) {
                // An alarm being delivered this second belongs to the OS.
                if let t = request.content.userInfo["holo_at"] as? Int64, t <= now && t >= now - 1 { continue }
                remove.append(request.identifier)
            }
            else { keep[request.identifier] = request }
        }
        if !remove.isEmpty { center.removePendingNotificationRequests(withIdentifiers: remove) }
        var ok = true
        for row in rows where row.at > now && row.at < row.expires {
            let id = prefix + row.key
            if let current = keep[id], current.content.title == row.title, current.content.body == row.body,
               current.content.userInfo["holo_at"] as? Int64 == row.at {
                receipts[row.key] = [row.at, row.expires]
                continue
            }
            // Remove the previous text even if scheduling a more private replacement fails.
            if keep[id] != nil { center.removePendingNotificationRequests(withIdentifiers: [id]) }
            let date = Date(timeIntervalSince1970: TimeInterval(row.at))
            guard date > Date() else { continue }
            var calendar = Calendar(identifier: .gregorian)
            calendar.timeZone = TimeZone(secondsFromGMT: 0)!
            let components = calendar.dateComponents([.timeZone, .year, .month, .day, .hour, .minute, .second], from: date)
            let trigger = UNCalendarNotificationTrigger(dateMatching: components, repeats: false)
            let content = UNMutableNotificationContent()
            content.title = row.title
            content.body = row.body
            content.sound = .default
            content.userInfo = ["holo_key": row.key, "holo_at": row.at]
            do {
                try await center.add(UNNotificationRequest(identifier: id, content: content, trigger: trigger))
                receipts[row.key] = [row.at, row.expires]
            } catch { ok = false }
        }
        if previous != receipts { UserDefaults.standard.set(receipts, forKey: slot) }
        return ok
    }
}

// Keep taps until the main webview has subscribed, including cold launches.
final class HoloPortablePlugin: Plugin, UNUserNotificationCenterDelegate {
    private weak var web: WKWebView?
    private let inlinePlayer = InlinePlayer()
    @objc public func scanLinkCode(_ invoke: Invoke) {
        DispatchQueue.main.async {
            guard #available(iOS 16.0, *), let presenter = self.web?.window?.rootViewController else {
                invoke.resolve(["state": "unavailable"])
                return
            }
            PairingScanner.show(from: presenter, reply: invoke)
        }
    }
    private let monitor = NWPathMonitor()
    private var metered = true
    private var active = true
    private var budgetReply: Invoke?
    private var lastReport: [Bool]?

    @objc private func becameActive() {
        active = true
        reportBudget()
    }
    @objc private func enteredBackground() {
        active = false
        reportBudget()
    }
    private func reportBudget() {
        guard let pending = budgetReply, [active, metered] != lastReport else { return }
        budgetReply = nil
        lastReport = [active, metered]
        pending.resolve(["active": active, "metered": metered])
    }
    @objc public func takeBudget(_ invoke: Invoke) {
        DispatchQueue.main.async {
            self.budgetReply?.resolve(["active": self.active, "metered": self.metered])
            self.budgetReply = invoke
            self.reportBudget()
        }
    }
    deinit {
        NotificationCenter.default.removeObserver(self)
        monitor.cancel()
    }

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
        NotificationCenter.default.addObserver(self, selector: #selector(enteredBackground), name: UIApplication.didEnterBackgroundNotification, object: nil)
        NotificationCenter.default.addObserver(self, selector: #selector(becameActive), name: UIApplication.didBecomeActiveNotification, object: nil)
        monitor.pathUpdateHandler = { [weak self] path in
            self?.metered = path.isExpensive || path.isConstrained || path.status != .satisfied
            self?.reportBudget()
        }
        monitor.start(queue: .main)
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

    @objc public func planReminders(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(Planned.self)
        Task { @MainActor in
            let ok = await ReminderCenter.apply(args.rows)
            invoke.resolve(["ok": ok])
        }
    }

    @objc public func deliver(_ invoke: Invoke) throws {
        let args = try invoke.parseArgs(MessageArgs.self)
        if ReminderCenter.reached(args.key) {
            invoke.resolve(["ok": true])
            return
        }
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
