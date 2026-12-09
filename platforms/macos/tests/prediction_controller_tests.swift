import AppKit
import Carbon
import CFusionIME
import FusionKit
import InputMethodKit
import XCTest
@testable import FusionInputMethod

final class PredictionControllerTests: XCTestCase {
    func testAngleBracketPagingMatchesArrowsAcrossSubpagesAndBoundaries() throws {
        struct DisplayedPage: Equatable {
            let composition: Composition
            let subpage: Int
            let range: Range<Int>
        }

        try withController { controller, host in
            controller.secureInputEnabled = { false }
            controller.makePanel = { CandidatePanel(visibleFrame: { _ in CGRect(x: 0, y: 0, width: 228, height: 768) }) }
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            var settings = runtime.settings
            settings.candidateSize = .extraLarge
            runtime.save(settings)

            func layout() throws -> CandidateLayout { try XCTUnwrap(controller.panel?.visibleLayout) }

            func walk(previous: String, next: String, modifiers: NSEvent.ModifierFlags) throws -> [DisplayedPage] {
                try type("nihongo", controller, host)
                let marks = host.markUpdates
                let previousCode = modifiers.isEmpty ? kVK_LeftArrow : kVK_ANSI_Comma
                let nextCode = modifiers.isEmpty ? kVK_RightArrow : kVK_ANSI_Period
                func current() throws -> DisplayedPage {
                    let composition = try XCTUnwrap(controller.panel?.visibleComposition)
                    let layout = try layout()
                    XCTAssertEqual(host.text, "nihongo")
                    XCTAssertEqual(host.markedRange(), NSRange(location: 0, length: 7))
                    XCTAssertEqual(host.markUpdates, marks)
                    XCTAssertTrue(host.insertionRanges.isEmpty)
                    return DisplayedPage(composition: composition, subpage: layout.subpage, range: layout.range)
                }
                func press(_ characters: String, keyCode: Int) throws -> DisplayedPage {
                    XCTAssertTrue(try key(characters, controller, host, modifiers: modifiers, keyCode: UInt16(keyCode)))
                    return try current()
                }

                let first = try current()
                XCTAssertGreaterThan(try layout().subpageCount, 1)
                XCTAssertEqual(try press(previous, keyCode: previousCode), first)
                var pages = [first]
                while try layout().hasNext {
                    let layout = try layout()
                    let step = try press(next, keyCode: nextCode)
                    if layout.subpage + 1 < layout.subpageCount {
                        XCTAssertEqual(step.composition.page, layout.page)
                        XCTAssertEqual(step.subpage, layout.subpage + 1)
                    } else {
                        XCTAssertEqual(step.composition.page.index, layout.page.index + 1)
                        XCTAssertEqual(step.subpage, 0)
                    }
                    guard !pages.contains(step) else {
                        XCTFail("下一页键没有继续翻页")
                        break
                    }
                    pages.append(step)
                }
                let last = try XCTUnwrap(pages.last)
                XCTAssertGreaterThan(last.composition.page.index, first.composition.page.index)
                XCTAssertEqual(try press(next, keyCode: nextCode), last)
                for page in pages.dropLast().reversed() {
                    XCTAssertEqual(try press(previous, keyCode: previousCode), page)
                }
                XCTAssertEqual(try press(previous, keyCode: previousCode), first)
                XCTAssertTrue(try key("\u{1b}", controller, host))
                return pages
            }

            let arrowPages = try walk(previous: "\u{f702}", next: "\u{f703}", modifiers: [])
            let bracketPages = try walk(previous: "<", next: ">", modifiers: .shift)
            XCTAssertEqual(bracketPages, arrowPages)

            try type("nihongo", controller, host)
            for modifier: KeyModifiers in [.control, .option, .command] {
                let shortcut = Key(character: ">", modifiers: [.shift, modifier])
                guard case let .session(translated, 0) = try layout().action(for: shortcut) else {
                    return XCTFail("带修饰键的尖括号被当成翻页键")
                }
                XCTAssertEqual(translated, shortcut)
            }
            XCTAssertTrue(try key(">", controller, host, keyCode: UInt16(kVK_ANSI_Period)))
            XCTAssertEqual(try layout().subpage, 1)
            XCTAssertTrue(try key("\u{1b}", controller, host))
        }
    }

    func testAngleBracketsWithoutCandidateLayoutStillPageDuringComposition() throws {
        try withController { controller, host in
            controller.secureInputEnabled = { false }
            var screen: CGRect?
            controller.makePanel = { CandidatePanel(visibleFrame: { _ in screen }) }
            try type("nihongo", controller, host)
            XCTAssertNil(controller.panel?.visibleLayout)
            screen = CGRect(x: 0, y: 0, width: 1024, height: 768)
            XCTAssertTrue(try key(">", controller, host, modifiers: .shift, keyCode: UInt16(kVK_ANSI_Period)))
            XCTAssertEqual(controller.panel?.visibleLayout?.page.index, 1)
            XCTAssertEqual(host.text, "nihongo")
            XCTAssertTrue(host.insertionRanges.isEmpty)
        }
    }

