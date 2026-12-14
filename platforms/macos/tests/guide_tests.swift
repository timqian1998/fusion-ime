import AppKit
import Carbon
import FusionKit
import InputMethodKit
import XCTest
@testable import FusionInputMethod

/// M27: every item of the 使用指南 is pressed through the real controller, and
/// the examples are typed on the full dictionary.
final class UsageGuideTests: XCTestCase {
    private var items: [UsageGuide.Item] { UsageGuide.sections(scheme: "quanpin").flatMap(\.items) }

    func testEveryBehaviorIsInTheGuideOnce() {
        let behaviors = items.map(\.behavior)
        XCTAssertEqual(behaviors.count, Set(behaviors).count)
        XCTAssertEqual(Set(behaviors), Set(UsageGuide.Behavior.allCases))
        for scheme in ["quanpin", "xiaohe", "weiruan", "sougou"] {
            for section in UsageGuide.sections(scheme: scheme) {
                XCTAssertFalse(section.items.isEmpty, section.title)
                for note in section.footnotes { XCTAssertTrue(note.hasSuffix("。"), note) }
                for item in section.items {
                    XCTAssertFalse(item.trigger.isEmpty, item.text)
                    XCTAssertFalse(item.text.isEmpty)
                    XCTAssertFalse(item.text.contains("→"), "说明里不用箭头：\(item.text)")
                    if let note = item.note { XCTAssertTrue(note.hasSuffix("。"), note) }
                    for token in item.trigger {
                        if case .join(let join) = token { XCTAssertTrue(UsageGuide.Token.joins.contains(join), join) }
                        if case .text(let words) = token { XCTAssertFalse(words.isEmpty) }
                    }
                    // A trigger does not start or end with a connector.
                    if case .join = item.trigger.first! { XCTFail(item.triggerText) }
                    if case .join = item.trigger.last! { XCTFail(item.triggerText) }
                }
            }
        }
        // Every key the guide draws as a keycap is one the user can press.
        let keys = Set(items.flatMap(\.trigger).compactMap { token -> UsageGuide.Key? in
            if case .key(let key) = token { return key }
            return nil
        })
        XCTAssertEqual(keys, Set(UsageGuide.Key.allCases))
    }

    /// The switch has no default, so a new behavior does not compile until it
    /// has a check here.
    func testEveryGuideItemMatchesTheRealKeys() throws {
        for behavior in UsageGuide.Behavior.allCases {
            try withController(realSchemes: true) { controller, host in
                try check(behavior, controller, host)
            }
        }
    }

