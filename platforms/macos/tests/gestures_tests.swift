import Foundation
import XCTest
@testable import FusionKit

final class GestureTests: XCTestCase {
    func testShiftSidesAndTimeWindow() {
        for (setting, left, right) in [
            (ShiftToggle.both, true, true), (.left, true, false), (.right, false, true), (.off, false, false),
        ] {
            for (side, expected) in [(ShiftSide.left, left), (.right, right)] {
                var tap = ShiftTap()
                XCTAssertFalse(tap.change(side: side, down: true, otherModifier: false, time: 1,
                                          interruptions: 0, setting: setting))
                XCTAssertEqual(tap.change(side: side, down: false, otherModifier: false, time: 1.5,
                                          interruptions: 0, setting: setting), expected)
            }
        }
        var tap = ShiftTap()
        _ = tap.change(side: .left, down: true, otherModifier: false, time: 1, interruptions: 0, setting: .both)
        XCTAssertFalse(tap.change(side: .left, down: false, otherModifier: false, time: 1.501,
                                  interruptions: 0, setting: .both))
    }

    func testRepeatedShiftEventsFromTheHostCountOnce() {
        // macOS 26 hosts may send each flagsChanged twice (M13 system log).
        var tap = ShiftTap()
        XCTAssertFalse(tap.change(side: .left, down: true, otherModifier: false, time: 1, interruptions: 0, setting: .both))
        XCTAssertFalse(tap.change(side: .left, down: true, otherModifier: false, time: 1.015, interruptions: 0,
                                  setting: .both))
        XCTAssertTrue(tap.change(side: .left, down: false, otherModifier: false, time: 1.15, interruptions: 0,
                                 setting: .both))
        XCTAssertFalse(tap.change(side: .left, down: false, otherModifier: false, time: 1.165, interruptions: 0,
                                  setting: .both), "the duplicate release does not toggle back")
        // The limit still counts from the first press.
        _ = tap.change(side: .right, down: true, otherModifier: false, time: 2, interruptions: 0, setting: .both)
        _ = tap.change(side: .right, down: true, otherModifier: false, time: 2.4, interruptions: 0, setting: .both)
        XCTAssertFalse(tap.change(side: .right, down: false, otherModifier: false, time: 2.6, interruptions: 0,
                                  setting: .both))
        // Pressing the other Shift is a chord, not a duplicate.
        _ = tap.change(side: .left, down: true, otherModifier: false, time: 3, interruptions: 0, setting: .both)
        _ = tap.change(side: .right, down: true, otherModifier: false, time: 3.05, interruptions: 0, setting: .both)
        XCTAssertFalse(tap.change(side: .left, down: false, otherModifier: false, time: 3.1, interruptions: 0,
                                  setting: .both))
    }

    func testShiftCancelledByAnotherKeyModifierOrMouseClick() {
        var tap = ShiftTap()
        func down(interruptions: UInt32 = 0) {
            _ = tap.change(side: .left, down: true, otherModifier: false, time: 1,
                           interruptions: interruptions, setting: .both)
        }
        func up(interruptions: UInt32 = 0) -> Bool {
            tap.change(side: .left, down: false, otherModifier: false, time: 1.1,
                       interruptions: interruptions, setting: .both)
        }
        down()
        tap.cancel()
        XCTAssertFalse(up())
        down()
        XCTAssertFalse(up(interruptions: 1))
        down()
        XCTAssertFalse(tap.change(side: .right, down: true, otherModifier: true, time: 1.05,
                                  interruptions: 0, setting: .both))
        XCTAssertFalse(up())
        down(interruptions: 1)
        XCTAssertTrue(up(interruptions: 1))
    }

    func testPunctuationRepeatRequiresSameKeyCursorTextAndTime() {
        var tracker = PunctuationRepeatTracker()
        var settings = Settings()
        let cursor = PunctuationCursor(location: 5, before: "like,")
        XCTAssertEqual(tracker.mode(for: comma(at: 0), cursor: cursor, settings: settings), .track)
        tracker.record(comma(at: 0), cursor: cursor, suffix: ",", expectedEnd: 5)
        XCTAssertEqual(tracker.mode(for: comma(at: 0.6), cursor: cursor, settings: settings), .continued)
        XCTAssertEqual(tracker.mode(for: comma(at: 0.601), cursor: cursor, settings: settings), .track)
        XCTAssertEqual(tracker.mode(for: comma(at: 0.2, code: 50), cursor: cursor, settings: settings), .track)
        XCTAssertEqual(tracker.mode(for: comma(at: 0.2, mouse: 1), cursor: cursor, settings: settings), .track)
        XCTAssertEqual(tracker.mode(for: comma(at: 0.2), cursor: nil, settings: settings), .track)
        let moved = PunctuationCursor(location: 10, before: "like,like,")
        XCTAssertEqual(tracker.mode(for: comma(at: 0.2), cursor: moved, settings: settings), .track)
        let edited = PunctuationCursor(location: 5, before: "bike,")
        XCTAssertEqual(tracker.mode(for: comma(at: 0.2), cursor: edited, settings: settings), .track)
        XCTAssertEqual(tracker.mode(for: comma(at: 0.2, repeatKey: true), cursor: cursor, settings: settings), .disabled)
        settings.punctuationRepeatMS = 150
        XCTAssertEqual(tracker.mode(for: comma(at: 0.2), cursor: cursor, settings: settings), .track)
        settings.punctuationRepeat = false
        XCTAssertEqual(tracker.mode(for: comma(at: 0.1), cursor: cursor, settings: settings), .disabled)
        settings.punctuationRepeat = true
        settings.englishMode = true
        XCTAssertEqual(tracker.mode(for: comma(at: 0.1), cursor: cursor, settings: settings), .disabled)
        settings.englishMode = false
        settings.punctuation = .alwaysFullwidth
        XCTAssertEqual(tracker.mode(for: comma(at: 0.1), cursor: cursor, settings: settings), .continued)
        tracker.clear()
        XCTAssertEqual(tracker.mode(for: comma(at: 0.1), cursor: cursor, settings: Settings()), .track)
    }