    func testAngleBracketsRetainPunctuationAndEnglishPassthrough() throws {
        try withController { controller, idleHost in
            controller.secureInputEnabled = { false }
            controller.makePanel = { CandidatePanel(visibleFrame: { _ in CGRect(x: 0, y: 0, width: 1024, height: 768) }) }
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            // English passthrough of <> is the follow-language behaviour.
            var followLanguage = runtime.settings
            followLanguage.punctuation = .followLanguage
            runtime.save(followLanguage)
            func bracket(_ characters: String, in host: RecordingClient) throws -> Bool {
                try key(characters, controller, host, modifiers: .shift,
                        keyCode: UInt16(characters == "<" ? kVK_ANSI_Comma : kVK_ANSI_Period))
            }

            XCTAssertTrue(try bracket("<", in: idleHost))
            XCTAssertTrue(try bracket(">", in: idleHost))
            XCTAssertEqual(idleHost.text, "《》")
            idleHost.insertText("abc", replacementRange: NSRange(location: NSNotFound, length: 0))
            XCTAssertTrue(try bracket("<", in: idleHost))
            XCTAssertTrue(try bracket(">", in: idleHost))
            XCTAssertEqual(idleHost.text, "《》abc<>")

            let host = RecordingClient()
            for (input, output) in [("<", "《"), (">", "》")] {
                try type("women ", controller, host)
                XCTAssertEqual(controller.panel?.visibleComposition?.isPredicting, true)
                let text = host.text
                let marks = host.markUpdates
                XCTAssertTrue(try bracket(input, in: host))
                XCTAssertEqual(host.text, text + output)
                XCTAssertEqual(host.markUpdates, marks)
                XCTAssertNil(controller.panel?.visibleLayout)
                XCTAssertFalse(try key("1", controller, host))
            }

            let text = host.text
            try type("women,women.", controller, host)
            XCTAssertEqual(host.text, text + "我们，我们。")

            var settings = runtime.settings
            settings.englishMode = true
            runtime.save(settings)
            let insertions = host.insertionRanges.count
            XCTAssertFalse(try bracket("<", in: host))
            XCTAssertFalse(try bracket(">", in: host))
            XCTAssertEqual(host.insertionRanges.count, insertions)
        }
    }

    func testCompositionKeepsEarlierLettersWhenClientIdentifierChangesEveryCall() throws {
        try withController { controller, host in
            controller.secureInputEnabled = { false }
            controller.makePanel = { CandidatePanel(visibleFrame: { _ in CGRect(x: 0, y: 0, width: 1024, height: 768) }) }
            XCTAssertNotEqual(host.uniqueClientIdentifierString(), host.uniqueClientIdentifierString())

            try type("f", controller, host)
            XCTAssertEqual(host.text, "f")
            try type("u", controller, host)
            XCTAssertEqual(host.text, "fu")
            XCTAssertEqual(host.markedRange(), NSRange(location: 0, length: 2))
            XCTAssertEqual(controller.panel?.visibleComposition?.remaining, "fu")

            try type("women", controller, host)
            XCTAssertEqual(host.text, "fuwomen")
            XCTAssertEqual(host.markedRange(), NSRange(location: 0, length: 7))
            XCTAssertEqual(controller.panel?.visibleComposition?.remaining, "fuwomen")
            XCTAssertTrue(host.insertionRanges.isEmpty)

            XCTAssertTrue(try key("\u{8}", controller, host, keyCode: UInt16(kVK_Delete)))
            XCTAssertEqual(host.text, "fuwome")
            XCTAssertEqual(controller.panel?.visibleComposition?.remaining, "fuwome")
        }
    }

    func testCommitAndFocusChangesWhenClientIdentifierChangesEveryCall() throws {
        try withController { controller, host in
            controller.secureInputEnabled = { false }
            controller.makePanel = { CandidatePanel(visibleFrame: { _ in CGRect(x: 0, y: 0, width: 1024, height: 768) }) }
            try type("women", controller, host)
            XCTAssertEqual(host.markedRange(), NSRange(location: 0, length: 5))
            XCTAssertFalse(controller.panel?.visibleComposition?.candidates.isEmpty ?? true)
            XCTAssertTrue(try key(" ", controller, host, keyCode: UInt16(kVK_Space)))
            XCTAssertEqual(host.text, "我们")
            XCTAssertEqual(host.markedRange().location, NSNotFound)

            // Leaving the field still finishes the composition with its keys.
            try type("ta", controller, host)
            XCTAssertEqual(host.text, "我们ta")
            controller.deactivateServer(host)
            XCTAssertEqual(host.text, "我们ta")
            XCTAssertEqual(host.markedRange().location, NSNotFound)
            XCTAssertNil(controller.panel?.visibleComposition)

            // Coming back starts a fresh composition.
            controller.activateServer(host)
            try type("men", controller, host)
            XCTAssertEqual(host.text, "我们tamen")
            XCTAssertEqual(host.markedRange(), NSRange(location: 4, length: 3))
            XCTAssertEqual(controller.panel?.visibleComposition?.remaining, "men")
        }
    }

