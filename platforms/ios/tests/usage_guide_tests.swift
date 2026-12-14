import Foundation
import FusionKit
import XCTest
@testable import KeyboardKit

final class UsageGuideTests: XCTestCase {
    func testEveryGuideItemMatchesTheKeyboard() throws {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"])
        let dictionary = URL(fileURLWithPath: path, isDirectory: true)
        let items = guideItems(for: .quanpin)
        for scheme in TrialGuide.Scheme.allCases {
            let behaviors = guideItems(for: scheme).map(\.behavior)
            XCTAssertEqual(Set(behaviors), Set(UsageGuide.Behavior.allCases))
            XCTAssertEqual(behaviors.count, UsageGuide.Behavior.allCases.count)
        }
        for item in items {
            try check(item.behavior, dictionary: dictionary)
        }
    }

    func testGuideAndTrialShareTheCurrentSchemeExamples() {
        for scheme in TrialGuide.Scheme.allCases {
            let cards = TrialGuide.chineseCards(for: scheme)
            XCTAssertEqual(cards.map(\.steps), scheme.examples.map(\.steps))
            XCTAssertEqual(cards.first { $0.title == "中英混打" }?.steps, [scheme.hello, TrialGuide.english])
            let schemeItem = UsageGuide.Topic.schemes.items(for: scheme).first { $0.behavior == .schemeExamples }
            XCTAssertEqual(schemeItem?.examples, cards.filter { $0.steps.count == 1 }.flatMap(\.steps))
            XCTAssertTrue(scheme.schemeNote.contains(scheme.title))
            let letters = UsageGuide.Topic.typing.items(for: scheme).first { $0.behavior == .letters }
            XCTAssertEqual(letters?.examples.first, scheme.hello)
        }
        XCTAssertEqual(TrialGuide.japaneseCards.flatMap(\.steps), TrialGuide.japanese)
        XCTAssertEqual(TrialGuide.englishCards.flatMap(\.steps), [TrialGuide.english, TrialGuide.directEnglish])
    }

    func testGuideExamplesWithFullDictionary() throws {
        guard let path = ProcessInfo.processInfo.environment["FUSION_IME_FULL_DICT"], !path.isEmpty else {
            throw XCTSkip("Set FUSION_IME_FULL_DICT to test usage guide examples with the full dictionary.")
        }
        let dictionary = URL(fileURLWithPath: path, isDirectory: true)
        for scheme in TrialGuide.Scheme.allCases {
            let harness = harness(dictionary, scheme: scheme)
            for item in guideItems(for: scheme) {
                for example in item.examples {
                    harness.reset()
                    let label = "指南 \(scheme.rawValue) \(example.keys) → \(example.result)"
                    if item.behavior == .english {
                        try verifyDirectEnglish(harness, example: example)
                        print("\(label) (直输)")
                    } else if item.behavior == .partialSelection {
                        try verifyPartial(harness, example: example, label: label)
                    } else if item.behavior == .filter {
                        harness.type(example.keys)
                        let rank = try rankedCandidate(example.result, in: harness, label: label)
                        harness.send(.filter(.japanese))
                        let filtered = try rankedCandidate(example.result, in: harness, label: label)
                        harness.send(.select(filtered))
                        XCTAssertEqual(harness.host.text, example.result, label)
                        print("\(label) #\(rank + 1) / 日 #\(filtered + 1)")
                    } else {
                        harness.type(example.keys)
                        let rank = try rankedCandidate(example.result, in: harness, label: label)
                        XCTAssertEqual(harness.candidates[rank].coveredKeys, example.keys.utf8.count, label)
                        harness.send(.select(rank))
                        XCTAssertEqual(harness.host.text, example.result, label)
                        print("\(label) #\(rank + 1)")
                    }
                }
            }
        }
    }

    private func guideItems(for scheme: TrialGuide.Scheme) -> [UsageGuide.Item] {
        UsageGuide.Topic.allCases.flatMap { $0.items(for: scheme) }
    }

    private func harness(_ dictionary: URL, scheme: TrialGuide.Scheme = .quanpin,
                         incognito: Bool = true, directory: URL? = nil) -> Harness {
        var settings = AppPreferences.defaults
        settings.scheme = scheme.rawValue
        settings.incognito = incognito
        let harness = Harness(dictionary: dictionary, settings: settings, directory: directory)
        XCTAssertFalse(harness.typing.dictionaryFailed, dictionary.path)
        return harness
    }

