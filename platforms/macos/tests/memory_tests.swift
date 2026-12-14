import AppKit
import Carbon
import CFusionIME
import FusionKit
import XCTest
@testable import FusionInputMethod

final class MemoryTests: XCTestCase {
    private let context = InputContext(before: "", allowLearning: true)

    private var config: Settings {
        var settings = Settings()
        settings.scheme = "xiaohe"
        return settings
    }

    private func withScratch(_ run: (URL, URL) throws -> Void) throws {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"])
        let fixtures = URL(fileURLWithPath: path, isDirectory: true)
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: scratch) }
        try run(scratch, fixtures)
    }

    private func makeEngine(_ dictionary: URL) throws -> Engine {
        let engine = try Engine(settings: config)
        try engine.attachDictionaries(at: dictionary)
        return engine
    }

    private func query(_ session: Session) throws -> Composition {
        try session.clear()
        let snapshots = try "xnhe".unicodeScalars.map { try session.key(Key(character: $0), context: context) }
        return try XCTUnwrap(snapshots.last)
    }

    private func selectXiaoHe(_ session: Session, first: String = "笑") throws {
        let before = try query(session)
        let small = try XCTUnwrap(before.candidates.firstIndex { $0.text == first && $0.coveredKeys == 2 })
        let partial = try session.select(small, context: context)
        XCTAssertEqual(partial.selected, first)
        let he = try XCTUnwrap(partial.candidates.firstIndex { $0.text == "和" })
        XCTAssertEqual(try session.select(he, context: context).commit, first + "和")
    }

    func testMemoryReloadAndEngineSharing() throws {
        try withScratch { scratch, fixtures in
            let journal = scratch.appendingPathComponent("memory.log")
            let engine = try makeEngine(fixtures)
            try engine.setMemoryFile(journal)
            let otherSession = try engine.makeSession()
            let observer = try makeEngine(fixtures)
            try observer.setMemoryFile(journal)
            let base = try query(otherSession)
            XCTAssertFalse(FileManager.default.fileExists(atPath: journal.path))
            try selectXiaoHe(engine.makeSession())
            let learned = try query(otherSession)
            XCTAssertTrue(learned.candidates.prefix(3).contains { $0.text == "笑和" })
            XCTAssertNotEqual(learned.candidates, base.candidates)
            XCTAssertEqual(try query(observer.makeSession()).candidates, learned.candidates)
            let restored = try makeEngine(fixtures)
            try restored.setMemoryFile(journal)
            XCTAssertEqual(try query(restored.makeSession()).candidates, learned.candidates)
        }
    }

    func testIncognitoReadsExistingMemoryAndSkipsWrites() throws {
        try withScratch { scratch, fixtures in
            let journal = scratch.appendingPathComponent("memory.log")
            let engine = try makeEngine(fixtures)
            try engine.setMemoryFile(journal)
            var settings = config
            settings.incognito = true
            try engine.update(settings)
            let session = try engine.makeSession()
            let baseline = try query(session)
            try selectXiaoHe(session)
            XCTAssertTrue(try FileManager.default.contentsOfDirectory(atPath: scratch.path).isEmpty)
            XCTAssertEqual(try query(session).candidates, baseline.candidates)
            try engine.update(config)
            try selectXiaoHe(session)
            let saved = try Data(contentsOf: journal)
            try engine.update(settings)
            let learned = try query(session)
            let index = try XCTUnwrap(learned.candidates.prefix(3).firstIndex { $0.text == "笑和" })
            let digit = try XCTUnwrap(Unicode.Scalar(49 + index))
            let deletion = try session.key(Key(character: digit, modifiers: [.control, .shift]), context: context)
            XCTAssertTrue(deletion.handled)
            XCTAssertEqual(deletion.candidates, learned.candidates)
            let tsv = scratch.appendingPathComponent("private.tsv")
            XCTAssertEqual(try engine.exportMemoryReport(to: tsv).error?.code, UInt32(FUSION_IME_MEMORY_INCOGNITO))
            XCTAssertEqual(try engine.importMemoryReport(from: tsv).error?.code, UInt32(FUSION_IME_MEMORY_INCOGNITO))
            XCTAssertThrowsError(try engine.clearMemory())
            XCTAssertFalse(FileManager.default.fileExists(atPath: tsv.path))
            XCTAssertEqual(try Data(contentsOf: journal), saved)
        }
    }

    func testEngineWithoutMemoryFileKeepsLearningOnlyInMemory() throws {
        try withScratch { _, fixtures in
            let engine = try makeEngine(fixtures)
            let baseline = try query(engine.makeSession())
            try selectXiaoHe(engine.makeSession())
            XCTAssertTrue(try query(engine.makeSession()).candidates.prefix(3).contains { $0.text == "笑和" })
            let status = try engine.memoryStatus()
            XCTAssertFalse(status.fileAttached)
            XCTAssertFalse(try engine.maintainMemory())
            XCTAssertNil(status.lastError)
            XCTAssertNil(try engine.retryMemory())
            XCTAssertEqual(try query(makeEngine(fixtures).makeSession()).candidates, baseline.candidates)
        }
    }

    func testMaintenanceSkipsIncognitoAndLogsCompactionFailure() throws {
        try withScratch { scratch, fixtures in
            let catalog = scratch.appendingPathComponent("schemes.json")
            try Data(#"{"schemes":[]}"#.utf8).write(to: catalog)
            var failures: [InputMethodRuntime.Failure] = []
            let runtime = try InputMethodRuntime(file: SettingsFile(url: scratch.appendingPathComponent("settings.json")),
                                                 dictionary: fixtures, schemesURL: catalog, log: { failures.append($0) })
            XCTAssertFalse(try runtime.engine.maintainMemory())
            let journal = scratch.appendingPathComponent("memory.log")
            _ = try Diagnostics.growLearningJournal(journal, using: runtime.engine.makeSession())
            let saved = try Data(contentsOf: journal)
            var settings = Settings()
            settings.incognito = true
            runtime.save(settings)
            XCTAssertFalse(try runtime.engine.maintainMemory())
            runtime.maintainMemoryAtBoundary()
            XCTAssertEqual(try Data(contentsOf: journal), saved)
            XCTAssertTrue(failures.isEmpty)

            settings.incognito = false
            runtime.save(settings)
            let backup = scratch.appendingPathComponent("backup.log")
            try FileManager.default.moveItem(at: journal, to: backup)
            runtime.maintainMemoryAtBoundary()
            XCTAssertEqual(failures, [.memoryMaintenance])
            XCTAssertFalse(runtime.takeMemoryWarning())
            try FileManager.default.moveItem(at: backup, to: journal)
            runtime.maintainMemoryAtBoundary()
            XCTAssertLessThan(try Data(contentsOf: journal).count, saved.count)
        }
    }

    func testTerminationNotificationPublishesDueSnapshot() throws {
        try withScratch { scratch, fixtures in
            let catalog = scratch.appendingPathComponent("schemes.json")
            try Data(#"{"schemes":[]}"#.utf8).write(to: catalog)
            let runtime = try InputMethodRuntime(file: SettingsFile(url: scratch.appendingPathComponent("settings.json")),
                                                 dictionary: fixtures, schemesURL: catalog)
            let journal = scratch.appendingPathComponent("memory.log")
            let before = try Diagnostics.growLearningJournal(journal, using: runtime.engine.makeSession())
            let center = NotificationCenter()
            let application = NSApplication.shared
            let observer = runtime.observeTermination(of: application, center: center)
            defer { center.removeObserver(observer) }
            center.post(name: NSApplication.willTerminateNotification, object: application)
            XCTAssertLessThan(try Data(contentsOf: journal).count, before)
        }
    }

    func testRuntimeKeepsReadOnlyAndCorruptJournalPathsForRecovery() throws {
        try withScratch { scratch, fixtures in
            let support = InputMethodRuntime.supportDirectory(override: scratch.appendingPathComponent("support").path)
            XCTAssertEqual(support.deletingLastPathComponent().path, scratch.path)
            let file = SettingsFile(url: support.appendingPathComponent("settings.json"))
            let catalog = scratch.appendingPathComponent("schemes.json")
            try Data(#"{"schemes":[]}"#.utf8).write(to: catalog)
            var failures: [InputMethodRuntime.Failure] = []
            let runtime = try InputMethodRuntime(file: file, dictionary: fixtures, schemesURL: catalog, log: { failures.append($0) })
            XCTAssertTrue(FileManager.default.fileExists(atPath: support.path))
            XCTAssertTrue(failures.isEmpty)
            runtime.save(config)
            try selectXiaoHe(runtime.engine.makeSession())
            let journal = support.appendingPathComponent("memory.log")
            XCTAssertTrue(FileManager.default.fileExists(atPath: journal.path))

            let manager = FileManager.default
            let saved = try Data(contentsOf: journal)
            try manager.setAttributes([.posixPermissions: 0o400], ofItemAtPath: journal.path)
            let readOnly = try InputMethodRuntime(file: file, dictionary: fixtures, schemesURL: catalog, log: { failures.append($0) })
            XCTAssertTrue(failures.isEmpty)
            XCTAssertTrue(try XCTUnwrap(readOnly.memoryStatus).fileAttached)
            let session = try readOnly.makeSession()
            XCTAssertTrue(try query(session).candidates.contains { $0.text == "笑和" })
            try selectXiaoHe(session, first: "小")
            XCTAssertEqual(readOnly.memoryStatus?.lastError?.code, UInt32(FUSION_IME_MEMORY_PERMISSION_DENIED))
            XCTAssertEqual(try Data(contentsOf: journal), saved)
            try manager.setAttributes([.posixPermissions: 0o600], ofItemAtPath: journal.path)
            XCTAssertNil(try readOnly.engine.retryMemory())
            XCTAssertNotEqual(try Data(contentsOf: journal), saved)

            let corrupt = Data("invalid journal\n".utf8)
            try corrupt.write(to: journal)
            let damaged = try InputMethodRuntime(file: file, dictionary: fixtures, schemesURL: catalog, log: { failures.append($0) })
            XCTAssertEqual(failures, [.memoryFile])
            XCTAssertEqual(damaged.memoryStatus?.lastError?.code, UInt32(FUSION_IME_MEMORY_INVALID_JOURNAL))
            let damagedSession = try damaged.makeSession()
            try selectXiaoHe(damagedSession)
            XCTAssertTrue(try query(damagedSession).candidates.prefix(3).contains { $0.text == "笑和" })
            XCTAssertEqual(try Data(contentsOf: journal), corrupt)
            try manager.removeItem(at: journal)
            XCTAssertNil(try damaged.engine.retryMemory())
            XCTAssertTrue(try damaged.engine.memoryStatus().fileAttached)
            let reopened = try makeEngine(fixtures)
            try reopened.setMemoryFile(journal)
            XCTAssertTrue(try query(reopened.makeSession()).candidates.prefix(3).contains { $0.text == "笑和" })
        }
    }

    func testMemoryStatusNotificationAndAutomaticRetry() throws {
        try withScratch { scratch, fixtures in
            let manager = FileManager.default
            let journal = scratch.appendingPathComponent("memory.log")
            let engine = try makeEngine(fixtures)
            try engine.setMemoryFile(journal)
            let session = try engine.makeSession()
            _ = try session.takeMemoryStatusChanged()
            XCTAssertFalse(try session.takeMemoryStatusChanged())
            try manager.setAttributes([.posixPermissions: 0o500], ofItemAtPath: scratch.path)
            defer { try? manager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: scratch.path) }
            try selectXiaoHe(session)
            XCTAssertTrue(try session.takeMemoryStatusChanged())
            XCTAssertFalse(try session.takeMemoryStatusChanged())
            let failed = try engine.memoryStatus()
            XCTAssertEqual(failed.lastError?.code, UInt32(FUSION_IME_MEMORY_PERMISSION_DENIED))
            XCTAssertTrue(failed.fileAttached)
            XCTAssertGreaterThan(failed.unixMilliseconds, 0)
            XCTAssertGreaterThanOrEqual(failed.consecutiveFailures, 1)
            XCTAssertTrue(try query(session).candidates.prefix(3).contains { $0.text == "笑和" })
            XCTAssertFalse(manager.fileExists(atPath: journal.path))
            _ = try session.takeMemoryStatusChanged()

            try manager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: scratch.path)
            let deadline = ProcessInfo.processInfo.systemUptime + 3
            var recovered = false
            repeat {
                _ = try session.key(Key(.up))
                recovered = try session.takeMemoryStatusChanged() && engine.memoryStatus().lastError == nil
                if !recovered { Thread.sleep(forTimeInterval: 0.03) }
            } while !recovered && ProcessInfo.processInfo.systemUptime < deadline
            XCTAssertTrue(recovered)
            XCTAssertFalse(try session.takeMemoryStatusChanged())
            XCTAssertEqual(try engine.memoryStatus().consecutiveFailures, 0)
            let reopened = try makeEngine(fixtures)
            try reopened.setMemoryFile(journal)
            XCTAssertTrue(try query(reopened.makeSession()).candidates.prefix(3).contains { $0.text == "笑和" })
        }
    }

    func testDeleteOnSecondDisplayPageRemovesTheDisplayedUserWord() throws {
        try withScratch { scratch, fixtures in
            let writer = try makeEngine(fixtures)
            let journal = scratch.appendingPathComponent("memory.log")
            try writer.setMemoryFile(journal)
            try selectXiaoHe(writer.makeSession(), first: "小")

            // Import a stronger but older user word for the same keys. Both
            // candidates will be supplied by memory in the reader.
            let tsv = scratch.appendingPathComponent("seed.tsv")
            let timestamp = Date().timeIntervalSince1970 - 60
            let seed = [
                "# fusion-ime-memory-tsv\t1",
                "kind\tscheme\tkeys\ttext\treading\tcount\tlast_used_unix\tlanguage\tapp\torigins",
                "word\t\"xiaohe\"\t\"xnhe\"\t\"小河\"\t\"xiao he\"\t8\t\(timestamp)\t\"zh\"\t\t",
            ].joined(separator: "\n") + "\n"
            try Data(seed.utf8).write(to: tsv)
            try writer.importMemory(from: tsv)

            let englishOnly = scratch.appendingPathComponent("english", isDirectory: true)
            try FileManager.default.createDirectory(at: englishOnly, withIntermediateDirectories: false)
            try FileManager.default.copyItem(at: fixtures.appendingPathComponent("en_words.dict"),
                                             to: englishOnly.appendingPathComponent("en_words.dict"))
            let reader = try makeEngine(englishOnly)
            try reader.setMemoryFile(journal)
            let session = try reader.makeSession()
            let before = try query(session)
            let firstWord = try XCTUnwrap(before.candidates.first)
            let secondWord = try XCTUnwrap(before.candidates.dropFirst().first)
            let first = CandidateRenderer.layout(before, size: .medium, maxWidth: 80)
            let second = CandidateRenderer.layout(before, size: .medium, maxWidth: 80, subpage: 1)
            XCTAssertEqual(first.range, 0..<1)
            XCTAssertEqual(second.range, 1..<2)
            XCTAssertEqual(secondWord.text, "小河")
            XCTAssertTrue(before.candidates.contains { $0.text == "小和" })

            let modifiers: NSEvent.ModifierFlags = [.control, .shift]
            let event = try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: modifiers,
                                                      timestamp: 0, windowNumber: 0, context: nil, characters: "!",
                                                      charactersIgnoringModifiers: "!", isARepeat: false,
                                                      keyCode: UInt16(kVK_ANSI_1)))
            let key = try XCTUnwrap(Key(event: event))
            if case .ignore = try second.action(for: Key(character: "2", modifiers: [.control, .shift]), session: session) {
            } else {
                XCTFail("空号不能用于删除")
            }
            guard case let .session(translated, subpage) = try second.action(for: key, session: session) else {
                return XCTFail("候选删除键没有传给会话")
            }
            XCTAssertEqual(translated, Key(character: "2", modifiers: [.control, .shift]))
            XCTAssertEqual(subpage, 1)
            let after = try session.key(translated, context: context)
            XCTAssertTrue(after.handled)
            XCTAssertEqual(after.remaining, "xnhe")
            XCTAssertTrue(after.commit.isEmpty)
            XCTAssertTrue(after.candidates.contains { $0.text == firstWord.text })
            XCTAssertTrue(after.candidates.contains { $0.text == "小和" })
            XCTAssertFalse(after.candidates.contains { $0.text == secondWord.text })
            let diskReader = try makeEngine(englishOnly)
            try diskReader.setMemoryFile(journal)
            XCTAssertEqual(try query(diskReader.makeSession()).candidates, after.candidates)
        }
    }

    func testDictionaryMenuOperationsAndCancellation() throws {
        try withScratch { scratch, fixtures in
            let engine = try makeEngine(fixtures)
            let baseline = try query(engine.makeSession())
            let dialogs = RecordingMemoryDialogs()
            let export = scratch.appendingPathComponent("exports.tsv")
            XCTAssertTrue(MemoryPanels.exportFilename(on: Date()).range(
                of: #"^fusion-ime-\d{4}-\d{2}-\d{2}\.tsv$"#, options: .regularExpression
            ) != nil)
            try selectXiaoHe(engine.makeSession())
            XCTAssertFalse(MemoryCommand.export.run(engine: engine, dialogs: dialogs))
            XCTAssertFalse(MemoryCommand.import.run(engine: engine, dialogs: dialogs))
            XCTAssertFalse(MemoryCommand.clear.run(engine: engine, dialogs: dialogs))
            XCTAssertFalse(FileManager.default.fileExists(atPath: export.path))
            XCTAssertTrue(try query(engine.makeSession()).candidates.prefix(3).contains { $0.text == "笑和" })

            dialogs.exportURL = export
            XCTAssertFalse(MemoryCommand.export.run(engine: engine, dialogs: dialogs))
            XCTAssertTrue(try String(contentsOf: export, encoding: .utf8).contains("笑和"))
            dialogs.clearConfirmed = true
            XCTAssertTrue(MemoryCommand.clear.run(engine: engine, dialogs: dialogs))
            XCTAssertEqual(try query(engine.makeSession()).candidates, baseline.candidates)
            dialogs.importURL = export
            XCTAssertTrue(MemoryCommand.import.run(engine: engine, dialogs: dialogs))
            XCTAssertTrue(try XCTUnwrap(dialogs.lastTitle).hasPrefix("已导入词库。\n新增 "))
            XCTAssertTrue(try query(engine.makeSession()).candidates.prefix(3).contains { $0.text == "笑和" })
            dialogs.importURL = scratch.appendingPathComponent("invalid.tsv")
            try Data("invalid TSV".utf8).write(to: XCTUnwrap(dialogs.importURL))
            XCTAssertFalse(MemoryCommand.import.run(engine: engine, dialogs: dialogs))
            XCTAssertEqual(dialogs.lastTitle, "导入失败。第 1 行，词库文件的表头或版本不受支持。")
            XCTAssertNotNil(dialogs.lastDetail)
            XCTAssertTrue(try query(engine.makeSession()).candidates.prefix(3).contains { $0.text == "笑和" })
        }
    }

    func testImportExportReportsAndWindowsNotices() throws {
        try withScratch { scratch, fixtures in
            let engine = try makeEngine(fixtures)
            let header = "# fusion-ime-memory-tsv\t1\nkind\tscheme\tkeys\ttext\treading\tcount\tlast_used_unix\tlanguage\tapp\torigins\n"
            func row(_ app: String, _ time: Int) -> String {
                "app\t\t\t\t\t1\t\(time)\t\"zh\"\t\"\(app)\"\t\n"
            }
            let seed = scratch.appendingPathComponent("seed.tsv")
            try Data((header + row("existing", 1)).utf8).write(to: seed)
            let mixed = scratch.appendingPathComponent("mixed.tsv")
            try Data((header + "\nwrong column count\n" + row("existing", 2) + row("new", 3)).utf8).write(to: mixed)
            let dialogs = RecordingMemoryDialogs()
            dialogs.importURL = mixed
            XCTAssertEqual(try engine.importMemoryReport(from: seed).added, 1)
            let result = try engine.importMemoryReport(from: mixed)
            XCTAssertEqual(result.added, 1)
            XCTAssertEqual(result.merged, 1)
            XCTAssertEqual(result.skipped, 1)
            XCTAssertEqual(result.firstIssue?.code, UInt32(FUSION_IME_MEMORY_INVALID_ROW))
            XCTAssertEqual(result.firstIssue?.line, 4)
            XCTAssertNil(result.error)
            try engine.clearMemory()
            XCTAssertEqual(try engine.importMemoryReport(from: seed).added, 1)
            XCTAssertTrue(MemoryCommand.import.run(engine: engine, dialogs: dialogs))
            XCTAssertEqual(dialogs.lastTitle, "已导入词库。\n新增 1 条，合并 1 条，跳过 1 条。\n首处异常在第 4 行，词库记录格式不正确。")
            XCTAssertEqual(dialogs.lastDetail, "Expected ten tab-separated columns.")

            let export = scratch.appendingPathComponent("export.tsv")
            dialogs.exportURL = export
            XCTAssertFalse(MemoryCommand.export.run(engine: engine, dialogs: dialogs))
            XCTAssertEqual(dialogs.lastTitle, "已导出词库，共 2 条。")
            XCTAssertEqual(try String(contentsOf: export, encoding: .utf8).split(separator: "\n").count, 4)
            let journal = scratch.appendingPathComponent("memory.log")
            try engine.setMemoryFile(journal)
            dialogs.exportURL = journal
            XCTAssertFalse(MemoryCommand.export.run(engine: engine, dialogs: dialogs))
            XCTAssertEqual(dialogs.lastTitle, "导出失败。文件路径无效或为词库保留路径。")
        }
    }
}

final class RecordingMemoryDialogs: MemoryDialogs {
    var exportURL: URL?
    var importURL: URL?
    var clearConfirmed = false
    var lastTitle: String?
    var lastDetail: String?

    func exportLocation() -> URL? { exportURL }
    func importLocation() -> URL? { importURL }
    func confirmClear() -> Bool { clearConfirmed }
    func showResult(_ title: String, detail: String?) {
        lastTitle = title
        lastDetail = detail
    }
}