    func testMenuHasOnlyTopLevelItemsAndRunsThePickedOne() throws {
        try withController(realSchemes: true) { controller, host in
            controller.secureInputEnabled = { false }
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            // On macOS 26 a pick inside a submenu reaches IMK as the first item
            // of that submenu, so the menu has none. A top-level pick arrives
            // with its own selector and title; IMK finds the item by title.
            func pick(_ title: String) throws {
                let item = try XCTUnwrap(controller.menu().item(withTitle: title), title)
                let info: [String: Any] = [kIMKCommandMenuItemName as String: item, "IMKMenuTitle": title,
                                           kIMKCommandClientName as String: host]
                _ = item.target?.perform(try XCTUnwrap(item.action), with: info)
            }
            func titles() throws -> [String] {
                try XCTUnwrap(controller.menu()).items.filter { !$0.isSeparatorItem }.map(\.title)
            }

            let menu = try XCTUnwrap(controller.menu())
            XCTAssertFalse(menu.items.contains { $0.hasSubmenu })
            XCTAssertEqual(try titles(), [
                "切换为纯英文（当前：融合）", "全拼", "小鹤双拼", "微软双拼", "自动纠错", "设置…",
                "无痕模式", "导出词库…", "导入词库…", "清除学习记录…", "打开设置文件", "打开日志文件夹", "关于",
            ])
            let actions = menu.items.compactMap(\.action)
            XCTAssertEqual(actions.count, controller.menuCommands.count)
            XCTAssertEqual(Set(actions).count, actions.count)

            try pick("小鹤双拼")
            XCTAssertEqual(try runtime.file.load().scheme, "xiaohe")
            XCTAssertEqual(controller.menu().item(withTitle: "小鹤双拼")?.state, .on)
            try pick("微软双拼")
            XCTAssertEqual(try runtime.file.load().scheme, "weiruan")
            try pick("全拼")
            XCTAssertEqual(try runtime.file.load().scheme, "quanpin")

            let before = try runtime.file.load()
            try pick("自动纠错")
            var after = try runtime.file.load()
            XCTAssertEqual(after.autocorrect, !before.autocorrect)
            XCTAssertEqual(after.englishMode, before.englishMode)
            try pick("无痕模式")
            after = try runtime.file.load()
            XCTAssertEqual(after.incognito, !before.incognito)
            XCTAssertEqual(after.englishMode, before.englishMode)
            XCTAssertEqual(after.scheme, "quanpin")

            // A scheme chosen in the settings window shows up in the menu too.
            let form = SettingsForm(runtime: runtime)
            form.choose(form.scheme, "搜狗双拼")
            XCTAssertEqual(try runtime.file.load().scheme, "sougou")
            XCTAssertEqual(try titles()[1...4], ["全拼", "小鹤双拼", "微软双拼", "搜狗双拼"])
            XCTAssertEqual(controller.menu().item(withTitle: "搜狗双拼")?.state, .on)
            try pick("小鹤双拼")
            XCTAssertNil(controller.menu().item(withTitle: "搜狗双拼"))
        }
    }

    func testFullCompositionWarnsAndNeverInsertsOverflowLetters() throws {
        try withController { controller, host in
            controller.secureInputEnabled = { false }
            controller.makePanel = { CandidatePanel(visibleFrame: { _ in CGRect(x: 0, y: 0, width: 1024, height: 768) }) }
            let keys = String(repeating: "zhongguo", count: 16)
            try type(String(keys.dropLast()), controller, host)
            XCTAssertEqual(controller.panel?.visibleLayout?.isCompositionFull, false)
            XCTAssertTrue(try key("o", controller, host))
            XCTAssertEqual(controller.panel?.visibleLayout?.headerText, "已到长度上限，请先选字")
            XCTAssertEqual(controller.panel?.canBecomeKey, false)
            let updates = host.markUpdates
            try type("xyz", controller, host)
            XCTAssertEqual(host.text, keys)
            XCTAssertEqual(host.markUpdates, updates)
            XCTAssertTrue(host.insertionRanges.isEmpty)
            XCTAssertTrue(try key("\u{7f}", controller, host))
            XCTAssertEqual(controller.panel?.visibleLayout?.isCompositionFull, false)
            XCTAssertEqual(host.text, String(keys.dropLast()))
            XCTAssertTrue(try key("o", controller, host))
            XCTAssertTrue(try key("\r", controller, host))
            XCTAssertNil(controller.panel?.visibleLayout)
            XCTAssertEqual(host.insertionRanges.count, 1)
            try type(keys, controller, host)
            XCTAssertTrue(try key("\u{1b}", controller, host))
            XCTAssertNil(controller.panel?.visibleLayout)
            XCTAssertEqual(host.insertionRanges.count, 1)
        }
    }

    func testLearningJournalCompactsAfterIdleAndStopsPolling() throws {
        var now: TimeInterval = 100
        try withController(now: { now }) { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            controller.secureInputEnabled = { false }
            let journal = runtime.file.url.deletingLastPathComponent().appendingPathComponent("memory.log")
            let session = try runtime.engine.makeSession()
            let before = try Diagnostics.growLearningJournal(journal, using: session)
            func bytes() throws -> Int { try Data(contentsOf: journal).count }

            now += 10
            runtime.checkIdleMemoryMaintenance()
            XCTAssertEqual(try bytes(), before)
            try type("women", controller, host)
            now += 0.75
            controller.selectCandidate(0, client: host)
            XCTAssertEqual(host.text, "我们")
            let afterSelection = try bytes()
            XCTAssertGreaterThan(afterSelection, before)
            now += 0.5
            runtime.checkIdleMemoryMaintenance()
            XCTAssertEqual(try bytes(), afterSelection)

            runtime.beginEditing()
            now += 1
            runtime.checkIdleMemoryMaintenance()
            XCTAssertEqual(try bytes(), afterSelection)
            runtime.endEditing()
            now += 1
            // Deliver a real run-loop tick after advancing the monotonic clock.
            let compacted = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in
                (try? bytes()).map { $0 < afterSelection } == true
            }, object: nil)
            wait(for: [compacted], timeout: 4)
            let snapshot = try bytes()
            XCTAssertLessThan(snapshot, afterSelection)
            XCTAssertFalse(try runtime.engine.maintainMemory())

