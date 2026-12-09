import Foundation
import ImageIO
import XCTest

/// M16: the bundle uses the shared 融 icons from assets/icon (T50).
final class BundleIconTests: XCTestCase {
    private let repository = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

    func testInfoPlistPointsAtTheSharedIcons() throws {
        let data = try Data(contentsOf: repository.appendingPathComponent("platforms/macos/bundle/Info.plist"))
        let plist = try XCTUnwrap(PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any])
        XCTAssertEqual(plist["CFBundleIconFile"] as? String, "fusion.icns")
        XCTAssertEqual(plist["tsInputMethodIconFileKey"] as? String, "fusion-template.tiff")
        XCTAssertEqual(plist["TISIconIsTemplate"] as? Bool, true)
        let modes = try XCTUnwrap((plist["ComponentInputModeDict"] as? [String: Any])?["tsInputModeListKey"] as? [String: Any])
        XCTAssertFalse(modes.isEmpty)
        for case let (id, mode as [String: Any]) in modes {
            XCTAssertEqual(mode["tsInputModeMenuIconFileKey"] as? String, "fusion-template.tiff", id)
            XCTAssertEqual(mode["tsInputModePaletteIconFileKey"] as? String, "fusion-template.tiff", id)
        }
        XCTAssertTrue(FileManager.default.fileExists(atPath: repository.appendingPathComponent("assets/icon/fusion.icns").path))
    }

    func testTemplateImagesAreBlackWithAlphaAtBothScales() throws {
        for (name, size) in [("fusion-template.png", 16), ("fusion-template@2x.png", 32)] {
            let url = repository.appendingPathComponent("assets/icon/\(name)")
            let source = try XCTUnwrap(CGImageSourceCreateWithURL(url as CFURL, nil), name)
            let image = try XCTUnwrap(CGImageSourceCreateImageAtIndex(source, 0, nil), name)
            XCTAssertEqual(image.width, size, name)
            XCTAssertEqual(image.height, size, name)
            XCTAssertTrue([.premultipliedLast, .last, .premultipliedFirst, .first].contains(image.alphaInfo), name)

            // Template images must carry their shape in alpha only.
            var pixels = [UInt8](repeating: 0, count: size * size * 4)
            let context = try XCTUnwrap(CGContext(data: &pixels, width: size, height: size, bitsPerComponent: 8,
                                                  bytesPerRow: size * 4, space: CGColorSpaceCreateDeviceRGB(),
                                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
            context.draw(image, in: CGRect(x: 0, y: 0, width: size, height: size))
            var opaque = 0, clear = 0
            for index in stride(from: 0, to: pixels.count, by: 4) {
                XCTAssertEqual(pixels[index] | pixels[index + 1] | pixels[index + 2], 0, "\(name) is not black")
                if pixels[index + 3] == 255 { opaque += 1 }
                if pixels[index + 3] == 0 { clear += 1 }
            }
            XCTAssertGreaterThan(opaque, size * size / 4, "\(name) has a solid plate")
            XCTAssertGreaterThan(clear, 0, "\(name) has a cut-out glyph or margin")
        }
    }
}