    private func layout(_ harness: Harness, scheme: TrialGuide.Scheme = .quanpin) -> KeyboardLayout {
        KeyboardLayout(size: KeyboardLayout.fittingSize(width: 402, compactHeight: false),
                       state: harness.keys, english: harness.typing.settings.englishMode,
                       globe: true, returnTitle: "换行", comma: "，", scheme: scheme.rawValue)
    }

    private func check(_ behavior: UsageGuide.Behavior, dictionary: URL) throws {
        let keyboard = harness(dictionary)
        switch behavior {
        case .letters:
            for input in ["zhongguo", "nihongo", "computer"] {
                keyboard.reset()
                keyboard.type(input)
                XCTAssertEqual(keyboard.host.marked?.filter { !$0.isWhitespace }, input)
                XCTAssertTrue(keyboard.host.text.isEmpty)
                XCTAssertFalse(keyboard.candidates.isEmpty)
            }
        case .space:
            keyboard.type("zhongguo")
            let first = try XCTUnwrap(keyboard.candidates.first?.text)
            keyboard.press(.space)
            XCTAssertEqual(keyboard.host.text, first)
        case .moveCursor:
            let keys = layout(keyboard)
            let space = try XCTUnwrap(keys.keys.first { $0.key == .space })
            let point = CGPoint(x: space.cap.midX, y: space.cap.midY)
            var tracker = TouchTracker<Int>()
            XCTAssertEqual(tracker.handle(.began, id: 0, point: point, time: 0, layout: keys),
                           [.scheduleTimer(0, after: 0.35)])
            XCTAssertEqual(tracker.fireTimer(for: 0, at: 0.35, layout: keys, englishPunctuation: false,
                                             canStartCursor: true), [.cursorBegan(x: point.x, at: 0.35)])
            XCTAssertEqual(tracker.handle(.moved, id: 0, point: CGPoint(x: point.x + 30, y: point.y),
                                          time: 0.55, layout: keys), [.cursorMoved(x: point.x + 30, at: 0.55)])
        case .select:
            keyboard.type("nihongo")
            let index = try XCTUnwrap(keyboard.candidates.dropFirst().firstIndex {
                $0.coveredKeys == "nihongo".count
            })
            let expected = keyboard.candidates[index].text
            XCTAssertNotEqual(expected, keyboard.candidates.first?.text)
            keyboard.send(.select(index))
            XCTAssertEqual(keyboard.host.text, expected)
        case .enter:
            keyboard.type("nihongo")
            keyboard.press(.enter)
            XCTAssertEqual(keyboard.host.text, "nihongo")
        case .backspace:
            keyboard.type("nihongox")
            keyboard.press(.backspace)
            XCTAssertEqual(keyboard.typing.composition?.remaining, "nihongo")
            XCTAssertTrue(keyboard.host.text.isEmpty)
        case .expand:
            keyboard.type("zhi")
            let layout = layout(keyboard)
            let collapsed = BarLayout(width: layout.bounds.width, hasCandidates: !keyboard.candidates.isEmpty,
                                      overlay: .keys)
            let expanded = BarLayout(width: layout.bounds.width, hasCandidates: !keyboard.candidates.isEmpty,
                                     overlay: .candidates)
            XCTAssertEqual(collapsed.expand?.action, .expand)
            XCTAssertEqual(expanded.expand?.action, .expand)
            XCTAssertEqual(collapsed.expand?.rect.maxX, layout.bounds.maxX)
            XCTAssertEqual(collapsed.expand?.title, "展开候选")
            XCTAssertEqual(expanded.expand?.title, "收起候选")
            var tracker = TouchTracker<Int>()
            for (bar, keys) in [(collapsed, layout), (expanded, nil)] {
                let rect = try XCTUnwrap(bar.expand?.rect)
                let point = CGPoint(x: rect.midX, y: rect.midY)
                _ = tracker.handle(.began, id: 0, point: point, time: 1, layout: keys, bar: bar)
                XCTAssertEqual(tracker.handle(.ended, id: 0, point: point, time: 1.1, layout: keys, bar: bar),
                               [.bar(.expand)])
            }
            XCTAssertTrue(keyboard.typing.goToPage(1, host: keyboard.host))
            XCTAssertTrue(keyboard.typing.goToPage(0, host: keyboard.host))
            XCTAssertTrue(keyboard.host.text.isEmpty)
        case .filter:
            keyboard.type(TrialGuide.japaneseFilterExample.keys)
            let panel = CandidatePanelLayout(area: layout(keyboard).keyArea, selected: .auto,
                                             active: true, japanese: true, english: true)
            XCTAssertEqual(panel.filters.map(\.title), TrialGuide.filters)
            for language in [Language.chinese, .japanese, .english, .auto] {
                keyboard.send(.filter(language))
                XCTAssertEqual(keyboard.typing.composition?.forcedLanguage, language)
                XCTAssertFalse(keyboard.candidates.isEmpty)
                if language != .auto {
                    XCTAssertTrue(keyboard.candidates.allSatisfy { $0.language == language })
                }
            }
            keyboard.send(.filter(.japanese))
            let index = try XCTUnwrap(keyboard.candidates.firstIndex { $0.text == TrialGuide.japaneseFilterExample.result })
            keyboard.send(.select(index))
            XCTAssertEqual(keyboard.host.text, TrialGuide.japaneseFilterExample.result)
        case .reading:
            keyboard.type("nihongo")
            let index = try XCTUnwrap(keyboard.candidates.firstIndex { $0.text == "日本語" })
            let items = keyboard.candidates.map(CandidateItem.init)
            XCTAssertTrue(items[index].note.contains("にほんご"))
            let theme = KeyboardTheme(dark: false)
            XCTAssertNil(CandidateLayout(items: items, width: 320, theme: theme).cells[index].noteOrigin)
            XCTAssertNotNil(CandidateLayout(items: items, width: 320, theme: theme, grid: true).cells[index].noteOrigin)
        case .english:
            try verifyDirectEnglish(keyboard, example: TrialGuide.directEnglish)
        case .shift, .capsLock:
            keyboard.press(.english)
            var keyState = KeyState()
            XCTAssertNil(keyState.tap(.shift, at: 1))
            if behavior == .capsLock { XCTAssertNil(keyState.tap(.shift, at: 1.15)) }
            keyboard.send(try XCTUnwrap(keyState.tap(.letter("a"), at: 2)))
            keyboard.send(try XCTUnwrap(keyState.tap(.letter("b"), at: 3)))
            if behavior == .capsLock {
                XCTAssertEqual(keyState.shift, .locked)
                XCTAssertNil(keyState.tap(.shift, at: 4))
            }
            keyboard.send(try XCTUnwrap(keyState.tap(.letter("c"), at: 5)))
            XCTAssertEqual(keyboard.host.text, behavior == .capsLock ? "ABc" : "Abc")
        case .quanpinKeys:
            keyboard.type("lv")
            XCTAssertTrue(keyboard.candidates.contains { $0.text == "绿" && $0.coveredKeys == 2 })
        case .xiaoheKeys:
            let xiaohe = harness(dictionary, scheme: .xiaohe)
            for (keys, candidate) in [("vsgo", "中国"), ("igru", "承る"), ("uijp", "世界"), ("mktm", "明天")] {
                xiaohe.reset()
                xiaohe.type(keys)
                XCTAssertTrue(xiaohe.candidates.contains { $0.text == candidate }, keys)
            }
        case .weiruanKeys:
            let microsoft = harness(dictionary, scheme: .weiruan)
            let layout = layout(microsoft, scheme: .weiruan)
            let semicolon = try XCTUnwrap(layout.keys.first { $0.key == .letter(";") })
            XCTAssertEqual(semicolon.hit.minY, layout.keys.first { $0.key == .letter("a") }?.hit.minY)
            microsoft.type("m;tm")
            microsoft.press(.space)
            XCTAssertEqual(microsoft.host.text, "明天")
        case .schemeExamples:
            let directory = try workspace()
            let app = AppPreferences(container: directory)
            var settings = try app.load()
            settings.scheme = TrialGuide.Scheme.weiruan.rawValue
            try app.save(settings)
            let typing = Typing(dictionary: dictionary, groupContainer: { directory })
            XCTAssertEqual(typing.settings.scheme, settings.scheme)
            XCTAssertEqual(TrialGuide.Scheme(rawValue: typing.settings.scheme), .weiruan)
        case .punctuation:
            XCTAssertEqual(keyboard.typing.settings.punctuation, .followLanguage)
            for (before, comma) in [("中文", "，"), ("かな", "，"), ("English", ","), ("20", "，")] {
                XCTAssertEqual(keyboard.typing.commaTitle(before: before), comma)
            }
            keyboard.type("zhongguo")
            XCTAssertEqual(keyboard.typing.commaTitle(before: keyboard.host.beforeInput), "，")
            keyboard.press(.comma)
            XCTAssertEqual(keyboard.host.text, "中国，")
        case .commaCycle:
            for (index, comma) in TrialGuide.commaCycle.enumerated() {
                keyboard.send(.key(Key(character: ","), 1 + Double(index) * 0.1))
                XCTAssertEqual(keyboard.host.text, comma)
            }
        case .longPressComma:
            let keyboardLayout = layout(keyboard)
            let comma = try XCTUnwrap(keyboardLayout.keys.first { $0.key == .comma })
            var tracker = TouchTracker<Int>()
            let point = CGPoint(x: comma.hit.midX, y: comma.hit.midY)
            XCTAssertEqual(tracker.handle(.began, id: 0, point: point, time: 1, layout: keyboardLayout),
                           [.scheduleTimer(0, after: 0.38)])
            _ = tracker.fireTimer(for: 0, at: 1.38, layout: keyboardLayout, englishPunctuation: false)
            _ = tracker.handle(.ended, id: 0, point: point, time: 1.4, layout: keyboardLayout)
            let period = try XCTUnwrap(tracker.choices.first { $0.label == TrialGuide.longPressPunctuation })
            let choice = CGPoint(x: period.hit.midX, y: period.hit.midY)
            _ = tracker.handle(.began, id: 1, point: choice, time: 1.5, layout: keyboardLayout)
            XCTAssertEqual(tracker.handle(.ended, id: 1, point: choice, time: 1.6, layout: keyboardLayout),
                           [.key(period.key, at: 1.6, repeating: false)])
            keyboard.press(period.key)
            XCTAssertEqual(keyboard.host.text, TrialGuide.longPressPunctuation)
        case .numbers:
            XCTAssertEqual(layout(keyboard).keys.first { $0.key == .numbers }?.label, "123")
            keyboard.press(.numbers)
            XCTAssertEqual(keyboard.keys.panel, .numbers)
            for period in [".", "。"] {
                let key = try XCTUnwrap(layout(keyboard).keys.first { $0.label == period }).key
                keyboard.press(key)
                XCTAssertEqual(keyboard.host.text, period)
                keyboard.press(.backspace)
            }
            let numbers = layout(keyboard)
            XCTAssertTrue(numbers.keys.contains { $0.key == .symbol("@") })
            keyboard.press(try XCTUnwrap(numbers.keys.first { $0.key == .digit("7") }).key)
            XCTAssertEqual(keyboard.host.text, "7")
            XCTAssertEqual(numbers.keys.first { $0.key == .alphabet }?.label, "拼音")
            keyboard.press(.alphabet)
            XCTAssertEqual(keyboard.keys.panel, .letters)
        case .romaji:
            for scheme in TrialGuide.Scheme.allCases {
                let keyboard = harness(dictionary, scheme: scheme)
                keyboard.type(TrialGuide.japaneseFilterExample.keys)
                XCTAssertEqual(keyboard.candidates.first?.text, TrialGuide.japaneseFilterExample.result)
            }
        case .mandarinReading:
            keyboard.type("chengru")
            XCTAssertTrue(keyboard.candidates.contains { $0.text == "承る" && $0.language == .japanese })
        case .partialSelection, .undoPartial:
            let xiaohe = harness(dictionary, scheme: .xiaohe)
            xiaohe.type("xnhe")
            let prefix = try XCTUnwrap(xiaohe.candidates.firstIndex { $0.text == "小" && $0.coveredKeys == 2 })
            xiaohe.send(.select(prefix))
            XCTAssertEqual(xiaohe.typing.composition?.selected, "小")
            XCTAssertEqual(xiaohe.typing.composition?.remaining, "he")
            XCTAssertTrue(xiaohe.host.text.isEmpty)
            if behavior == .undoPartial {
                xiaohe.press(.backspace)
                XCTAssertEqual(xiaohe.typing.composition?.selected, "")
                XCTAssertEqual(xiaohe.typing.composition?.remaining, "xnhe")
            } else {
                let rest = try XCTUnwrap(xiaohe.candidates.firstIndex { $0.text == "和" })
                xiaohe.send(.select(rest))
                XCTAssertEqual(xiaohe.host.text, "小和")
            }
        case .learning, .incognito, .clearLearning, .offline:
            try verifyPrivacy(behavior, dictionary: dictionary)
        }
    }