            try type("women ", controller, host)
            XCTAssertGreaterThan(try bytes(), snapshot)
            XCTAssertFalse(try runtime.engine.maintainMemory())
            now += 2
            runtime.checkIdleMemoryMaintenance()
            let grownAgain = try Diagnostics.growLearningJournal(journal, using: session)
            now += 10
            runtime.checkIdleMemoryMaintenance()
            XCTAssertEqual(try bytes(), grownAgain)
            controller.deactivateServer(host)
            XCTAssertLessThan(try bytes(), grownAgain)
        }
    }

    func testClosingControllerChecksLearningJournalWithoutWaiting() throws {
        try withController { controller, _ in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            let journal = runtime.file.url.deletingLastPathComponent().appendingPathComponent("memory.log")
            let before = try Diagnostics.growLearningJournal(journal, using: runtime.engine.makeSession())
            controller.inputControllerWillClose()
            XCTAssertLessThan(try Data(contentsOf: journal).count, before)
        }
    }

    func testSecureInputPassesThroughWithoutLearningOrReadingTheClient() throws {
        try withController { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            let journal = runtime.file.url.deletingLastPathComponent().appendingPathComponent("memory.log")
            var secure = false
            controller.secureInputEnabled = { secure }
            try type("women", controller, host)
            let reads = host.contextReads
            let updates = host.markUpdates
            secure = true
            controller.selectCandidate(0, client: host)
            XCTAssertFalse(try key("1", controller, host))
            XCTAssertFalse(try key("p", controller, host))
            controller.commitComposition(host)
            XCTAssertTrue(host.insertionRanges.isEmpty)
            XCTAssertEqual(host.markUpdates, updates)
            XCTAssertEqual(host.contextReads, reads)
            XCTAssertFalse(FileManager.default.fileExists(atPath: journal.path))
            XCTAssertFalse(FileManager.default.fileExists(atPath: journal.path + ".lock"))
        }
    }

    func testDeleteShortcutPassesThroughWithNoVisibleCandidates() throws {
        try withController { controller, host in
            controller.secureInputEnabled = { false }
            func removeFirst() throws -> Bool {
                try key("!", controller, host, modifiers: [.control, .shift], keyCode: UInt16(kVK_ANSI_1))
            }
            XCTAssertFalse(try removeFirst())
            try type("women", controller, host)
            controller.hidePalettes()
            XCTAssertFalse(try removeFirst())
            XCTAssertTrue(host.insertionRanges.isEmpty)
        }
    }

    func testIncognitoMenuOrderAndImmediateEngineUpdate() throws {
        try withController { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            controller.secureInputEnabled = { false }
            let titles = ["无痕模式", "导出词库…", "导入词库…", "清除学习记录…"]
            let tsv = runtime.file.url.deletingLastPathComponent().appendingPathComponent("export.tsv")
            for enabled in [false, true, false] {
                let menu = try XCTUnwrap(controller.menu())
                let index = menu.indexOfItem(withTitle: titles[0])
                XCTAssertGreaterThan(index, 0)
                guard index > 0 else { return }
                XCTAssertTrue(menu.items[index - 1].isSeparatorItem)
                XCTAssertTrue(menu.items[index + titles.count].isSeparatorItem)
                let items = Array(menu.items[index..<(index + titles.count)])
                XCTAssertEqual(items.map(\.title), titles)
                XCTAssertEqual(items[0].state, enabled ? .on : .off)
                XCTAssertEqual(items.dropFirst().map(\.isEnabled), Array(repeating: !enabled, count: 3))
                XCTAssertEqual(try runtime.file.load().incognito, enabled)
                if enabled {
                    XCTAssertThrowsError(try runtime.engine.exportMemory(to: tsv))
                    try type("women ", controller, host)
                    let journal = runtime.file.url.deletingLastPathComponent().appendingPathComponent("memory.log")
                    XCTAssertFalse(FileManager.default.fileExists(atPath: journal.path))
                } else {
                    try runtime.engine.exportMemory(to: tsv)
                }
                let info: [String: Any] = [kIMKCommandMenuItemName as String: items[0], kIMKCommandClientName as String: host]
                _ = items[0].target?.perform(try XCTUnwrap(items[0].action), with: info)
            }
        }
    }

    func testMemoryWarningAppearsOnceAndRetryClearsVisibleMarker() throws {
        try withController { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            controller.secureInputEnabled = { false }
            controller.makePanel = { CandidatePanel(visibleFrame: { _ in CGRect(x: 0, y: 0, width: 1024, height: 768) }) }
            let manager = FileManager.default
            let directory = runtime.file.url.deletingLastPathComponent()
            let journal = directory.appendingPathComponent("memory.log")
            try manager.setAttributes([.posixPermissions: 0o500], ofItemAtPath: directory.path)
            defer { try? manager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: directory.path) }

            // A real IMK key event commits and leaves a prediction panel to mark.
            try type("women ", controller, host)
            XCTAssertEqual(host.text, "我们")
            XCTAssertEqual(runtime.memoryStatus?.lastError?.code, UInt32(FUSION_IME_MEMORY_PERMISSION_DENIED))
            XCTAssertEqual(controller.panel?.visibleLayout?.memoryWarning, true)
            XCTAssertEqual(controller.statusHintPanel?.displayedHint, .unsaved)
            controller.statusHintPanel?.hide()
            try type("zhongguo", controller, host)
            XCTAssertNil(controller.statusHintPanel?.displayedHint)
            XCTAssertEqual(controller.panel?.visibleLayout?.memoryWarning, true)

            let warning = "学习记录没能保存：没有访问权限或文件为只读"
            let menu = try XCTUnwrap(controller.menu())
            let explanation = try XCTUnwrap(menu.item(withTitle: warning))
            XCTAssertFalse(explanation.isEnabled)
            XCTAssertNil(explanation.action)
            let retry = try XCTUnwrap(menu.item(withTitle: "重试"))
            XCTAssertTrue(retry.isEnabled)
            guard case .memory(.retry) = controller.menuCommands[retry.tag] else {
                return XCTFail("重试项未绑定到词库操作")
            }
            let dialogs = RecordingMemoryDialogs()
            XCTAssertFalse(MemoryCommand.retry.run(engine: runtime.engine, dialogs: dialogs))
            XCTAssertEqual(dialogs.lastTitle, "重试失败。没有访问权限或文件为只读。")

            // Keep writes blocked while allowing settings.json to be saved.
            try manager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: directory.path)
            let lock = journal.appendingPathExtension("lock")
            XCTAssertTrue(manager.createFile(atPath: lock.path, contents: nil, attributes: [.posixPermissions: 0o400]))
            var settings = runtime.settings
            settings.incognito = true
            runtime.save(settings)
            controller.menuSettingsChanged(runtime, client: host)
            XCTAssertEqual(controller.panel?.visibleLayout?.memoryWarning, true)
            XCTAssertEqual(controller.panel?.visibleLayout?.incognito, true)
            let privateMenu = try XCTUnwrap(controller.menu())
            XCTAssertEqual(privateMenu.item(withTitle: "重试")?.isEnabled, true)
            XCTAssertEqual(privateMenu.item(withTitle: "导入词库…")?.isEnabled, false)
            XCTAssertEqual(privateMenu.item(withTitle: "导出词库…")?.isEnabled, false)
            XCTAssertFalse(MemoryCommand.retry.run(engine: runtime.engine, dialogs: dialogs))
            XCTAssertEqual(dialogs.lastTitle, "重试失败。无痕模式下无法执行此操作。")

            try manager.setAttributes([.posixPermissions: 0o600], ofItemAtPath: lock.path)
            settings.incognito = false
            runtime.save(settings)
            XCTAssertTrue(MemoryCommand.retry.run(engine: runtime.engine, dialogs: dialogs))
            runtime.refreshMemoryStatus()
            controller.syncMemoryStatus(runtime, client: host)
            XCTAssertNil(runtime.memoryStatus?.lastError)
            XCTAssertEqual(controller.panel?.visibleLayout?.memoryWarning, false)
            XCTAssertNil(controller.statusHintPanel?.displayedHint)
            XCTAssertNil(controller.menu().item(withTitle: warning))
            XCTAssertNil(controller.menu().item(withTitle: "重试"))
            let reopened = try Engine()
            try reopened.setMemoryFile(journal)
            XCTAssertGreaterThan(try reopened.memoryStatus().entries, 0)
        }
    }

    func testPredictionInsertsAtCaretAndStartsNewCompositionOnLetter() throws {
        try withController { controller, host in
            try type("zhongguo ", controller, host)
            XCTAssertEqual(host.text, "中国")
            XCTAssertEqual(host.markedRange().location, NSNotFound)
            let markCount = host.markUpdates
            XCTAssertEqual(host.anchors.last, 2)

            controller.selectCandidate(0, client: host)
            XCTAssertEqual(host.text, "中国人民")
            XCTAssertEqual(host.insertionRanges.last?.location, NSNotFound)
            XCTAssertEqual(host.anchors.last, 4)
            XCTAssertEqual(host.markUpdates, markCount)
            XCTAssertTrue(try key("1", controller, host))
            XCTAssertEqual(host.text, "中国人民生活")
            XCTAssertEqual(host.insertionRanges.last?.location, NSNotFound)
            XCTAssertEqual(host.markUpdates, markCount)

            host.move(to: 0)
            try type("women ", controller, host)
            let oldMarks = host.markUpdates
            XCTAssertTrue(try key("n", controller, host))
            XCTAssertEqual(host.text, "我们n中国人民生活")
            XCTAssertEqual(host.markedRange(), NSRange(location: 2, length: 1))
            XCTAssertEqual(host.markUpdates, oldMarks + 1)
        }
    }

    func testHostKeysPassThroughAndDismissPrediction() throws {
        try withController { controller, host in
            for (characters, modifiers) in [
                (" ", NSEvent.ModifierFlags()), ("\r", []), ("\t", []), ("\u{7f}", []),
                ("\u{f702}", []), ("\u{f703}", []), ("\u{f700}", []), ("\u{f701}", []),
                ("\u{f72c}", []), ("\u{f72d}", []), (".", .control), ("v", .command), ("å", .option),
            ] {
                host.move(to: 0)
                try type("women ", controller, host)
                let text = host.text
                let updates = host.markUpdates
                XCTAssertFalse(try key(characters, controller, host, modifiers: modifiers))
                // A following digit would select a candidate if the session had not been cleared.
                controller.selectCandidate(0, client: host)
                XCTAssertFalse(try key("1", controller, host))
                XCTAssertEqual(host.text, text)
                XCTAssertEqual(host.markUpdates, updates)
            }
            host.move(to: 0)
            try type("women ", controller, host)
            XCTAssertTrue(try key("\u{1b}", controller, host))
            XCTAssertFalse(try key("1", controller, host))
        }
    }

    func testCursorAndFocusChangesDismissPrediction() throws {
        try withController { controller, host in
            try type("women ", controller, host)
            host.move(to: 0)
            controller.selectCandidate(0, client: host)
            XCTAssertFalse(try key("1", controller, host))
            XCTAssertEqual(host.text, "我们")

            try type("women ", controller, host)
            let click = try XCTUnwrap(NSEvent.mouseEvent(with: .leftMouseDown, location: .zero, modifierFlags: [],
                                                         timestamp: 0, windowNumber: 0, context: nil, eventNumber: 0,
                                                         clickCount: 1, pressure: 1))
            XCTAssertFalse(controller.handle(click, client: host))
            XCTAssertFalse(try key("1", controller, host))

            try type("women ", controller, host)
            let otherField = RecordingClient()
            XCTAssertFalse(try key("1", controller, otherField))
            XCTAssertEqual(otherField.text, "")

            host.move(to: 0)
            try type("women ", controller, host)
            controller.deactivateServer(host)
            XCTAssertFalse(try key("1", controller, host))

            host.move(to: 0)
            try type("women ", controller, host)
            controller.hidePalettes()
            XCTAssertFalse(try key("1", controller, host))
        }
    }

    func testMacIgnoresPredictionAfterCommitFromOldSettings() throws {
        // M23: the old settings file below turns it on; macOS keeps it off.
        try withController(predictionAfterCommit: false) { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            XCTAssertTrue(try runtime.file.load().predictAfterCommit)
            XCTAssertFalse(runtime.settings.predictAfterCommit)
            XCTAssertNil(controller.menu().item(withTitle: "上屏后联想"))
            try type("women ", controller, host)
            controller.selectCandidate(0, client: host)
            XCTAssertFalse(try key("1", controller, host))
            XCTAssertEqual(host.text, "我们")
            var settings = runtime.settings
            settings.predictAfterCommit = true
            settings.autocorrect.toggle()
            runtime.save(settings)
            XCTAssertFalse(runtime.settings.predictAfterCommit)
            XCTAssertFalse(try runtime.file.load().predictAfterCommit)
        }
    }

    func testMicrosoftShuangpinSemicolonComposesIng() throws {
        // Microsoft shuangpin puts the final ing on ";" (m; = ming). The key
        // reaches the session through the punctuation path, which must keep
        // composing; when idle it is punctuation again.
        try withController(realSchemes: true, predictionAfterCommit: false) { controller, host in
            controller.makePanel = { CandidatePanel(visibleFrame: { _ in CGRect(x: 0, y: 0, width: 1024, height: 768) }) }
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            var settings = runtime.settings
            settings.scheme = "weiruan"
            runtime.save(settings)
            XCTAssertEqual(runtime.settings.scheme, "weiruan")
            func compose(_ keys: String) throws -> Composition {
                for character in keys {
                    let code = character == ";" ? UInt16(kVK_ANSI_Semicolon) : 0
                    XCTAssertTrue(try key(String(character), controller, host, keyCode: code), "\(keys): \(character)")
                }
                return try XCTUnwrap(controller.panel?.visibleComposition)
            }
            func commit() throws { XCTAssertTrue(try key(" ", controller, host, keyCode: UInt16(kVK_Space))) }

            var composition = try compose("m;tm")
            XCTAssertEqual(composition.remaining, "m;tm")
            XCTAssertEqual(composition.candidates.first?.text, "明天")
            try commit()
            XCTAssertEqual(host.text, "明天")
            composition = try compose("oa")
            XCTAssertEqual(composition.candidates.first?.text, "啊")
            try commit()
            XCTAssertEqual(host.text, "明天啊")
            composition = try compose("ly")
            XCTAssertEqual(composition.candidates.first?.reading, "lv")
            XCTAssertTrue(composition.candidates.contains { $0.text == "绿" })
            XCTAssertTrue(try key("\u{1b}", controller, host, keyCode: UInt16(kVK_Escape)))
            XCTAssertEqual(host.text, "明天啊")
            XCTAssertTrue(try key(";", controller, host, keyCode: UInt16(kVK_ANSI_Semicolon)))
            XCTAssertEqual(host.text, "明天啊；")
        }
    }

    func testControlPeriodTogglesAndSavesPunctuation() throws {
        try withController { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            XCTAssertEqual(runtime.settings.punctuation, .alwaysFullwidth)
            _ = try key(".", controller, host, modifiers: .control, keyCode: UInt16(kVK_ANSI_Period))
            XCTAssertEqual(runtime.settings.punctuation, .followLanguage)
            XCTAssertEqual(try runtime.file.load().punctuation, .followLanguage)
            _ = try key(".", controller, host, modifiers: .control, keyCode: UInt16(kVK_ANSI_Period))
            XCTAssertEqual(try runtime.file.load().punctuation, .alwaysFullwidth)
        }
    }

    func testShapeCodeSettingRefreshesActiveComposition() throws {
        try withController { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            controller.secureInputEnabled = { false }
            controller.makePanel = { CandidatePanel(visibleFrame: { _ in CGRect(x: 0, y: 0, width: 1024, height: 768) }) }
            let form = SettingsForm(runtime: runtime)
            form.onChange = { controller.menuSettingsChanged(runtime, client: host) }
            func select(_ title: String) throws {
                form.reload()
                if title == "显示形码" {
                    // Like a click; the window ignores it while auxiliary codes are off.
                    form.toggle(form.showShapeCodes)
                } else {
                    form.auxiliary.selectItem(at: try XCTUnwrap(["关", "部首（内置）", "小鹤形"].firstIndex(of: title)))
                    form.send(form.auxiliary)
                }
            }
            func check(_ note: String, checked: Bool, enabled: Bool) throws {
                let composition = try XCTUnwrap(controller.panel?.visibleComposition)
                XCTAssertEqual(composition.remaining, "wo")
                XCTAssertEqual(composition.candidates.first?.text, "我")
                XCTAssertEqual(composition.candidates.first?.note, note)
                XCTAssertEqual(host.text, "wo")
                XCTAssertTrue(host.insertionRanges.isEmpty)
                form.reload()
                XCTAssertEqual(form.showShapeCodes.state, checked ? .on : .off)
                XCTAssertEqual(form.showShapeCodes.isEnabled, enabled)
                XCTAssertEqual(try runtime.file.load().showShapeCodes, checked)
            }

            try type("wo", controller, host)
            try check("", checked: false, enabled: false)
            try select("显示形码")
            try check("", checked: false, enabled: false)
            try select("部首（内置）")
            try check("", checked: false, enabled: true)
            try select("显示形码")
            try check("g", checked: true, enabled: true)
            try select("关")
            try check("", checked: true, enabled: false)
            try select("显示形码")
            try check("", checked: true, enabled: false)
            try select("小鹤形")
            try check("g", checked: true, enabled: true)

            let source = runtime.file.url.deletingLastPathComponent().appendingPathComponent("sample")
            for code in ["jk", "qx"] {
                try Data((Diagnostics.sampleAuxiliaryTable() + "我\t\(code)\n").utf8).write(to: source)
                XCTAssertTrue(AuxiliaryPanels.importTable(from: source, using: runtime).succeeded)
                controller.menuSettingsChanged(runtime, client: host)
                try check(code, checked: true, enabled: true)
            }
            try select("部首（内置）")
            try check("g", checked: true, enabled: true)
            try select("小鹤形")
            try check("qx", checked: true, enabled: true)
            try select("显示形码")
            try check("", checked: false, enabled: true)
        }
    }

    // macOS 26 hosts send Shift as flagsChanged with keyCode 56 / 60 and
    // only the device-independent .shift flag (0x20000), no left/right
    // device bits; a deliberate tap takes about 150 ms (M13 system log).
    func testLoneShiftTapTogglesEnglishModeLikeOtherMacInputMethods() throws {
        try withController { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            XCTAssertFalse(runtime.settings.englishMode)
            shiftTap(controller, host, at: 10)
            XCTAssertTrue(runtime.settings.englishMode, "left Shift tap switches to English")
            XCTAssertTrue(try runtime.file.load().englishMode)
            XCTAssertFalse(try key("a", controller, host), "English mode passes letters to the host")
            shiftTap(controller, host, keyCode: UInt16(kVK_RightShift), at: 20)
            XCTAssertFalse(runtime.settings.englishMode, "right Shift tap switches back")
            XCTAssertTrue(try key("n", controller, host))
            XCTAssertEqual(host.markedText, "n")
        }
    }

    func testShiftTapDuringCompositionCommitsLettersAndSwitchesToEnglish() throws {
        try withController { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            try type("women", controller, host)
            shiftTap(controller, host, at: 10)
            XCTAssertTrue(runtime.settings.englishMode)
            XCTAssertEqual(host.text, "women")
            XCTAssertEqual(host.markedText, "")
        }
    }

    func testShiftTapRightAfterCommitToggles() throws {
        for predict in [false, true] {
            try withController { controller, host in
                let runtime = try XCTUnwrap(InputMethodRuntime.shared)
                var settings = runtime.settings
                settings.predictAfterCommit = predict
                runtime.save(settings)
                try type("women", controller, host)
                XCTAssertTrue(try key(" ", controller, host, keyCode: UInt16(kVK_Space)))
                XCTAssertEqual(host.text, "我们", "predict=\(predict)")
                shiftTap(controller, host, at: 10)
                XCTAssertTrue(runtime.settings.englishMode, "predict=\(predict)")
            }
        }
    }

    func testShiftTapCountsOnceWhenTheHostSendsEachEventTwice() throws {
        // Seen in the M13 system log: down, down 15 ms later, up, up.
        try withController { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            for (index, expected) in [true, false, true].enumerated() {
                let start = TimeInterval(10 + index * 10)
                modifier(controller, host, flags: .shift, at: start)
                modifier(controller, host, flags: .shift, at: start + 0.015)
                modifier(controller, host, flags: [], at: start + 0.15)
                modifier(controller, host, flags: [], at: start + 0.165)
                XCTAssertEqual(runtime.settings.englishMode, expected, "tap \(index + 1)")
            }
        }
    }

    func testSettingsReloadBetweenShiftPressAndReleaseKeepsTheTap() throws {
        try withController { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            modifier(controller, host, flags: .shift, at: 10)
            var settings = try runtime.file.load()
            settings.candidateSize = .large
            try runtime.file.save(settings)
            modifier(controller, host, flags: [], at: 10.15)
            XCTAssertTrue(runtime.settings.englishMode)
            XCTAssertEqual(runtime.settings.candidateSize, .large)
        }
    }

    func testShiftUsedAsModifierOrHeldDoesNotToggle() throws {
        try withController { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            // Shift+letter: a key between press and release.
            XCTAssertFalse(modifier(controller, host, flags: .shift, at: 10))
            _ = try key("A", controller, host, modifiers: .shift)
            XCTAssertFalse(modifier(controller, host, flags: [], at: 10.1))
            XCTAssertFalse(runtime.settings.englishMode)
            // Shift+Command.
            XCTAssertFalse(modifier(controller, host, flags: .shift, at: 20))
            XCTAssertFalse(modifier(controller, host, keyCode: UInt16(kVK_Command), flags: [.shift, .command], at: 20.05))
            XCTAssertFalse(modifier(controller, host, keyCode: UInt16(kVK_Command), flags: .shift, at: 20.1))
            XCTAssertFalse(modifier(controller, host, flags: [], at: 20.15))
            XCTAssertFalse(runtime.settings.englishMode)
            // Held past the tap limit.
            XCTAssertFalse(modifier(controller, host, flags: .shift, at: 30))
            XCTAssertFalse(modifier(controller, host, flags: [], at: 31))
            XCTAssertFalse(runtime.settings.englishMode)
        }
    }

    private func shiftTap(_ controller: FusionInputController, _ host: RecordingClient,
                          keyCode: UInt16 = UInt16(kVK_Shift), at time: TimeInterval) {
        XCTAssertFalse(modifier(controller, host, keyCode: keyCode, flags: .shift, at: time))
        XCTAssertFalse(modifier(controller, host, keyCode: keyCode, flags: [], at: time + 0.15))
    }

    @discardableResult
    private func modifier(_ controller: FusionInputController, _ host: RecordingClient,
                          keyCode: UInt16 = UInt16(kVK_Shift), flags: NSEvent.ModifierFlags,
                          at time: TimeInterval) -> Bool {
        guard let event = NSEvent.keyEvent(with: .flagsChanged, location: .zero, modifierFlags: flags,
                                           timestamp: time, windowNumber: 0, context: nil, characters: "",
                                           charactersIgnoringModifiers: "", isARepeat: false, keyCode: keyCode) else {
            XCTFail("could not create flagsChanged event")
            return false
        }
        return controller.handle(event, client: host)
    }

    private func withController(now: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
                                realSchemes: Bool = false, predictionAfterCommit: Bool = true,
                                _ test: (FusionInputController, RecordingClient) throws -> Void) throws {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"])
        let dict = URL(fileURLWithPath: path, isDirectory: true)
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: scratch) }
        let file = SettingsFile(url: scratch.appendingPathComponent("settings.json"))
        var settings = Settings()
        settings.predictAfterCommit = true
        try file.save(settings)
        var catalog = scratch.appendingPathComponent("schemes.json")
        if realSchemes {
            catalog = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
                .deletingLastPathComponent().deletingLastPathComponent()
                .appendingPathComponent("data/shuangpin_schemes.json")
        } else {
            try Data(#"{"schemes":[]}"#.utf8).write(to: catalog)
        }
        let runtime = try InputMethodRuntime(file: file, dictionary: dict, schemesURL: catalog, now: now,
                                             predictionAfterCommit: predictionAfterCommit)
        XCTAssertNotNil(runtime.dictionaryLocation)
        InputMethodRuntime.shared = runtime
        defer { InputMethodRuntime.shared = nil }
        let host = RecordingClient()
        let controller = try XCTUnwrap(FusionInputController(server: nil, delegate: nil, client: nil))
        // Another app's password field turns secure input on for the whole
        // session, which makes the controller pass every key through.
        controller.secureInputEnabled = { false }
        defer { controller.inputControllerWillClose() }
        try test(controller, host)
    }

    private func type(_ characters: String, _ controller: FusionInputController, _ host: RecordingClient) throws {
        for character in characters {
            XCTAssertTrue(try key(String(character), controller, host))
        }
    }

    private func key(_ characters: String, _ controller: FusionInputController, _ host: RecordingClient,
                     modifiers: NSEvent.ModifierFlags = [], keyCode: UInt16 = 0) throws -> Bool {
        let event = try XCTUnwrap(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: modifiers,
                                                  timestamp: 0, windowNumber: 0, context: nil, characters: characters,
                                                  charactersIgnoringModifiers: characters, isARepeat: false, keyCode: keyCode))
        return controller.handle(event, client: host)
    }
}