    // swiftlint:disable:next cyclomatic_complexity function_body_length
    private func check(_ behavior: UsageGuide.Behavior, _ controller: FusionInputController,
                       _ host: RecordingClient) throws {
        let runtime = try XCTUnwrap(InputMethodRuntime.shared)
        let label = "\(behavior)"
        controller.makePanel = { CandidatePanel(visibleFrame: { _ in CGRect(x: 0, y: 0, width: 1024, height: 768) }) }
        func composition() throws -> Composition { try XCTUnwrap(controller.panel?.visibleComposition, label) }
        func first() throws -> String? { try composition().candidates.first.map(\.text) }
        func press(_ characters: String, _ code: Int, _ modifiers: NSEvent.ModifierFlags = [],
                   at time: TimeInterval = 0) throws -> Bool {
            try key(characters, controller, host, modifiers: modifiers, keyCode: UInt16(code), timestamp: time)
        }
        func escape() throws { XCTAssertTrue(try press("\u{1b}", kVK_Escape), label) }
        func update(_ change: (inout Settings) -> Void) {
            var settings = runtime.settings
            change(&settings)
            runtime.save(settings)
        }

        switch behavior {
        case .lettersCompose:
            for (keys, word, language) in [("nihao", "你好", Language.chinese), ("nihongo", "日本語", .japanese),
                                           ("computer", "computer", .english)] {
                try type(keys, controller, host)
                XCTAssertEqual(host.markedText, keys, label)
                XCTAssertEqual(try first(), word, label)
                XCTAssertEqual(try composition().candidates.first?.language, language, label)
                try escape()
            }
            XCTAssertTrue(host.insertionRanges.isEmpty, label)

        case .spaceCommitsFirst:
            try type("nihao ", controller, host)
            XCTAssertEqual(host.text, "你好", label)

        case .digitsSelect:
            try type("nihongo", controller, host)
            XCTAssertEqual(try composition().candidates[1].text, "にほんご", label)
            XCTAssertTrue(try press("2", kVK_ANSI_2), label)
            XCTAssertEqual(host.text, "にほんご", label)
            // A click on the third cell picks the third candidate. The click
            // reaches the client through IMK's client(), which is nil in a
            // test, so call what the click calls.
            try type("nihongo", controller, host)
            let third = try composition().candidates[2].text
            let layout = try XCTUnwrap(controller.panel?.visibleLayout)
            XCTAssertEqual(layout.candidateIndex(forSlot: 2), 2, label)
            controller.selectCandidate(2, client: host)
            XCTAssertEqual(host.text, "にほんご" + third, label)

        case .enterCommitsLetters:
            try type("nihao", controller, host)
            XCTAssertTrue(try press("\r", kVK_Return), label)
            XCTAssertEqual(host.text, "nihao", label)
            XCTAssertEqual(host.markedText, "", label)

        case .deleteRemovesKey:
            try type("nihao", controller, host)
            XCTAssertTrue(try press("\u{7f}", kVK_Delete), label)
            XCTAssertEqual(host.markedText, "niha", label)

        case .escapeCancels:
            try type("nihao", controller, host)
            try escape()
            XCTAssertEqual(host.text, "", label)
            XCTAssertNil(controller.panel?.visibleComposition, label)

        case .tabCyclesLanguages:
            func tab() throws -> Language {
                XCTAssertTrue(try press("\t", kVK_Tab), label)
                let shown = try composition()
                XCTAssertTrue(shown.candidates.allSatisfy { $0.language == shown.forcedLanguage }, label)
                return shown.forcedLanguage
            }
            try type("nihongo", controller, host)
            XCTAssertEqual(try composition().forcedLanguage, .auto, label)
            XCTAssertEqual(try [tab(), tab(), tab(), tab()], [.chinese, .japanese, .english, .chinese], label)
            XCTAssertTrue(try press("\u{7f}", kVK_Delete), label)
            XCTAssertEqual(try composition().forcedLanguage, .auto, "删字回到自动识别")
            try type("o", controller, host)
            XCTAssertEqual(try tab(), .chinese, label)
            try type("o", controller, host)
            XCTAssertEqual(try composition().forcedLanguage, .auto, "打字回到自动识别")
            XCTAssertEqual(host.text, "nihongoo", "Tab 不上屏")
            try escape()
            update { $0.japanese = false }
            try type("nihongo", controller, host)
            XCTAssertEqual(try [tab(), tab(), tab()], [.chinese, .english, .chinese], "关掉的语言会跳过")

        case .shiftTogglesEnglish:
            shiftTap(controller, host, at: 10)
            XCTAssertTrue(runtime.settings.englishMode, label)
            XCTAssertEqual(controller.panel?.displayedHint, .english, label)
            XCTAssertFalse(try key("a", controller, host), "纯英文时字母交给宿主")
            shiftTap(controller, host, at: 20)
            XCTAssertFalse(runtime.settings.englishMode, label)
            XCTAssertEqual(controller.panel?.displayedHint, .fusion, label)
            try type("women", controller, host)
            shiftTap(controller, host, at: 30)
            XCTAssertEqual(host.text, "women", "输入时按，字母原样上屏")
            shiftTap(controller, host, at: 40)
            update { $0.shiftToggle = .left }
            shiftTap(controller, host, keyCode: UInt16(kVK_RightShift), at: 50)
            XCTAssertFalse(runtime.settings.englishMode, "只用左边的 Shift 时右边不切换")
            shiftTap(controller, host, at: 60)
            XCTAssertTrue(runtime.settings.englishMode, label)

        case .capsLockTypesLetters:
            XCTAssertFalse(try press("A", kVK_ANSI_A, .capsLock), label)
            XCTAssertEqual(host.text, "", label)
            XCTAssertNil(controller.panel?.visibleComposition, label)

        case .previousPage, .nextPage:
            // ← / PageUp / < / - and → / PageDown / > / =, each pressed in turn.
            typealias Press = (characters: String, code: Int, modifiers: NSEvent.ModifierFlags)
            let pairs: [(previous: Press, next: Press)] = [
                (("\u{f702}", kVK_LeftArrow, []), ("\u{f703}", kVK_RightArrow, [])),
                (("\u{f72c}", kVK_PageUp, []), ("\u{f72d}", kVK_PageDown, [])),
                (("<", kVK_ANSI_Comma, .shift), (">", kVK_ANSI_Period, .shift)),
                (("-", kVK_ANSI_Minus, []), ("=", kVK_ANSI_Equal, [])),
            ]
            func position() throws -> [String] {
                let layout = try XCTUnwrap(controller.panel?.visibleLayout, label)
                return layout.range.map { try? composition().candidates[$0].text }.compactMap { $0 }
            }
            try type("nihongo", controller, host)
            let start = try position()
            for pair in pairs {
                let (forward, back) = behavior == .nextPage ? (pair.next, pairs[0].previous) : (pairs[0].next, pair.previous)
                XCTAssertTrue(try press(forward.0, forward.1, forward.2), label)
                XCTAssertNotEqual(try position(), start, "下一页 \(forward.0)")
                XCTAssertTrue(try press(back.0, back.1, back.2), label)
                XCTAssertEqual(try position(), start, "上一页 \(back.0)")
            }
            XCTAssertEqual(host.text, "nihongo", "翻页不上屏")
            if behavior == .nextPage {
                // The footnotes: each group can be turned off in the settings
                // window, and PageUp and PageDown still page.
                update {
                    $0.pagingArrows = false
                    $0.pagingMinusEqual = false
                    $0.pagingBrackets = false
                }
                XCTAssertTrue(try press(pairs[0].next.0, pairs[0].next.1), label)
                XCTAssertEqual(try position(), start, "关掉后方向键不翻页")
                XCTAssertTrue(try press(pairs[1].next.0, pairs[1].next.1), label)
                XCTAssertNotEqual(try position(), start, "PageDown 始终可用")
                update {
                    $0.pagingArrows = true
                    $0.pagingMinusEqual = true
                    $0.pagingBrackets = true
                }
                try escape()
                try type("ko-hi-", controller, host)
                XCTAssertEqual(host.markedText, "ko-hi-", "第一页按 - 仍是长音")
                XCTAssertTrue(try composition().candidates.contains { $0.text == "コーヒー" }, label)
                // < and > type 《》 when nothing is being composed.
                try escape()
                XCTAssertTrue(try press("<", kVK_ANSI_Comma, .shift, at: 5), label)
                XCTAssertTrue(try press(">", kVK_ANSI_Period, .shift, at: 10), label)
                XCTAssertEqual(host.text, "《》", "没在输入时照常打出《》")
            }

        case .punctuationCommitsFirst:
            XCTAssertEqual(runtime.settings.punctuation, .followLanguage, "默认跟着语言")
            try type("nihao", controller, host)
            XCTAssertTrue(try press(",", kVK_ANSI_Comma), label)
            XCTAssertEqual(host.text, "你好，", "输入时按标点，先上屏第一个候选")
            try type("nihongo", controller, host)
            XCTAssertTrue(try press("[", kVK_ANSI_LeftBracket, at: 5), label)
            XCTAssertEqual(host.text, "你好，日本語【", "日语后面用全角中文标点")
            try type("like", controller, host)
            XCTAssertTrue(try press("\r", kVK_Return), label)
            XCTAssertTrue(try press(".", kVK_ANSI_Period, at: 10), label)
            XCTAssertEqual(host.text, "你好，日本語【like。", "按整句话的语言决定")

        case .controlPeriodToggles:
            func afterEnglish() throws -> String {
                try type("like", controller, host)
                XCTAssertTrue(try press("\r", kVK_Return), label)
                let before = host.text
                XCTAssertTrue(try press(",", kVK_ANSI_Comma, at: Double(before.count) * 5), label)
                return String(host.text.dropFirst(before.count))
            }
            XCTAssertEqual(try afterEnglish(), ",", "跟着语言")
            _ = try press(".", kVK_ANSI_Period, .control)
            XCTAssertEqual(runtime.settings.punctuation, .alwaysFullwidth, label)
            XCTAssertEqual(try runtime.file.load().punctuation, .alwaysFullwidth, label)
            XCTAssertEqual(try afterEnglish(), "，", "总是全角时，英文后面也用全角")
            _ = try press(".", kVK_ANSI_Period, .control)
            XCTAssertEqual(runtime.settings.punctuation, .followLanguage, label)

        case .commaCycles:
            var seen: [String] = []
            for (index, time) in [1.0, 1.1, 1.2, 1.3].enumerated() {
                XCTAssertTrue(try press(",", kVK_ANSI_Comma, at: time), "\(label) \(index)")
                seen.append(host.text)
            }
            XCTAssertEqual(seen, ["，", "、", ",", "，"], label)

        case .punctuationRepeatToggles:
            XCTAssertTrue(try press(".", kVK_ANSI_Period, at: 1), label)
            XCTAssertTrue(try press(".", kVK_ANSI_Period, at: 1.1), label)
            XCTAssertEqual(host.text, ".", "连按在全角和半角之间换")
            XCTAssertTrue(try press(".", kVK_ANSI_Period, at: 1.2), label)
            XCTAssertEqual(host.text, "。", label)
            update { $0.punctuationRepeat = false }
            XCTAssertTrue(try press(".", kVK_ANSI_Period, at: 5), label)
            XCTAssertTrue(try press(".", kVK_ANSI_Period, at: 5.1), label)
            XCTAssertEqual(host.text, "。。。", "关掉连按")

        case .partialSelection:
            try type("zhongguoren", controller, host)
            XCTAssertEqual(try composition().candidates[1].text, "中国", label)
            XCTAssertTrue(try press("2", kVK_ANSI_2), label)
            XCTAssertEqual(try composition().selected, "中国", label)
            XCTAssertEqual(try composition().remaining, "ren", label)
            XCTAssertEqual(try first(), "人", label)
            try type(" ", controller, host)
            XCTAssertEqual(host.text, "中国人", label)

        case .deleteUndoesSelection:
            try type("zhongguoren", controller, host)
            XCTAssertTrue(try press("2", kVK_ANSI_2), label)
            XCTAssertEqual(try composition().selected, "中国", label)
            XCTAssertTrue(try press("\u{7f}", kVK_Delete), label)
            XCTAssertEqual(try composition().selected, "", label)
            XCTAssertEqual(try composition().remaining, "zhongguoren", label)
            XCTAssertEqual(try first(), "中国人", label)

        case .japaneseRomaji:
            for scheme in UsageGuide.exampleSchemes {
                update { $0.scheme = scheme }
                let before = host.text
                try type("tsunami ", controller, host)
                XCTAssertEqual(host.text, before + "津波", "\(label) \(scheme)")
            }

        case .mandarinReadings:
            // 承 is cheng in Mandarin; る is typed as romaji.
            try type("chengru", controller, host)
            XCTAssertEqual(try first(), "承る", label)
            XCTAssertEqual(try composition().candidates.first?.language, .japanese, label)

        case .forgetLearning:
            func forgetFirst() throws -> Bool {
                try press("!", kVK_ANSI_1, [.control, .shift])
            }
            try type("nihongo", controller, host)
            XCTAssertEqual(try first(), "日本語", label)
            XCTAssertTrue(try press("2", kVK_ANSI_2), label)
            try type("nihongo", controller, host)
            XCTAssertEqual(try first(), "にほんご", "选过的排到前面")
            XCTAssertTrue(try forgetFirst(), label)
            XCTAssertEqual(try first(), "日本語", "删掉学习记录后回到原来的顺序")
            XCTAssertEqual(host.markedText, "nihongo", label)

        case .auxiliaryCodes:
            try type("wo[", controller, host)
            XCTAssertEqual(host.text, "我【", "没开辅助码时 [ 是标点")
            update { $0.auxiliary = true }
            try type("wo[g", controller, host)
            XCTAssertEqual(try composition().remaining, "wo[g", label)
            XCTAssertEqual(try first(), "我", label)
            XCTAssertEqual(host.text, "我【wo[g", label)

        case .incognito:
            let item = try XCTUnwrap(controller.menu().item(withTitle: "无痕模式"))
            let info: [String: Any] = [kIMKCommandMenuItemName as String: item, kIMKCommandClientName as String: host]
            _ = item.target?.perform(try XCTUnwrap(item.action), with: info)
            XCTAssertTrue(runtime.settings.incognito, label)
            XCTAssertEqual(controller.statusHintPanel?.displayedHint, .incognito, "光标旁显示「无痕」")
            try type("women ", controller, host)
            let journal = runtime.file.url.deletingLastPathComponent().appendingPathComponent("memory.log")
            XCTAssertFalse(FileManager.default.fileExists(atPath: journal.path), "不记新的学习记录")

        case .settingsWindow:
            let titles = try XCTUnwrap(controller.menu()).items.map(\.title)
            XCTAssertTrue(titles.contains("设置…"), label)
            let form = SettingsForm(runtime: runtime)
            func labels(in view: NSView) -> [String] {
                ((view as? NSTextField).map { [$0.stringValue] } ?? []) + view.subviews.flatMap(labels)
            }
            let shown = labels(in: try XCTUnwrap(form.window.contentView))
            for title in ["拼音方案", "候选字号", "模糊音", "标点", "Shift 切换中英文", "翻页"] {
                XCTAssertTrue(shown.contains(title), title)
            }
        }
    }

