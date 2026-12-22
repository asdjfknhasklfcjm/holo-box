import AVFoundation
import Tauri
import UIKit
import Vision
import VisionKit

/// Read the QR payload as text. Do not ask the browser to interpret HB1 as
/// a custom URL, open scanned links, or send camera frames to the web view.
@available(iOS 16.0, *)
@MainActor
final class PairingScanner: NSObject, DataScannerViewControllerDelegate {
    private static var current: PairingScanner?
    private let reply: Invoke
    private var scanner: DataScannerViewController?
    private var finishing = false

    private init(_ reply: Invoke) { self.reply = reply }

    static func show(from presenter: UIViewController, reply: Invoke) {
        guard current == nil, presenter.presentedViewController == nil,
              DataScannerViewController.isSupported else {
            reply.resolve(["state": "unavailable"])
            return
        }
        let reader = PairingScanner(reply)
        current = reader
        Task { @MainActor in
            guard await AVCaptureDevice.requestAccess(for: .video) else {
                reader.finish("denied")
                return
            }
            guard presenter.viewIfLoaded?.window != nil,
                  presenter.presentedViewController == nil,
                  UIApplication.shared.applicationState != .background,
                  DataScannerViewController.isAvailable else {
                reader.finish("unavailable")
                return
            }
            reader.present(from: presenter)
        }
    }

    private func present(from presenter: UIViewController) {
        let reader = DataScannerViewController(
            recognizedDataTypes: [.barcode(symbologies: [.qr])],
            recognizesMultipleItems: false,
            isHighlightingEnabled: true
        )
        scanner = reader
        reader.delegate = self
        reader.navigationItem.title = "Holo Box"
        reader.navigationItem.leftBarButtonItem = UIBarButtonItem(
            barButtonSystemItem: .cancel, target: self, action: #selector(cancel)
        )
        let nav = UINavigationController(rootViewController: reader)
        nav.modalPresentationStyle = .fullScreen
        NotificationCenter.default.addObserver(self, selector: #selector(cancel),
            name: UIApplication.didEnterBackgroundNotification, object: nil)
        presenter.present(nav, animated: true) { [weak self] in
            guard let self = self, !self.finishing else { return }
            do { try reader.startScanning() }
            catch { self.finish("unavailable") }
        }
    }

    func dataScanner(_ scanner: DataScannerViewController, didAdd addedItems: [RecognizedItem],
                     allItems: [RecognizedItem]) {
        for item in addedItems {
            if case .barcode(let barcode) = item, let payload = barcode.payloadStringValue {
                guard payload.utf8.count <= 512 else { finish("scanned"); return }
                finish("scanned", code: payload)
                return
            }
        }
    }

    func dataScanner(_ scanner: DataScannerViewController,
                     becameUnavailableWithError error: DataScannerViewController.ScanningUnavailable) {
        finish("unavailable")
    }

    @objc private func cancel() { finish("cancel") }

    private func finish(_ state: String, code: String = "") {
        guard !finishing else { return }
        finishing = true
        NotificationCenter.default.removeObserver(self)
        scanner?.delegate = nil
        scanner?.stopScanning()
        let nav = scanner?.navigationController
        scanner = nil
        let done = {
            Self.current = nil
            self.reply.resolve(["state": state, "code": code])
        }
        if let nav = nav, nav.presentingViewController != nil {
            nav.dismiss(animated: UIApplication.shared.applicationState == .active, completion: done)
        } else {
            done()
        }
    }
}