private final class RecordingClient: NSObject, IMKTextInput {
    private let buffer = NSMutableString()
    private var selection = NSRange(location: 0, length: 0)
    private var mark = NSRange(location: NSNotFound, length: 0)
    private(set) var markUpdates = 0
    private(set) var contextReads = 0
    private(set) var anchors: [Int] = []
    private(set) var insertionRanges: [NSRange] = []
    var text: String { buffer as String }
    var markedText: String { mark.location == NSNotFound ? "" : buffer.substring(with: mark) }

    func move(to location: Int) { selection = NSRange(location: location, length: 0) }
    func selectedRange() -> NSRange { selection }
    func markedRange() -> NSRange { mark }
    // macOS 26 returns a fresh identifier on every call; the controller must
    // not treat that as a client switch (M13).
    func uniqueClientIdentifierString() -> String! { UUID().uuidString }
    func attributedSubstring(from range: NSRange) -> NSAttributedString! {
        contextReads += 1
        return NSAttributedString(string: buffer.substring(with: range))
    }

    func insertText(_ value: Any!, replacementRange: NSRange) {
        let text = value as! String
        insertionRanges.append(replacementRange)
        let target = replacement(for: replacementRange)
        buffer.replaceCharacters(in: target, with: text)
        move(to: target.location + text.utf16.count)
        mark = NSRange(location: NSNotFound, length: 0)
    }