    func testGuideWindowShowsEveryItemForTheCurrentScheme() throws {
        try withController(realSchemes: true) { _, _ in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            let guide = GuideWindow(runtime: runtime)
            defer { guide.window.close() }
            XCTAssertEqual(guide.window.title, "融合输入法使用指南")
            XCTAssertTrue(guide.window.styleMask.contains(.nonactivatingPanel))
            XCTAssertEqual(guide.window.level, .floating)
            XCTAssertFalse(guide.window.hidesOnDeactivate)

            func expected(_ scheme: String) -> [String] {
                UsageGuide.sections(scheme: scheme).flatMap { section -> [String] in
                    let rows = section.items.flatMap { [$0.triggerText, $0.text + ($0.note.map { "\n" + $0 } ?? "")] }
                    let notes = section.footnotes.isEmpty ? [] : [section.footnotes.joined(separator: "\n")]
                    let examples = section.examples.isEmpty ? [] : [
                        UsageGuide.tryLabel,
                        section.examples.map(\.text).joined(separator: GuidePage.exampleSeparator),
                    ]
                    return [section.title] + rows + notes + examples
                }
            }
            let texts = guide.texts
            XCTAssertEqual(texts.first, UsageGuide.intro(scheme: "quanpin", schemeName: "全拼"))
            XCTAssertEqual(Array(texts.dropFirst()), expected("quanpin"))
            XCTAssertTrue(texts.contains("输入时按 Tab"))
            XCTAssertTrue(texts.contains("有候选时按 Control + Shift + 1 ～ 9"))
            XCTAssertTrue(texts.contains { $0.contains("nihao → 你好") })
            XCTAssertTrue(texts.contains { $0.contains("zhongguoren → 中国人（先选「中国」再选「人」）") })
            XCTAssertTrue(texts.contains("← / PageUp / < / -"))
            XCTAssertTrue(texts.contains("→ / PageDown / > / ="))

            var settings = runtime.settings
            for (scheme, name, sample) in [("xiaohe", "小鹤双拼", "nihc → 你好"), ("weiruan", "微软双拼", "nihk → 你好"),
                                           ("sougou", "搜狗双拼", "nihao → 你好")] {
                settings.scheme = scheme
                runtime.save(settings)
                guide.reload(runtime)
                XCTAssertEqual(guide.texts.first, UsageGuide.intro(scheme: scheme, schemeName: name), scheme)
                XCTAssertEqual(Array(guide.texts.dropFirst()), expected(scheme), scheme)
                XCTAssertTrue(guide.texts.contains { $0.contains(sample) }, scheme)
            }
            XCTAssertTrue(UsageGuide.intro(scheme: "sougou", schemeName: "搜狗双拼").contains("例子按全拼显示"))

            // The window fits the screen; the text scrolls.
            let frame = guide.window.contentRect(forFrameRect: guide.window.frame)
            XCTAssertEqual(frame.width, GuideWindow.defaultWidth)
            XCTAssertLessThanOrEqual(frame.height, 660)
            guide.window.orderFront(nil)
            XCTAssertTrue(guide.window.isVisible)
            guide.done.performClick(nil)
            XCTAssertFalse(guide.window.isVisible)
        }
    }