    func testSessionCyclesOnlyTheInsertedPunctuation() throws {
        // T63: following the language, the cycle after English starts at ","
        // and goes "，" then "、".
        var followLanguage = Settings()
        followLanguage.punctuation = .followLanguage
        try cycleCommas(after: "like", settings: followLanguage, expected: [",", "，", "、", ","])
        // T64: always fullwidth, the default since 2026-12-10, starts at "，" even after English.
        try cycleCommas(after: "like", settings: Settings(), expected: ["，", "、", ",", "，"])

        let session = try Engine(settings: followLanguage).makeSession()
        let repeated = try session.punctuation(Key(character: ",", modifiers: .repeating),
                                                context: InputContext(before: "like,"), repeatMode: .continued)
        XCTAssertEqual(repeated.deleteBefore, 0)
        XCTAssertTrue(repeated.suffix.isEmpty)
        XCTAssertFalse(repeated.composition.handled)
    }

    private func cycleCommas(after start: String, settings: Settings, expected: [String]) throws {
        let session = try Engine(settings: settings).makeSession()
        let key = Key(character: ",")
        var tracker = PunctuationRepeatTracker()
        var text = start
        func cursor() -> PunctuationCursor { PunctuationCursor(location: text.utf16.count, before: text) }
        for (index, comma) in expected.enumerated() {
            let (time, delete) = (Double(index) * 0.2, index == 0 ? 0 : 1)
            let stroke = self.comma(at: time)
            let before = cursor()
            let mode = tracker.mode(for: stroke, cursor: before, settings: settings)
            let edit = try session.punctuation(key, context: InputContext(before: text), repeatMode: mode)
            XCTAssertEqual(edit.deleteBefore, delete)
            let commit = edit.composition.commit
            let end: Int?
            if delete == 0 {
                text += commit
                end = cursor().location
            } else {
                end = tracker.replace(commit, deleteBefore: delete, cursor: before) { value, range in
                    let replace = range ?? NSRange(location: text.utf16.count, length: 0)
                    text = (text as NSString).replacingCharacters(in: replace, with: value)
                } readCursor: { cursor() }
            }
            tracker.record(stroke, cursor: cursor(), suffix: edit.suffix, expectedEnd: end)
            XCTAssertEqual(text, start + comma, "\(settings.punctuation) press \(index + 1)")
        }
    }

    func testReplacementUsesUTF16AndFallsBackWhenHostRejectsRange() {
        var tracker = PunctuationRepeatTracker()
        let original = PunctuationCursor(location: 4, before: "字😀!")
        tracker.record(comma(at: 0), cursor: original, suffix: "😀!", expectedEnd: 4)
        XCTAssertNil(tracker.replacementRange(deleteBefore: 1, cursor: original))
        XCTAssertEqual(tracker.replacementRange(deleteBefore: 2, cursor: original), NSRange(location: 1, length: 3))

        var ranges: [NSRange?] = []
        XCTAssertNil(tracker.replace("。", deleteBefore: 2, cursor: original) { text, range in
            XCTAssertEqual(text, "。")
            ranges.append(range)
        } readCursor: { original })
        XCTAssertEqual(ranges, [NSRange(location: 1, length: 3), nil])

        ranges.removeAll()
        XCTAssertNil(tracker.replace("。", deleteBefore: 2, cursor: original) { _, range in
            ranges.append(range)
        } readCursor: { nil })
        XCTAssertEqual(ranges, [NSRange(location: 1, length: 3)])
    }

    private func comma(at time: TimeInterval, code: UInt16 = 43, mouse: UInt32 = 0,
                       repeatKey: Bool = false) -> PunctuationStroke {
        PunctuationStroke(keyCode: code, scalar: ",", time: time, mouseClicks: mouse, isRepeat: repeatKey)
    }
}
