// Check the raster emitted by actool, not just the icon catalog in the source tree.
import AppKit
func pixels(_ path: String) -> [UInt8] {
    guard let image = NSImage(contentsOfFile: path),
          let cg = image.cgImage(forProposedRect: nil, context: nil, hints: nil),
          cg.width == 120, cg.height == 120 else { fatalError("Missing 120px launcher icon") }
    var sample = [UInt8](repeating: 0, count: 32 * 32 * 4)
    sample.withUnsafeMutableBytes { buffer in
        let context = CGContext(data: buffer.baseAddress, width: 32, height: 32, bitsPerComponent: 8,
            bytesPerRow: 128, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        context.interpolationQuality = .high
        context.draw(cg, in: CGRect(x: 0, y: 0, width: 32, height: 32))
    }
    return sample
}
let expected = pixels("src-tauri/icons/ios/AppIcon-60x60@2x.png")
let actual = pixels(CommandLine.arguments[1])
let difference = zip(expected, actual).reduce(0) { $0 + abs(Int($1.0) - Int($1.1)) }
guard difference < expected.count * 6 else {
    print("The packaged launcher icon differs from Holo Box")
    exit(1)
}
print("Verified Holo Box launcher icon")