    /// M30: two columns with one 「怎么按」 width for the page, rows stacked in a
    /// narrow window, keycaps for every key, outlines only for high contrast.
    func testGuideLayoutFollowsWidthAndContrast() throws {
        let guide = GuideWindow()
        defer { guide.window.close() }
        guide.highContrastOverride = false
        guide.reload(scheme: "xiaohe", schemeName: "小鹤双拼")
        let wide = try XCTUnwrap(guide.page)
        XCTAssertFalse(wide.stacked)
        let share = wide.triggerWidth / wide.innerWidth
        XCTAssertTrue(GuidePage.columnShare.contains(share), "\(share)")
        XCTAssertEqual(wide.view.frame.height, wide.height)

        let sections = UsageGuide.sections(scheme: "xiaohe")
        let keys = sections.flatMap(\.items).flatMap(\.trigger).compactMap { token -> String? in
            if case .key(let key) = token { return key.rawValue }
            return nil
        }
        XCTAssertEqual(wide.keycaps.map(\.label), keys + sections.flatMap(\.examples).map(\.keys))
        for cap in wide.keycaps { XCTAssertGreaterThanOrEqual(cap.bounds.width, cap.bounds.height, cap.label) }
        XCTAssertFalse(wide.keycaps.contains(where: \.outlined))
        XCTAssertEqual(wide.exampleBlocks.count, 3)
        XCTAssertTrue(wide.exampleBlocks.allSatisfy { $0.fill != nil && $0.border == nil })
        let texts = guide.texts

        guide.window.setContentSize(NSSize(width: GuideWindow.minWidth, height: 500))
        let narrow = try XCTUnwrap(guide.page)
        XCTAssertTrue(narrow.stacked)
        XCTAssertEqual(narrow.triggerWidth, 0)
        XCTAssertEqual(guide.texts, texts, "上下排时文字不变")

        guide.highContrastOverride = true
        let contrast = try XCTUnwrap(guide.page)
        XCTAssertTrue(contrast.keycaps.allSatisfy(\.outlined))
        XCTAssertTrue(contrast.exampleBlocks.allSatisfy { $0.fill == nil && $0.border != nil })
        XCTAssertEqual(guide.texts, texts)
    }

