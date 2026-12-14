import Foundation
import XCTest
@testable import KeyboardKit

final class CursorSlideTests: XCTestCase {
    /// A text view behind the document proxy. Every move is followed by the reports measured on
    /// iOS 26: the proxy's own guess in whole characters, the old context, and the real one.
    private final class Host {
        let document = UUID()
        let text: String
        let utf16: Bool
        /// The readable context stops at line breaks.
        let lines: Bool
        var answers = true
        private(set) var index: Int
        private(set) var offsets: [Int] = []
        private var reports: [DocumentPosition] = []
        private var clock: TimeInterval = 0

        init(_ text: String, utf16: Bool, atEnd: Bool = false, lines: Bool = false) {
            self.text = text
            self.utf16 = utf16
            self.lines = lines
            index = atEnd ? text.utf16.count : 0
        }

        var identity: DocumentWriteGate.Document { .identified(document) }
        var position: DocumentPosition { context(at: index) }
        private var ends: [Int] { (0...text.count).map { text.prefix($0).utf16.count } }

        private func context(at index: Int) -> DocumentPosition {
            var before = String(decoding: text.utf16.prefix(index), as: UTF16.self)
            var after = String(decoding: text.utf16.dropFirst(index), as: UTF16.self)
            if lines {
                before = before.split(separator: "\n", omittingEmptySubsequences: false).last.map(String.init) ?? ""
                after = after.split(separator: "\n", omittingEmptySubsequences: false).first.map(String.init) ?? ""
            }
            return DocumentPosition(document: document, before: before, after: after, selection: nil)
        }

        /// The text before the caret, or nil inside a character.
        var crossed: String? { ends.contains(index) ? String(decoding: text.utf16.prefix(index), as: UTF16.self) : nil }

        private func stepping(_ offset: Int, characters: Bool) -> Int {
            guard characters else { return max(0, min(text.utf16.count, index + offset)) }
            let ends = ends
            let current = ends.lastIndex { $0 <= index } ?? 0
            return ends[max(0, min(ends.count - 1, current + offset))]
        }

        func move(_ offset: Int) {
            guard offset != 0 else { return }
            offsets.append(offset)
            let old = position
            let guess = context(at: stepping(offset, characters: true))
            index = stepping(offset, characters: !utf16)
            if answers { reports = [guess, old, position] }
        }

        /// Polls the host as the controller does, until the cursor stops waiting.
        func settle(_ cursor: inout CursorSlide) {
            for _ in 0..<400 {
                clock += reports.isEmpty ? 0.015 : 0.001
                let report = reports.isEmpty ? (answers ? position : nil) : reports.removeFirst()
                guard let report else { return }
                move(cursor.observe(report, at: clock))
                if reports.isEmpty && !cursor.isWaiting { return }
            }
            XCTFail("The cursor never settled: \(offsets)")
        }

        func slide(_ cursor: inout CursorSlide, to x: CGFloat, after seconds: TimeInterval = 1) {
            clock += seconds
            move(cursor.moved(to: x, at: clock))
        }

        func start() -> CursorSlide {
            var cursor = CursorSlide()
            begin(&cursor)
            return cursor
        }

        func begin(_ cursor: inout CursorSlide) { cursor.start(document: identity, position: position, x: 0, at: clock) }
    }

    func testAccelerationAndBatching() {
        let gains: [(CGFloat, CGFloat)] = [(0, 1), (150, 1), (225, 1.35), (300, 1.7), (650, 1.9), (1000, 2.1), (1200, 2.1)]
        for (speed, gain) in gains { XCTAssertEqual(CursorSlide.gain(for: speed), gain, accuracy: 0.00001) }
        let host = Host(String(repeating: "a", count: 32), utf16: false)
        var slow = host.start()
        XCTAssertEqual(slow.moved(to: 80, at: 0.8), 10)
        var fast = host.start()
        XCTAssertEqual(fast.moved(to: 80, at: 80.0 / 300), 17)
    }

    func testMixedWidthsAndReverseMotionRetainTheFractionalDistance() {
        let host = Host("a中b", utf16: true)
        var cursor = host.start()
        for (x, before) in [(7.0, ""), (8, "a"), (23, "a"), (24, "a中"), (28, "a中"), (23, "a中"), (8, "a"), (0, "")] {
            host.slide(&cursor, to: x)
            host.settle(&cursor)
            XCTAssertEqual(host.crossed, before, "x=\(x)")
        }
        XCTAssertEqual(host.offsets, [1, 1, -1, -1])
    }

    func testUnreadableContextLeavesTheCountingToTheHost() {
        let position = DocumentPosition(document: UUID(), before: nil, after: nil, selection: nil)
        var cursor = CursorSlide()
        cursor.start(document: .identified(position.document!), position: position, x: 0, at: 0)
        XCTAssertEqual(cursor.moved(to: 24, at: 1), 3)
        XCTAssertEqual(cursor.moved(to: -16, at: 2), -5)
        XCTAssertFalse(cursor.isWaiting)
    }

