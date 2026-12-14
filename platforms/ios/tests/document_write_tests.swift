import Foundation
import FusionKit
import XCTest
@testable import KeyboardKit

private final class Turns {
    var scheduled: [() -> Void] = []
    var document: DocumentWriteGate.Document? = .identified(UUID())
    lazy var gate = DocumentWriteGate(schedule: { [unowned self] in scheduled.append($0) },
                                      currentDocument: { [unowned self] in document })

    func endTurn() {
        let work = scheduled
        scheduled.removeAll()
        for callback in work { callback() }
    }
}

private final class CoalescingHost: InputHost {
    enum Edit {
        case mark(String), unmark, insert(String), delete
    }

    private let turns: Turns?
    private var sent: [Edit] = []
    private var logicalPrefix = ""
    var committed = ""
    var marked: String?
    var beforeInput: String? { logicalPrefix }
    let hasSelection = false

    init(turns: Turns? = nil) { self.turns = turns }

    func setMarkedText(_ text: String, selectedRange: NSRange) { send(.mark(text), kind: .mark) }
    func unmarkText() { send(.unmark, kind: .unmark) }
    func insertText(_ text: String) { send(.insert(text), kind: .insert) }
    func deleteBackward() { send(.delete, kind: .delete) }

    private var logicalMark: String?

    func send(_ edit: Edit, kind: DocumentWriteGate.Kind) {
        switch edit {
        case .mark(let text): logicalMark = text
        case .unmark:
            logicalPrefix += logicalMark ?? ""
            logicalMark = nil
        case .insert(let text): logicalPrefix += text
        case .delete: logicalPrefix = String(logicalPrefix.dropLast())
        }
        if let turns, let document = turns.document {
            turns.gate.submit(kind, to: document) { [unowned self] in sent.append(edit) }
        } else {
            sent.append(edit)
        }
    }

    func endTurn() {
        // Initial marks are replaced by the final marked edit. Inserts and deletes
        // act first, and a mark following an insert on a marked document can be lost.
        let hadMark = marked != nil
        var finalMark = marked
        var unmarked = false
        var inserted = false
        for edit in sent {
            switch edit {
            case .mark(let text): finalMark = hadMark && inserted ? nil : text; unmarked = false
            case .unmark: unmarked = true
            case .insert(let text): committed += text; inserted = true
            case .delete: if !committed.isEmpty { committed.removeLast() }
            }
        }
        if unmarked {
            committed += finalMark ?? ""
            marked = nil
        } else {
            marked = hadMark && inserted ? nil : finalMark
        }
        sent.removeAll()
        turns?.endTurn()
    }
}

final class DocumentWriteTests: XCTestCase {
    func testAllowedPairsWriteImmediatelyAndEveryOtherPairWaits() {
        typealias Kind = DocumentWriteGate.Kind
        let cases: [Kind] = [.insert, .delete, .mark, .unmark, .move]
        for first in cases {
            for second in cases {
                let turns = Turns()
                let document = turns.document!
                var writes: [Kind] = []
                let allowed = ([.insert, .delete].contains(first) && [.insert, .delete].contains(second))
                    || (first == .mark && [.mark, .unmark].contains(second))
                    || (first == .move && second == .move)
                XCTAssertFalse(turns.gate.submit(first, to: document) { writes.append(first) })
                XCTAssertEqual(turns.gate.submit(second, to: document) { writes.append(second) }, !allowed)
                XCTAssertEqual(writes, allowed ? [first, second] : [first], "\(first) → \(second)")
                turns.endTurn()
                XCTAssertEqual(writes, [first, second])
            }
        }
    }

    func testQueuedWritesKeepTheirOrderAcrossThreeTurns() {
        let turns = Turns()
        let document = turns.document!
        var writes: [DocumentWriteGate.Kind] = []
        for kind: DocumentWriteGate.Kind in [.mark, .unmark, .insert, .delete, .mark, .unmark] {
            turns.gate.submit(kind, to: document) { writes.append(kind) }
        }
        XCTAssertEqual(writes, [.mark, .unmark])
        turns.endTurn()
        XCTAssertEqual(writes, [.mark, .unmark, .insert, .delete])
        turns.endTurn()
        XCTAssertEqual(writes, [.mark, .unmark, .insert, .delete, .mark, .unmark])
        turns.endTurn()
        XCTAssertTrue(turns.scheduled.isEmpty)
    }

    func testChangedDocumentDropsQueueAndFinishDrainsTheCurrentDocument() {
        let turns = Turns()
        let old = turns.document!
        var writes: [String] = []
        turns.gate.submit(.unmark, to: old) { writes.append("unmark") }
        turns.gate.submit(.insert, to: old) { writes.append("old") }
        turns.document = .identified(UUID())
        turns.endTurn()
        XCTAssertEqual(writes, ["unmark"])

        let current = turns.document!
        turns.gate.submit(.mark, to: current) { writes.append("mark") }
        turns.gate.submit(.insert, to: current) { writes.append("insert") }
        turns.gate.submit(.move, to: current) { writes.append("move") }
        turns.gate.finish(for: current)
        XCTAssertEqual(writes, ["unmark", "mark", "insert", "move"])
        turns.endTurn()
        XCTAssertEqual(writes, ["unmark", "mark", "insert", "move"])
    }

