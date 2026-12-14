import CoreGraphics
import Foundation
import FusionKit
import XCTest
@testable import KeyboardKit

/// M35: the 123 page lists both periods, and each always types itself.
final class PeriodKeyTests: XCTestCase {
    private final class Host: InputHost {
        var text: String
        var marked: String?
        /// Some hosts report nothing before the caret.
        var reports = true
        var beforeInput: String? { reports ? text : nil }
        let hasSelection = false

        init(_ text: String = "") { self.text = text }
        func insertText(_ added: String) { text += added }
        func setMarkedText(_ text: String, selectedRange: NSRange) { marked = text }
        func unmarkText() { text += marked ?? ""; marked = nil }
        func deleteBackward() { if !text.isEmpty { text.removeLast() } }
    }

    private let periods: [KeyboardKey] = [.digit("."), .symbol("。")]

    private func typing(_ change: (inout Settings) -> Void = { _ in }) throws -> Typing {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"])
        var settings = AppPreferences.defaults
        change(&settings)
        let typing = Typing(dictionary: URL(fileURLWithPath: path), settings: settings)
        XCTAssertFalse(typing.dictionaryFailed)
        return typing
    }

    private func layout(titles: [Unicode.Scalar: String] = [:], width: CGFloat = 402, compact: Bool = false) -> KeyboardLayout {
        var state = KeyState()
        state.restorePanel(.numbers)
        return KeyboardLayout(size: KeyboardLayout.fittingSize(width: width, compactHeight: compact),
                              state: state, english: false, globe: false, returnTitle: "", comma: "，",
                              punctuationTitles: titles)
    }

    private func press(_ key: KeyboardKey, at time: TimeInterval = 0, _ typing: Typing, _ host: Host) throws {
        var state = KeyState()
        state.restorePanel(.numbers)
        typing.send(try XCTUnwrap(state.tap(key, at: time)), to: host)
    }

    private func type(_ letters: String, _ typing: Typing, _ host: Host) {
        for letter in letters.unicodeScalars { typing.send(.key(Key(character: letter), 0), to: host) }
    }

    func testBothPeriodsSitSideBySideAndEveryKeyStaysWiderThanALetter() throws {
        for (width, compact) in [(320.0, false), (375, false), (402, false), (440, false), (568, true), (874, true), (1032, false)] {
            let keys = layout(width: width, compact: compact).keys
            let backspace = try XCTUnwrap(keys.first { $0.key == .backspace })
            let row = keys.filter { $0.hit.minY == backspace.hit.minY }
            XCTAssertEqual(row.map(\.label), ["#+=", ".", "。", ",", "?", "!", "'", "⌫"])
            XCTAssertEqual(row[1...2].map(\.key), periods)
            let digit = try XCTUnwrap(keys.first { $0.key == .digit("1") })
            for key in row { XCTAssertGreaterThan(key.cap.width, digit.cap.width, "\(key.label) \(width)") }
            for (left, right) in zip(row, row.dropFirst()) { XCTAssertEqual(left.hit.maxX, right.hit.minX, accuracy: 0.001) }
        }
    }

    func testPeriodsIgnoreTheTextTheModeAndTheLastCommit() throws {
        for mode in PunctuationMode.allCases {
            let typing = try typing { $0.punctuation = mode }
            for (letters, language) in [("", Language.auto), ("zhongguo", .chinese), ("example", .english)] {
                for before: String? in ["", nil, "中文", "かな", "English", "今天买了3", "I bought 3", "你好。", "Done."] {
                    for (key, mark) in zip(periods, [".", "。"]) {
                        let host = Host()
                        typing.send(.finish, to: host)
                        if language != .auto {
                            type(letters, typing, host)
                            typing.send(.filter(language), to: host)
                            typing.send(.select(0), to: host)
                        }
                        host.text = before ?? ""
                        host.reports = before != nil
                        let titles = typing.punctuationTitles(on: .numbers, before: before)
                        let cap = try XCTUnwrap(layout(titles: titles).keys.first { $0.key == key })
                        XCTAssertEqual(cap.label, mark)
                        // Repeating a key types it again instead of switching to the other width.
                        for time in 0..<3 { try press(key, at: Double(time) / 10, typing, host) }
                        XCTAssertEqual(host.text, (before ?? "") + mark + mark + mark, "\(mode) \(language) \(before as Any)")
                    }
                }
            }
        }
    }

    func testPeriodsCommitTheFirstCandidateAndEndTheRepeatOfOtherKeys() throws {
        for scheme in ["quanpin", "xiaohe"] {
            let typing = try typing { $0.scheme = scheme; $0.predictAfterCommit = true }
            for (key, mark) in zip(periods, [".", "。"]) {
                let host = Host()
                typing.send(.finish, to: host)
                type(scheme == "quanpin" ? "nihao" : "nihc", typing, host)
                XCTAssertEqual(typing.composition?.candidates.first?.text, "你好")
                try press(key, typing, host)
                XCTAssertEqual(host.text, "你好" + mark)
                XCTAssertNil(host.marked)
                XCTAssertFalse(typing.composition?.isActive ?? false)
                XCTAssertFalse(typing.composition?.isPredicting ?? false)
                try press(.symbol(","), at: 1, typing, host)
                try press(key, at: 1.1, typing, host)
                try press(.symbol(","), at: 1.2, typing, host)
                XCTAssertEqual(host.text, "你好" + mark + "，" + mark + "，")
            }
        }
    }

    func testDecimalAfterChineseKeepsTheHalfWidthPeriod() throws {
        let typing = try typing()
        let host = Host("圆周率是")
        for key in [KeyboardKey.digit("3"), .digit("."), .digit("1"), .digit("4"), .symbol("。")] { try press(key, typing, host) }
        XCTAssertEqual(host.text, "圆周率是3.14。")
    }

    func testHalfWidthPeriodStillJoinsAnAddress() throws {
        let typing = try typing()
        let host = Host()
        type("www", typing, host)
        try press(.digit("."), typing, host)
        type("example", typing, host)
        try press(.digit("."), typing, host)
        type("com", typing, host)
        XCTAssertEqual(typing.composition?.remaining, "www.example.com")
        XCTAssertEqual(host.text, "")
        typing.send(.key(Key(.enter), 0), to: host)
        XCTAssertEqual(host.text, "www.example.com")
    }

    func testPeriodsStayFixedInPureEnglish() throws {
        let typing = try typing { $0.englishMode = true }
        for (key, mark) in zip(periods, [".", "。"]) {
            let host = Host("你好")
            try press(key, typing, host)
            XCTAssertEqual(host.text, "你好" + mark)
        }
    }
}