    private func verifyDirectEnglish(_ harness: Harness, example: TrialGuide.Input) throws {
        XCTAssertEqual(layout(harness).keys.first { $0.key == .english }?.label, "中")
        harness.press(.english)
        XCTAssertEqual(layout(harness).keys.first { $0.key == .english }?.label, "英")
        harness.type(example.keys)
        XCTAssertEqual(harness.host.text, example.result)
        XCTAssertTrue(harness.candidates.isEmpty)
        harness.press(.english)
        XCTAssertEqual(layout(harness).keys.first { $0.key == .english }?.label, "中")
        harness.type("zhongguo")
        XCTAssertTrue(harness.typing.composition?.isActive == true)
    }

    private func rankedCandidate(_ text: String, in harness: Harness, label: String) throws -> Int {
        let candidates = harness.candidates.prefix(3)
        return try XCTUnwrap(candidates.firstIndex { $0.text == text },
                             "\(label), top 3: \(candidates.map(\.text))")
    }

    private func verifyPartial(_ harness: Harness, example: TrialGuide.Input, label: String) throws {
        harness.type(example.keys)
        let first = try rankedCandidate(UsageGuide.partialPrefix, in: harness, label: label)
        harness.send(.select(first))
        XCTAssertEqual(harness.typing.composition?.selected, UsageGuide.partialPrefix)
        XCTAssertTrue(harness.host.text.isEmpty)
        let second = try rankedCandidate(UsageGuide.partialSuffix, in: harness, label: label)
        harness.send(.select(second))
        XCTAssertEqual(harness.host.text, example.result)
        print("\(label): \(UsageGuide.partialPrefix) #\(first + 1), \(UsageGuide.partialSuffix) #\(second + 1)")
    }

