import Foundation
import FusionKit
import XCTest
@testable import KeyboardKit

final class PunctuationTitleTests: XCTestCase {
    private final class Host: InputHost {
        var prefix: String?
        var committed = ""
        var marked: String?
        /// Hosts may report less than the document holds, such as only the current paragraph.
        var visible: String??
        var beforeInput: String? { visible ?? prefix.map { $0 + committed } }
        let hasSelection = false

        init(_ prefix: String?) { self.prefix = prefix }
        func insertText(_ text: String) { committed += text }
        func setMarkedText(_ text: String, selectedRange: NSRange) { marked = text }
        func unmarkText() { committed += marked ?? ""; marked = nil }
        func deleteBackward() { if !committed.isEmpty { committed.removeLast() } }
    }

    private func typing(settings: Settings = AppPreferences.defaults) throws -> Typing {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"])
        let typing = Typing(dictionary: URL(fileURLWithPath: path), settings: settings)
        XCTAssertFalse(typing.dictionaryFailed)
        return typing
    }

    private let titles = [
        "1 2 3 4 5 6 7 8 9 0 - / ： ； （ ） ￥ & @ “ . 。 ， ？ ！ ‘",
        "【 】 { } # % …… * + = —— 、 | ～ 《 》 € £ ¥ • ° … ¿ ¡ ·",
    ]
    private let halfwidthTitles = [
        "1 2 3 4 5 6 7 8 9 0 - / : ; ( ) $ & @ \" . 。 , ? ! '",
        "[ ] { } # % ^ * + = _ \\ | ~ < > € £ ¥ • ° … ¿ ¡ `",
    ]
    private let fullwidthTitles = [
        "1 2 3 4 5 6 7 8 9 0 － ／ ： ； （ ） ￥ ＆ ＠ “ . 。 ， ？ ！ ‘",
        "【 】 ｛ ｝ ＃ ％ …… ＊ ＋ ＝ —— 、 ｜ ～ 《 》 € £ ¥ • ° … ¿ ¡ ·",
    ]

    func testEveryPanelCharacterMatchesTheCommitInBothModes() throws {
        XCTAssertEqual(AppPreferences.defaults.punctuation, .followLanguage)
        for mode in PunctuationMode.allCases { try checkEveryPanelCharacter(mode) }
    }

    private func checkEveryPanelCharacter(_ mode: PunctuationMode) throws {
        var settings = AppPreferences.defaults
        settings.punctuation = mode
        let typing = try typing(settings: settings)
        let contexts: [(String?, Bool)] = [
            ("", false), (nil, false), ("中文", false), ("English", true), ("20", false),
            ("かな", false), ("iPhone。", true), ("我用 iPhone", false), ("I love 寿司", true),
        ]
        for (prefix, english) in contexts {
            for (index, panel) in [KeyboardPanel.numbers, .symbols].enumerated() {
                let frames = layout(panel, titles: typing.punctuationTitles(on: panel, before: prefix)).keys
                let printable = frames.filter {
                    switch $0.key {
                    case .digit, .symbol: return true
                    default: return false
                    }
                }
                let marks = mode == .alwaysFullwidth ? fullwidthTitles : english ? halfwidthTitles : titles
                let expected = marks[index].split(separator: " ").map(String.init)
                XCTAssertEqual(printable.map(\.label), expected, "\(mode), \(prefix as Any), \(panel)")
                for (frame, expected) in zip(printable, expected) {
                    let host = Host(prefix)
                    typing.send(.finish, to: host)
                    switch frame.key {
                    case .digit(let scalar): typing.send(.digit(scalar), to: host)
                    case .symbol(let scalar): typing.send(.key(Key(character: scalar), 0), to: host)
                    default: XCTFail("Unexpected panel character")
                    }
                    XCTAssertEqual(host.committed, expected, "\(mode), \(prefix as Any), \(frame.key)")
                }
            }
        }
    }

    func testPreviewUsesTheLastCommitWhenTheVisibleTextSettlesNothing() throws {
        let typing = try typing()
        for (letters, language) in [("zhongguo", Language.chinese), ("nihongo", .japanese), ("example", .english)] {
            for visible: String? in ["", nil, "\n", "😀\n", "20 "] {
                for (key, chinese) in [("(", "（"), (",", "，"), ("?", "？"), ("[", "【"), ("/", "/")] {
                    let host = Host("")
                    typing.send(.finish, to: host)
                    for letter in letters.unicodeScalars { typing.send(.key(Key(character: letter), 0), to: host) }
                    typing.send(.filter(language), to: host)
                    XCTAssertEqual(typing.composition?.candidates.first?.language, language, letters)
                    typing.send(.select(0), to: host)
                    host.visible = .some(visible)
                    host.committed = ""
                    let scalar = try XCTUnwrap(key.unicodeScalars.first)
                    let expected = language == .english ? key : chinese
                    let titles = [KeyboardPanel.numbers, .symbols].map { typing.punctuationTitles(on: $0, before: visible) }
                    XCTAssertEqual(titles.compactMap { $0[scalar] }.first ?? key, expected, "\(language), \(visible as Any), \(key)")
                    typing.send(.key(Key(character: scalar), 1), to: host)
                    XCTAssertEqual(host.committed, expected, "\(language), \(visible as Any), \(key)")
                }
            }
        }
    }

