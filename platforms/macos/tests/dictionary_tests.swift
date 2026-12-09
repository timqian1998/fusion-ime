import FusionKit
import XCTest
@testable import FusionInputMethod

final class DictionaryTests: XCTestCase {
    private typealias Location = InputMethodRuntime.DictionaryLocation
    private let manager = FileManager.default

    private func withLocations(_ run: (URL, Bundle, URL, URL) throws -> Void) throws {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"])
        let fixtures = URL(fileURLWithPath: path, isDirectory: true)
        let scratch = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        let app = scratch.appendingPathComponent("Test.app", isDirectory: true)
        let contents = app.appendingPathComponent("Contents", isDirectory: true)
        let resources = contents.appendingPathComponent("Resources", isDirectory: true)
        try manager.createDirectory(at: resources, withIntermediateDirectories: true)
        defer { try? manager.removeItem(at: scratch) }
        let plist = try PropertyListSerialization.data(fromPropertyList: ["CFBundlePackageType": "APPL"],
                                                       format: .xml, options: 0)
        try plist.write(to: contents.appendingPathComponent("Info.plist"))
        try Data(#"{"schemes":[]}"#.utf8).write(to: resources.appendingPathComponent("shuangpin_schemes.json"))

        let bundle = try XCTUnwrap(Bundle(url: app))
        let development = scratch.appendingPathComponent("development", isDirectory: true)
        let locations = Location.searchOrder(developmentHome: development.path, bundle: bundle, home: scratch)
        for location in locations {
            try manager.createDirectory(at: location.directory.deletingLastPathComponent(), withIntermediateDirectories: true)
            try manager.copyItem(at: fixtures, to: location.directory)
        }
        try run(scratch, bundle, development, fixtures)
    }

    private func runtime(_ scratch: URL, _ bundle: Bundle, _ locations: [Location],
                         log: @escaping (InputMethodRuntime.Failure) -> Void = { XCTFail("意外日志：\($0)") }) throws -> InputMethodRuntime {
        let settings = scratch.appendingPathComponent("support/settings.json")
        return try InputMethodRuntime(file: SettingsFile(url: settings), dictionaryLocations: locations,
                                      schemesURL: bundle.url(forResource: "shuangpin_schemes", withExtension: "json"), log: log)
    }

    private func query(_ keys: String, runtime: InputMethodRuntime) throws -> Composition {
        let session = try runtime.makeSession()
        let context = InputContext(before: "", allowLearning: false)
        let snapshots = try keys.unicodeScalars.map { try session.key(Key(character: $0), context: context) }
        return try XCTUnwrap(snapshots.last)
    }

    func testDevelopmentThenAppThenCache() throws {
        try withLocations { scratch, bundle, development, _ in
            let locations = Location.searchOrder(developmentHome: development.path, bundle: bundle, home: scratch)
            let developerRuntime = try runtime(scratch, bundle, locations)
            XCTAssertEqual(developerRuntime.dictionaryLocation?.source, .development)
            XCTAssertEqual(developerRuntime.dictionaryLocation?.directory, locations[0].directory)

            let withoutOverride = Location.searchOrder(developmentHome: nil, bundle: bundle, home: scratch)
            let appRuntime = try runtime(scratch, bundle, withoutOverride)
            XCTAssertEqual(appRuntime.dictionaryLocation?.source, .bundle)
            XCTAssertEqual(appRuntime.dictionaryLocation?.directory, locations[1].directory)
            XCTAssertTrue(try query("zhongguo", runtime: appRuntime).candidates.contains { $0.text == "中国" })

            try manager.moveItem(at: locations[0].directory, to: scratch.appendingPathComponent("previous-development"))
            XCTAssertEqual(try runtime(scratch, bundle, locations).dictionaryLocation?.source, .bundle)
        }
    }

    func testDamagedAppFallsBackToCacheThenRawInput() throws {
        try withLocations { scratch, bundle, _, _ in
            let locations = Location.searchOrder(developmentHome: nil, bundle: bundle, home: scratch)
            for location in locations {
                let chinese = location.directory.appendingPathComponent("zh_lexicon.dict")
                try Data("invalid".utf8).write(to: chinese, options: .atomic)
                if location.source == .bundle {
                    let cached = try runtime(scratch, bundle, locations)
                    XCTAssertEqual(cached.dictionaryLocation?.source, .cache)
                    XCTAssertEqual(cached.dictionaryLocation?.directory, locations[1].directory)
                    XCTAssertTrue(try query("zhongguo", runtime: cached).candidates.contains { $0.text == "中国" })
                }
            }
            var failures: [InputMethodRuntime.Failure] = []
            let unavailable = try runtime(scratch, bundle, locations) { failures.append($0) }
            XCTAssertNil(unavailable.dictionaryLocation)
            XCTAssertEqual(failures, [.dictionaryFormat])
            XCTAssertEqual(try query("zhongguo", runtime: unavailable).candidates.map(\.text), ["zhongguo"])
        }
    }

    func testMovingBundleKeepsPreviouslyMappedDictionariesReadable() throws {
        try withLocations { scratch, bundle, _, fixtures in
            let locations = Location.searchOrder(developmentHome: nil, bundle: bundle, home: scratch)
            let old = try runtime(scratch, bundle, locations)
            let app = bundle.bundleURL
            let previous = scratch.appendingPathComponent("previous.app", isDirectory: true)
            try manager.moveItem(at: app, to: previous)
            XCTAssertTrue(try query("zhongguo", runtime: old).candidates.contains { $0.text == "中国" })

            // Give the replacement Chinese-only fixtures. The old engine must
            // still find Japanese entries in its original memory mappings.
            let newDictionary = locations[0].directory
            try manager.createDirectory(at: newDictionary, withIntermediateDirectories: true)
            let catalog = "shuangpin_schemes.json"
            try manager.copyItem(at: previous.appendingPathComponent("Contents/Resources/\(catalog)"),
                                 to: newDictionary.deletingLastPathComponent().appendingPathComponent(catalog))
            let chinese = "zh_lexicon.dict"
            try manager.copyItem(at: fixtures.appendingPathComponent(chinese), to: newDictionary.appendingPathComponent(chinese))
            let replacement = try runtime(scratch, bundle, locations)
            XCTAssertEqual(replacement.dictionaryLocation?.source, .bundle)
            XCTAssertTrue(try query("nihongo", runtime: old).candidates.contains { $0.text == "日本語" })
            XCTAssertFalse(try query("nihongo", runtime: replacement).candidates.contains { $0.text == "日本語" })
        }
    }
}