    private func workspace() throws -> URL {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        addTeardownBlock { try FileManager.default.removeItem(at: directory) }
        return directory
    }

    private func verifyPrivacy(_ behavior: UsageGuide.Behavior, dictionary: URL) throws {
        let root = try workspace()
        let local = root.appendingPathComponent("keyboard")
        let keyboard = harness(dictionary, incognito: behavior == .incognito, directory: local)
        XCTAssertTrue(keyboard.typing.memoryAttached)
        let journal = local.appendingPathComponent("memory.log")
        let before = try? Data(contentsOf: journal)
        let learned = "にほんご"
        let keys = "nihongo"
        keyboard.type(keys)
        let originalRank = try XCTUnwrap(keyboard.candidates.firstIndex { $0.text == learned })
        XCTAssertGreaterThan(originalRank, 0)
        for _ in 0..<3 {
            let index = try XCTUnwrap(keyboard.candidates.firstIndex { $0.text == learned })
            keyboard.send(.select(index))
            XCTAssertEqual(keyboard.host.text, learned)
            keyboard.reset()
            keyboard.type(keys)
        }
        let rank = try XCTUnwrap(keyboard.candidates.firstIndex { $0.text == learned })
        if behavior == .incognito {
            XCTAssertEqual(rank, originalRank)
            XCTAssertEqual(try? Data(contentsOf: journal), before)
        } else {
            XCTAssertLessThan(rank, originalRank)
            XCTAssertNotEqual(try Data(contentsOf: journal), before)
        }
        if behavior == .offline {
            let file = SettingsFile(url: local.appendingPathComponent("settings.json"))
            var settings = AppPreferences.defaults
            settings.scheme = "xiaohe"
            try file.save(settings)
            var source: KeyboardPreferences.Source?
            keyboard.typing.prepareAppearance { source = $0 } cleared: { _ in XCTFail("Unexpected clear") }
            XCTAssertEqual(source, .local)
            XCTAssertEqual(keyboard.typing.settings.scheme, "xiaohe")
            keyboard.reset()
            keyboard.type("mktm")
            keyboard.press(.space)
            XCTAssertEqual(keyboard.host.text, "明天")
        }
        if behavior == .clearLearning {
            let group = root.appendingPathComponent("group")
            let app = AppPreferences(container: group)
            let request = try app.requestClear()
            let typing = Typing(dictionary: dictionary, directory: local, groupContainer: { group })
            var cleared: [UUID] = []
            typing.prepareAppearance { _ in } cleared: { cleared.append($0) }
            typing.prepareAppearance { _ in } cleared: { cleared.append($0) }
            XCTAssertEqual(cleared, [request])
            let after = harness(dictionary, directory: local)
            after.type(keys)
            XCTAssertEqual(after.candidates.firstIndex { $0.text == learned }, originalRank)
        }
    }
}