    func testCoalescingHostMatchesThePlannerProbe() {
        typealias Edit = CoalescingHost.Edit
        let probes: [(String?, [[Edit]], String, String?)] = [
            ("ni", [[.mark("C"), .unmark, .insert("L")]], "LC", nil),
            ("ni", [[.mark("CL"), .unmark]], "CL", nil),
            ("ni", [[.insert("C"), .insert("L")]], "CL", nil),
            ("ni", [[.mark("C"), .unmark], [.insert("L")]], "CL", nil),
            ("ni", [[.mark("C"), .unmark, .mark("n")]], "", "n"),
            ("ni", [[.mark("C"), .unmark], [.mark("n")]], "C", "n"),
            ("ni", [[.insert("C"), .mark("n")]], "C", nil),
            ("ni", [[.unmark, .insert("L")]], "Lni", nil),
            ("ni", [[.mark("C"), .unmark, .delete]], "C", nil),
            ("ni", [[.mark("C"), .unmark], [.delete]], "", nil),
            (nil, [[.insert("C"), .delete]], "", nil),
            (nil, [[.insert("CD"), .delete, .insert("E")]], "CE", nil),
            (nil, [[.delete, .insert("D")]], "D", nil),
            (nil, [[.mark("C"), .unmark, .insert("L")]], "LC", nil),
        ]
        for (index, probe) in probes.enumerated() {
            let (initial, batches, committed, marked) = probe
            let host = CoalescingHost()
            if let initial { host.setMarkedText(initial, selectedRange: NSRange()); host.endTurn() }
            for batch in batches {
                for edit in batch {
                    switch edit {
                    case .mark(let text): host.setMarkedText(text, selectedRange: NSRange())
                    case .unmark: host.unmarkText()
                    case .insert(let text): host.insertText(text)
                    case .delete: host.deleteBackward()
                    }
                }
                host.endTurn()
            }
            XCTAssertEqual(host.committed, committed, "probe \(index)")
            XCTAssertEqual(host.marked, marked, "probe \(index)")
        }
    }

    private func typing(scheme: String = "quanpin", full: Bool = false) throws -> Typing {
        let key = full ? "FUSION_IME_FULL_DICT" : "FUSION_IME_TEST_DICT"
        if full && ProcessInfo.processInfo.environment[key] == nil { throw XCTSkip("Requires the full dictionary") }
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment[key])
        var settings = AppPreferences.defaults
        settings.scheme = scheme
        settings.incognito = true
        let typing = Typing(dictionary: URL(fileURLWithPath: path), settings: settings)
        XCTAssertFalse(typing.dictionaryFailed)
        return typing
    }

    private func type(_ keys: String, into typing: Typing, host: CoalescingHost, slow: Bool = false,
                      deferred: Bool = false) {
        for key in keys.unicodeScalars {
            typing.send(.key(Key(character: key), 1), to: host, deferReading: deferred)
            if slow { host.endTurn() }
        }
    }

    func testFlightNumberAndChineseCandidateBeforeDigitAtBothSpeeds() throws {
        for slow in [false, true] {
            for (reading, digits, expected) in [("as", "299", "as299"), ("vsgo", "1", "中国1")] {
                let typing = try typing(scheme: "weiruan", full: true)
                let host = CoalescingHost(turns: Turns())
                type(reading, into: typing, host: host, slow: slow)
                for digit in digits.unicodeScalars {
                    typing.send(.digit(digit), to: host)
                    if slow { host.endTurn() }
                }
                host.endTurn()
                host.endTurn()
                XCTAssertEqual(host.committed, expected)
                XCTAssertNil(host.marked)
            }
        }
    }

    func testDeferredReadingPartialCandidateAndExplicitFullwidthPunctuation() throws {
        for deferred in [false, true] {
            let typing = try typing()
            let host = CoalescingHost(turns: Turns())
            type("zhongguo", into: typing, host: host, deferred: deferred)
            typing.send(.digit("1"), to: host)
            typing.flushPendingReading(to: host)
            host.endTurn()
            XCTAssertEqual(host.committed, "中国1")
            XCTAssertNil(host.marked)
        }
        let partial = try typing(scheme: "weiruan", full: true)
        let host = CoalescingHost(turns: Turns())
        let reading = "vsgoqzx"
        type(reading, into: partial, host: host)
        let first = try XCTUnwrap(partial.composition?.candidates.first)
        XCTAssertGreaterThan(first.coveredKeys, 0)
        XCTAssertLessThan(first.coveredKeys, reading.count)
        partial.send(.digit("2"), to: host)
        host.endTurn()
        XCTAssertEqual(host.committed, first.text + reading.dropFirst(first.coveredKeys) + "2")
        XCTAssertNil(host.marked)

        let punctuation = try typing()
        let punctuationHost = CoalescingHost(turns: Turns())
        type("zhongguo", into: punctuation, host: punctuationHost)
        type("。。", into: punctuation, host: punctuationHost)
        punctuationHost.endTurn()
        punctuationHost.endTurn()
        XCTAssertEqual(punctuationHost.committed, "中国。。")
        XCTAssertNil(punctuationHost.marked)
    }

    func testSameTurnActionsPreserveTextAfterCommitting() throws {
        let cases: [(InputAction, InputAction, String, String?)] = [
            (.key(Key(character: " "), 1), .key(Key(character: ","), 1), "中国，", nil),
            (.key(Key(character: " "), 1), .digit("1"), "中国1", nil),
            (.key(Key(character: " "), 1), .key(Key(character: "n"), 1), "中国", "n"),
            (.select(0), .key(Key(character: "n"), 1), "中国", "n"),
            (.key(Key(character: " "), 1), .key(Key(.backspace), 1), "中", nil),
        ]
        for (first, next, committed, marked) in cases {
            let typing = try typing()
            let host = CoalescingHost(turns: Turns())
            type("zhongguo", into: typing, host: host, slow: true)
            typing.send(first, to: host)
            typing.send(next, to: host)
            host.endTurn()
            host.endTurn()
            XCTAssertEqual(host.committed, committed, "\(first), \(next)")
            XCTAssertEqual(host.marked, marked, "\(first), \(next)")
        }
    }
}