    func testMenuAndSettingsWindowOpenTheGuide() throws {
        try withController(realSchemes: true) { controller, host in
            let runtime = try XCTUnwrap(InputMethodRuntime.shared)
            let titles = try XCTUnwrap(controller.menu()).items.filter { !$0.isSeparatorItem }.map(\.title)
            let settings = try XCTUnwrap(titles.firstIndex(of: "设置…"))
            XCTAssertEqual(titles[settings + 1], UsageGuide.menuTitle)

            let item = try XCTUnwrap(controller.menu().item(withTitle: UsageGuide.menuTitle))
            let info: [String: Any] = [kIMKCommandMenuItemName as String: item, kIMKCommandClientName as String: host]
            _ = item.target?.perform(try XCTUnwrap(item.action), with: info)
            runMainLoop { GuideWindow.shown != nil }
            let opened = try XCTUnwrap(GuideWindow.shown)
            XCTAssertTrue(opened.window.isVisible)
            // Opening it again brings the same window back.
            XCTAssertTrue(GuideWindow.show(runtime: runtime, returningTo: nil) === opened)
            opened.window.close()
            runMainLoop { GuideWindow.shown == nil }
            XCTAssertNil(GuideWindow.shown)

            let form = SettingsForm(runtime: runtime)
            XCTAssertEqual(form.guide.title, UsageGuide.menuTitle)
            form.send(form.guide)
            let fromSettings = try XCTUnwrap(GuideWindow.shown)
            XCTAssertTrue(fromSettings.window.isVisible)
            fromSettings.window.close()
            runMainLoop { GuideWindow.shown == nil }
        }
    }