    func testWholeCharactersAcrossBothHostCountingConventionsAndDirections() {
        let text = "a😀b👨‍👩‍👧e\u{301}中👍🏽z"
        for utf16 in [false, true] {
            for forwards in [false, true] {
                let host = Host(text, utf16: utf16, atEnd: !forwards)
                var cursor = host.start()
                var x = 0.0
                let ordered = forwards ? Array(text) : Array(text.reversed())
                for (index, character) in (ordered + ordered.reversed()).enumerated() {
                    let right = index < text.count ? forwards : !forwards
                    x += (character.isASCII ? 8 : 16) * (right ? 1 : -1)
                    host.slide(&cursor, to: x)
                    host.settle(&cursor)
                    XCTAssertFalse(cursor.isWaiting)
                    let steps = index < text.count ? index + 1 : 2 * text.count - index - 1
                    XCTAssertEqual(host.crossed, String(text.prefix(forwards ? steps : text.count - steps)))
                }
            }
        }
    }

    func testOneFastFrameCrossesEverythingInOrder() {
        let text = "ab😀cd👨‍👩‍👧\n中😀z"
        for utf16 in [false, true] {
            for lines in [false, true] {
                for forwards in [false, true] {
                    let host = Host(text, utf16: utf16, atEnd: !forwards, lines: lines)
                    var cursor = host.start()
                    // 112 pt is exactly the width of the text at this slow speed.
                    host.slide(&cursor, to: forwards ? 112 : -112, after: 10)
                    host.settle(&cursor)
                    XCTAssertEqual(host.crossed, forwards ? text : "", "utf16=\(utf16) lines=\(lines) \(host.offsets)")
                    XCTAssertFalse(cursor.isWaiting)
                }
            }
        }
    }

    func testTheDocumentEndStopsTheCaretAndReversingLeavesItAtOnce() {
        let host = Host("ab", utf16: true, atEnd: true)
        var cursor = host.start()
        host.slide(&cursor, to: 40)
        XCTAssertTrue(cursor.isWaiting)
        host.settle(&cursor)
        XCTAssertEqual(host.offsets, [1])
        host.slide(&cursor, to: 80)
        XCTAssertFalse(cursor.isWaiting)
        XCTAssertEqual(host.offsets, [1])
        host.slide(&cursor, to: 72)
        XCTAssertEqual(host.crossed, "a")
    }

    func testReleaseDuringTheProbeStillCompletesTheCharacter() {
        for utf16 in [false, true] {
            let host = Host("👨‍👩‍👧z", utf16: utf16)
            var cursor = host.start()
            host.slide(&cursor, to: 16)
            XCTAssertEqual(host.offsets, [1])
            cursor.release()
            XCTAssertTrue(cursor.isWaiting)
            XCTAssertTrue(cursor.ownsCallbacks(from: host.identity))
            host.settle(&cursor)
            XCTAssertEqual(host.crossed, "👨‍👩‍👧")
            XCTAssertFalse(cursor.ownsCallbacks(from: host.identity))
        }
    }

    func testNoReportUsesUTF16AndAnotherDocumentForgetsTheUnit() {
        let host = Host("👨‍👩‍👧😀z", utf16: true)
        host.answers = false
        var cursor = host.start()
        let start = host.position
        host.slide(&cursor, to: 16)
        cursor.release(cancelled: true)
        XCTAssertNil(host.crossed)
        XCTAssertEqual(cursor.observe(start, at: 1.1), 0)
        host.move(cursor.observe(start, at: 1.16))
        XCTAssertEqual(host.crossed, "👨‍👩‍👧")
        XCTAssertFalse(cursor.isWaiting)
        host.begin(&cursor)
        host.slide(&cursor, to: 16)
        XCTAssertEqual(host.offsets.last, 2)
        let other = Host("😀z", utf16: false)
        other.begin(&cursor)
        XCTAssertFalse(cursor.ownsCallbacks(from: host.identity))
        other.slide(&cursor, to: 16)
        XCTAssertEqual(other.offsets, [1])
        XCTAssertTrue(cursor.isWaiting)
    }

    func testAQuietReportReplacesAPredictionThatTheHostNeverMatches() {
        // WebKit shows an extra space after a line break.
        let document = UUID()
        func position(_ before: String?, _ after: String?) -> DocumentPosition {
            DocumentPosition(document: document, before: before, after: after, selection: nil)
        }
        let start = position("\n 行", nil)
        let final = position("文字内", "容")
        var cursor = CursorSlide()
        cursor.start(document: .identified(document), position: start, x: 100, at: 0)
        // All of the known text is used up, but the host is one character further on.
        XCTAssertEqual(cursor.moved(to: 50, at: 1), -3)
        XCTAssertTrue(cursor.isWaiting)
        XCTAssertEqual(cursor.observe(start, at: 1.05), 0, "The old context is not an answer, however long it stays")
        XCTAssertEqual(cursor.observe(final, at: 1.06), 0)
        XCTAssertEqual(cursor.observe(start, at: 1.07), 0)
        XCTAssertEqual(cursor.observe(final, at: 1.08), 0)
        XCTAssertEqual(cursor.observe(final, at: 1.10), 0)
        XCTAssertEqual(cursor.observe(final, at: 1.115), -1)
        XCTAssertFalse(cursor.isWaiting)
    }

    func testALongWindowContinuesWithTheHostsNewerContext() {
        // The proxy shows at most 32 characters to the right of the caret.
        let host = Host(String(repeating: "0123456789", count: 8), utf16: true)
        var cursor = host.start()
        host.slide(&cursor, to: 400, after: 10)
        host.settle(&cursor)
        XCTAssertEqual(host.crossed?.count, 50)
        XCTAssertFalse(cursor.isWaiting)
    }
}
