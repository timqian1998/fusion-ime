import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers
import XCTest
@testable import FusionInputMethod

/// M21: web page screenshots keep their pixels and lose their metadata.
final class WebsiteScreenshotTests: XCTestCase {
    func testStrippingKeepsThePixelsAndDropsMetadataChunks() throws {
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: scratch) }
        let url = scratch.appendingPathComponent("sample.png")

        let context = try XCTUnwrap(CGContext(data: nil, width: 6, height: 4, bitsPerComponent: 8, bytesPerRow: 0,
                                              space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        context.setFillColor(CGColor(red: 0.33, green: 0.29, blue: 0.72, alpha: 1))
        context.fill(CGRect(x: 0, y: 0, width: 3, height: 4))
        let image = try XCTUnwrap(context.makeImage())
        let destination = try XCTUnwrap(CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil))
        let properties: [CFString: Any] = [
            kCGImagePropertyPNGDictionary: [kCGImagePropertyPNGDescription: "private note",
                                            kCGImagePropertyPNGAuthor: "someone"],
            kCGImagePropertyDPIWidth: 144, kCGImagePropertyDPIHeight: 144,
        ]
        CGImageDestinationAddImage(destination, image, properties as CFDictionary)
        XCTAssertTrue(CGImageDestinationFinalize(destination))
        let before = try chunks(url)
        XCTAssertTrue(before.contains { ["tEXt", "iTXt", "zTXt", "eXIf", "pHYs"].contains($0) }, "\(before)")

        try Diagnostics.stripPNGMetadata(at: url)
        let after = try chunks(url)
        XCTAssertEqual(after.first, "IHDR")
        XCTAssertEqual(after.last, "IEND")
        XCTAssertTrue(Set(after).isSubset(of: ["IHDR", "PLTE", "tRNS", "sRGB", "IDAT", "IEND"]), "\(after)")
        XCTAssertFalse(try Data(contentsOf: url).range(of: Data("private note".utf8)) != nil)

        let source = try XCTUnwrap(CGImageSourceCreateWithURL(url as CFURL, nil))
        let decoded = try XCTUnwrap(CGImageSourceCreateImageAtIndex(source, 0, nil))
        XCTAssertEqual(decoded.width, 6)
        XCTAssertEqual(decoded.height, 4)
        XCTAssertEqual(pixels(decoded), pixels(image))

        try Data("not a png".utf8).write(to: url)
        XCTAssertThrowsError(try Diagnostics.stripPNGMetadata(at: url))
    }

    private func chunks(_ url: URL) throws -> [String] {
        let data = try Data(contentsOf: url)
        var offset = 8
        var types: [String] = []
        while offset + 8 <= data.count {
            let length = data[offset..<offset + 4].reduce(0) { $0 << 8 | Int($1) }
            types.append(String(decoding: data[offset + 4..<offset + 8], as: UTF8.self))
            offset += 12 + length
        }
        return types
    }

    private func pixels(_ image: CGImage) -> [UInt8] {
        var bytes = [UInt8](repeating: 0, count: image.width * image.height * 4)
        let context = CGContext(data: &bytes, width: image.width, height: image.height, bitsPerComponent: 8,
                                bytesPerRow: image.width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        context?.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        return bytes
    }
}