    /// Opening and closing finish in a later block on the main queue. A fixed
    /// short wait can end before it runs when earlier tests left work behind.
    private func runMainLoop(until done: () -> Bool) {
        let deadline = Date(timeIntervalSinceNow: 5)
        while !done(), Date() < deadline { RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02)) }
    }

    func testGuideHintShowsOnceAfterAFreshInstall() throws {
        let manager = FileManager.default
        let scratch = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try manager.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? manager.removeItem(at: scratch) }
        let dictionary = URL(fileURLWithPath: try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"]),
                             isDirectory: true)
        let catalog = scratch.appendingPathComponent("schemes.json")
        try Data(#"{"schemes":[]}"#.utf8).write(to: catalog)

        func runtime(_ name: String) throws -> InputMethodRuntime {
            let file = SettingsFile(url: scratch.appendingPathComponent(name).appendingPathComponent("settings.json"))
            return try InputMethodRuntime(file: file, dictionary: dictionary, schemesURL: catalog)
        }
        func activate(_ runtime: InputMethodRuntime, secure: Bool = false) throws -> ModeHint? {
            let controller = try XCTUnwrap(FusionInputController(server: nil, delegate: nil, client: nil))
            controller.secureInputEnabled = { secure }
            controller.makePanel = { CandidatePanel(visibleFrame: { _ in CGRect(x: 0, y: 0, width: 1024, height: 768) }) }
            InputMethodRuntime.shared = runtime
            defer {
                controller.statusHintPanel?.hide()
                InputMethodRuntime.shared = nil
            }
            let host = RecordingClient()
            controller.activateServer(host)
            let hint = controller.statusHintPanel?.displayedHint
            // Any key hides it.
            if hint != nil {
                XCTAssertTrue(try key("n", controller, host))
                XCTAssertNil(controller.statusHintPanel?.displayedHint)
            }
            controller.inputControllerWillClose()
            return hint
        }
        func stored(_ runtime: InputMethodRuntime) throws -> Bool? {
            try runtime.file.extraField(InputMethodRuntime.guideHintKey) as? Bool
        }

        // Fresh install: no settings file yet. Shown once, then remembered.
        let fresh = try runtime("fresh")
        XCTAssertFalse(manager.fileExists(atPath: fresh.file.url.path))
        XCTAssertEqual(try activate(fresh), .guide)
        XCTAssertEqual(try stored(fresh), true)
        XCTAssertNil(try activate(fresh))
        XCTAssertNil(try activate(try runtime("fresh")), "重启后也不再提示")
        // Saving other settings keeps the field.
        var settings = fresh.settings
        settings.scheme = "xiaohe"
        fresh.save(settings)
        XCTAssertEqual(try stored(fresh), true)
        XCTAssertEqual(try fresh.file.load().scheme, "xiaohe")

        // An update from 1.0.0: a settings file without the field.
        let upgraded = try runtime("upgraded")
        try upgraded.file.save(Settings())
        XCTAssertNil(try activate(upgraded))
        XCTAssertNil(try stored(upgraded))

        // Set to false by hand: shown again, without restarting.
        let again = try runtime("again")
        try again.file.save(Settings())
        XCTAssertNil(try activate(again))
        try again.file.setExtraField(InputMethodRuntime.guideHintKey, false)
        XCTAssertEqual(try activate(again), .guide)
        XCTAssertEqual(try stored(again), true)
        XCTAssertNil(try activate(again), "同一进程里只提示一次")

        // Not in a password field or in incognito mode; it waits for later.
        let secure = try runtime("secure")
        XCTAssertNil(try activate(secure, secure: true))
        XCTAssertFalse(manager.fileExists(atPath: secure.file.url.path))
        var incognito = Settings()
        incognito.incognito = true
        let privateRuntime = try runtime("incognito")
        try privateRuntime.file.save(incognito)
        try privateRuntime.file.setExtraField(InputMethodRuntime.guideHintKey, false)
        XCTAssertNil(try activate(privateRuntime))
        XCTAssertEqual(try stored(privateRuntime), false)
    }

    func testGuideHintFitsItsText() {
        for size in CandidateSize.allCases {
            let guide = CandidateRenderer.modeHintSize(.guide, size: size)
            let english = CandidateRenderer.modeHintSize(.english, size: size)
            XCTAssertEqual(english.width, ceil(2.4 * size.pointSize), accuracy: 1.5, "\(size)")
            XCTAssertGreaterThan(guide.width, 12 * size.pointSize, "\(size)")
            XCTAssertLessThan(guide.width, CGFloat(UsageGuide.hint.count + 2) * size.pointSize, "\(size)")
            XCTAssertEqual(guide.height, english.height)
        }
        XCTAssertEqual(ModeHint.guide.duration, 6)
        XCTAssertEqual(ModeHint.english.duration, 0.8)
        XCTAssertEqual(UsageGuide.hint, "组字时按 Tab 切换中日英 · 菜单里有使用指南")
    }

    /// The examples, typed in each of the three schemes on the full
    /// dictionary. Set FUSION_IME_FULL_DICT to run it.
    func testGuideExamplesWithFullDictionary() throws {
        guard let path = ProcessInfo.processInfo.environment["FUSION_IME_FULL_DICT"], !path.isEmpty else {
            throw XCTSkip("Set FUSION_IME_FULL_DICT to type the guide examples on the full dictionary.")
        }
        let dictionary = URL(fileURLWithPath: path, isDirectory: true)
        for scheme in UsageGuide.exampleSchemes {
            try withController(realSchemes: true, dictionary: dictionary) { controller, host in
                let runtime = try XCTUnwrap(InputMethodRuntime.shared)
                controller.makePanel = { CandidatePanel(visibleFrame: { _ in CGRect(x: 0, y: 0, width: 1024, height: 768) }) }
                var settings = runtime.settings
                settings.scheme = scheme
                settings.incognito = true
                runtime.save(settings)
                let examples = UsageGuide.sections(scheme: scheme).flatMap(\.examples)
                XCTAssertEqual(examples.count, 7)
                for example in examples {
                    let before = host.text
                    try type(example.keys, controller, host)
                    for pick in example.picks.isEmpty ? [example.result] : example.picks {
                        let candidates = try XCTUnwrap(controller.panel?.visibleComposition).candidates.prefix(3)
                        let label = "\(scheme) \(example.keys) → \(pick)"
                        let rank = try XCTUnwrap(candidates.firstIndex { $0.text == pick },
                                                 "\(label): \(candidates.map(\.text))")
                        print("\(label) #\(rank + 1)")
                        XCTAssertTrue(try key(String(rank + 1), controller, host, keyCode: UInt16(kVK_ANSI_1 + rank)))
                    }
                    XCTAssertEqual(host.text, before + example.result, "\(scheme) \(example.text)")
                }
            }
        }
    }
}
