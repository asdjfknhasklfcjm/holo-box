import UIKit
import XCTest

// Use Accessibility on the installed app. Do not add a test bridge or
// developer options to the production executable.
final class PhoneNavigationTests: XCTestCase {
    @MainActor
    func testNavigation() throws {
        continueAfterFailure = false
        let app = XCUIApplication(bundleIdentifier: "com.holobox.mobile")
        app.launchArguments = ["-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        if !simulatorSwiftPath.isEmpty {
            app.launchEnvironment["DYLD_FALLBACK_LIBRARY_PATH"] = simulatorSwiftPath
        }
        let device = XCUIDevice.shared
        device.orientation = .portrait
        defer { device.orientation = .portrait }

        func shot(_ name: String) {
            let image = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
            image.name = "iPhone-" + name
            image.lifetime = .keepAlways
            add(image)
        }
        func button(_ name: String) throws -> XCUIElement {
            // A WebKit button with aria-haspopup can be exposed as a
            // menu or popup button rather than XCUIElementTypeButton.
            let target = app.descendants(matching: .any).matching(
                NSPredicate(format: "label == %@ OR identifier == %@", name, name)
            ).firstMatch
            guard target.waitForExistence(timeout: 18) else {
                shot("missing-" + name.replacingOccurrences(of: " ", with: "-"))
                throw NSError(domain: "SmokeCheck", code: 1, userInfo: [NSLocalizedDescriptionKey:"Missing control " + name])
            }
            return target
        }
        func press(_ name: String) throws {
            try button(name).tap()
            // Wait past any route / sheet transition.
            Thread.sleep(forTimeInterval: 0.65)
        }
        app.launch()
        try press("Explore all activities")
        shot("home")
        try press("More")
        _ = try button("Calendar")
        shot("menu")
        try press("Calendar")
        try press("Next month")
        try press("Previous month")
        _ = try button("Today")
        shot("calendar")
        try press("More")
        try press("Settings")
        _ = try button("General")
        shot("settings")
        for direction in [UIDeviceOrientation.landscapeLeft, .landscapeRight] {
            device.orientation = direction
            Thread.sleep(forTimeInterval: 1.3)
            let more = try button("More")
            let general = try button("General")
            let screen = app.frame
            let edge = screen.width > 2 * screen.height ? min(screen.width * 0.07, 66) : 0
            shot(direction == .landscapeLeft ? "wide" : "opposite")
            XCTAssertGreaterThan(screen.width, screen.height)
            XCTAssertGreaterThanOrEqual(general.frame.minX, screen.minX + edge)
            XCTAssertLessThanOrEqual(more.frame.maxX, screen.maxX - edge)
            XCTAssertTrue(more.isHittable)
            if direction == .landscapeRight {
                try press("More")
                _ = try button("Calendar")
                shot("horizontalmenu")
                try press("Settings")
            }
        }
        device.orientation = .portrait
        Thread.sleep(forTimeInterval: 1)
        try press("More")
        try press("Members")
        _ = try button("More")
        shot("members")
        app.terminate()
        app.launch()
        _ = try button("More")
        XCTAssertFalse(app.buttons["Explore all activities"].exists)
        shot("return")
        try press("More")
        try press("Bookmarks")
        // "Videos" appears both in the category strip and the bottom bar.
        // Open the upper control even if the bottom bar comes first in AX.
        _ = try button("Videos")
        let videos = app.descendants(matching: .any).matching(
            NSPredicate(format: "label == %@", "Videos")
        ).allElementsBoundByIndex.filter { $0.isHittable }.min { $0.frame.minY < $1.frame.minY }
        try XCTUnwrap(videos).tap()
        Thread.sleep(forTimeInterval: 1)
        shot("library")
        for site in ["Bilibili", "YouTube"] {
            // A refreshed activity takes precedence over the cached bookmark
            // text. The public Bilibili sample is also in the built-in feed.
            let title = site == "Bilibili" ? "flower rhapsody" : "I VISITED "
            let sample = app.descendants(matching: .any).matching(
                NSPredicate(format: "label CONTAINS[c] %@ OR label CONTAINS[c] %@", site + " sample", title)
            ).firstMatch
            XCTAssertTrue(sample.waitForExistence(timeout: 10), "Missing the \(site) bookmark")
            sample.tap()
            let close = try button("Close player")
            XCTAssertTrue(close.isHittable, "Close button hidden behind the \(site) view")
            // External services can reject the CI network. Retain the actual
            // screen for inspection. Opening the shell alone is not playback.
            Thread.sleep(forTimeInterval: 9)
            shot(site)
            // One capture before the tap for autoplay and two after for
            // tap-to-play. Inspect the video's frames, not just the controls.
            Thread.sleep(forTimeInterval: 4)
            shot(site + "-ready")
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.40)).tap()
            Thread.sleep(forTimeInterval: 7)
            shot(site + "-played")
            Thread.sleep(forTimeInterval: 5)
            shot(site + "-later")
            try press("Close player")
            XCTAssertTrue(sample.waitForExistence(timeout: 10), "Did not return from \(site)")
        }
        try press("Shorts")
        let short = app.descendants(matching: .any).matching(
            NSPredicate(format: "label BEGINSWITH %@ OR label CONTAINS[c] %@", "Play Short ", "Short sample")
        ).firstMatch
        XCTAssertTrue(short.waitForExistence(timeout: 10), "Missing the saved Short")
        short.tap()
        _ = try button("Close player")
        Thread.sleep(forTimeInterval: 9)
        shot("Shorts")
        Thread.sleep(forTimeInterval: 5)
        shot("Shorts-later")
        let official = app.descendants(matching: .any).matching(
            NSPredicate(format: "label == %@", "Open YouTube here")
        ).firstMatch
        if !official.waitForExistence(timeout: 8) {
            try press("Close player")
            try press("Uploads")
            let upload = app.descendants(matching: .any).matching(
                NSPredicate(format: "label CONTAINS[c] %@ OR label CONTAINS[c] %@", "YouTube sample", "I VISITED ")
            ).firstMatch
            XCTAssertTrue(upload.waitForExistence(timeout: 10))
            upload.tap()
            _ = try button("Close player")
            Thread.sleep(forTimeInterval: 8)
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.40)).tap()
        }
        if official.waitForExistence(timeout: 14) && official.isHittable {
            official.tap()
            Thread.sleep(forTimeInterval: 8)
            shot("official")
        } else {
            try press("Close player")
        }
        app.terminate()
    }
}