    func testEnglishPanelUsesTheLiteralAndPreviewKeepsTheActiveComposition() throws {
        let typing = try typing()
        let host = Host("“")
        for key in "zhongguo".unicodeScalars {
            typing.send(.key(Key(character: key), 0), to: host)
        }
        let composition = typing.composition
        let panel = typing.punctuationTitles(on: .numbers, before: host.beforeInput)
        XCTAssertEqual(panel[","], "，")
        XCTAssertNil(panel["."])
        XCTAssertEqual(panel["\""], "”")
        XCTAssertNil(panel["'"])
        XCTAssertNil(panel["-"])
        XCTAssertEqual(typing.composition, composition)
        XCTAssertTrue(typing.punctuationTitles(on: .letters, before: "20").isEmpty)
        typing.send(.key(Key(character: "\""), 1), to: host)
        XCTAssertEqual(host.committed, "中国”")
        typing.send(.toggleEnglish, to: host)
        for page in [KeyboardPanel.numbers, .symbols] {
            XCTAssertTrue(typing.punctuationTitles(on: page, before: "中文").isEmpty)
        }
        XCTAssertEqual(typing.commaTitle(before: "中文"), ",")
    }

    func testQuotePreviewClosesTheQuoteBeforeTheCaret() throws {
        let typing = try typing()
        for (before, double, single) in [("他说“hello", "”", "‘"), ("他说“你好”", "“", "‘"), ("‘好", "“", "’")] {
            let titles = typing.punctuationTitles(on: .numbers, before: before)
            XCTAssertEqual(titles["\""], double, before)
            XCTAssertEqual(titles["'"], single, before)
            let host = Host(before)
            typing.send(.finish, to: host)
            typing.send(.key(Key(character: "\""), 0), to: host)
            XCTAssertEqual(host.committed, double, before)
        }
    }

    func testAngleBracketCommitsTheFirstCandidateInsteadOfTurningAPage() throws {
        let typing = try typing()
        XCTAssertTrue(typing.settings.pagingBrackets)
        for updated in [false, true] {
            if updated {
                var next = typing.settings
                next.incognito = true
                XCTAssertTrue(typing.replaceSettings(next))
                XCTAssertTrue(typing.settings.pagingBrackets)
            }
            for (key, title) in [("<", "《"), (">", "》"), ("=", "=")] {
                let host = Host("")
                typing.send(.finish, to: host)
                for letter in "zhongguo".unicodeScalars { typing.send(.key(Key(character: letter), 0), to: host) }
                let scalar = try XCTUnwrap(key.unicodeScalars.first)
                XCTAssertEqual(typing.punctuationTitles(on: .symbols, before: "")[scalar] ?? key, title)
                typing.send(.key(Key(character: scalar), 1), to: host)
                XCTAssertEqual(host.committed, "中国" + title)
            }
        }
    }

    func testTwoCharacterTitlesFitTheirCapsAndBubbles() throws {
        let typing = try typing()
        let drawing = KeyboardDrawing(theme: KeyboardTheme(dark: false))
        let keys = layout(.symbols, titles: typing.punctuationTitles(on: .symbols, before: nil), width: 320)
        for label in ["……", "——"] {
            let frame = try XCTUnwrap(keys.keys.first { $0.label == label })
            for (artwork, rect) in [(drawing.key(frame, shift: .lower), frame.cap),
                                     (drawing.key(frame, shift: .lower, pressed: true), frame.cap),
                                     (drawing.bubble(frame, layout: keys, shift: .lower), keys.bubble(for: frame))] {
                let inks = artwork.compactMap { item -> CGRect? in
                    if case .ink(let bounds, _) = item { return bounds }
                    return nil
                }
                XCTAssertEqual(inks.count, 1)
                for ink in inks { XCTAssertTrue(rect.contains(ink), "\(label) \(ink) outside \(rect)") }
            }
        }
    }

    private func layout(_ panel: KeyboardPanel, titles: [Unicode.Scalar: String], width: CGFloat = 402) -> KeyboardLayout {
        var state = KeyState()
        state.restorePanel(panel)
        return KeyboardLayout(size: KeyboardLayout.fittingSize(width: width, compactHeight: false),
                              state: state, english: false, globe: false, returnTitle: "", comma: "，",
                              punctuationTitles: titles)
    }
}