    func setMarkedText(_ value: Any!, selectionRange: NSRange, replacementRange: NSRange) {
        let text = (value as? NSAttributedString)?.string ?? value as! String
        let target = replacement(for: replacementRange)
        buffer.replaceCharacters(in: target, with: text)
        mark = NSRange(location: target.location, length: text.utf16.count)
        move(to: target.location + selectionRange.location)
        markUpdates += 1
    }

    private func replacement(for range: NSRange) -> NSRange {
        if range.location != NSNotFound { return range }
        return mark.location == NSNotFound ? selection : mark
    }

    func attributes(forCharacterIndex index: Int, lineHeightRectangle rect: UnsafeMutablePointer<NSRect>!) -> [AnyHashable: Any]! {
        XCTAssertEqual(index, 0)
        anchors.append(mark.location == NSNotFound ? selection.location : mark.location)
        return [:]
    }

    func length() -> Int { buffer.length }
    func windowLevel() -> CGWindowLevel { 0 }
    func bundleIdentifier() -> String! { "io.github.timqian1998.fusionime.tests" }
    func supportsUnicode() -> Bool { true }
    func supportsProperty(_ property: TSMDocumentPropertyTag) -> Bool { false }
    func overrideKeyboard(withKeyboardNamed name: String!) {}
    func selectMode(_ modeIdentifier: String!) {}
    func validAttributesForMarkedText() -> [Any]! { [] }
    func characterIndex(for point: NSPoint, tracking mode: IMKLocationToOffsetMappingMode,
                        inMarkedRange: UnsafeMutablePointer<ObjCBool>!) -> Int { NSNotFound }
    func string(from range: NSRange, actualRange: NSRangePointer!) -> String! {
        actualRange?.pointee = range
        return buffer.substring(with: range)
    }
    func firstRect(forCharacterRange range: NSRange, actualRange: NSRangePointer!) -> NSRect { .zero }
}
