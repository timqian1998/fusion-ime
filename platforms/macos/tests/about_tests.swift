import Foundation
import XCTest
@testable import FusionInputMethod

final class AboutTests: XCTestCase {
    func testTextShowsVersionEngineDictionaryAndLicense() {
        let text = AboutPanel.text(version: "版本 0.1.0（1）", engine: "1.2.3", dictionary: "词典已加载（App 内）")
        XCTAssertEqual(text, "版本 0.1.0（1）\n引擎 1.2.3\n词典已加载（App 内）\n\n本软件以 GPL-3.0-only 许可发布。")
    }

    func testDocumentsAppearOnlyWhenPackagedInOrder() throws {
        try withScratch { resources in
            XCTAssertTrue(AboutPanel.availableDocuments(in: nil).isEmpty)
            XCTAssertTrue(AboutPanel.availableDocuments(in: resources).isEmpty, "development builds have neither file")
            try Data("notices".utf8).write(to: resources.appendingPathComponent("THIRD_PARTY_NOTICES.md"))
            XCTAssertEqual(AboutPanel.availableDocuments(in: resources).map(\.title), ["第三方声明"])
            try Data("GPL".utf8).write(to: resources.appendingPathComponent("LICENSE"))
            XCTAssertEqual(AboutPanel.availableDocuments(in: resources).map(\.title), ["许可证", "第三方声明"])
        }
    }

    func testDocumentsOpenAsACopyOutsideTheBundle() throws {
        try withScratch { scratch in
            let resources = scratch.appendingPathComponent("Resources", isDirectory: true)
            try FileManager.default.createDirectory(at: resources, withIntermediateDirectories: false)
            let license = resources.appendingPathComponent("LICENSE")
            try Data("GPL".utf8).write(to: license)
            var opened: [URL] = []
            let copies = scratch.appendingPathComponent("copies", isDirectory: true)
            let copy = try XCTUnwrap(AboutPanel.openCopy(of: license, into: copies) { opened.append($0); return true })
            XCTAssertEqual(opened, [copy])
            XCTAssertEqual(copy.lastPathComponent, "LICENSE.txt", "TextEdit needs an extension")
            XCTAssertEqual(copy.deletingLastPathComponent().standardizedFileURL, copies.standardizedFileURL)
            try Data("edited".utf8).write(to: copy)
            XCTAssertEqual(try String(contentsOf: license, encoding: .utf8), "GPL", "the bundle stays untouched")
            // Opening again replaces the stale copy.
            XCTAssertNotNil(AboutPanel.openCopy(of: license, into: copies) { _ in true })
            XCTAssertEqual(try String(contentsOf: copy, encoding: .utf8), "GPL")
            XCTAssertNil(AboutPanel.openCopy(of: resources.appendingPathComponent("missing"), into: copies) { _ in true })
        }
    }

    private func withScratch(_ test: (URL) throws -> Void) throws {
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: scratch) }
        try test(scratch)
    }
}
