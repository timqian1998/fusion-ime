import Foundation
import FusionKit
import XCTest
@testable import KeyboardKit

final class MarkedTextTests: XCTestCase {
    private enum Call: Equatable {
        case mark(String, NSRange)
        case insert(String)
        case unmark
        case delete
    }

    private final class Host: InputHost {
        var calls: [Call] = []
        var committed = ""
        var marked: String?
        var beforeInput: String? { committed }
        var hasSelection = false

        func setMarkedText(_ text: String, selectedRange: NSRange) {
            calls.append(.mark(text, selectedRange))
            marked = text
        }

        func unmarkText() {
            calls.append(.unmark)
            committed += marked ?? ""
            marked = nil
        }

        func insertText(_ text: String) {
            calls.append(.insert(text))
            committed += text
        }

        func deleteBackward() {
            calls.append(.delete)
            if !committed.isEmpty { committed.removeLast() }
        }
    }

    private func setup() throws -> (StartupInput, Typing, Host) {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["FUSION_IME_TEST_DICT"])
        let typing = Typing(dictionary: URL(fileURLWithPath: path))
        XCTAssertFalse(typing.dictionaryFailed)
        let input = StartupInput()
        let host = Host()
        input.ready(typing, host: host)
        return (input, typing, host)
    }

    private func type(_ keys: String, input: StartupInput, host: Host, deferReading: Bool = false) {
        for key in keys.unicodeScalars {
            input.send(.key(Key(character: key), 0), to: host, deferReading: deferReading)
        }
    }

    private func mark(_ text: String) -> Call { .mark(text, NSRange(location: text.utf16.count, length: 0)) }

    func testTypingBackspaceAndDeletingTheLastMarkedLetter() throws {
        let (input, _, host) = try setup()
        type("zhongguo", input: input, host: host)
        XCTAssertEqual(host.calls.first, mark("z"))
        XCTAssertEqual(host.calls.last, mark("zhong guo"))
        XCTAssertTrue(host.committed.isEmpty)
        input.send(.key(Key(.backspace), 1), to: host)
        XCTAssertEqual(host.calls.last, mark("zhong gu"))
        input.finish(host: host)
        host.calls.removeAll()
        type("a", input: input, host: host)
        input.send(.key(Key(.backspace), 2), to: host)
        input.send(.key(Key(.backspace), 3), to: host)
        XCTAssertEqual(host.calls, [mark("a"), mark(""), .unmark, .delete])
    }

    func testSelectionReplacesMarkedTextAndPredictionInsertsAtCaret() throws {
        let (input, typing, host) = try setup()
        type("zhongguo", input: input, host: host)
        host.calls.removeAll()
        input.send(.select(0), to: host)
        XCTAssertEqual(host.calls, [mark("中国"), .unmark])
        XCTAssertEqual(host.committed, "中国")
        XCTAssertNil(host.marked)
        let prediction = try XCTUnwrap(typing.composition?.candidates.first?.text)
        input.send(.select(0), to: host)
        XCTAssertEqual(host.calls.last, .insert(prediction))
    }

    func testPartialSelectionUpdatesInlineReadingAndCanBeUndone() throws {
        let (input, typing, host) = try setup()
        var settings = typing.settings
        settings.scheme = "xiaohe"
        XCTAssertTrue(typing.replaceSettings(settings))
        type("xnhe", input: input, host: host)
        let first = try XCTUnwrap(typing.composition?.candidates.firstIndex { $0.text == "小" && $0.coveredKeys == 2 })
        let before = try XCTUnwrap(host.marked)
        host.calls.removeAll()
        input.send(.select(first), to: host)
        let partial = try XCTUnwrap(host.marked)
        XCTAssertTrue(partial.hasPrefix("小 "))
        XCTAssertEqual(host.calls, [mark(partial)])
        input.send(.key(Key(.backspace), 1), to: host)
        XCTAssertEqual(host.calls, [mark(partial), mark(before)])
        input.send(.select(first), to: host)
        let last = try XCTUnwrap(typing.composition?.candidates.firstIndex { $0.text == "和" })
        input.send(.select(last), to: host)
        XCTAssertEqual(Array(host.calls.suffix(2)), [mark("小和"), .unmark])
        XCTAssertEqual(host.committed, "小和")
    }

    func testHideAndExternalMoveUnmarkExactlyOnceAndClearTheSession() throws {
        let (input, typing, host) = try setup()
        type("zhongguo", input: input, host: host)
        host.calls.removeAll()
        input.finish(host: host)
        input.finish(host: host)
        XCTAssertEqual(host.calls, [.unmark])
        XCTAssertEqual(host.committed, "zhong guo")
        XCTAssertNil(typing.composition)

        type("a", input: input, host: host)
        host.calls.removeAll()
        // The old document is finished before subsequent keys target the new caret.
        input.finish(host: host)
        let newCaret = Host()
        newCaret.committed = "前缀"
        input.send(.select(0), to: newCaret)
        type("ni", input: input, host: newCaret)
        XCTAssertEqual(host.calls, [.unmark])
        XCTAssertEqual(newCaret.committed, "前缀")
        XCTAssertEqual(newCaret.calls, [mark("n"), mark("ni")])
    }

    func testFilterAndPageNavigationLeaveTheHostMarkAlone() throws {
        let (input, typing, host) = try setup()
        type("shi", input: input, host: host)
        host.calls.removeAll()
        XCTAssertTrue(typing.goToPage(1, host: host))
        XCTAssertTrue(typing.goToPage(0, host: host))
        input.send(.filter(.japanese), to: host)
        XCTAssertEqual(typing.composition?.forcedLanguage, .japanese)
        input.send(.filter(.auto), to: host)
        XCTAssertEqual(typing.composition?.forcedLanguage, .auto)
        XCTAssertEqual(typing.composition?.remaining, "shi")
        XCTAssertTrue(host.calls.isEmpty)
    }

    func testRapidKeysPublishCandidatesAndOnlyWriteTheNewestReading() throws {
        let (input, typing, host) = try setup()
        type("zhongguo", input: input, host: host, deferReading: true)
        XCTAssertEqual(typing.composition?.candidates.first?.text, "中国")
        XCTAssertTrue(host.calls.isEmpty)
        typing.flushPendingReading(to: host)
        typing.flushPendingReading(to: host)
        XCTAssertEqual(host.calls, [mark("zhong guo")])
    }

    func testIdleReadingWritesImmediatelyAndBurstWritesTheLatestOnFlush() throws {
        let (input, typing, host) = try setup()
        var cadence = ReadingCadence()
        func send(_ key: Unicode.Scalar, at time: TimeInterval) {
            let deferReading = cadence.shouldDefer(keyAt: time, alreadyQueued: typing.hasPendingReading)
            input.send(.key(Key(character: key), time), to: host, deferReading: deferReading)
        }
        send("n", at: 1)
        XCTAssertEqual(host.calls, [mark("n")])
        cadence.didWrite(returnedAt: 1.002)

        send("i", at: 1.010)
        send("h", at: 1.013)
        XCTAssertTrue(typing.hasPendingReading)
        XCTAssertEqual(host.calls, [mark("n")])
        typing.flushPendingReading(to: host)
        typing.flushPendingReading(to: host)
        XCTAssertEqual(host.calls, [mark("n"), mark("ni h")])
        cadence.didWrite(returnedAt: 1.030)
        send("a", at: 1.100)
        XCTAssertFalse(typing.hasPendingReading)
        XCTAssertEqual(host.calls.last, mark("ni ha"))
    }

    func testAKeyThatArrivedDuringASlowHostWriteIsCoalesced() {
        var cadence = ReadingCadence()
        XCTAssertFalse(cadence.shouldDefer(keyAt: 1, alreadyQueued: false))
        cadence.didWrite(returnedAt: 1.040)
        XCTAssertTrue(cadence.shouldDefer(keyAt: 1.030, alreadyQueued: false))
        XCTAssertTrue(cadence.shouldDefer(keyAt: 1.080, alreadyQueued: true))
        XCTAssertFalse(cadence.shouldDefer(keyAt: 1.120, alreadyQueued: false))
    }

    func testSelectionReplacesTheMarkAndCancelsQueuedReading() throws {
        for flushFirst in [false, true] {
            let (input, typing, host) = try setup()
            type("zhong", input: input, host: host, deferReading: true)
            if flushFirst { typing.flushPendingReading(to: host) }
            type("guo", input: input, host: host, deferReading: true)
            input.send(.select(0), to: host)
            typing.flushPendingReading(to: host)
            XCTAssertEqual(host.calls, flushFirst ? [mark("zhong"), mark("中国"), .unmark] : [.insert("中国")])
            XCTAssertEqual(host.committed, "中国")
            XCTAssertNil(host.marked)
        }
    }

    func testLiteralCombinesWithTheCommitWhetherTheReadingWasWrittenOrDeferred() throws {
        for (action, text) in [(InputAction.digit("1"), "中国1"), (.key(Key(character: "。"), 1), "中国。")] {
            for deferred in [false, true] {
                let (input, typing, host) = try setup()
                type("zhongguo", input: input, host: host, deferReading: deferred)
                host.calls.removeAll()
                input.send(action, to: host)
                typing.flushPendingReading(to: host)
                XCTAssertEqual(host.calls, deferred ? [.insert(text)] : [mark(text), .unmark])
                XCTAssertEqual(host.committed, text)
            }
        }
    }

    func testDeletingToEmptyCancelsQueuedReading() throws {
        let (input, typing, host) = try setup()
        type("an", input: input, host: host, deferReading: true)
        input.send(.key(Key(.backspace), 1), to: host, deferReading: true)
        XCTAssertTrue(host.calls.isEmpty)
        input.send(.key(Key(.backspace), 2), to: host, deferReading: true)
        typing.flushPendingReading(to: host)
        XCTAssertTrue(host.calls.isEmpty)
        XCTAssertEqual(host.committed, "")
    }

    func testHideFlushesLatestReadingButMovingCaretDiscardsIt() throws {
        let (input, typing, host) = try setup()
        type("ni", input: input, host: host, deferReading: true)
        typing.flushPendingReading(to: host)
        type("hao", input: input, host: host, deferReading: true)
        input.finish(host: host)
        typing.flushPendingReading(to: host)
        XCTAssertEqual(host.calls, [mark("ni"), mark("ni hao"), .unmark])
        XCTAssertEqual(host.committed, "ni hao")

        type("z", input: input, host: host)
        type("hong", input: input, host: host, deferReading: true)
        host.calls.removeAll()
        input.finish(host: host, preservingPendingReading: false)
        typing.flushPendingReading(to: host)
        XCTAssertEqual(host.calls, [.unmark])
        XCTAssertNil(typing.composition)
    }
}
