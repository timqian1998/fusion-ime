import Foundation
import FusionKit
import XCTest
@testable import KeyboardKit

final class PreferencesTests: XCTestCase {
    private func directory() throws -> URL {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("fusion-prefs-" + UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        addTeardownBlock { try FileManager.default.removeItem(at: root) }
        return root
    }

    func testGroupSettingsWinAndPreserveUnrecognizedFields() throws {
        let root = try directory()
        let app = AppPreferences(container: root.appendingPathComponent("group"))
        let local = root.appendingPathComponent("keyboard")
        let fallback = SettingsFile(url: local.appendingPathComponent("settings.json"))
        try fallback.save(Settings())
        let groupDirectory = try XCTUnwrap(app.directory)
        try FileManager.default.createDirectory(at: groupDirectory, withIntermediateDirectories: true)
        let url = groupDirectory.appendingPathComponent("settings.json")
        try Data("{\"future\":{\"keep\":true}}".utf8).write(to: url)
        var settings = try app.load()
        settings.scheme = "xiaohe"
        settings.japanese = false
        try app.save(settings)

        let keyboard = KeyboardPreferences(local: local) { root.appendingPathComponent("group") }
        let loaded = keyboard.load()
        XCTAssertEqual(loaded.source, .group)
        XCTAssertEqual(loaded.settings, settings)
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        XCTAssertEqual((json["future"] as? [String: Bool])?["keep"], true)
        XCTAssertEqual(try fallback.load(), Settings())
    }

    func testOldDefaultPunctuationFollowsTheNewDefaultUntilChosenAgain() throws {
        let root = try directory()
        let app = AppPreferences(container: root)
        let directory = try XCTUnwrap(app.directory)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let url = directory.appendingPathComponent("settings.json")
        let old = Data("{\"punctuation\":\"always_fullwidth\",\"scheme\":\"xiaohe\"}".utf8)
        try old.write(to: url)

        // The keyboard can only read the Group file, so reading alone has to settle it.
        let keyboard = KeyboardPreferences(local: nil) { root }
        for settings in [keyboard.load().settings, keyboard.load().settings, try app.load()] {
            XCTAssertEqual(settings.punctuation, .followLanguage)
            XCTAssertEqual(settings.scheme, "xiaohe")
        }
        XCTAssertEqual(try Data(contentsOf: url), old)

        var chosen = try app.load()
        chosen.punctuation = .alwaysFullwidth
        try app.save(chosen)
        XCTAssertEqual(try app.load().punctuation, .alwaysFullwidth)
        XCTAssertEqual(KeyboardPreferences(local: nil) { root }.load().settings.punctuation, .alwaysFullwidth)
    }

    func testKeyHapticsDefaultOffAndRoundTripThroughTheGroup() throws {
        let root = try directory()
        let app = AppPreferences(container: root)
        XCTAssertFalse(try app.loadKeyHaptics())
        try app.saveKeyHaptics(true)
        XCTAssertTrue(try AppPreferences(container: root).loadKeyHaptics())
        try app.saveKeyHaptics(false)
        XCTAssertFalse(try AppPreferences(container: root).loadKeyHaptics())
    }

    func testFuzzySectionsCoverExactlyTheSharedSettingsPairs() {
        let sections = FuzzySettings.sections
        XCTAssertEqual(sections.map(\.title), ["声母", "韵母", "hu 与 f 互通"])
        XCTAssertEqual(sections.map { $0.pairs.count }, [6, 5, 8])
        let pairs = sections.flatMap(\.pairs)
        XCTAssertEqual(pairs.count, 19)
        XCTAssertEqual(Set(pairs).count, 19)
        XCTAssertEqual(Set(pairs), Set(Settings.fuzzyGroups))
    }

    func testFuzzyPairEditsSaveInABIOrderAndPreserveOtherFields() throws {
        let root = try directory()
        let app = AppPreferences(container: root)
        let folder = try XCTUnwrap(app.directory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let url = folder.appendingPathComponent("settings.json")
        try Data(#"{"scheme":"xiaohe","fuzzy":["fu-hu","en-eng"],"future":{"keep":true}}"#.utf8).write(to: url)
        func storedFields() throws -> [String: Any] {
            try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        }

        var settings = try app.load()
        FuzzySettings.setEnabled(true, pairs: ["z-zh"], in: &settings)
        try app.save(settings)
        XCTAssertEqual(try storedFields()["fuzzy"] as? [String], ["z-zh", "en-eng", "fu-hu"])
        FuzzySettings.setEnabled(false, pairs: ["en-eng"], in: &settings)
        try app.save(settings)
        let json = try storedFields()
        XCTAssertEqual(json["fuzzy"] as? [String], ["z-zh", "fu-hu"])
        XCTAssertEqual(json["scheme"] as? String, "xiaohe")
        XCTAssertEqual(json["future"] as? [String: Bool], ["keep": true])
    }

    func testFuzzySectionActionsAndStatusIncludePreviouslyEnabledPairs() throws {
        let app = AppPreferences(container: try directory())
        var settings = try app.load()
        XCTAssertEqual(FuzzySettings.summary(settings.fuzzy), "关")
        settings.fuzzy = Settings.fuzzyGroups
        try app.save(settings)
        settings = try app.load()
        XCTAssertTrue(FuzzySettings.sections.allSatisfy { $0.actionTitle(in: settings.fuzzy) == "全关" })

        settings.fuzzy = ["z-zh", "in-ing", "fu-hu"]
        XCTAssertEqual(FuzzySettings.summary(settings.fuzzy), "已开 3 项")
        let finals = FuzzySettings.sections[1]
        XCTAssertEqual(finals.actionTitle(in: settings.fuzzy), "全开")
        FuzzySettings.setEnabled(true, pairs: finals.pairs, in: &settings)
        XCTAssertEqual(finals.actionTitle(in: settings.fuzzy), "全关")
        XCTAssertEqual(settings.fuzzy, ["z-zh"] + finals.pairs + ["fu-hu"])
        FuzzySettings.setEnabled(false, pairs: finals.pairs, in: &settings)
        XCTAssertEqual(finals.actionTitle(in: settings.fuzzy), "全开")
        XCTAssertEqual(settings.fuzzy, ["z-zh", "fu-hu"])
    }

    func testMissingAndInvalidGroupFallBackToLocalThenPhoneDefaults() throws {
        let root = try directory()
        let local = root.appendingPathComponent("keyboard")
        var group: URL?
        let keyboard = KeyboardPreferences(local: local) { group }
        XCTAssertEqual(keyboard.load().source, .default)
        XCTAssertTrue(keyboard.load().settings.predictAfterCommit)
        var settings = Settings()
        settings.scheme = "weiruan"
        let localFile = SettingsFile(url: local.appendingPathComponent("settings.json"))
        try localFile.save(settings)
        XCTAssertEqual(keyboard.load().source, .local)
        XCTAssertEqual(keyboard.load().settings, settings)

        group = root.appendingPathComponent("group")
        let app = AppPreferences(container: group)
        XCTAssertTrue(try app.load().predictAfterCommit)
        let groupDirectory = try XCTUnwrap(app.directory)
        try FileManager.default.createDirectory(at: groupDirectory, withIntermediateDirectories: true)
        try Data("invalid".utf8).write(to: groupDirectory.appendingPathComponent("settings.json"))
        XCTAssertEqual(keyboard.load().source, .local)
        try FileManager.default.removeItem(at: localFile.url)
        XCTAssertEqual(keyboard.load().source, .default)
    }

    func testUnchangedModificationTimeKeepsCachedSettings() throws {
        let group = try directory()
        let app = AppPreferences(container: group)
        let keyboard = KeyboardPreferences(local: nil) { group }
        try app.save(AppPreferences.defaults)
        let url = try XCTUnwrap(app.directory).appendingPathComponent("settings.json")
        let original = Date(timeIntervalSince1970: 1_800_000_000)
        try FileManager.default.setAttributes([.modificationDate: original], ofItemAtPath: url.path)
        XCTAssertEqual(keyboard.load().settings.scheme, "quanpin")

        var changed = AppPreferences.defaults
        changed.scheme = "xiaohe"
        try app.save(changed)
        try FileManager.default.setAttributes([.modificationDate: original], ofItemAtPath: url.path)
        XCTAssertEqual(keyboard.load().settings.scheme, "quanpin")
        try FileManager.default.setAttributes([.modificationDate: original.addingTimeInterval(1)], ofItemAtPath: url.path)
        XCTAssertEqual(keyboard.load().settings.scheme, "xiaohe")
    }

    func testClearIsAcknowledgedInKeyboardContainerOnlyAndSurvivesRestart() throws {
        let root = try directory()
        let local = root.appendingPathComponent("keyboard")
        let group = root.appendingPathComponent("group")
        try FileManager.default.createDirectory(at: local, withIntermediateDirectories: true)
        let app = AppPreferences(container: group)
        let first = try app.requestClear()
        var calls = 0
        let clear = { calls += 1; return true }
        let keyboard = KeyboardPreferences(local: local) { group }
        XCTAssertNil(try keyboard.processClear { false })
        XCTAssertEqual(try keyboard.processClear(clear), first)
        XCTAssertNil(try keyboard.processClear(clear))
        let restarted = KeyboardPreferences(local: local) { group }
        XCTAssertNil(try restarted.processClear(clear))

        let second = try app.requestClear()
        XCTAssertNotEqual(first, second)
        XCTAssertEqual(try restarted.processClear(clear), second)
        XCTAssertEqual(calls, 2)
        let sharedRequest = try XCTUnwrap(app.directory).appendingPathComponent("clear-memory-request")
        XCTAssertEqual(try String(contentsOf: sharedRequest, encoding: .utf8), second.uuidString)
    }

    func testClearDoesNotRepeatAfterAcknowledgementWriteIsRetried() throws {
        let root = try directory()
        let local = root.appendingPathComponent("keyboard")
        let marker = local.appendingPathComponent("clear-memory-handled")
        try FileManager.default.createDirectory(at: marker, withIntermediateDirectories: true)
        let app = AppPreferences(container: root)
        let request = try app.requestClear()
        let keyboard = KeyboardPreferences(local: local) { root }
        var calls = 0
        let clear = { calls += 1; return true }
        XCTAssertThrowsError(try keyboard.processClear(clear))
        try FileManager.default.removeItem(at: marker)
        XCTAssertEqual(try keyboard.processClear(clear), request)
        XCTAssertEqual(calls, 1)
    }

    func testConcurrentReadersHandleOneRequestOnce() throws {
        let root = try directory()
        let local = root.appendingPathComponent("keyboard")
        try FileManager.default.createDirectory(at: local, withIntermediateDirectories: true)
        try AppPreferences(container: root).requestClear()
        let lock = NSLock()
        var clears = 0
        var failures = 0
        DispatchQueue.concurrentPerform(iterations: 8) { _ in
            let keyboard = KeyboardPreferences(local: local) { root }
            do {
                try keyboard.processClear {
                    lock.withLock { clears += 1 }
                    return true
                }
            } catch {
                lock.withLock { failures += 1 }
            }
        }
        XCTAssertEqual(clears, 1)
        XCTAssertEqual(failures, 0)
    }

    func testAppearanceAppliesGroupSettingsAndClearsPrivateLearningInIncognito() throws {
        let root = try directory()
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"])
        let local = root.appendingPathComponent("keyboard")
        let group = root.appendingPathComponent("group")
        let app = AppPreferences(container: group)
        let typing = Typing(dictionary: URL(fileURLWithPath: path), directory: local, groupContainer: { group })
        XCTAssertTrue(typing.memoryAttached)
        let host = DiagnosticHost()
        for letter in "zhongguo ".unicodeScalars { typing.send(.key(Key(character: letter), 0), to: host) }
        typing.send(.finish, to: host)
        let memory = local.appendingPathComponent("memory.log")
        let learned = try Data(contentsOf: memory)
        var next = AppPreferences.defaults
        next.scheme = "xiaohe"
        next.incognito = true
        try app.save(next)
        let request = try app.requestClear()
        var acknowledged: [UUID] = []
        typing.prepareAppearance { XCTAssertEqual($0, .group) } cleared: { acknowledged.append($0) }
        XCTAssertEqual(typing.settings, next)
        XCTAssertEqual(acknowledged, [request])
        XCTAssertNotEqual(try Data(contentsOf: memory), learned)

        typing.prepareAppearance { XCTAssertEqual($0, .group) } cleared: { acknowledged.append($0) }
        XCTAssertEqual(acknowledged, [request])
        XCTAssertFalse(FileManager.default.fileExists(atPath: local.appendingPathComponent("settings.json").path))
    }
}
